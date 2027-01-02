mod i18n;
mod orchestrator;
mod ui;
mod updater;

use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result};
use crossbeam_channel::{Sender, unbounded};
use directories::ProjectDirs;
use govor_core::APP_NAME;
use govor_core::ipc::{IpcCommand, IpcResponse, ipc_socket_name};
#[cfg(not(windows))]
use interprocess::local_socket::{GenericFilePath, ToFsName};
use interprocess::local_socket::{ListenerOptions, traits::ListenerExt as _};
use tracing::{info, warn};

fn spawn_ipc_server(tx: Sender<(IpcCommand, Sender<IpcResponse>)>) {
    let sock_name = ipc_socket_name();
    let _ = thread::Builder::new()
        .name("govor-ipc".to_string())
        .spawn(move || {
            #[cfg(not(windows))]
            let _ = std::fs::remove_file(&sock_name);

            #[cfg(not(windows))]
            let Ok(name) = sock_name.clone().to_fs_name::<GenericFilePath>() else {
                warn!("invalid IPC socket path");
                return;
            };
            #[cfg(windows)]
            let Ok(name) = ({
                use interprocess::local_socket::{GenericNamespaced, ToNsName};
                sock_name.clone().to_ns_name::<GenericNamespaced>()
            }) else {
                warn!("invalid IPC pipe name");
                return;
            };

            let Ok(listener) = ListenerOptions::new().name(name).create_sync() else {
                warn!("could not bind IPC listener");
                return;
            };
            info!(socket = %sock_name, "IPC listener ready");

            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok()
                    && let Ok(cmd) = serde_json::from_str::<IpcCommand>(line.trim())
                {
                    let (rep_tx, rep_rx) = unbounded();
                    let _ = tx.send((cmd, rep_tx));
                    let resp = rep_rx
                        .recv_timeout(std::time::Duration::from_secs(2))
                        .unwrap_or(IpcResponse {
                            ok: false,
                            state: "timeout".to_string(),
                            message: "app did not respond".to_string(),
                        });
                    if let Ok(mut raw) = serde_json::to_string(&resp) {
                        raw.push('\n');
                        let mut stream = reader.into_inner();
                        let _ = stream.write_all(raw.as_bytes());
                        let _ = stream.flush();
                    }
                }
            }
        });
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Enforce single running instance without admin privileges.
    let dirs = ProjectDirs::from("dev", "govor", "Govor")
        .context("could not resolve application data directory")?;
    std::fs::create_dir_all(dirs.data_local_dir())?;
    let lock_path = dirs.data_local_dir().join("govor.lock");
    let mut lock = fslock::LockFile::open(&lock_path)?;
    if !lock.try_lock()? {
        eprintln!("{APP_NAME} is already running.");
        return Ok(());
    }

    let (ipc_tx, ipc_rx) = unbounded();
    spawn_ipc_server(ipc_tx);

    let start_hidden = std::env::args().any(|a| a == "--hidden");
    let store = Arc::new(Mutex::new(govor_store::Store::open_default()?));
    let (recovered, config) = {
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        let recovered = s.recover_orphaned_recordings().unwrap_or(0);
        if recovered > 0 {
            info!(
                recovered,
                "recovered orphaned recording files from previous run"
            );
        }
        let config = s.load_config()?;
        let _ = s.apply_retention(config.retention);
        (recovered, config)
    };

    let handle = orchestrator::spawn_orchestrator(Arc::clone(&store), config, ipc_rx, recovered)?;
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1040.0, 700.0])
            .with_min_inner_size([760.0, 520.0])
            .with_visible(!start_hidden),
        ..Default::default()
    };

    let run_res = eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| Ok(Box::new(ui::GovorApp::new(cc, handle, store, start_hidden)))),
    );
    let _ = lock.unlock();
    run_res.map_err(|e| anyhow::anyhow!("UI error: {e}"))
}
