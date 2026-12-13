# mc-bot 4.0 (Rust + Azalea)

Same web page, same REST/WebSocket API, same `data/app.db` and `data.key` as v3.4.0.
No Bun, no node_modules at run time: one binary.

## Build

1. Put this folder next to your Azalea checkout (`azalea-main/`), or edit the `path` in `Cargo.toml`.
2. Build the page script once (needs Bun or esbuild, build time only): `./build-web.sh`
3. `cargo build --release` (Azalea needs Rust **nightly**, `rust-toolchain.toml` selects it)
4. Run `./target/release/mc-bot`. Copy your old `data/` and `data.key` next to it to keep users and bots.

`PORT`, `KEY_FILE`, `BEDROCK_PREFIX`, `GEYSER_API`, `TEXTURE_BASE`, `TEXTURE_VERSION` work as before.

## Differences from v3.4.0

- **One Minecraft version.** Azalea speaks MC 26.4 only (no auto detection). Older servers need ViaVersion / ViaBackwards.
- Offline (cracked) accounts only, as before. The `/login` flow is unchanged.
- `bots.json` import from v2 is gone (the SQLite import stays).
- Automine's "blocks mined" counter is not kept; the activity line shows the block being mined.
- Texture version falls back to `TEXTURE_VERSION` (1.21.1) if the asset repo has no 26.4 images.

## Status

Written against the Azalea source in `azalea-main` (0.16, MC 26.4) but **not compiled or run** where it was written
(no Rust toolchain there). Expect a few compile errors on the first `cargo build`, mostly import paths.

## Static binary and the web page

The page (`web/index.html`, `web/style.css`, `web/app.js`) is embedded in the binary with `include_str!`,
so the binary serves the page by itself. `web/app.js` is generated, run `./build-web.sh` before `cargo build`.
The musl build (`--target x86_64-unknown-linux-musl`) has no shared library dependencies:
SQLite and TLS (rustls) are compiled in. At run time it only creates `data/` and `data.key` next to it.
