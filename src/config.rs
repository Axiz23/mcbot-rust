use std::env;

pub struct Config {
    pub port: u16,
    pub db_file: String,
    pub key_file: String,
    pub default_port: u16,
    pub bedrock_prefix: String,
    pub geyser_api: String,
    pub skin_cdn: String,
    pub texture_base: String,
    pub texture_version: String,
}

fn var(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

pub fn load() -> Config {
    Config {
        port: var("PORT", "3000").parse().unwrap_or(3000),
        db_file: "data/app.db".into(),
        key_file: var("KEY_FILE", "data.key"),
        default_port: 25565,
        bedrock_prefix: var("BEDROCK_PREFIX", "."),
        geyser_api: var("GEYSER_API", "https://api.geysermc.org"),
        skin_cdn: "https://textures.minecraft.net/texture".into(),
        texture_base: var(
            "TEXTURE_BASE",
            "https://raw.githubusercontent.com/PrismarineJS/minecraft-assets/master/data",
        ),
        texture_version: var("TEXTURE_VERSION", "1.21.1"),
    }
}
