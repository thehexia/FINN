//! Composition root: the only place that knows about every module.

mod dialog;

use std::{
    env,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use anyhow::Context;
use finn_gateway::Dispatcher;
use finn_kernel::Module;
use finn_permissions::Permissions;
use finn_scanner::ScannerModule;
use finn_system::SystemModule;
use tracing_subscriber::EnvFilter;

const DEFAULT_PORT: u16 = 7346;

// Returning cannot end the process while a dialog blocks the main thread, hence `exit`.
// Clippy permits it in `main`, except when compiling the test harness.
#[cfg_attr(test, expect(clippy::exit, reason = "see above"))]
fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let (prompter, dialogs) = dialog::channel();

    // macOS only shows dialogs from the main thread, so the server gets its own.
    let server = thread::spawn(move || {
        let code = match run_server(prompter) {
            Ok(()) => 0,
            Err(error) => {
                tracing::error!("{error:#}");
                1
            }
        };
        // Exit directly: an open dialog may be blocking the main thread.
        std::process::exit(code);
    });

    dialogs.run();
    // The channel closes once the server stops. Its thread exits the process,
    // so joining only returns if it panicked.
    server.join().ok();
    std::process::exit(1);
}

#[tokio::main]
async fn run_server(prompter: dialog::DialogPrompter) -> anyhow::Result<()> {
    let permissions = Permissions::load(permissions_path()?, Arc::new(prompter))?;

    // Register new modules here.
    let modules: Vec<Arc<dyn Module>> = vec![
        Arc::new(SystemModule),
        Arc::new(ScannerModule::new(helper_dir())),
    ];

    let app = finn_gateway::router(Dispatcher::new(modules, Arc::new(permissions)));

    let port = port()?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| format!("could not listen on port {port}; is FINN already running?"))?;
    tracing::info!("listening on ws://{}/ws", listener.local_addr()?);

    tokio::select! {
        result = axum::serve(listener, app) => result.context("server stopped"),
        result = tokio::signal::ctrl_c() => result.context("could not listen for Ctrl-C"),
    }
}

fn port() -> anyhow::Result<u16> {
    match env::var("FINN_PORT") {
        Ok(value) => value.parse().context("FINN_PORT is not a valid port"),
        Err(env::VarError::NotPresent) => Ok(DEFAULT_PORT),
        Err(error) => Err(error).context("FINN_PORT is not a valid port"),
    }
}

fn permissions_path() -> anyhow::Result<PathBuf> {
    let dir = match env::var_os("FINN_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::data_local_dir()
            .context("could not find the user data directory")?
            .join("FINN"),
    };
    Ok(dir.join("permissions.json"))
}

/// The scanner helpers live next to the FINN executable. Without that
/// directory FINN still starts, and the scanner reports its helper as missing.
fn helper_dir() -> PathBuf {
    let dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    dir.unwrap_or_else(|| {
        tracing::warn!("could not find the FINN executable's directory; scanning is unavailable");
        PathBuf::new()
    })
}
