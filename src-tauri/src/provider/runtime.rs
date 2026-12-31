use super::{Inner, ModelOption, ProviderState, ProviderStatus, Rpc, auth::update_account};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, Emitter, Manager, State};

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
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        let manifest = include_str!("../../runtime-manifest.win32-x64.json");
        #[cfg(not(any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "windows", target_arch = "x86_64")
        )))]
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

const RUNTIME_RELATIVE_PATH: &str = if cfg!(target_os = "windows") {
    "runtime/codex.exe"
} else {
    "runtime/codex"
};

pub(crate) fn verify_runtime_binary(binary: &Path) -> Result<(), String> {
    let mut file = fs::File::open(binary).map_err(|_| {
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

    Ok(())
}

fn runtime_path(app: &AppHandle) -> Result<PathBuf, String> {
    if !cfg!(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    )) {
        return Err(
            "Runtime disponível somente para macOS ARM64, Linux x86_64 e Windows x86_64.".into(),
        );
    }

    let binary = if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(RUNTIME_RELATIVE_PATH)
    } else {
        let resources = app
            .path()
            .resource_dir()
            .map_err(|_| "Recursos do aplicativo indisponíveis.".to_string())?;
        #[cfg(target_os = "linux")]
        let resources = linux_runtime_directory(&resources, &app.package_info().name)?;
        resources.join(RUNTIME_RELATIVE_PATH)
    };

    verify_runtime_binary(&binary)?;

    Ok(binary)
}

enum StartMode {
    Automatic,
    Manual,
}

pub(super) fn emit_updated(app: &AppHandle) {
    let _ = app.emit_to("main", "provider-updated", ());
}

pub(crate) fn spawn_auto_start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let active_provider = app
            .state::<crate::storage::StorageState>()
            .0
            .lock()
            .ok()
            .and_then(|store| store.provider_settings().ok())
            .map(|settings| settings.active_provider)
            .unwrap_or_default();

        match active_provider {
            super::ActiveProviderKind::Chatgpt => {
                let _ = app
                    .state::<ProviderState>()
                    .start(&app, StartMode::Automatic)
                    .await;
            }
            super::ActiveProviderKind::OpencodeGo => {
                app.state::<ProviderState>()
                    .refresh_opencode_models_if_configured(&app)
                    .await;
            }
        }
    });
}

