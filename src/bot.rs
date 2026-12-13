use crate::{
    config::Config,
    crypto::Crypto,
    db::{AutoCommand, BotRecord, Db},
    engine::{BotState, Cmd},
    error::{ApiError, ApiResult},
    inv, live,
};
use azalea::{Client, Event, WalkDirection, client_chat::ChatPacket};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::broadcast, sync::mpsc::UnboundedSender, task::JoinHandle, time::sleep};

pub static MANAGER: OnceLock<Arc<Manager>> = OnceLock::new();

const MAX_LOG: usize = 200;
const MAX_ATTEMPTS: u32 = 3; // reconnect after 10 s, 20 s, 30 s
const SWITCH_COOLDOWN: Duration = Duration::from_secs(8);
const RESUME_GAP: Duration = Duration::from_secs(4);
const HOLD_TIMEOUT: Duration = Duration::from_millis(1500);
pub const CONTROL_KEYS: [&str; 6] = ["forward", "back", "left", "right", "jump", "sneak"];
pub const DIRECTIONS: [&str; 6] = ["north", "south", "east", "west", "up", "down"];

/// Shared by everything: database, crypto, config, the event hub and the way into Azalea.
pub struct Ctx {
    pub db: Db,
    pub crypto: Crypto,
    pub cfg: &'static Config,
    pub hub: broadcast::Sender<(i64, String)>,
    pub cmd_tx: UnboundedSender<Cmd>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum St {
    #[default]
    Offline,
    Connecting,
    Online,
}
impl St {
    fn as_str(self) -> &'static str {
        match self {
            St::Offline => "offline",
            St::Connecting => "connecting",
            St::Online => "online",
        }
    }
}

#[derive(Default)]
struct Rt {
    state: St,
    log: VecDeque<String>,
    client: Option<Client>,
    epoch: u64,
    manual_quit: bool,
    attempts: u32,
    reconnect_at: Option<u64>, // unix ms
    reconnect_task: Option<JoinHandle<()>>,
    auto_run: u64,
    frozen: bool, // the server is shutting down: keep the saved running flag
    joined: bool, // spawned at least once on this connection
    last_auto_at: Option<Instant>,
    held: HashMap<String, Instant>,
}

