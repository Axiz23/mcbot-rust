//! Player heads, Bedrock skins and block / item textures: downloaded once, cached on disk.

use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

const TTL: Duration = Duration::from_secs(24 * 60 * 60);
const MISS_TTL: Duration = Duration::from_secs(10 * 60);

pub struct Assets {
    http: reqwest::Client,
    cfg: &'static crate::config::Config,
    misses: Mutex<HashMap<String, Instant>>,
    versions: Mutex<HashMap<String, (Option<String>, Instant)>>,
}

pub fn valid_name(n: &str) -> bool {
    (1..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn valid_texture(version: &str, name: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_fresh(path: &Path, ttl: Duration) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < ttl)
}

fn candidates(name: &str) -> Vec<String> {
    let alias = match name {
        "water" | "bubble_column" => Some("water_still"),
        "lava" => Some("lava_still"),
        "snow_block" => Some("snow"),
        "magma_block" => Some("magma"),
        // chests are block entities, their real texture is in the entity atlas
        "chest" | "trapped_chest" => Some("oak_planks"),
        "ender_chest" => Some("obsidian"),
        _ => None,
    };
    let mut base = name;
    for s in ["slab", "stairs", "wall", "fence_gate", "fence", "pressure_plate", "button", "carpet", "trapdoor"] {
        if let Some(b) = name.strip_suffix(&format!("_{s}")) {
            base = b;
            break;
        }
    }
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s)
        }
    };
    if let Some(a) = alias {
        add(a.into());
    }
    add(format!("{name}_top"));
    add(name.into());
    if base != name {
        for s in [format!("{base}_top"), base.into(), format!("{base}_planks"), format!("{base}s"), format!("{base}_block_top"), format!("{base}_block")] {
            add(s);
        }
    }
    out
}

impl Assets {
    pub fn new(cfg: &'static crate::config::Config) -> Assets {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(5)).build().expect("http client");
        Assets { http, cfg, misses: Mutex::new(HashMap::new()), versions: Mutex::new(HashMap::new()) }
    }

    fn missed(&self, key: &str) -> bool {
        self.misses.lock().unwrap().get(key).is_some_and(|t| *t > Instant::now())
    }
    fn miss(&self, key: &str) {
        self.misses.lock().unwrap().insert(key.to_string(), Instant::now() + MISS_TTL);
    }

    async fn get(&self, url: &str) -> Option<Vec<u8>> {
        let res = self.http.get(url).send().await.ok()?;
        if !res.status().is_success() {
            return None;
        }
        Some(res.bytes().await.ok()?.to_vec())
    }
    async fn get_json(&self, url: &str) -> Option<Value> {
        serde_json::from_slice(&self.get(url).await?).ok()
    }
    async fn store(path: &Path, data: &[u8]) -> bool {
        if let Some(dir) = path.parent() {
            let _ = tokio::fs::create_dir_all(dir).await;
        }
        tokio::fs::write(path, data).await.is_ok()
    }

    /// 2D head of a Java player.
    pub async fn head(&self, name: &str) -> Option<PathBuf> {
        let key = name.to_lowercase();
        let path = PathBuf::from(format!("data/heads/{key}.png"));
        let cached = path.exists();
        if cached && is_fresh(&path, TTL) {
            return Some(path);
        }
        let miss_key = format!("head/{key}");
        if self.missed(&miss_key) {
            return cached.then_some(path);
        }
        if let Some(data) = self.get(&format!("https://minotar.net/helm/{key}/64.png")).await {
            if Self::store(&path, &data).await {
                return Some(path);
            }
        }
        self.miss(&miss_key);
        crate::warn!("Head fetch failed for {key}");
        cached.then_some(path)
    }