#[tauri::command]
pub async fn provider_start(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ProviderStatus, String> {
    state.start(&app, StartMode::Manual).await
}

impl ProviderState {
    async fn start(&self, app: &AppHandle, mode: StartMode) -> Result<ProviderStatus, String> {
        let _operation = self.operation.lock().await;
        let (epoch, previous_rpc) = {
            let mut inner = self.inner.lock().await;
            let Some(start) = inner.begin_runtime_start(mode) else {
                return Ok(inner.status_snapshot());
            };

            start
        };
        emit_updated(app);

        if let Some(rpc) = previous_rpc {
            rpc.stop().await;
        }

        let result = start_inner(app, self, epoch).await;
        if let Err(error) = &result {
            let rpc = self.inner.lock().await.fail_runtime_start(epoch, error);
            if let Some(rpc) = rpc {
                rpc.stop().await;
            }
        }
        emit_updated(app);
        result?;

        Ok(self.inner.lock().await.status_snapshot())
    }

    pub async fn shutdown(&self) {
        let rpc = self.inner.lock().await.stop_runtime();
        if let Some(rpc) = rpc {
            rpc.stop().await;
        }
    }
}

impl Inner {
    fn begin_runtime_start(&mut self, mode: StartMode) -> Option<(u64, Option<Arc<Rpc>>)> {
        if self.status.runtime == "ready" {
            return None;
        }

        if matches!(mode, StartMode::Automatic)
            && (self.epoch != 0 || self.status.runtime != "stopped")
        {
            return None;
        }

        let previous_rpc = self.stop_runtime();
        self.status.runtime = "starting".into();
        self.status.message = "Verificando o runtime e iniciando conexão isolada…".into();

        Some((self.epoch, previous_rpc))
    }

    fn fail_runtime_start(&mut self, epoch: u64, error: &str) -> Option<Arc<Rpc>> {
        if self.epoch != epoch {
            return None;
        }

        let rpc = self.stop_runtime();
        self.status.runtime = "failed".into();
        self.status.message = error.into();

        rpc
    }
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

    let (rpc, events) = {
        let mut inner = state.inner.lock().await;
        if inner.epoch != epoch {
            return Err("Inicialização interrompida.".into());
        }

        let (rpc, events) = Rpc::spawn(&binary, &home, &workspace)?;
        inner.rpc = Some(rpc.clone());

        (rpc, events)
    };
    tokio::spawn(super::events::consume(state.inner.clone(), epoch, events));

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

impl Inner {
    fn stop_runtime(&mut self) -> Option<Arc<Rpc>> {
        self.epoch += 1;
        self.status.runtime = "stopped".into();
        self.status.authenticated = false;
        self.status.login_pending = false;
        self.status.login_url = None;
        self.login_id = None;

        if let Some(analysis) = self
            .status
            .analysis
            .as_mut()
            .filter(|analysis| analysis.active())
        {
            analysis.status = "cancelled".into();
            analysis.message = "Runtime encerrado; análise interrompida localmente.".into();
        }
        self.finish_analysis();
        self.status.message =
            "Runtime encerrado. A conexão salva permanece no diretório privado do Coplayer.".into();

        self.rpc.take()
    }
}

#[tauri::command]
pub async fn provider_stop(app: AppHandle, state: State<'_, ProviderState>) -> Result<(), String> {
    // Do not wait for the operation mutex: stop must interrupt an RPC timeout.
    state.shutdown().await;
    emit_updated(&app);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_start_only_runs_for_initial_stopped_state() {
        let mut inner = Inner::default();

        assert!(inner.begin_runtime_start(StartMode::Automatic).is_some());
        assert_eq!(inner.status.runtime, "starting");

        inner.stop_runtime();
        assert!(inner.begin_runtime_start(StartMode::Automatic).is_none());
        assert_eq!(inner.status.runtime, "stopped");
        assert!(inner.begin_runtime_start(StartMode::Manual).is_some());
    }

    #[test]
    fn start_failure_does_not_override_manual_stop() {
        let mut inner = Inner::default();
        let (epoch, _) = inner.begin_runtime_start(StartMode::Automatic).unwrap();

        inner.stop_runtime();
        let stopped_message = inner.status.message.clone();
        inner.fail_runtime_start(epoch, "Falha atrasada");
        assert_eq!(inner.status.runtime, "stopped");
        assert_eq!(inner.status.message, stopped_message);

        let (epoch, _) = inner.begin_runtime_start(StartMode::Manual).unwrap();
        inner.fail_runtime_start(epoch, "Falha atual");
        assert_eq!(inner.status.runtime, "failed");
        assert_eq!(inner.status.message, "Falha atual");
    }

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
            .join("runtime/codex")
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(
            config["bundle"]["linux"]["appimage"]["files"][&destination],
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

    #[test]
    fn windows_runtime_location_matches_bundle_config() {
        let (windows_config, _) = tauri::utils::config::parse::read_from(
            tauri::utils::platform::Target::Windows,
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )
        .unwrap();
        let _: tauri::utils::config::Config =
            serde_json::from_value(windows_config.clone()).unwrap();
        assert_eq!(windows_config["productName"], "Coplayer");
        assert!(windows_config["bundle"]["resources"]["runtime/codex"].is_null());
        assert_eq!(
            windows_config["bundle"]["resources"]["runtime/codex.exe"],
            "runtime/codex.exe"
        );

        let manifest: RuntimeManifest =
            serde_json::from_str(include_str!("../../runtime-manifest.win32-x64.json")).unwrap();
        assert_eq!(manifest.version, version());
        assert_eq!(manifest.executable_sha256.len(), 64);
    }
}
