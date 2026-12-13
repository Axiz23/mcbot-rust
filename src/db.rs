use crate::{
    crypto::{clean_text, new_token, sha256, is_token},
    error::{ApiError, ApiResult},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Mutex, MutexGuard},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: i64,
    pub label: String,
    pub is_admin: bool,
    pub max_bots: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AutoCommand {
    pub command: String,
    pub delay: u64,
}

#[derive(Clone, Debug)]
pub struct BotRecord {
    pub id: String,
    pub owner_id: i64,
    pub username: String,
    pub host: String,
    pub port: u16,
    pub password_enc: String,
    pub automine: bool,
    pub direction: Option<String>,
    pub chat: bool,
    pub auto_reconnect: bool,
    pub auto_commands: Vec<AutoCommand>,
    pub running: bool,
}

pub struct Db(Mutex<Connection>);

fn parse_commands(text: &str, shared_delay: u64) -> Vec<AutoCommand> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else { return vec![] };
    items
        .into_iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(AutoCommand { command: s, delay: shared_delay }),
            Value::Object(_) => serde_json::from_value(v).ok(),
            _ => None,
        })
        .collect()
}

fn user_from(r: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User { id: r.get(0)?, label: r.get(1)?, is_admin: r.get::<_, i64>(2)? == 1, max_bots: r.get(3)? })
}
const USER_COLS: &str = "id, label, is_admin, max_bots";

