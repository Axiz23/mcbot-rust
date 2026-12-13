use crate::{
    assets::{self, Assets},
    bot::{Bot, CONTROL_KEYS, Ctx, DIRECTIONS, Manager},
    crypto::{clean_text, new_id, sha256},
    db::{AutoCommand, BotRecord, User},
    error::{ApiError, ApiResult, user},
    live,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        FromRequestParts, Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{Uri, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const HOUR: Duration = Duration::from_secs(3600);
const MAX_REGISTRATIONS_PER_HOUR: usize = 20;

struct Page {
    html: String,
    js: &'static str,
    css: &'static str,
    js_name: String,
    css_name: String,
}

#[derive(Clone)]
pub struct AppState {
    pub ctx: Arc<Ctx>,
    pub mgr: Arc<Manager>,
    assets: Arc<Assets>,
    page: Arc<Page>,
    recent: Arc<Mutex<VecDeque<Instant>>>,
}

// the page is part of the binary: build it first with ./build-web.sh
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");
const INDEX_HTML: &str = include_str!("../web/index.html");

pub fn router(ctx: Arc<Ctx>, mgr: Arc<Manager>) -> Router {
    let digest = |t: &str| sha256(t)[..10].to_string();
    let (js_name, css_name) = (format!("app-{}.js", digest(APP_JS)), format!("style-{}.css", digest(STYLE_CSS)));
    let html = INDEX_HTML
        .replacen("/app.js", &format!("/assets/{js_name}"), 1)
        .replacen("/style.css", &format!("/assets/{css_name}"), 1);
    let state = AppState {
        assets: Arc::new(Assets::new(ctx.cfg)),
        ctx,
        mgr,
        page: Arc::new(Page { html, js: APP_JS, css: STYLE_CSS, js_name, css_name }),
        recent: Arc::new(Mutex::new(VecDeque::new())),
    };
    Router::new()
        .route("/", get(page))
        .route("/assets/{file}", get(asset))
        .route("/app.js", get(|State(s): State<AppState>| async move { text(s.page.js, "text/javascript; charset=utf-8", "no-store") }))
        .route("/style.css", get(|State(s): State<AppState>| async move { text(s.page.css, "text/css; charset=utf-8", "no-store") }))
        .route("/auth/status", get(auth_status))
        .route("/auth/setup", post(auth_setup))
        .route("/auth/register", post(auth_register))
        .route("/ws", get(ws_upgrade))
        .route("/api/me", get(me))
        .route("/api/textures/{version}/{name}", get(texture_block))
        .route("/api/items/{version}/{name}", get(texture_item))
        .route("/api/skins/bedrock/{name}", get(bedrock_skin))
        .route("/api/heads/{name}", get(head))
        .route("/api/bots", get(list_bots).post(create_bot))
        .route("/api/bots/{id}", patch(update_bot).delete(delete_bot))
        .route("/api/bots/{id}/log", get(bot_log))
        .route("/api/bots/{id}/say", post(say))
        .route("/api/bots/{id}/inventory", get(inventory))
        .route("/api/bots/{id}/inventory/move", post(inv_move))
        .route("/api/bots/{id}/inventory/hold", post(inv_hold))
        .route("/api/bots/{id}/inventory/drop", post(inv_drop))
        .route("/api/bots/{id}/{action}", post(bot_action))
        .route("/api/admin/users", get(admin_users).post(admin_create_user))
        .route("/api/admin/users/{id}", patch(admin_update_user).delete(admin_delete_user))
        .route("/api/admin/users/{id}/token", post(admin_token))
        .route("/api/admin/settings", get(admin_settings).patch(admin_update_settings))
        .fallback(fallback)
        .with_state(state)
}

// ---- helpers ----

fn text(body: &'static str, kind: &'static str, cache: &'static str) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache)], body).into_response()
}

fn parse<T: DeserializeOwned>(b: &Bytes) -> ApiResult<T> {
    serde_json::from_slice(b).map_err(|_| user("Invalid request"))
}

async fn image(path: Option<PathBuf>, cache: &'static str) -> ApiResult<Response> {
    let path = path.ok_or_else(|| ApiError::new(404, "Not found"))?;
    let data = tokio::fs::read(path).await.map_err(|_| ApiError::new(404, "Not found"))?;
    Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, cache)], data).into_response())
}

fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

