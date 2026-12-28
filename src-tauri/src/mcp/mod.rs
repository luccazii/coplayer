mod advisor;
mod package;
mod protocol;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::bridge_from_args;
#[cfg(windows)]
use windows::{accept, bind};

use crate::storage::{StorageState, private_directory};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncRead, AsyncWrite};

/// Command that desktop agents launch to reach the running app over stdio.
#[derive(Clone, Serialize)]
pub struct Stdio {
    command: PathBuf,
    args: Vec<String>,
}

#[derive(Clone, Serialize)]
pub struct Settings {
    endpoint: PathBuf,
    stdio: Stdio,
    catalog: PathBuf,
    extension: Option<PathBuf>,
}

pub struct Server(Result<Settings, String>);

pub fn start(app: AppHandle, directory: &Path) -> Server {
    Server(listen(app, directory))
}

fn listen(app: AppHandle, directory: &Path) -> Result<Settings, String> {
    private_directory(directory)?;

    let (listener, endpoint, stdio) = bind(directory).map_err(|error| error.to_string())?;
    let catalog = package::catalog(directory, &stdio).map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    let extension =
        Some(package::extension(directory, &endpoint).map_err(|error| error.to_string())?);
    #[cfg(not(target_os = "macos"))]
    let extension = None;

    tauri::async_runtime::spawn(accept(listener, app));

    Ok(Settings {
        endpoint,
        stdio,
        catalog,
        extension,
    })
}

fn connect(app: &AppHandle, stream: impl AsyncRead + AsyncWrite + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = protocol::serve(
            stream,
            Some(&app),
            &app.state::<StorageState>(),
            |campaign| {
                let _ = app.emit(
                    "campaign-memory-updated",
                    serde_json::json!({"campaignId":campaign}),
                );
            },
        )
        .await;
    });
}

#[cfg(unix)]
fn bind(directory: &Path) -> std::io::Result<(tokio::net::UnixListener, PathBuf, Stdio)> {
    use std::{fs, os::unix::fs::FileTypeExt};

    let socket = directory.join("mcp.sock");
    // Store::open already holds the exclusive lock for this app data directory.
    if fs::symlink_metadata(&socket).is_ok_and(|metadata| metadata.file_type().is_socket()) {
        fs::remove_file(&socket)?;
    }

    let listener = std::os::unix::net::UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    let listener =
        tauri::async_runtime::block_on(async { tokio::net::UnixListener::from_std(listener) })?;
    let path = socket
        .to_str()
        .ok_or_else(|| std::io::Error::other("MCP socket path is not valid UTF-8"))?
        .to_owned();
    let stdio = Stdio {
        command: "/usr/bin/nc".into(),
        args: vec!["-U".into(), path],
    };

    Ok((listener, socket, stdio))
}

#[cfg(unix)]
async fn accept(listener: tokio::net::UnixListener, app: AppHandle) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => connect(&app, stream),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(250)).await,
        }
    }
}

#[tauri::command]
pub fn mcp_settings(server: State<'_, Server>) -> Result<Settings, String> {
    server.0.clone()
}

use crate::storage::updates::Policy;

#[tauri::command]
pub fn mcp_preferences(storage: State<'_, StorageState>) -> Result<serde_json::Value, String> {
    let store = storage
        .0
        .lock()
        .map_err(|_| "Armazenamento indisponível.")?;

    Ok(serde_json::json!({"policy":store.mcp_policy()?,"history":store.mcp_history()?}))
}

#[tauri::command]
pub fn mcp_save_policy(storage: State<'_, StorageState>, policy: Policy) -> Result<(), String> {
    storage
        .0
        .lock()
        .map_err(|_| "Armazenamento indisponível.")?
        .save_mcp_policy(policy)
}

#[tauri::command]
pub fn mcp_undo(
    app: AppHandle,
    storage: State<'_, StorageState>,
    campaign_id: String,
    id: String,
) -> Result<(), String> {
    storage
        .0
        .lock()
        .map_err(|_| "Armazenamento indisponível.")?
        .undo_mcp_change(&campaign_id, &id)?;
    let _ = app.emit(
        "campaign-memory-updated",
        serde_json::json!({"campaignId":campaign_id}),
    );

    Ok(())
}
