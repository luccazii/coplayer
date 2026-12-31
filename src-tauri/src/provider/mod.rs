pub(crate) mod analysis;
pub(crate) mod auth;
mod events;
pub(crate) mod images;
pub(crate) mod opencode;
#[cfg(test)]
pub(crate) mod planning;
#[cfg(not(test))]
mod planning;
#[cfg(test)]
pub(crate) mod protocol;
#[cfg(not(test))]
mod protocol;
#[cfg(test)]
pub(crate) mod rpc;
#[cfg(not(test))]
mod rpc;
pub(crate) mod runtime;
pub(crate) mod structured;

use crate::storage::StorageState;
pub(crate) use analysis::{AnalysisInput, AnalysisJob};
use opencode::{
    catalog::{OpenCodeModelSpec, fetch_vision_models},
    credentials::{OpenCodeKeySource, clear_api_key, resolve_api_key, save_api_key},
};
use protocol::Analysis;
use rpc::Rpc;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) use structured::{StructuredParseOutcome, structured_analysis_schema};
use tauri::{AppHandle, Manager, State};
use tokio::sync::Mutex;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveProviderKind {
    #[default]
    Chatgpt,
    OpencodeGo,
}

impl ActiveProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chatgpt => "chatgpt",
            Self::OpencodeGo => "opencode_go",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, String> {
        match value {
            "chatgpt" => Ok(Self::Chatgpt),
            "opencode_go" => Ok(Self::OpencodeGo),
            _ => Err("Provedor de IA inválido no armazenamento local.".into()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderSettings {
    pub active_provider: ActiveProviderKind,
    pub opencode_go_model: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub runtime: String,
    pub runtime_version: String,
    pub authenticated: bool,
    pub plan: Option<String>,
    pub login_pending: bool,
    pub login_url: Option<String>,
    pub message: String,
    pub models: Vec<ModelOption>,
    pub busy: bool,
    pub analysis: Option<Analysis>,
}

impl Default for ProviderStatus {
    fn default() -> Self {
        Self {
            runtime: "stopped".into(),
            runtime_version: runtime::version().to_owned(),
            authenticated: false,
            plan: None,
            login_pending: false,
            login_url: None,
            message: "Inicie o runtime para conectar sua assinatura.".into(),
            models: Vec::new(),
            busy: false,
            analysis: None,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenCodeGoStatus {
    pub state: String,
    pub authenticated: bool,
    pub key_configured: bool,
    pub key_source: OpenCodeKeySource,
    pub message: String,
    pub models: Vec<ModelOption>,
    pub selected_model: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatProviderStatus {
    pub active_provider: ActiveProviderKind,
    pub busy: bool,
    pub chatgpt: ProviderStatus,
    pub opencode_go: OpenCodeGoStatus,
}

struct OpenCodeGoState {
    state: String,
    message: String,
    specs: Vec<OpenCodeModelSpec>,
}

impl Default for OpenCodeGoState {
    fn default() -> Self {
        Self {
            state: "unconfigured".into(),
            message: "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão."
                .into(),
            specs: Vec::new(),
        }
    }
}

type Completion = Box<dyn FnOnce(&Analysis) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
struct Inner {
    status: ProviderStatus,
    opencode_go: OpenCodeGoState,
    rpc: Option<Arc<Rpc>>,
    epoch: u64,
    login_id: Option<String>,
    completion: Option<Completion>,
}

impl Inner {
    fn status_snapshot(&self) -> ProviderStatus {
        let mut status = self.status.clone();
        status.busy = status.analysis.as_ref().is_some_and(Analysis::active);
        status.analysis = status.analysis.filter(|analysis| !analysis.scoped_to_chat);
        status
    }

    fn opencode_go_status(&self, data_dir: &Path, saved_model: &str) -> OpenCodeGoStatus {
        let key_source = resolve_api_key(data_dir)
            .map(|(_, source)| source)
            .unwrap_or(OpenCodeKeySource::None);
        let key_configured = key_source != OpenCodeKeySource::None;

        let selected_model = if self
            .opencode_go
            .specs
            .iter()
            .any(|spec| spec.id == saved_model)
        {
            saved_model.to_string()
        } else {
            self.opencode_go
                .specs
                .first()
                .map(|spec| spec.id.clone())
                .unwrap_or_default()
        };

        let models: Vec<ModelOption> = self
            .opencode_go
            .specs
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let is_default = if !selected_model.is_empty() {
                    spec.id == selected_model
                } else {
                    index == 0
                };
                spec.to_model_option(is_default)
            })
            .collect();

        let (state, message) = if !key_configured {
            (
                "unconfigured".into(),
                crate::i18n::pick(
                    "Enter your OpenCode Go oc_sk_ key to load vision models.",
                    "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão.",
                )
                .into(),
            )
        } else if self.opencode_go.state == "unconfigured" {
            (
                "unconfigured".into(),
                crate::i18n::pick(
                    "OpenCode Go key detected. Click Refresh models to validate.",
                    "Chave do OpenCode Go detectada. Clique em Atualizar modelos para validar.",
                )
                .into(),
            )
        } else {
            (
                self.opencode_go.state.clone(),
                self.opencode_go.message.clone(),
            )
        };

        let authenticated = key_configured && state == "ready" && !models.is_empty();

        OpenCodeGoStatus {
            state,
            authenticated,
            key_configured,
            key_source,
            message,
            models,
            selected_model,
        }
    }

    fn chat_status_snapshot(
        &self,
        data_dir: &Path,
        settings: &ProviderSettings,
    ) -> ChatProviderStatus {
        let chatgpt = self.status_snapshot();
        let opencode_go = self.opencode_go_status(data_dir, &settings.opencode_go_model);

        ChatProviderStatus {
            active_provider: settings.active_provider,
            busy: chatgpt.busy,
            chatgpt,
            opencode_go,
        }
    }

    fn finish_analysis(&mut self) {
        if let Some(analysis) = self
            .status
            .analysis
            .as_mut()
            .filter(|analysis| !analysis.active())
            && let Some(complete) = self.completion.take()
            && let Err(error) = complete(analysis)
        {
            analysis.fail(&format!(
                "{} {error}",
                crate::i18n::pick(
                    "Could not save the result locally.",
                    "Não foi possível salvar o resultado localmente.",
                )
            ));
        }
    }

    fn fail_job_start(&mut self, epoch: u64, error: &str) -> Option<Arc<Rpc>> {
        if self.epoch != epoch {
            return None;
        }

        self.epoch += 1;
        self.status.runtime = "failed".into();
        self.status.authenticated = false;
        self.status.message = error.into();

        if let Some(analysis) = self
            .status
            .analysis
            .as_mut()
            .filter(|analysis| analysis.active())
        {
            analysis.fail(error);
        }
        self.finish_analysis();

        self.rpc.take()
    }
}

#[derive(Default)]
pub struct ProviderState {
    inner: Arc<Mutex<Inner>>,
    operation: Arc<Mutex<()>>,
    cancel_notify: Arc<tokio::sync::Notify>,
}

fn storage_context(app: &AppHandle) -> Result<(PathBuf, ProviderSettings), String> {
    let storage = app.state::<StorageState>();
    let store = storage.0.lock().map_err(|e| e.to_string())?;

    Ok((store.root_dir().to_path_buf(), store.provider_settings()?))
}

impl ProviderState {
    #[cfg(test)]
    pub(crate) async fn register_test_analysis(
        &self,
        request_id: &str,
        backend: ActiveProviderKind,
    ) -> u64 {
        let mut inner = self.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: request_id.into(),
            status: "starting".into(),
            backend,
            structured: true,
            ..Analysis::default()
        });

        inner.epoch
    }

    #[cfg(test)]
    pub(crate) async fn test_analysis_snapshot(&self) -> Option<Analysis> {
        self.inner.lock().await.status.analysis.clone()
    }

    #[cfg(test)]
    pub(crate) async fn request_test_cancel(&self) {
        {
            let mut inner = self.inner.lock().await;
            if let Some(analysis) = inner
                .status
                .analysis
                .as_mut()
                .filter(|analysis| analysis.active())
            {
                analysis.cancel_requested = true;
                analysis.status = "cancelling".into();
            }
        }
        self.cancel_notify.notify_waiters();
    }

    pub(crate) async fn refresh_opencode_models(&self, app: &AppHandle) -> Result<(), String> {
        let (data_dir, _) = storage_context(app)?;
        let Some((api_key, _)) = resolve_api_key(&data_dir) else {
            {
                let mut inner = self.inner.lock().await;
                inner.opencode_go = OpenCodeGoState::default();
            }
            runtime::emit_updated(app);
            return Err(crate::i18n::pick(
                "Configure an OpenCode Go key before refreshing models.",
                "Configure uma chave do OpenCode Go antes de atualizar os modelos.",
            )
            .into());
        };

        {
            let mut inner = self.inner.lock().await;
            inner.opencode_go.state = "loading".into();
            inner.opencode_go.message = crate::i18n::pick(
                "Loading OpenCode Go vision models…",
                "Consultando modelos com visão do OpenCode Go…",
            )
            .into();
        }
        runtime::emit_updated(app);

        match fetch_vision_models(&api_key).await {
            Ok(specs) => {
                let count = specs.len();
                let first_id = specs
                    .first()
                    .map(|spec| spec.id.clone())
                    .unwrap_or_default();
                let should_persist = {
                    let storage = app.state::<StorageState>();
                    let store = storage.0.lock().map_err(|e| e.to_string())?;
                    let current = store.provider_settings()?.opencode_go_model;
                    current.is_empty() || !specs.iter().any(|spec| spec.id == current)
                };

                if should_persist && !first_id.is_empty() {
                    let storage = app.state::<StorageState>();
                    let mut store = storage.0.lock().map_err(|e| e.to_string())?;
                    let _ = store.save_opencode_go_model(&first_id);
                }

                let mut inner = self.inner.lock().await;
                inner.opencode_go.state = "ready".into();
                inner.opencode_go.message = match crate::i18n::current() {
                    crate::i18n::Locale::En => {
                        format!("Connected to OpenCode Go ({count} vision model(s) available).")
                    }
                    crate::i18n::Locale::PtBr => format!(
                        "Conectado ao OpenCode Go ({count} modelo(s) com visão disponíveis)."
                    ),
                };
                inner.opencode_go.specs = specs;
                drop(inner);
                runtime::emit_updated(app);

                Ok(())
            }
            Err(error) => {
                let mut inner = self.inner.lock().await;
                inner.opencode_go.state = "failed".into();
                inner.opencode_go.message = error.clone();
                inner.opencode_go.specs.clear();
                drop(inner);
                runtime::emit_updated(app);

                Err(error)
            }
        }
    }

    pub(crate) async fn refresh_opencode_models_if_configured(&self, app: &AppHandle) {
        let Ok((data_dir, _)) = storage_context(app) else {
            return;
        };
        if resolve_api_key(&data_dir).is_none() {
            return;
        }

        let _ = self.refresh_opencode_models(app).await;
    }
}

fn identifier(prefix: &str) -> String {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{prefix}-{time}-{sequence}")
}

async fn session(state: &ProviderState) -> Result<(Arc<Rpc>, u64), String> {
    let inner = state.inner.lock().await;
    if inner.status.runtime != "ready" {
        return Err(
            crate::i18n::pick("Start the runtime first.", "Inicie o runtime primeiro.").into(),
        );
    }

    Ok((
        inner
            .rpc
            .clone()
            .ok_or_else(|| crate::i18n::pick("Runtime unavailable.", "Runtime indisponível."))?,
        inner.epoch,
    ))
}

#[tauri::command]
pub async fn provider_status(state: State<'_, ProviderState>) -> Result<ProviderStatus, String> {
    Ok(state.inner.lock().await.status_snapshot())
}

#[tauri::command]
pub async fn chat_provider_status(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    let (data_dir, settings) = storage_context(&app)?;

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[tauri::command]
pub async fn provider_set_active(
    provider: ActiveProviderKind,
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    {
        let inner = state.inner.lock().await;
        if inner.status.analysis.as_ref().is_some_and(Analysis::active) {
            return Err(crate::i18n::pick(
                "Wait for or cancel the current analysis before switching providers.",
                "Aguarde ou cancele a análise em andamento antes de trocar o provedor.",
            )
            .into());
        }
    }

    let (data_dir, settings) = {
        let storage = app.state::<StorageState>();
        let mut store = storage.0.lock().map_err(|e| e.to_string())?;
        store.save_active_provider(provider)?;
        (store.root_dir().to_path_buf(), store.provider_settings()?)
    };

    if provider == ActiveProviderKind::OpencodeGo {
        let needs_load = {
            let inner = state.inner.lock().await;
            inner.opencode_go.specs.is_empty() && inner.opencode_go.state != "loading"
        };
        if needs_load {
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                app_clone
                    .state::<ProviderState>()
                    .refresh_opencode_models_if_configured(&app_clone)
                    .await;
            });
        }
    }

    runtime::emit_updated(&app);

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[tauri::command]
pub async fn opencode_go_save_key(
    api_key: String,
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    let (data_dir, _) = storage_context(&app)?;
    save_api_key(&data_dir, &api_key)?;
    state.refresh_opencode_models(&app).await?;
    let (data_dir, settings) = storage_context(&app)?;

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[tauri::command]
pub async fn opencode_go_clear_key(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    let (data_dir, settings) = storage_context(&app)?;
    clear_api_key(&data_dir)?;

    {
        let mut inner = state.inner.lock().await;
        inner.opencode_go = OpenCodeGoState::default();
    }
    runtime::emit_updated(&app);

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[tauri::command]
pub async fn opencode_go_refresh_models(
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    state.refresh_opencode_models(&app).await?;
    let (data_dir, settings) = storage_context(&app)?;

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[tauri::command]
pub async fn opencode_go_set_model(
    model: String,
    app: AppHandle,
    state: State<'_, ProviderState>,
) -> Result<ChatProviderStatus, String> {
    let trimmed = model.trim();
    {
        let inner = state.inner.lock().await;
        if !inner
            .opencode_go
            .specs
            .iter()
            .any(|spec| spec.id == trimmed)
        {
            return Err("Selecione um modelo visual disponível no OpenCode Go.".into());
        }
    }

    let (data_dir, settings) = {
        let storage = app.state::<StorageState>();
        let mut store = storage.0.lock().map_err(|e| e.to_string())?;
        store.save_opencode_go_model(trimmed)?;
        (store.root_dir().to_path_buf(), store.provider_settings()?)
    };
    runtime::emit_updated(&app);

    Ok(state
        .inner
        .lock()
        .await
        .chat_status_snapshot(&data_dir, &settings))
}

#[cfg(test)]
mod lifecycle_tests;
