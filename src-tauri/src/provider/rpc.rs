use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, mpsc, oneshot},
    time::timeout,
};

type Reply = Result<Value, String>;
const MAX_LINE: u64 = 2 * 1024 * 1024;

pub struct Rpc {
    input: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    sequence: AtomicU64,
    pub(super) planner_events: tokio::sync::broadcast::Sender<Value>,
}

impl Rpc {
    pub fn spawn(
        binary: &Path,
        home: &Path,
        cwd: &Path,
    ) -> Result<(Arc<Self>, mpsc::Receiver<Value>), String> {
        let mut command = Command::new(binary);
        command
            .args(["app-server", "--listen", "stdio://"])
            .env_clear()
            .env("CODEX_HOME", home)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        #[cfg(not(target_os = "windows"))]
        {
            command
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("LANG", "en_US.UTF-8");

            // macOS/Linux APIs need the user's real home; CODEX_HOME alone owns credentials
            // and config. No API keys, parent Codex env, or shell startup are inherited.
            if let Some(home) = std::env::var_os("HOME") {
                command.env("HOME", home);
            }
            if let Some(tmp) = std::env::var_os("TMPDIR") {
                command.env("TMPDIR", tmp);
            }
        }

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);

            // Forward only the minimal OS variables required by Win32, Winsock, TLS,
            // and temp directories. No API keys or parent Codex env are inherited.
            for key in [
                "SYSTEMROOT",
                "COMSPEC",
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "TEMP",
                "TMP",
            ] {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }

            let system_root = std::env::var_os("SYSTEMROOT")
                .unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows"));
            let root = Path::new(&system_root);
            if let Ok(path) = std::env::join_paths([root.join("System32"), root.to_path_buf()]) {
                command.env("PATH", path);
            }
        }

        let mut child = command
            .spawn()
            .map_err(|_| "Não foi possível iniciar o runtime empacotado.".to_string())?;
        let input = child.stdin.take().ok_or("Runtime sem entrada padrão.")?;
        let output = child.stdout.take().ok_or("Runtime sem saída padrão.")?;
        let rpc = Arc::new(Self {
            input: Mutex::new(input),
            child: Mutex::new(child),
            pending: Mutex::new(HashMap::new()),
            sequence: AtomicU64::new(1),
            planner_events: tokio::sync::broadcast::channel(12).0,
        });

        let weak = Arc::downgrade(&rpc);
        let (events, receiver) = mpsc::channel(128);
        tokio::spawn(async move {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let read = (&mut reader)
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut line)
                    .await;
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) if line.len() as u64 > MAX_LINE => break,
                    Ok(_) => {}
                }

                let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                let Some(rpc) = weak.upgrade() else { return };

                if message.get("method").is_some() && message.get("id").is_some() {
                    // No approvals, tool execution, token delegation or elicitation
                    // are supported by this consultative proof.
                    let response = json!({"id":message["id"],"error":{"code":-32601,"message":"Coplayer proof does not allow runtime tools or approval requests"}});
                    let _ = rpc.write(&response).await;
                    let _ = events.send(json!({"method":"coplayer/toolRejected"})).await;
                } else if let Some(id) = message.get("id").and_then(Value::as_u64) {
                    if let Some(sender) = rpc.pending.lock().await.remove(&id) {
                        let result = if message.get("error").is_some() {
                            Err("O runtime recusou a operação. Verifique autenticação, limites e compatibilidade da versão.".into())
                        } else {
                            Ok(message["result"].clone())
                        };
                        let _ = sender.send(result);
                    }
                } else {
                    if rpc.planner_events.receiver_count() > 0
                        && matches!(
                            message["method"].as_str(),
                            Some("item/completed" | "turn/completed" | "error")
                        )
                    {
                        let _ = rpc.planner_events.send(message.clone());
                    }

                    if events.send(message).await.is_err() {
                        break;
                    }
                }
            }

            if let Some(rpc) = weak.upgrade() {
                for (_, sender) in rpc.pending.lock().await.drain() {
                    let _ = sender.send(Err("A conexão com o runtime foi encerrada.".into()));
                }
                let _ = rpc.child.lock().await.kill().await;
            }
            let _ = events.send(json!({"method":"coplayer/disconnected"})).await;
        });

        Ok((rpc, receiver))
    }

    async fn write(&self, message: &Value) -> Result<(), String> {
        let mut bytes =
            serde_json::to_vec(message).map_err(|_| "Mensagem inválida.".to_string())?;
        bytes.push(b'\n');

        let mut input = self.input.lock().await;
        input
            .write_all(&bytes)
            .await
            .map_err(|_| "Runtime desconectado.".to_string())?;
        input
            .flush()
            .await
            .map_err(|_| "Runtime desconectado.".to_string())
    }

    pub async fn request(&self, method: &str, params: Value) -> Reply {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let result = timeout(Duration::from_secs(40), async {
            self.write(&json!({"id":id,"method":method,"params":params}))
                .await?;
            receiver
                .await
                .map_err(|_| "Runtime desconectado.".to_string())?
        })
        .await
        .unwrap_or_else(|_| {
            Err("O runtime não respondeu a tempo. Encerre e reinicie para tentar novamente.".into())
        });

        self.pending.lock().await.remove(&id);

        result
    }

    pub async fn notify(&self, method: &str) -> Result<(), String> {
        self.write(&json!({"method":method})).await
    }

    pub async fn stop(&self) {
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = timeout(Duration::from_secs(3), child.wait()).await;
    }
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;

    /// Builds a fake runtime that must be spawned with the returned directory as its cwd.
    ///
    /// `runtime` links to `/bin/sh`, which reads the script from `./app-server` (the first
    /// spawn argument). Executing a freshly written script directly can fail with ETXTBSY
    /// when a parallel test forks while the write descriptor is still open.
    pub(in crate::provider) fn fixture(script: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(super::super::identifier("coplayer-rpc-test"));
        std::fs::create_dir_all(&directory).unwrap();

        std::fs::write(directory.join("app-server"), format!("{script}\n")).unwrap();
        std::os::unix::fs::symlink("/bin/sh", directory.join("runtime")).unwrap();

        directory
    }

    #[tokio::test]
    async fn runtime_eof_rejects_waiting_request() {
        let directory = fixture("IFS= read -r line\nexit 0");
        let (rpc, mut events) =
            Rpc::spawn(&directory.join("runtime"), &directory, &directory).unwrap();

        let result = timeout(Duration::from_secs(3), rpc.request("probe", json!({})))
            .await
            .unwrap();
        assert!(result.is_err());
        assert_eq!(
            events.recv().await.unwrap()["method"],
            "coplayer/disconnected"
        );

        rpc.stop().await;
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn runtime_tool_requests_are_rejected_instead_of_approved() {
        let directory = fixture(
            r#"IFS= read -r line
printf '%s\n' '{"id":"tool-1","method":"item/commandExecution/requestApproval","params":{}}'
IFS= read -r line
case "$line" in
  *'"code":-32601'*) printf '%s\n' '{"id":1,"result":{"denied":true}}' ;;
  *) printf '%s\n' '{"id":1,"result":{"denied":false}}' ;;
esac
IFS= read -r line"#,
        );
        let (rpc, mut events) =
            Rpc::spawn(&directory.join("runtime"), &directory, &directory).unwrap();

        let result = timeout(Duration::from_secs(3), rpc.request("probe", json!({})))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["denied"], true);
        assert_eq!(
            events.recv().await.unwrap()["method"],
            "coplayer/toolRejected"
        );

        rpc.stop().await;
        std::fs::remove_dir_all(directory).unwrap();
    }
}