/// Token from the Authorization header, or the `token` query (WebSocket and images).
fn token_of(parts: &Parts) -> Option<String> {
    if let Some(h) = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = h.strip_prefix("Bearer ") {
            return Some(t.to_string());
        }
    }
    parts.uri.query()?.split('&').find_map(|kv| kv.strip_prefix("token=")).map(String::from)
}

pub struct Auth(pub User);
pub struct Admin(pub User);

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, s: &AppState) -> Result<Self, ApiError> {
        token_of(parts)
            .and_then(|t| s.ctx.db.user_by_token(&t))
            .map(Auth)
            .ok_or_else(|| ApiError::new(401, "Invalid token"))
    }
}
impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, s: &AppState) -> Result<Self, ApiError> {
        let Auth(u) = Auth::from_request_parts(parts, s).await?;
        if u.is_admin { Ok(Admin(u)) } else { Err(ApiError::new(403, "Not allowed")) }
    }
}

/// The bot, only when it belongs to the caller. Other users' bots look like they do not exist.
fn owned(s: &AppState, u: &User, id: &str) -> ApiResult<Arc<Bot>> {
    s.mgr.get(id).filter(|b| b.owner() == u.id).ok_or_else(|| ApiError::new(404, "Not found"))
}

// ---- page ----

async fn page(State(s): State<AppState>) -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], s.page.html.clone()).into_response()
}

async fn asset(State(s): State<AppState>, Path(file): Path<String>) -> ApiResult<Response> {
    let long = "public, max-age=31536000, immutable";
    if file == s.page.js_name {
        Ok(text(s.page.js, "text/javascript; charset=utf-8", long))
    } else if file == s.page.css_name {
        Ok(text(s.page.css, "text/css; charset=utf-8", long))
    } else {
        Err(ApiError::new(404, "Not found"))
    }
}

/// The web app has its own routes (/bots/..., /users): the server answers them with the same page.
async fn fallback(State(s): State<AppState>, uri: Uri) -> Response {
    let p = uri.path();
    let last = p.rsplit('/').next().unwrap_or("");
    let has_ext = last.rsplit_once('.').is_some_and(|(_, e)| !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric()));
    if p.starts_with("/api/") || p.starts_with("/auth/") || p == "/ws" || has_ext {
        return ApiError::new(404, "Not found").into_response();
    }
    page(State(s)).await
}

// ---- accounts ----

async fn auth_status(State(s): State<AppState>) -> Json<Value> {
    Json(json!({ "setup": s.ctx.db.count_users() == 0, "registration": s.ctx.db.registration_open() }))
}

async fn auth_setup(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let (_, token) = s.ctx.db.create_user("Admin", true, 0)?;
    s.mgr.restore(); // bots imported from an older version now have an owner
    crate::info!("Admin account created");
    Ok(Json(json!({ "token": token })))
}

async fn auth_register(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    if !s.ctx.db.registration_open() {
        return Err(ApiError::new(403, "Registration is closed"));
    }
    {
        let mut recent = s.recent.lock().unwrap();
        while recent.front().is_some_and(|t| t.elapsed() > HOUR) {
            recent.pop_front();
        }
        if recent.len() >= MAX_REGISTRATIONS_PER_HOUR {
            return Err(ApiError::new(429, "Try again later"));
        }
        recent.push_back(Instant::now());
    }
    let (u, token) = s.ctx.db.create_user("", false, s.ctx.db.default_max_bots())?;
    crate::info!("User {} registered", u.id);
    Ok(Json(json!({ "token": token })))
}

async fn me(State(s): State<AppState>, Auth(u): Auth) -> Json<Value> {
    let mut v = serde_json::to_value(&u).unwrap_or_default();
    v["botCount"] = json!(s.mgr.count_for(u.id));
    Json(v)
}

// ---- images ----