pub struct Bot {
    pub record: Mutex<BotRecord>,
    rt: Mutex<Rt>,
    ctx: Arc<Ctx>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn offline() -> ApiError {
    ApiError::new(409, "Bot is offline")
}

fn walk_direction(keys: &[String]) -> WalkDirection {
    let has = |k: &str| keys.iter().any(|x| x == k);
    let fwd = has("forward") as i8 - has("back") as i8;
    let side = has("right") as i8 - has("left") as i8;
    match (fwd, side) {
        (1, 0) => WalkDirection::Forward,
        (-1, 0) => WalkDirection::Backward,
        (0, -1) => WalkDirection::Left,
        (0, 1) => WalkDirection::Right,
        (1, 1) => WalkDirection::ForwardRight,
        (1, -1) => WalkDirection::ForwardLeft,
        (-1, 1) => WalkDirection::BackwardRight,
        (-1, -1) => WalkDirection::BackwardLeft,
        _ => WalkDirection::None,
    }
}

fn apply_keys(c: &Client, keys: &[String]) {
    let has = |k: &str| keys.iter().any(|x| x == k);
    c.walk(walk_direction(keys));
    let _ = c.set_jumping(has("jump"));
    let _ = c.set_crouching(has("sneak"));
}

/// Automine: the bot never walks, it only digs what it looks at.
fn apply_mine(c: &Client, direction: Option<&str>, on: bool) {
    if on {
        if let Some(d) = direction {
            // Minecraft degrees: yaw 0 = south, 90 = west, 180 = north, -90 = east; pitch -90 = up
            let (yaw, pitch) = match d {
                "north" => (180.0, 0.0),
                "south" => (0.0, 0.0),
                "east" => (-90.0, 0.0),
                "west" => (90.0, 0.0),
                "up" => (0.0, -90.0),
                "down" => (0.0, 90.0),
                _ => (0.0, 0.0),
            };
            let _ = c.set_direction(yaw, pitch);
        }
        c.left_click_mine(true);
    } else {
        c.left_click_mine(false);
    }
}

impl Bot {
    fn new(record: BotRecord, ctx: Arc<Ctx>) -> Arc<Bot> {
        Arc::new(Bot { record: Mutex::new(record), rt: Mutex::new(Rt::default()), ctx })
    }
    fn rt(&self) -> MutexGuard<'_, Rt> {
        lock(&self.rt)
    }
    pub fn id(&self) -> String {
        lock(&self.record).id.clone()
    }
    pub fn owner(&self) -> i64 {
        lock(&self.record).owner_id
    }
    pub fn record(&self) -> BotRecord {
        lock(&self.record).clone()
    }
    pub fn state_str(&self) -> &'static str {
        self.rt().state.as_str()
    }
    pub fn is_offline(&self) -> bool {
        self.rt().state == St::Offline
    }
    pub fn log(&self) -> Vec<String> {
        self.rt().log.iter().cloned().collect()
    }

    fn emit(&self, v: Value) {
        let _ = self.ctx.hub.send((self.owner(), v.to_string()));
    }
    fn persist(&self) {
        self.ctx.db.save_bot(&self.record());
    }
    fn push(&self, line: impl Into<String>) {
        let line = line.into();
        {
            let mut rt = self.rt();
            rt.log.push_back(line.clone());
            if rt.log.len() > MAX_LOG {
                rt.log.pop_front();
            }
        }
        self.emit(json!({ "type": "line", "id": self.id(), "text": line }));
    }
    fn changed(&self) {
        // wanted online: connecting, online, or waiting to reconnect
        let wanted = {
            let rt = self.rt();
            rt.state != St::Offline || rt.reconnect_at.is_some()
        };
        self.set_running(wanted);
        self.emit(json!({ "type": "changed", "id": self.id() }));
    }
    /// Saved, so the bot starts again after a restart of the server. Not while the server shuts down.
    fn set_running(&self, value: bool) {
        if self.rt().frozen {
            return;
        }
        {
            let mut r = lock(&self.record);
            if r.running == value {
                return;
            }
            r.running = value;
        }
        self.persist();
    }
    pub fn freeze(&self) {
        self.rt().frozen = true;
    }

    // ---- connection ----

    /// Start by hand: cancels a pending reconnect and resets the attempt counter.
    pub fn join(self: &Arc<Self>) -> bool {
        self.cancel_reconnect();
        {
            let mut rt = self.rt();
            rt.attempts = 0;
            rt.manual_quit = false;
        }
        self.set_running(true);
        self.connect()
    }

    fn connect(self: &Arc<Self>) -> bool {
        let epoch = {
            let mut rt = self.rt();
            if rt.state != St::Offline {
                return false;
            }
            rt.state = St::Connecting;
            rt.epoch += 1;
            rt.epoch
        };
        let r = self.record();
        crate::info!("[{}] Connecting to {}:{}", r.id, r.host, r.port);
        self.changed();
        let _ = self.ctx.cmd_tx.send(Cmd::Join { id: r.id, epoch, username: r.username, host: r.host, port: r.port });
        true
    }

    /// Called by the engine when the client exists (it may already have been told to stop).
    pub fn attach(&self, epoch: u64, client: Client) {
        let mut rt = self.rt();
        if rt.epoch == epoch {
            rt.client = Some(client);
        } else {
            drop(rt);
            client.disconnect(); // quit while it was still connecting
        }
    }

    pub fn quit(self: &Arc<Self>) -> bool {
        {
            let mut rt = self.rt();
            rt.manual_quit = true;
            rt.auto_run += 1;
            rt.attempts = 0;
        }
        self.set_running(false);
        let waiting = self.cancel_reconnect();
        let (state, client) = {
            let rt = self.rt();
            (rt.state, rt.client.clone())
        };
        if state == St::Offline {
            if waiting {
                self.push("> Reconnect cancelled");
                self.changed();
                return true;
            }
            return false;
        }
        if let Some(c) = client {
            c.disconnect();
        }
        self.finish("Disconnected");
        true
    }

    pub async fn rejoin(self: &Arc<Self>) {
        self.cancel_reconnect();
        if !self.is_offline() {
            self.quit();
        }
        self.join();
    }

    /// The connection ended (kick, error, quit). Idempotent: Azalea can report the same end twice.
    fn finish(self: &Arc<Self>, reason: &str) {
        let auto = self.record().auto_reconnect;
        let reconnect = {
            let mut rt = self.rt();
            if rt.state == St::Offline && rt.client.is_none() {
                return;
            }
            rt.held.clear();
            rt.auto_run += 1;
            rt.joined = false;
            rt.client = None;
            rt.state = St::Offline;
            rt.epoch += 1; // events of the old connection are ignored from now on
            !rt.manual_quit && auto
        };
        crate::info!("[{}] Disconnected: {reason}", self.id());
        self.push(format!("> Disconnected: {reason}"));
        if reconnect {
            self.schedule_reconnect();
        } else {
            self.changed();
        }
    }

    fn cancel_reconnect(&self) -> bool {
        let mut rt = self.rt();
        rt.reconnect_at = None;
        match rt.reconnect_task.take() {
            Some(h) => {
                h.abort();
                true
            }
            None => false,
        }
    }

    /// Retry after 10 s, then 20 s, then 30 s. A successful spawn resets the counter.
    fn schedule_reconnect(self: &Arc<Self>) {
        let step = {
            let mut rt = self.rt();
            if rt.attempts >= MAX_ATTEMPTS {
                rt.attempts = 0;
                None
            } else {
                rt.attempts += 1;
                let delay = rt.attempts as u64 * 10_000;
                rt.reconnect_at = Some(now_ms() + delay);
                Some((rt.attempts, delay))
            }
        };
        let Some((n, delay)) = step else {
            self.push(format!("> Reconnect stopped after {MAX_ATTEMPTS} attempts"));
            self.changed();
            return;
        };
        self.push(format!("> Reconnecting in {}s ({n}/{MAX_ATTEMPTS})", delay / 1000));
        let me = self.clone();
        let handle = tokio::spawn(async move {
            sleep(Duration::from_millis(delay)).await;
            {
                let mut rt = me.rt();
                rt.reconnect_task = None;
                rt.reconnect_at = None;
            }
            me.connect();
        });
        self.rt().reconnect_task = Some(handle);
        self.changed();
    }

    // ---- events from Azalea ----

    pub fn on_event(self: &Arc<Self>, client: Client, event: Event, epoch: u64) {
        if self.rt().epoch != epoch {
            return;
        }
        match event {
            Event::Login => {
                // the first login is the initial join, a later one after the first spawn is a proxy server switch
                if self.rt().joined {
                    self.on_switch(client);
                }
            }
            Event::Spawn => self.on_spawn(client),
            Event::Chat(m) => {
                if let ChatPacket::System(p) = &m {
                    if p.overlay {
                        return; // the action bar is resent every tick by some servers
                    }
                }
                let text = m.message().to_string();
                let text = text.trim();
                if !text.is_empty() && self.record().chat {
                    self.push(text);
                }
            }
            Event::AddPlayer(_) | Event::RemovePlayer(_) => self.changed(),
            Event::Disconnect(reason) => {
                let text = reason.map(|r| r.to_string()).unwrap_or_else(|| "Connection closed".into());
                self.finish(&text);
            }
            Event::ConnectionFailed(e) => self.finish(&format!("Connection failed: {e}")),
            _ => {}
        }
    }

    fn on_spawn(self: &Arc<Self>, client: Client) {
        {
            let mut rt = self.rt();
            rt.client = Some(client.clone());
            if rt.joined {
                return; // respawn or world change, not a new join
            }
            rt.joined = true;
            rt.state = St::Online;
            rt.attempts = 0;
        }
        let r = self.record();
        crate::info!("[{}] Spawned", r.id);
        self.push(format!("> Spawned on {}:{}", r.host, r.port));
        self.changed();
        match self.ctx.crypto.decrypt(&r.password_enc, &r.id) {
            Some(pw) => client.chat(format!("/login {pw}")),
            None => {
                crate::error!("[{}] Saved password cannot be decrypted", r.id);
                self.push("> Saved password cannot be read, recreate the bot");
            }
        }
        self.run_auto_commands(client.clone());
        if r.automine {
            let label = r.direction.as_deref().map(|d| format!(" ({d})")).unwrap_or_default();
            self.push(format!("> Automine resumed{label}"));
            apply_mine(&client, r.direction.as_deref(), true);
        }
    }

    /// A proxy (BungeeCord, Velocity) that moves the bot to another server sends a new login on the same
    /// connection. A switch within a few seconds of an auto command is most likely caused by it and is ignored.
    fn on_switch(self: &Arc<Self>, client: Client) {
        if self.rt().last_auto_at.is_some_and(|t| t.elapsed() < SWITCH_COOLDOWN) {
            return;
        }
        self.push("> Moved to another server");
        self.run_auto_commands(client);
    }

    /// Auto commands in order: wait the delay of each one, then send it.
    fn run_auto_commands(self: &Arc<Self>, client: Client) {
        let commands = self.record().auto_commands;
        if commands.is_empty() {
            return;
        }
        let (run, epoch) = {
            let mut rt = self.rt();
            rt.auto_run += 1;
            (rt.auto_run, rt.epoch)
        };
        let me = self.clone();
        tokio::spawn(async move {
            for AutoCommand { command, delay } in commands {
                sleep(Duration::from_millis(delay)).await;
                {
                    let mut rt = me.rt();
                    if rt.auto_run != run || rt.epoch != epoch {
                        return;
                    }
                    rt.last_auto_at = Some(Instant::now());
                }
                client.chat(command);
            }
        });
    }

    // ---- control ----

    fn online_client(&self) -> ApiResult<Client> {
        let rt = self.rt();
        match (&rt.client, rt.state) {
            (Some(c), St::Online) => Ok(c.clone()),
            _ => Err(offline()),
        }
    }

    pub fn say(&self, text: &str) -> bool {
        match self.online_client() {
            Ok(c) => {
                c.chat(text.to_string());
                true
            }
            Err(_) => false,
        }
    }

    /// A pressed key stays held until released. As a safety net it releases after 1.5 s without a refresh
    /// (the page refreshes every 400 ms), so a lost message can never leave the bot walking.
    pub fn control(&self, key: &str, on: bool) -> bool {
        let Ok(client) = self.online_client() else { return false };
        let keys = {
            let mut rt = self.rt();
            if on {
                rt.held.insert(key.to_string(), Instant::now() + HOLD_TIMEOUT);
            } else {
                rt.held.remove(key);
            }
            rt.held.keys().cloned().collect::<Vec<_>>()
        };
        apply_keys(&client, &keys);
        true
    }

    pub fn expire_held(&self) {
        let (client, keys) = {
            let mut rt = self.rt();
            let now = Instant::now();
            let before = rt.held.len();
            rt.held.retain(|_, until| *until > now);
            if rt.held.len() == before {
                return;
            }
            (rt.client.clone(), rt.held.keys().cloned().collect::<Vec<_>>())
        };
        if let Some(c) = client {
            apply_keys(&c, &keys);
        }
    }

    pub fn set_automine(&self, enabled: bool, direction: Option<String>) {
        let changed = {
            let mut r = lock(&self.record);
            if r.automine == enabled && r.direction == direction {
                return;
            }
            r.automine = enabled;
            r.direction = direction.clone();
            true
        };
        let _ = changed;
        let label = direction.as_deref().map(|d| format!(" ({d})")).unwrap_or_default();
        match self.online_client() {
            Ok(c) => {
                self.push(if enabled { format!("> Automine enabled{label}") } else { "> Automine disabled".into() });
                apply_mine(&c, direction.as_deref(), enabled);
            }
            Err(_) => self.push(format!(
                "> Automine {}, {}",
                if enabled { "enabled" } else { "disabled" },
                if enabled { "starts when the bot joins" } else { "saved" }
            )),
        }
    }

    pub fn set_chat(&self, enabled: bool) {
        lock(&self.record).chat = enabled;
    }

    pub fn set_auto_reconnect(&self, enabled: bool) {
        lock(&self.record).auto_reconnect = enabled;
        if !enabled && self.cancel_reconnect() {
            self.rt().attempts = 0;
            self.push("> Reconnect cancelled");
            self.changed();
        }
    }

    pub fn set_auto_commands(&self, commands: Vec<AutoCommand>) {
        lock(&self.record).auto_commands = commands;
    }

    // ---- inventory ----

    pub fn inventory_view(&self) -> ApiResult<Value> {
        inv::view(&self.online_client()?, azalea::protocol::packets::VERSION_NAME)
    }
    pub fn move_item(&self, from: usize, to: usize) -> ApiResult<()> {
        inv::move_item(&self.online_client()?, from, to)
    }
    pub fn drop_item(&self, slot: usize, all: bool) -> ApiResult<()> {
        inv::throw(&self.online_client()?, slot, all)
    }
    pub fn select_hotbar(&self, slot: u8) -> ApiResult<()> {
        inv::hold(&self.online_client()?, slot);
        Ok(())
    }

    // ---- views ----

    fn activity(&self, r: &BotRecord) -> String {
        let (state, client, reconnect_at, attempts, held) = {
            let rt = self.rt();
            (rt.state, rt.client.clone(), rt.reconnect_at, rt.attempts, rt.held.keys().cloned().collect::<Vec<_>>())
        };
        match state {
            St::Connecting => return "Connecting".into(),
            St::Offline => {
                return match reconnect_at {
                    None => "Offline".into(),
                    Some(at) => format!(
                        "Reconnecting in {}s ({attempts}/{MAX_ATTEMPTS})",
                        at.saturating_sub(now_ms()).div_ceil(1000)
                    ),
                };
            }
            St::Online => {}
        }
        if !held.is_empty() {
            return format!("Moving: {}", held.join(", "));
        }
        if r.automine {
            let text = match client.as_ref().and_then(live::target_block) {
                Some(name) => format!("Mining {name}"),
                None => "No block in reach".into(),
            };
            return format!("Automine: {text}");
        }
        "Idle".into()
    }

    pub fn view(&self) -> Value {
        let r = self.record();
        let (state, client, reconnecting) = {
            let rt = self.rt();
            (rt.state, rt.client.clone(), rt.reconnect_at.is_some())
        };
        let mut v = json!({
            "id": r.id, "username": r.username, "host": r.host, "port": r.port,
            "state": state.as_str(), "automine": r.automine, "chat": r.chat,
            "autoReconnect": r.auto_reconnect, "autoCommands": r.auto_commands,
            "reconnecting": reconnecting, "activity": self.activity(&r), "players": [],
        });
        if let Some(d) = &r.direction {
            v["direction"] = json!(d);
        }
        let Some(c) = client.filter(|_| state == St::Online) else { return v };
        if let Ok(h) = c.health() {
            v["health"] = json!(h);
        }
        if let Ok(h) = c.hunger() {
            v["food"] = json!(h.food);
        }
        if let Ok(p) = c.position() {
            v["position"] = json!(format!("{:.0}, {:.0}, {:.0}", p.x, p.y, p.z));
        }
        if let Ok(tab) = c.tab_list() {
            if let Some(me) = tab.get(&c.uuid()) {
                v["ping"] = json!(me.latency);
            }
            let mut players: Vec<_> = tab
                .values()
                .map(|p| {
                    let name = p.profile.name.clone();
                    let bedrock = name.starts_with(&self.ctx.cfg.bedrock_prefix);
                    json!({ "name": name, "ping": p.latency, "bedrock": bedrock })
                })
                .collect();
            players.sort_by_key(|p| p["name"].as_str().unwrap_or("").to_lowercase());
            v["players"] = json!(players);
        }
        v
    }

    pub fn live_view(&self, radius: i32) -> Option<Value> {
        let c = self.online_client().ok()?;
        let r = self.record();
        live::build(&c, &r.id, azalea::protocol::packets::VERSION_NAME, &self.activity(&r), radius)
    }
}

