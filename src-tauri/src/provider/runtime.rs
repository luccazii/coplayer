use super::{ModelOption, ProviderState, ProviderStatus, Rpc, auth::update_account};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager, State};

pub(super) fn version() -> &'static str {
    &runtime_manifest().version
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeManifest {
    version: String,
    executable_sha256: String,
}
fn runtime_manifest() -> &'static RuntimeManifest {
    static MANIFEST: std::sync::OnceLock<RuntimeManifest> = std::sync::OnceLock::new();
    MANIFEST.get_or_init(|| {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        let manifest = include_str!("../../runtime-manifest.linux-x64.json");
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        let manifest = include_str!("../../runtime-manifest.json");
        serde_json::from_str(manifest).expect("invalid bundled runtime manifest")
    })
}
fn private_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|_| "Não foi possível preparar os dados privados do Coplayer.".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| "Não foi possível proteger o diretório privado.".to_string())?;
    }
    Ok(())
}

pub(super) fn root(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Diretório local indisponível.".to_string())?
        .join("proof-0.2"))
}

#[cfg(any(target_os = "linux", test))]
fn linux_runtime_directory(resources: &Path, product_name: &str) -> Result<PathBuf, String> {
    // Tauri resolves AppImage resources to <AppDir>/usr/lib/<product>.
    // Keep the static PIE runtime in libexec: linuxdeploy rewrites RPATH for
    // every ELF under usr/lib, including binaries that have no DT_NEEDED.
    let library_dir = resources
        .parent()
        .filter(|path| path.file_name() == Some(std::ffi::OsStr::new("lib")))
        .filter(|_| resources.file_name() == Some(std::ffi::OsStr::new(product_name)))
        .ok_or("Estrutura de recursos do pacote Linux inesperada.")?;
    let prefix = library_dir
        .parent()
        .ok_or("Diretório do pacote Linux indisponível.")?;
    Ok(prefix.join("libexec").join(product_name))
}

fn runtime_path(app: &AppHandle) -> Result<PathBuf, String> {
    if !cfg!(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64")
    )) {
        return Err("Runtime disponível somente para macOS ARM64 e Linux x86_64.".into());
    }
    let binary = if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/codex")
    } else {
        let resources = app
            .path()
            .resource_dir()
            .map_err(|_| "Recursos do aplicativo indisponíveis.".to_string())?;
        #[cfg(target_os = "linux")]
        let resources = linux_runtime_directory(&resources, &app.package_info().name)?;
        resources.join("runtime/codex")
    };
    let mut file = fs::File::open(&binary).map_err(|_| {
        "Runtime não encontrado. Execute npm run prepare:runtime e gere o aplicativo novamente."
            .to_string()
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let bytes = file
            .read(&mut buffer)
            .map_err(|_| "Falha ao verificar o runtime.".to_string())?;
        if bytes == 0 {
            break;
        }
        hasher.update(&buffer[..bytes]);
    }
    if format!("{:x}", hasher.finalize()) != runtime_manifest().executable_sha256 {
        return Err("O runtime difere do artefato publicado e fixado. Prepare-o novamente.".into());
    }
    Ok(binary)
}