async fn texture(s: &AppState, version: &str, name: &str, item: bool) -> ApiResult<Response> {
    if !assets::valid_texture(version, name) {
        return Err(ApiError::new(404, "Not found"));
    }
    image(s.assets.texture(version, name, item).await, "private, max-age=2592000").await
}
async fn texture_block(State(s): State<AppState>, _: Auth, Path((v, n)): Path<(String, String)>) -> ApiResult<Response> {
    texture(&s, &v, &n, false).await
}
async fn texture_item(State(s): State<AppState>, _: Auth, Path((v, n)): Path<(String, String)>) -> ApiResult<Response> {
    texture(&s, &v, &n, true).await
}
async fn bedrock_skin(State(s): State<AppState>, _: Auth, Path(name): Path<String>) -> ApiResult<Response> {
    if !s.assets.is_bedrock(&name) {
        return Err(ApiError::new(404, "Not found"));
    }
    image(s.assets.bedrock_skin(&name).await, "private, max-age=86400").await
}
async fn head(State(s): State<AppState>, _: Auth, Path(name): Path<String>) -> ApiResult<Response> {
    if !assets::valid_name(&name) {
        return Err(ApiError::new(404, "Not found"));
    }
    image(s.assets.head(&name).await, "private, max-age=86400").await
}

// ---- bots ----

fn parse_server(input: &str, default_port: u16) -> Option<(String, u16)> {
    let (host, port) = match input.rfind(':') {
        None => (input, default_port),
        Some(i) => (&input[..i], input[i + 1..].parse::<u32>().ok().filter(|p| (1..=65535).contains(p))? as u16),
    };
    let ok = (1..=253).contains(&host.len()) && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    ok.then(|| (host.to_string(), port))
}

async fn list_bots(State(s): State<AppState>, Auth(u): Auth) -> Json<Value> {
    Json(json!(s.mgr.list(u.id)))
}

#[derive(Deserialize)]
struct NewBot {
    username: String,
    server: String,
    password: String,
}

async fn create_bot(State(s): State<AppState>, Auth(u): Auth, body: Bytes) -> ApiResult<Json<Value>> {
    let b: NewBot = parse(&body)?;
    if b.username.len() > 32 || b.server.len() > 300 || b.password.is_empty() || b.password.len() > 128 {
        return Err(user("Invalid request"));
    }
    let username = b.username.trim().to_string();
    let valid_name = (3..=16).contains(&username.len()) && username.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    if !valid_name {
        return Err(user("Invalid username"));
    }
    let (host, port) = parse_server(b.server.trim(), s.ctx.cfg.default_port).ok_or_else(|| user("Invalid server address"))?;
    if !u.is_admin && s.mgr.count_for(u.id) as i64 >= u.max_bots {
        return Err(ApiError::new(403, "Bot limit reached"));
    }
    if s.mgr.exists_for(u.id, &username, &host, port) {
        return Err(ApiError::new(409, "This bot already exists"));
    }
    let id = new_id();
    let bot = s.mgr.add(BotRecord {
        password_enc: s.ctx.crypto.encrypt(&b.password, &id),
        id: id.clone(),
        owner_id: u.id,
        username,
        host,
        port,
        automine: false,
        direction: None,
        chat: true,
        auto_reconnect: true,
        auto_commands: vec![],
        running: false,
    });
    crate::info!("[{id}] Created");
    Ok(Json(bot.view()))
}

async fn bot_log(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(json!(owned(&s, &u, &id)?.log())))
}

#[derive(Deserialize)]
struct Say {
    text: String,
}
async fn say(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    let t: Say = parse(&body)?;
    if t.text.is_empty() || t.text.chars().count() > 256 {
        return Err(user("Invalid request"));
    }
    if !bot.say(&t.text) {
        return Err(ApiError::new(409, "Bot is offline"));
    }
    if t.text.starts_with('/') {
        crate::info!("[{id}] Command sent");
    }
    Ok(ok())
}