// ---------------------------------------------------------------------------------------------

type Account = (String, String, u16); // username, host, port (lowercase compared)
fn same_account(a: &Account, b: &Account) -> bool {
    a.0.eq_ignore_ascii_case(&b.0) && a.1.eq_ignore_ascii_case(&b.1) && a.2 == b.2
}
fn account_of(r: &BotRecord) -> Account {
    (r.username.clone(), r.host.clone(), r.port)
}

pub struct Manager {
    bots: Mutex<HashMap<String, Arc<Bot>>>,
    pub ctx: Arc<Ctx>,
}

impl Manager {
    pub fn new(ctx: Arc<Ctx>) -> Arc<Manager> {
        Arc::new(Manager { bots: Mutex::new(HashMap::new()), ctx })
    }

    /// Loads bots from the database. Safe to call again, bots that are loaded are kept.
    pub fn restore(&self) {
        for record in self.ctx.db.load_bots() {
            let mut bots = lock(&self.bots);
            if !bots.contains_key(&record.id) {
                bots.insert(record.id.clone(), Bot::new(record, self.ctx.clone()));
            }
        }
        crate::info!("Loaded {} bot(s)", lock(&self.bots).len());
    }

    /// Start the bots that were running when the server stopped, a few seconds apart per game server.
    pub async fn resume(self: Arc<Self>) {
        let mut last_start: HashMap<String, Instant> = HashMap::new();
        for bot in self.all() {
            let r = bot.record();
            if !r.running {
                continue;
            }
            let server = format!("{}:{}", r.host.to_lowercase(), r.port);
            if let Some(t) = last_start.get(&server) {
                let wait = (*t + RESUME_GAP).saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    sleep(wait).await;
                }
            }
            // the user may have quit, deleted or started the bot while it waited
            let still = self.get(&r.id).is_some_and(|b| Arc::ptr_eq(&b, &bot));
            if !still || !bot.record().running || !bot.is_offline() {
                continue;
            }
            if self.in_use(&bot) {
                crate::warn!("[{}] Not started, the account is already in use", r.id);
                continue;
            }
            crate::info!("[{}] Starting again after a restart", r.id);
            bot.join();
            last_start.insert(server, Instant::now());
        }
    }

    /// Disconnect all bots politely without forgetting which ones were running.
    pub fn shutdown(&self) {
        let bots = self.all();
        for b in &bots {
            b.freeze();
        }
        for b in &bots {
            b.quit();
        }
    }

    pub fn get(&self, id: &str) -> Option<Arc<Bot>> {
        lock(&self.bots).get(id).cloned()
    }
    pub fn all(&self) -> Vec<Arc<Bot>> {
        lock(&self.bots).values().cloned().collect()
    }
    pub fn list(&self, owner: i64) -> Vec<Value> {
        let mut bots: Vec<_> = self.all().into_iter().filter(|b| b.owner() == owner).collect();
        bots.sort_by_key(|b| b.id());
        bots.iter().map(|b| b.view()).collect()
    }
    pub fn count_for(&self, owner: i64) -> usize {
        self.all().iter().filter(|b| b.owner() == owner).count()
    }
    /// True when this user already has a bot with the same account on the same server.
    pub fn exists_for(&self, owner: i64, username: &str, host: &str, port: u16) -> bool {
        let wanted = (username.to_string(), host.to_string(), port);
        self.all().iter().any(|b| b.owner() == owner && same_account(&account_of(&b.record()), &wanted))
    }
    /// True when another bot with the same account is connected to the same server:
    /// two connections with one name would kick each other.
    pub fn in_use(&self, bot: &Arc<Bot>) -> bool {
        let mine = account_of(&bot.record());
        self.all().iter().any(|b| !Arc::ptr_eq(b, bot) && !b.is_offline() && same_account(&account_of(&b.record()), &mine))
    }

    pub fn add(&self, record: BotRecord) -> Arc<Bot> {
        self.ctx.db.save_bot(&record);
        let bot = Bot::new(record, self.ctx.clone());
        lock(&self.bots).insert(bot.id(), bot.clone());
        bot
    }
    pub fn save(&self) {
        for b in self.all() {
            b.persist();
        }
    }
    pub fn remove(&self, id: &str) {
        let bot = lock(&self.bots).remove(id);
        if let Some(b) = bot {
            b.quit();
        }
        self.ctx.db.delete_bot(id);
    }
    pub fn remove_owner(&self, owner: i64) {
        for b in self.all() {
            if b.owner() == owner {
                self.remove(&b.id());
            }
        }
    }

    // ---- from the engine ----
    pub fn handle_event(&self, state: &BotState, client: Client, event: Event) {
        if let Some(bot) = self.get(&state.id) {
            bot.on_event(client, event, state.epoch);
        }
    }
    pub fn attach(&self, id: &str, epoch: u64, client: Client) {
        match self.get(id) {
            Some(bot) => bot.attach(epoch, client),
            None => client.disconnect(), // deleted while connecting
        }
    }
    pub fn connect_failed(&self, id: &str, epoch: u64, reason: &str) {
        if let Some(bot) = self.get(id) {
            if bot.rt().epoch == epoch {
                bot.finish(reason);
            }
        }
    }
}
