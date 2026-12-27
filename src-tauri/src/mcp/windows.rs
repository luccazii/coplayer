//! Named pipe transport for the local MCP server on Windows.
//!
//! Windows has no system `nc` for Unix sockets, so desktop agents launch the installed
//! Coplayer executable with `--mcp-stdio <pipe>`. That process relays stdio to the pipe
//! served by the running app and exits without starting the UI.

use super::{Stdio, connect};
use std::{
    fs, io,
    path::{Path, PathBuf},
    ptr,
    time::Duration,
};
use tauri::AppHandle;
use tokio::{
    io::AsyncWriteExt,
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, HANDLE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

const PREFIX: &str = r"\\.\pipe\coplayer-mcp-";
const BRIDGE_FLAG: &str = "--mcp-stdio";
const PIPE_ID_LENGTH: usize = 32;

pub(super) struct Listener {
    name: String,
    security: PipeSecurity,
    server: NamedPipeServer,
}

pub(super) fn bind(directory: &Path) -> io::Result<(Listener, PathBuf, Stdio)> {
    let name = format!("{PREFIX}{}", pipe_id(directory)?);
    let security = PipeSecurity::current_user()?;
    let server = tauri::async_runtime::block_on(async { security.create(&name, true) })?;

    let stdio = Stdio {
        command: std::env::current_exe()?,
        args: vec![BRIDGE_FLAG.into(), name.clone()],
    };
    let endpoint = PathBuf::from(&name);

    Ok((
        Listener {
            name,
            security,
            server,
        },
        endpoint,
        stdio,
    ))
}

pub(super) async fn accept(mut listener: Listener, app: AppHandle) {
    loop {
        let connected = listener.server.connect().await;

        // Keep one instance listening so the pipe name never disappears between clients.
        let next = loop {
            match listener.security.create(&listener.name, false) {
                Ok(server) => break server,
                Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
            }
        };
        let server = std::mem::replace(&mut listener.server, next);

        if connected.is_ok() {
            connect(&app, server);
        }
    }
}

/// Returns a stable, unguessable pipe identifier stored in the private app data directory.
///
/// The pipe namespace is shared by every account on the machine. A random name prevents
/// another account from creating the pipe first and impersonating Coplayer.
fn pipe_id(directory: &Path) -> io::Result<String> {
    let path = directory.join("pipe-id");
    if let Ok(saved) = fs::read_to_string(&path) {
        let saved = saved.trim();
        if saved.len() == PIPE_ID_LENGTH && saved.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(saved.to_ascii_lowercase());
        }
    }

    let mut bytes = [0u8; PIPE_ID_LENGTH / 2];
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(io::Error::other(format!(
            "Failed to generate the MCP pipe name (NTSTATUS {status:#x})"
        )));
    }

    let id: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    fs::write(&path, &id)?;

    Ok(id)
}

/// Security descriptor granting pipe access only to the account running Coplayer.
struct PipeSecurity(PSECURITY_DESCRIPTOR);

// The descriptor is immutable after creation and freed exactly once in `Drop`.
unsafe impl Send for PipeSecurity {}

impl PipeSecurity {
    fn current_user() -> io::Result<Self> {
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{})", user_sid()?)
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = ptr::null_mut();
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        if converted == 0 {
            return Err(io::Error::last_os_error());
        }

        Ok(Self(descriptor))
    }

    fn create(&self, name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        };

        // SAFETY: `attributes` and the descriptor it points to outlive the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let sid = token_user_sid(token);
    unsafe { CloseHandle(token) };

    sid
}

fn token_user_sid(token: HANDLE) -> io::Result<String> {
    let mut size = 0;
    unsafe { GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size) };
    if size == 0 {
        return Err(io::Error::last_os_error());
    }

    // u64 storage keeps TOKEN_USER and its trailing SID correctly aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }

    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut text: *mut u16 = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let length = (0..)
        .take_while(|&index| unsafe { *text.add(index) } != 0)
        .count();
    let sid = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    unsafe { LocalFree(text.cast()) };

    Ok(sid)
}

/// Runs the stdio bridge when the executable was launched with `--mcp-stdio <pipe>`.
///
/// Returns the process exit code in bridge mode and `None` for a normal app launch.
pub fn bridge_from_args() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|flag| flag != BRIDGE_FLAG) {
        return None;
    }

    let name = match (args.next().map(|name| name.into_string()), args.next()) {
        (Some(Ok(name)), None) if name.starts_with(PREFIX) => name,
        _ => {
            eprintln!("Usage: coplayer {BRIDGE_FLAG} {PREFIX}<id>");
            return Some(2);
        }
    };

    Some(bridge(&name))
}

fn bridge(name: &str) -> i32 {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Coplayer MCP: {error}");
            return 1;
        }
    };

    let result = runtime.block_on(relay(name));
    // The blocking stdin reader cannot be interrupted, so do not wait for it.
    runtime.shutdown_background();

    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Coplayer MCP: {error}");
            1
        }
    }
}

async fn relay(name: &str) -> io::Result<()> {
    let pipe = open(name).await?;
    let (mut reader, mut writer) = tokio::io::split(pipe);
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();

    // Named pipes have no half-close, so the bridge ends when either side closes.
    tokio::select! {
        result = tokio::io::copy(&mut stdin, &mut writer) => result.map(|_| ()),
        result = async {
            tokio::io::copy(&mut reader, &mut stdout).await?;
            stdout.flush().await
        } => result,
    }
}

async fn open(name: &str) -> io::Result<NamedPipeClient> {
    for _ in 0..50 {
        match ClientOptions::new().open(name) {
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "Coplayer is not running. Open Coplayer and try again.",
                ));
            }
            result => return result,
        }
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "The Coplayer MCP server stayed busy.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[test]
    fn pipe_id_is_random_and_stable() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();

        let id = pipe_id(first.path()).unwrap();

        assert_eq!(id.len(), PIPE_ID_LENGTH);
        assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(pipe_id(first.path()).unwrap(), id);
        assert_ne!(pipe_id(second.path()).unwrap(), id);
    }

    #[tokio::test]
    async fn current_user_pipe_accepts_a_local_client_and_rejects_duplicates() {
        let directory = tempfile::tempdir().unwrap();
        let name = format!("{PREFIX}{}", pipe_id(directory.path()).unwrap());
        let security = PipeSecurity::current_user().unwrap();
        let server = security.create(&name, true).unwrap();
        assert!(security.create(&name, true).is_err());

        let client = open(&name).await.unwrap();
        server.connect().await.unwrap();

        let (server_reader, mut server_writer) = tokio::io::split(server);
        let (client_reader, mut client_writer) = tokio::io::split(client);
        client_writer.write_all(b"ping\n").await.unwrap();
        let mut request = String::new();
        BufReader::new(server_reader)
            .read_line(&mut request)
            .await
            .unwrap();
        assert_eq!(request, "ping\n");

        server_writer.write_all(b"pong\n").await.unwrap();
        let mut reply = String::new();
        BufReader::new(client_reader)
            .read_line(&mut reply)
            .await
            .unwrap();
        assert_eq!(reply, "pong\n");
    }

    #[tokio::test]
    async fn bridge_reports_a_missing_app() {
        let error = open(&format!("{PREFIX}{}", "0".repeat(PIPE_ID_LENGTH)))
            .await
            .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
