mod api;
mod config;
mod downloads;
mod errors;
mod image;
mod inference;
mod jobs;
mod models;
mod onnx_patch;
mod state;
mod video;

pub use models::BackgroundModel;

use std::io::{self, Write};

use tokio::net::TcpListener;
use tracing::info;

use crate::config::SidecarConfig;
use crate::state::AppState;

pub const BOUND_PORT_ENV_PREFIX: &str = "RUST_BACKGROUND_REMOVER_BOUND_PORT=";

pub async fn run_server() -> Result<(), String> {
    let config = SidecarConfig::from_env()?;

    tokio::fs::create_dir_all(&config.models_dir)
        .await
        .map_err(|err| format!("failed to create models directory: {err}"))?;

    let address = config.bind_address();
    let state = AppState::new(config.clone())
        .await
        .map_err(|err| format!("failed to initialize background remover state: {err}"))?;
    let router = api::create_router(state);

    let listener = TcpListener::bind(&address)
        .await
        .map_err(|err| format!("failed to bind to {address}: {err}"))?;
    let bound_port = listener
        .local_addr()
        .map_err(|err| format!("failed to read bound socket address: {err}"))?
        .port();

    announce_bound_port(bound_port)?;

    info!(
        mode = "gpu",
        host = %config.host,
        port = bound_port,
        models_dir = %config.models_dir.display(),
        "rust_background_remover sidecar started"
    );

    axum::serve(listener, router)
        .await
        .map_err(|err| format!("background remover sidecar server failed: {err}"))
}

fn announce_bound_port(port: u16) -> Result<(), String> {
    let mut stdout = io::stdout();
    writeln!(stdout, "{BOUND_PORT_ENV_PREFIX}{port}")
        .map_err(|err| format!("failed to write bound port announcement: {err}"))?;
    stdout
        .flush()
        .map_err(|err| format!("failed to flush bound port announcement: {err}"))
}
