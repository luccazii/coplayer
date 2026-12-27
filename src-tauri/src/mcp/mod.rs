mod package;
mod protocol;

use crate::storage::{StorageState, private_directory};
use serde::Serialize;
use std::{
    fs, io,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::net::UnixListener;

#[derive(Clone, Serialize)]
pub struct Settings {
    socket: PathBuf,
    catalog: PathBuf,
    extension: PathBuf,
}

pub struct Server(Result<Settings, String>);

pub fn start(app: AppHandle, directory: &Path) -> Server {
    Server(listen(app, directory))
}

fn listen(app: AppHandle, directory: &Path) -> Result<Settings, String> {
    private_directory(directory)?;
    let socket = directory.join("mcp.sock");
    // Store::open already holds the exclusive lock for this app data directory.
    if fs::symlink_metadata(&socket).is_ok_and(|metadata| metadata.file_type().is_socket()) {
        fs::remove_file(&socket).map_err(|error| error.to_string())?;
    }

    let listener =
        std::os::unix::net::UnixListener::bind(&socket).map_err(|error| error.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let listener = tauri::async_runtime::block_on(async { UnixListener::from_std(listener) })
        .map_err(|error| error.to_string())?;
    let catalog = package::prepare(package::Client::Chatgpt, directory, &socket)
        .map_err(|error| error.to_string())?;
    let extension = package::prepare(package::Client::Claude, directory, &socket)
        .map_err(|error| error.to_string())?;

    tauri::async_runtime::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = protocol::serve(stream, &app.state::<StorageState>(), |campaign| {
                            let _ = app.emit(
                                "campaign-memory-updated",
                                serde_json::json!({"campaignId":campaign}),
                            );
                        })
                        .await;
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(250)).await,
            }
        }
    });

    Ok(Settings {
        socket,
        catalog,
        extension,
    })
}

#[tauri::command]
pub fn mcp_settings(server: State<'_, Server>) -> Result<Settings, String> {
    server.0.clone()
}