async fn bot_action(State(s): State<AppState>, Auth(u): Auth, Path((id, action)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    if !matches!(action.as_str(), "join" | "quit" | "rejoin") {
        return Err(ApiError::new(404, "Not found"));
    }
    if action != "quit" && s.mgr.in_use(&bot) {
        return Err(ApiError::new(409, "This account is already in use on that server"));
    }
    match action.as_str() {
        "join" => {
            bot.join();
        }
        "quit" => {
            bot.quit();
        }
        _ => bot.rejoin().await,
    }
    Ok(Json(bot.view()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Patch {
    automine: Option<bool>,
    direction: Option<String>,
    chat: Option<bool>,
    auto_reconnect: Option<bool>,
    auto_commands: Option<Vec<AutoCommand>>,
}

async fn update_bot(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    let p: Patch = parse(&body)?;
    let direction = p.direction.filter(|d| !d.is_empty());
    if let Some(d) = &direction {
        if !DIRECTIONS.contains(&d.as_str()) {
            return Err(user("Invalid direction"));
        }
    }
    let commands = match p.auto_commands {
        Some(list) => {
            if list.len() > 20 || list.iter().any(|c| c.command.chars().count() > 256 || !(100..=600_000).contains(&c.delay)) {
                return Err(user("Invalid request"));
            }
            // leading slash, empty ones dropped
            Some(
                list.into_iter()
                    .map(|c| AutoCommand { command: clean_text(&c.command, 256), delay: c.delay })
                    .filter(|c| !c.command.is_empty())
                    .map(|c| AutoCommand { command: if c.command.starts_with('/') { c.command } else { format!("/{}", c.command) }, delay: c.delay })
                    .collect::<Vec<_>>(),
            )
        }
        None => None,
    };
    if let Some(on) = p.automine {
        bot.set_automine(on, direction);
    }
    if let Some(c) = p.chat {
        bot.set_chat(c);
    }
    if let Some(a) = p.auto_reconnect {
        bot.set_auto_reconnect(a);
    }
    if let Some(c) = commands {
        bot.set_auto_commands(c);
    }
    s.mgr.save();
    Ok(Json(bot.view()))
}

async fn delete_bot(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    s.mgr.remove(&bot.id());
    crate::info!("[{id}] Deleted");
    Ok(ok())
}

// ---- inventory ----

async fn inventory(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(owned(&s, &u, &id)?.inventory_view()?))
}

#[derive(Deserialize)]
struct Move {
    from: usize,
    to: usize,
}
async fn inv_move(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    let m: Move = parse(&body)?;
    if !(5..=45).contains(&m.from) || !(5..=45).contains(&m.to) {
        return Err(user("Invalid request"));
    }
    if m.from == m.to {
        return Err(user("Same slot"));
    }
    bot.inventory_view()?;
    bot.move_item(m.from, m.to)?;
    settle().await;
    Ok(Json(bot.inventory_view()?))
}

#[derive(Deserialize)]
struct Hold {
    slot: u8,
}
async fn inv_hold(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    let h: Hold = parse(&body)?;
    if h.slot > 8 {
        return Err(user("Invalid request"));
    }
    bot.inventory_view()?;
    bot.select_hotbar(h.slot)?;
    settle().await;
    Ok(Json(bot.inventory_view()?))
}

#[derive(Deserialize)]
struct Drop {
    slot: usize,
    all: bool,
}
async fn inv_drop(State(s): State<AppState>, Auth(u): Auth, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let bot = owned(&s, &u, &id)?;
    let d: Drop = parse(&body)?;
    if !(5..=45).contains(&d.slot) {
        return Err(user("Invalid request"));
    }
    bot.inventory_view()?;
    bot.drop_item(d.slot, d.all)?;
    settle().await;
    Ok(Json(bot.inventory_view()?))
}

/// Clicks are applied on the next game tick (50 ms).
async fn settle() {
    tokio::time::sleep(Duration::from_millis(120)).await;
}

// ---- admin ----

fn user_id(s: &AppState, raw: &str) -> ApiResult<i64> {
    raw.parse::<i64>().ok().filter(|i| *i >= 1 && s.ctx.db.get_user(*i).is_some()).ok_or_else(|| ApiError::new(404, "Not found"))
}

async fn admin_users(State(s): State<AppState>, _: Admin) -> Json<Value> {
    Json(json!(s.ctx.db.list_users()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewUser {
    label: Option<String>,
    max_bots: i64,
}
async fn admin_create_user(State(s): State<AppState>, _: Admin, body: Bytes) -> ApiResult<Json<Value>> {
    let n: NewUser = parse(&body)?;
    if !(0..=1000).contains(&n.max_bots) || n.label.as_deref().is_some_and(|l| l.chars().count() > 80) {
        return Err(user("Invalid request"));
    }
    let (u, token) = s.ctx.db.create_user(n.label.as_deref().unwrap_or(""), false, n.max_bots)?;
    crate::info!("User {} created", u.id);
    Ok(Json(json!({ "token": token })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserPatch {
    label: Option<String>,
    max_bots: Option<i64>,
}
async fn admin_update_user(State(s): State<AppState>, _: Admin, Path(id): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    let id = user_id(&s, &id)?;
    let p: UserPatch = parse(&body)?;
    if p.max_bots.is_some_and(|m| !(0..=1000).contains(&m)) || p.label.as_deref().is_some_and(|l| l.chars().count() > 80) {
        return Err(user("Invalid request"));
    }
    s.ctx.db.update_user(id, p.label.as_deref(), p.max_bots)?;
    Ok(ok())
}

async fn admin_token(State(s): State<AppState>, _: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = user_id(&s, &id)?;
    Ok(Json(json!({ "token": s.ctx.db.regenerate_token(id)? })))
}

async fn admin_delete_user(State(s): State<AppState>, _: Admin, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id = user_id(&s, &id)?;
    if s.ctx.db.get_user(id).is_some_and(|u| u.is_admin) {
        return Err(ApiError::new(403, "Admins cannot be deleted"));
    }
    s.mgr.remove_owner(id);
    s.ctx.db.delete_user(id)?;
    crate::info!("User {id} deleted");
    Ok(ok())
}

fn settings_json(s: &AppState) -> Json<Value> {
    Json(json!({ "registration": s.ctx.db.registration_open(), "defaultMaxBots": s.ctx.db.default_max_bots() }))
}
async fn admin_settings(State(s): State<AppState>, _: Admin) -> Json<Value> {
    settings_json(&s)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPatch {
    registration: Option<bool>,
    default_max_bots: Option<i64>,
}
async fn admin_update_settings(State(s): State<AppState>, _: Admin, body: Bytes) -> ApiResult<Json<Value>> {
    let p: SettingsPatch = parse(&body)?;
    if p.default_max_bots.is_some_and(|m| !(0..=1000).contains(&m)) {
        return Err(user("Invalid request"));
    }
    if let Some(r) = p.registration {
        s.ctx.db.set_setting("registration", if r { "1" } else { "0" })?;
    }
    if let Some(m) = p.default_max_bots {
        s.ctx.db.set_setting("default_max_bots", &m.to_string())?;
    }
    Ok(settings_json(&s))
}

// ---- websocket ----

async fn ws_upgrade(State(s): State<AppState>, Auth(u): Auth, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |sock| socket(s, u.id, sock))
}

#[derive(Deserialize)]
struct WsMsg {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    prev: Option<String>,
    radius: Option<i64>,
    key: Option<String>,
    state: Option<bool>,
}

/// Each user only receives events of their own bots. Map frames are built twice per second,
/// only for the bot this socket watches.
async fn socket(s: AppState, uid: i64, mut sock: WebSocket) {
    let mut events = s.ctx.hub.subscribe();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let mut watch: Option<(String, i32)> = None;
    loop {
        tokio::select! {
            msg = sock.recv() => {
                let Some(Ok(msg)) = msg else { break };
                match msg {
                    Message::Text(t) => {
                        let Ok(m) = serde_json::from_str::<WsMsg>(&t) else { continue };
                        match m.kind.as_deref() {
                            Some("watch") => {
                                if m.prev.is_some() { watch = None; }
                                let radius = m.radius.unwrap_or(0) as i32;
                                if let Some(id) = m.id {
                                    let mine = s.mgr.get(&id).is_some_and(|b| b.owner() == uid);
                                    if mine && live::RADII.contains(&radius) { watch = Some((id, radius)); }
                                }
                            }
                            Some("control") => {
                                let (Some(id), Some(key), Some(on)) = (m.id, m.key, m.state) else { continue };
                                if !CONTROL_KEYS.contains(&key.as_str()) { continue; }
                                if let Some(bot) = s.mgr.get(&id).filter(|b| b.owner() == uid) { bot.control(&key, on); }
                            }
                            _ => {}
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            ev = events.recv() => match ev {
                Ok((owner, text)) if owner == uid => {
                    if sock.send(Message::Text(text.into())).await.is_err() { break; }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                _ => {}
            },
            _ = tick.tick() => {
                let Some((id, radius)) = watch.clone() else { continue };
                let Some(bot) = s.mgr.get(&id) else { continue };
                let view = tokio::task::spawn_blocking(move || bot.live_view(radius)).await.ok().flatten();
                if let Some(view) = view {
                    let frame = json!({ "type": "live", "view": view }).to_string();
                    if sock.send(Message::Text(frame.into())).await.is_err() { break; }
                }
            }
        }
    }
}
