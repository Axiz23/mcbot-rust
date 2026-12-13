mod assets;
mod bot;
mod config;
mod crypto;
mod db;
mod engine;
mod error;
mod inv;
mod live;
mod log;
mod web;

use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::{broadcast, mpsc}};

#[tokio::main]
async fn main() {
    let cfg: &'static config::Config = Box::leak(Box::new(config::load()));

    let (crypto, had_key) = crypto::Crypto::load(&cfg.key_file).unwrap_or_else(|e| {
        error!("{e}");
        std::process::exit(1);
    });
    let db = db::Db::open(&cfg.db_file).unwrap_or_else(|e| {
        error!("Cannot open {}: {e}", cfg.db_file);
        std::process::exit(1);
    });
    if db.bot_count() > 0 && !had_key {
        error!("{} is missing, saved bot passwords cannot be decrypted", cfg.key_file);
    }
    let users = db.count_users();

    let (hub, _) = broadcast::channel(1024);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let ctx = Arc::new(bot::Ctx { db, crypto, cfg, hub, cmd_tx });
    let manager = bot::Manager::new(ctx.clone());
    let _ = bot::MANAGER.set(manager.clone());
    manager.restore();

    let listener = TcpListener::bind(("0.0.0.0", cfg.port)).await.unwrap_or_else(|e| {
        error!("Cannot listen on port {}: {e}", cfg.port);
        std::process::exit(1);
    });
    let app = web::router(ctx.clone(), manager.clone());
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            error!("Web server stopped: {e}");
        }
    });
    info!("Web controller running on port {}", cfg.port);
    if users == 0 {
        info!("No users yet: open the website now to create the admin account");
    }

    // release keys that were not refreshed (a lost "release" message must never leave a bot walking)
    let m = manager.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        loop {
            tick.tick().await;
            m.all().iter().for_each(|b| b.expire_held());
        }
    });

    tokio::spawn(manager.clone().resume());

    // bots that were running keep that state, so they start again after the next start
    let m = manager.clone();
    tokio::spawn(async move {
        wait_for_stop().await;
        info!("Stopping");
        m.shutdown();
        tokio::time::sleep(Duration::from_millis(500)).await;
        std::process::exit(0);
    });

    // Azalea runs on this task (it needs a LocalSet) until the process ends
    engine::run(cmd_rx).await;
}

async fn wait_for_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("signal handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}
