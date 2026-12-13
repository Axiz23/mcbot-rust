//! The Azalea side. One swarm for all bots, running on the main task (Azalea needs a LocalSet).
//! Everything else talks to it through `Cmd` messages, or calls `Client` methods directly (they are thread safe).

use crate::bot::MANAGER;
use azalea::{
    JoinOpts,
    prelude::*,
    protocol::address::ResolvableAddr,
    swarm::prelude::*,
};
use std::sync::{Mutex, OnceLock};
use tokio::sync::mpsc::UnboundedReceiver;

pub enum Cmd {
    Join { id: String, epoch: u64, username: String, host: String, port: u16 },
}

/// Per bot state stored on the ECS entity. `epoch` tells connections of the same bot apart,
/// so late events of an old connection are ignored.
#[derive(Clone, Component, Default)]
pub struct BotState {
    pub id: String,
    pub epoch: u64,
}

#[derive(Clone, Default, Resource)]
pub struct SwarmState;

static CMD_RX: OnceLock<Mutex<Option<UnboundedReceiver<Cmd>>>> = OnceLock::new();

pub async fn run(rx: UnboundedReceiver<Cmd>) {
    let _ = CMD_RX.set(Mutex::new(Some(rx)));
    // Built in reconnecting is off: the manager reconnects (3 tries, 10/20/30 s, per bot switch).
    // The address here is only a default, every bot brings its own.
    let exit = SwarmBuilder::new()
        .set_handler(on_event)
        .set_swarm_handler(on_swarm)
        .reconnect_after(None::<std::time::Duration>)
        .start("127.0.0.1")
        .await;
    crate::error!("Azalea stopped: {exit:?}");
}

async fn on_event(client: Client, event: Event, state: BotState) {
    if let Some(m) = MANAGER.get() {
        m.handle_event(&state, client, event);
    }
}

async fn on_swarm(swarm: Swarm, event: SwarmEvent, _state: SwarmState) {
    if !matches!(event, SwarmEvent::Init) {
        return;
    }
    let Some(mut rx) = CMD_RX.get().and_then(|m| m.lock().ok()?.take()) else { return };
    while let Some(cmd) = rx.recv().await {
        match cmd {
            Cmd::Join { id, epoch, username, host, port } => {
                let swarm = swarm.clone();
                // joining one bot must never block the others
                tokio::task::spawn_local(async move {
                    let target = format!("{host}:{port}");
                    let resolved = match target.as_str().resolve().await {
                        Ok(r) => r,
                        Err(e) => {
                            if let Some(m) = MANAGER.get() {
                                m.connect_failed(&id, epoch, &format!("Cannot resolve {target}: {e}"));
                            }
                            return;
                        }
                    };
                    let opts = JoinOpts::new()
                        .custom_server_addr(resolved.server.clone())
                        .custom_socket_addr(resolved.socket);
                    let client = swarm
                        .add_with_opts(&Account::offline(&username), BotState { id: id.clone(), epoch }, &opts)
                        .await;
                    if let Some(m) = MANAGER.get() {
                        m.attach(&id, epoch, client);
                    }
                });
            }
        }
    }
}