    pub fn is_bedrock(&self, name: &str) -> bool {
        let p = &self.cfg.bedrock_prefix;
        let rest = name.strip_prefix(p.as_str());
        rest.is_some_and(|r| (1..=15).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    }

    /// Full skin of a Bedrock player (gamertag -> xuid -> texture). The page cuts the head out.
    pub async fn bedrock_skin(&self, name: &str) -> Option<PathBuf> {
        let key = name.strip_prefix(self.cfg.bedrock_prefix.as_str())?.to_lowercase();
        let path = PathBuf::from(format!("data/skins/bedrock/{key}.png"));
        let cached = path.exists();
        if cached && is_fresh(&path, TTL) {
            return Some(path);
        }
        let miss_key = format!("bedrock/{key}");
        if self.missed(&miss_key) {
            return cached.then_some(path);
        }
        let result = async {
            let gamertag = key.replace('_', " ");
            let xuid = self
                .get_json(&format!("{}/v2/xbox/xuid/{}", self.cfg.geyser_api, gamertag.replace(' ', "%20")))
                .await?["xuid"]
                .clone();
            let xuid = xuid.as_u64().map(|n| n.to_string()).or_else(|| xuid.as_str().map(String::from))?;
            if xuid.is_empty() || xuid.len() > 20 || !xuid.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let skin = self.get_json(&format!("{}/v2/skin/{xuid}", self.cfg.geyser_api)).await?;
            let tex = skin["texture_id"].as_str()?.to_string();
            if !(16..=64).contains(&tex.len()) || !tex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let png = self.get(&format!("{}/{tex}", self.cfg.skin_cdn)).await?;
            Self::store(&path, &png).await.then_some(())
        }
        .await;
        if result.is_some() {
            return Some(path);
        }
        self.miss(&miss_key);
        crate::warn!("Bedrock skin fetch failed for {key}");
        cached.then_some(path)
    }

    /// Use the bot's version when the asset repo has it, otherwise the configured fallback version.
    async fn resolve_version(&self, version: &str) -> Option<String> {
        if let Some((v, until)) = self.versions.lock().unwrap().get(version) {
            if v.is_some() || *until > Instant::now() {
                return v.clone();
            }
        }
        let mut found = None;
        for v in [version, self.cfg.texture_version.as_str()] {
            if self.get(&format!("{}/{v}/blocks/stone.png", self.cfg.texture_base)).await.is_some() {
                found = Some(v.to_string());
                break;
            }
        }
        if found.is_none() {
            crate::warn!("No textures available for {version}");
        }
        self.versions.lock().unwrap().insert(version.to_string(), (found.clone(), Instant::now() + MISS_TTL));
        found
    }

    async fn download_texture(&self, ver: &str, folder: &str, texture: &str) -> Option<Vec<u8>> {
        self.get(&format!("{}/{ver}/{folder}/{texture}.png", self.cfg.texture_base)).await
    }

    /// 16x16 PNG (animated ones are a vertical strip). Items fall back to the block texture.
    pub async fn texture(&self, version: &str, name: &str, item: bool) -> Option<PathBuf> {
        let ver = self.resolve_version(version).await?;
        if item {
            let path = PathBuf::from(format!("data/textures/{ver}/items/{name}.png"));
            if path.exists() {
                return Some(path);
            }
            let miss_key = format!("item/{ver}/{name}");
            if !self.missed(&miss_key) {
                if let Some(d) = self.download_texture(&ver, "items", name).await {
                    if Self::store(&path, &d).await {
                        return Some(path);
                    }
                }
                self.miss(&miss_key);
            }
        }
        let path = PathBuf::from(format!("data/textures/{ver}/{name}.png"));
        if path.exists() {
            return Some(path);
        }
        let miss_key = format!("block/{ver}/{name}");
        if self.missed(&miss_key) {
            return None;
        }
        for tex in candidates(name) {
            if let Some(d) = self.download_texture(&ver, "blocks", &tex).await {
                if Self::store(&path, &d).await {
                    return Some(path);
                }
            }
        }
        self.miss(&miss_key);
        None
    }
}