#[tauri::command]
pub async fn provider_start(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ProviderStatus, String> {
    let _operation = state.operation.lock().await;
    {
        let inner = state.inner.lock().await;
        if inner.status.runtime == "ready" {
            return Ok(inner.status_snapshot());
        }
    }
    stop_inner(&state).await;
    let epoch = {
        let mut inner = state.inner.lock().await;
        inner.status.runtime = "starting".into();
        inner.status.message = "Verificando o runtime e iniciando conexão isolada…".into();
        inner.epoch
    };
    let result = start_inner(&app, &state, epoch).await;
    if let Err(error) = result {
        stop_inner(&state).await;
        let mut inner = state.inner.lock().await;
        inner.status.runtime = "failed".into();
        inner.status.message = error.clone();
        return Err(error);
    }
    Ok(state.inner.lock().await.status_snapshot())
}

async fn start_inner(app: &AppHandle, state: &ProviderState, epoch: u64) -> Result<(), String> {
    let app_clone = app.clone();
    let binary = tokio::task::spawn_blocking(move || runtime_path(&app_clone))
        .await
        .map_err(|_| "Falha ao verificar o runtime.".to_string())??;
    let directory = root(app)?;
    let home = directory.join("runtime-home");
    let workspace = directory.join("workspace");
    for path in [&directory, &home, &workspace] {
        private_directory(path)?;
    }
    fs::write(home.join("config.toml"), include_str!("runtime.toml"))
        .map_err(|_| "Falha ao preparar configuração isolada.".to_string())?;
    let (rpc, mut events) = Rpc::spawn(&binary, &home, &workspace)?;
    {
        let mut inner = state.inner.lock().await;
        if inner.epoch != epoch {
            rpc.stop().await;
            return Err("Inicialização interrompida.".into());
        }
        inner.rpc = Some(rpc.clone());
    }
    let shared = state.inner.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let mut inner = shared.lock().await;
            if inner.epoch != epoch {
                return;
            }
            let method = event.get("method").and_then(Value::as_str).unwrap_or("");
            let params = &event["params"];
            let mut shutdown = false;
            match method {
                "coplayer/disconnected" => {
                    inner.status.runtime = "failed".into();
                    inner.status.authenticated = false;
                    inner.status.login_pending = false;
                    inner.status.login_url = None;
                    inner.login_id = None;
                    inner.status.message =
                        "Runtime desconectado. Inicie novamente; pedidos não são reenviados."
                            .into();
                    if let Some(analysis) = inner
                        .status
                        .analysis
                        .as_mut()
                        .filter(|analysis| analysis.active())
                    {
                        analysis.fail("Runtime desconectado; a análise não foi concluída.");
                    }
                }
                "account/updated" => {
                    inner.status.authenticated = params["authMode"].as_str() == Some("chatgpt");
                    if inner.status.authenticated {
                        inner.status.login_pending = false;
                        inner.status.login_url = None;
                        inner.login_id = None;
                    }
                    inner.status.plan = params["planType"].as_str().map(str::to_string);
                    inner.status.message = if inner.status.authenticated {
                        "Assinatura conectada; acesso ao modelo ainda precisa da análise real."
                    } else {
                        "Assinatura desconectada. Conecte novamente."
                    }
                    .into();
                }
                "account/login/completed" => {
                    if inner.login_id.as_deref() == params["loginId"].as_str() {
                        inner.status.login_pending = false;
                        inner.status.login_url = None;
                        inner.login_id = None;
                        if params["success"].as_bool() != Some(true) {
                            inner.status.message =
                                "Login não concluído. Você pode tentar novamente.".into();
                        }
                    }
                }
                "coplayer/toolRejected" => {
                    shutdown = true;
                    inner.status.message =
                        "O runtime solicitou uma ferramenta; a solicitação foi recusada.".into();
                }
                _ => {
                    if let Some(analysis) = inner.status.analysis.as_mut() {
                        analysis.apply(method, params);
                        shutdown = analysis.requires_shutdown;
                    }
                }
            }
            if shutdown {
                inner.status.runtime = "failed".into();
                inner.status.authenticated = false;
                inner.status.login_pending = false;
                inner.status.login_url = None;
                inner.login_id = None;
                inner.status.message = "Runtime encerrado após exceder limites da prova ou solicitar ferramenta não permitida.".into();
                if let Some(analysis) = inner
                    .status
                    .analysis
                    .as_mut()
                    .filter(|analysis| analysis.active())
                {
                    analysis
                        .fail("A prova foi interrompida por um limite local; não houve conclusão.");
                }
                inner.finish_analysis();
                let child = inner.rpc.take();
                drop(inner);
                if let Some(child) = child {
                    child.stop().await;
                }
                return;
            }
            inner.finish_analysis();
        }
    });
    rpc.request("initialize", json!({"clientInfo":{"name":"coplayer","title":"Coplayer","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":false}})).await?;
    rpc.notify("initialized").await?;
    let account = rpc
        .request("account/read", json!({"refreshToken":false}))
        .await?;
    let models = rpc
        .request("model/list", json!({"limit":100,"includeHidden":false}))
        .await?;
    let model_options: Vec<ModelOption> = models["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|model| {
            model["inputModalities"]
                .as_array()
                .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some("image")))
        })
        .filter_map(|model| {
            Some(ModelOption {
                id: model["model"].as_str()?.into(),
                name: model["displayName"].as_str()?.into(),
                is_default: model["isDefault"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    let mut inner = state.inner.lock().await;
    if inner.epoch != epoch || inner.status.runtime == "failed" {
        return Err("Runtime desconectado durante a inicialização.".into());
    }
    inner.status.runtime = "ready".into();
    inner.status.models = model_options;
    update_account(&mut inner.status, &account);
    Ok(())
}

async fn stop_inner(state: &ProviderState) {
    let rpc = {
        let mut inner = state.inner.lock().await;
        inner.epoch += 1;
        inner.status.runtime = "stopped".into();
        inner.status.authenticated = false;
        inner.status.login_pending = false;
        inner.status.login_url = None;
        inner.login_id = None;
        if let Some(analysis) = inner
            .status
            .analysis
            .as_mut()
            .filter(|analysis| analysis.active())
        {
            analysis.status = "cancelled".into();
            analysis.message = "Runtime encerrado; análise interrompida localmente.".into();
        }
        inner.finish_analysis();
        inner.status.message =
            "Runtime encerrado. A conexão salva permanece no diretório privado do Coplayer.".into();
        inner.rpc.take()
    };
    if let Some(rpc) = rpc {
        rpc.stop().await;
    }
}

#[tauri::command]
pub async fn provider_stop(state: State<'_, ProviderState>) -> Result<(), String> {
    // Do not wait for the operation mutex: stop must interrupt an RPC timeout.
    stop_inner(&state).await;
    Ok(())
}

impl ProviderState {
    pub async fn shutdown(&self) {
        stop_inner(self).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_runtime_location_matches_bundle_config_and_rejects_unknown_layouts() {
        let (config, _) = tauri::utils::config::parse::read_from(
            tauri::utils::platform::Target::Linux,
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )
        .unwrap();
        let _: tauri::utils::config::Config = serde_json::from_value(config.clone()).unwrap();
        assert!(config["bundle"]["resources"].is_null());
        assert_eq!(config["productName"], "Coplayer");
        let destination = linux_runtime_directory(Path::new("/usr/lib/Coplayer"), "Coplayer")
            .unwrap()
            .join("runtime/codex");
        assert_eq!(
            config["bundle"]["linux"]["appimage"]["files"][destination.to_str().unwrap()],
            "runtime/codex"
        );
        assert_eq!(
            linux_runtime_directory(
                Path::new("/tmp/with spaces/Coplayer.AppDir/usr/lib/Coplayer"),
                "Coplayer"
            )
            .unwrap(),
            PathBuf::from("/tmp/with spaces/Coplayer.AppDir/usr/libexec/Coplayer")
        );
        for path in ["/", "/tmp/target/release", "/usr/lib/Other"] {
            assert!(linux_runtime_directory(Path::new(path), "Coplayer").is_err());
        }
        let (macos_config, _) = tauri::utils::config::parse::read_from(
            tauri::utils::platform::Target::MacOS,
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )
        .unwrap();
        assert_eq!(
            macos_config["bundle"]["resources"]["runtime/codex"],
            "runtime/codex"
        );
    }
}