impl Db {
    /// Same schema as the Bun version, so an existing data/app.db keeps working.
    pub fn open(path: &str) -> rusqlite::Result<Db> {
        if let Some(dir) = Path::new(path).parent() {
            let _ = fs::create_dir_all(dir);
        }
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS users (
               id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
               is_admin INTEGER NOT NULL DEFAULT 0, max_bots INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS bots (
               id TEXT PRIMARY KEY, owner_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
               username TEXT NOT NULL, host TEXT NOT NULL, port INTEGER NOT NULL, password_enc TEXT NOT NULL,
               automine INTEGER NOT NULL DEFAULT 0, direction TEXT, chat INTEGER NOT NULL DEFAULT 1,
               auto_reconnect INTEGER NOT NULL DEFAULT 1, auto_commands TEXT NOT NULL DEFAULT '[]',
               auto_interval INTEGER NOT NULL DEFAULT 2000, running INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS idx_bots_owner ON bots(owner_id);",
        )?;
        // columns added by older versions of the app
        let cols: Vec<String> = c
            .prepare("PRAGMA table_info(bots)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        for (name, ddl) in [
            ("auto_reconnect", "ALTER TABLE bots ADD COLUMN auto_reconnect INTEGER NOT NULL DEFAULT 1"),
            ("auto_commands", "ALTER TABLE bots ADD COLUMN auto_commands TEXT NOT NULL DEFAULT '[]'"),
            ("running", "ALTER TABLE bots ADD COLUMN running INTEGER NOT NULL DEFAULT 0"),
            ("auto_interval", "ALTER TABLE bots ADD COLUMN auto_interval INTEGER NOT NULL DEFAULT 2000"),
        ] {
            if !cols.iter().any(|x| x == name) {
                c.execute(ddl, [])?;
            }
        }
        Ok(Db(Mutex::new(c)))
    }

    fn c(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- users ----
    pub fn count_users(&self) -> i64 {
        self.c().query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap_or(0)
    }

    pub fn get_user(&self, id: i64) -> Option<User> {
        self.c()
            .query_row(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"), [id], user_from)
            .optional()
            .ok()
            .flatten()
    }

    /// Only the hash of a token is stored, so it can be shown once and never again.
    pub fn user_by_token(&self, token: &str) -> Option<User> {
        if !is_token(token) {
            return None;
        }
        self.c()
            .query_row(
                &format!("SELECT {USER_COLS} FROM users WHERE token_hash = ?"),
                [sha256(&token.to_lowercase())],
                user_from,
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The first user is the admin. Creating an admin when users exist is refused.
    pub fn create_user(&self, label: &str, is_admin: bool, max_bots: i64) -> ApiResult<(User, String)> {
        let token = new_token();
        let mut c = self.c();
        let tx = c.transaction()?;
        if is_admin && tx.query_row("SELECT COUNT(*) FROM users", [], |r| r.get::<_, i64>(0))? > 0 {
            return Err(ApiError::new(403, "Already set up"));
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        tx.execute(
            "INSERT INTO users (label, token_hash, is_admin, max_bots, created_at) VALUES (?, ?, ?, ?, ?)",
            params![clean_text(label, 40), sha256(&token), is_admin as i64, max_bots, now],
        )?;
        let id = tx.last_insert_rowid();
        let mut label = clean_text(label, 40);
        if label.is_empty() {
            label = if is_admin { "Admin".into() } else { format!("User {id}") };
            tx.execute("UPDATE users SET label = ? WHERE id = ?", params![label, id])?;
        }
        if is_admin {
            tx.execute(
                "UPDATE bots SET owner_id = (SELECT id FROM users WHERE is_admin = 1 ORDER BY id LIMIT 1) WHERE owner_id IS NULL",
                [],
            )?;
        }
        tx.commit()?;
        Ok((User { id, label, is_admin, max_bots }, token))
    }

    pub fn list_users(&self) -> Vec<Value> {
        let c = self.c();
        let Ok(mut st) = c.prepare(
            "SELECT u.id, u.label, u.is_admin, u.max_bots, (SELECT COUNT(*) FROM bots b WHERE b.owner_id = u.id) FROM users u ORDER BY u.id",
        ) else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(json!({ "id": r.get::<_, i64>(0)?, "label": r.get::<_, String>(1)?, "isAdmin": r.get::<_, i64>(2)? == 1,
                       "maxBots": r.get::<_, i64>(3)?, "botCount": r.get::<_, i64>(4)? }))
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn update_user(&self, id: i64, label: Option<&str>, max_bots: Option<i64>) -> ApiResult<()> {
        let c = self.c();
        if let Some(l) = label {
            let l = clean_text(l, 40);
            let l = if l.is_empty() { format!("User {id}") } else { l };
            c.execute("UPDATE users SET label = ? WHERE id = ?", params![l, id])?;
        }
        if let Some(m) = max_bots {
            c.execute("UPDATE users SET max_bots = ? WHERE id = ?", params![m, id])?;
        }
        Ok(())
    }

    pub fn regenerate_token(&self, id: i64) -> ApiResult<String> {
        let token = new_token();
        self.c().execute("UPDATE users SET token_hash = ? WHERE id = ?", params![sha256(&token), id])?;
        Ok(token)
    }

    /// Admins cannot be deleted. Their bots go with them (foreign key cascade).
    pub fn delete_user(&self, id: i64) -> ApiResult<()> {
        self.c().execute("DELETE FROM users WHERE id = ? AND is_admin = 0", [id])?;
        Ok(())
    }

    // ---- settings ----
    fn setting(&self, key: &str, fallback: &str) -> String {
        self.c()
            .query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or_else(|| fallback.to_string())
    }
    pub fn set_setting(&self, key: &str, value: &str) -> ApiResult<()> {
        self.c().execute(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }
    pub fn registration_open(&self) -> bool {
        self.setting("registration", "0") == "1"
    }
    pub fn default_max_bots(&self) -> i64 {
        self.setting("default_max_bots", "1").parse().unwrap_or(1)
    }

    // ---- bots ----
    pub fn load_bots(&self) -> Vec<BotRecord> {
        let c = self.c();
        let Ok(mut st) = c.prepare(
            "SELECT id, owner_id, username, host, port, password_enc, automine, direction, chat, auto_reconnect, auto_commands, auto_interval, running FROM bots WHERE owner_id IS NOT NULL",
        ) else {
            return vec![];
        };
        st.query_map([], |r| {
            let cmds: String = r.get(10)?;
            Ok(BotRecord {
                id: r.get(0)?,
                owner_id: r.get(1)?,
                username: r.get(2)?,
                host: r.get(3)?,
                port: r.get::<_, i64>(4)? as u16,
                password_enc: r.get(5)?,
                automine: r.get::<_, i64>(6)? == 1,
                direction: r.get(7)?,
                chat: r.get::<_, i64>(8)? == 1,
                auto_reconnect: r.get::<_, i64>(9)? == 1,
                auto_commands: parse_commands(&cmds, r.get::<_, i64>(11)? as u64),
                running: r.get::<_, i64>(12)? == 1,
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn save_bot(&self, r: &BotRecord) {
        let res = self.c().execute(
            "INSERT INTO bots (id, owner_id, username, host, port, password_enc, automine, direction, chat, auto_reconnect, auto_commands, running)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET owner_id = excluded.owner_id, username = excluded.username, host = excluded.host,
               port = excluded.port, password_enc = excluded.password_enc, automine = excluded.automine,
               direction = excluded.direction, chat = excluded.chat, auto_reconnect = excluded.auto_reconnect,
               auto_commands = excluded.auto_commands, running = excluded.running",
            params![
                r.id, r.owner_id, r.username, r.host, r.port as i64, r.password_enc, r.automine as i64, r.direction,
                r.chat as i64, r.auto_reconnect as i64,
                serde_json::to_string(&r.auto_commands).unwrap_or_else(|_| "[]".into()), r.running as i64
            ],
        );
        if let Err(e) = res {
            crate::error!("Saving bot {} failed: {e}", r.id);
        }
    }

    pub fn delete_bot(&self, id: &str) {
        let _ = self.c().execute("DELETE FROM bots WHERE id = ?", [id]);
    }

    pub fn bot_count(&self) -> i64 {
        self.c().query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0)).unwrap_or(0)
    }
}
