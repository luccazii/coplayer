pub(crate) mod analysis;
pub(crate) mod auth;
mod events;
pub(crate) mod images;
mod protocol;
mod rpc;
pub(crate) mod runtime;
pub(crate) mod structured;

pub(crate) use analysis::{AnalysisInput, AnalysisJob};
use protocol::Analysis;
use rpc::Rpc;
use serde::Serialize;
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) use structured::{StructuredParseOutcome, structured_analysis_schema};
use tauri::State;
use tokio::sync::Mutex;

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

type Completion = Box<dyn FnOnce(&Analysis) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
struct Inner {
    status: ProviderStatus,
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
                "Não foi possível salvar o resultado localmente. {error}"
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
        return Err("Inicie o runtime primeiro.".into());
    }

    Ok((
        inner.rpc.clone().ok_or("Runtime indisponível.")?,
        inner.epoch,
    ))
}

#[tauri::command]
pub async fn provider_status(state: State<'_, ProviderState>) -> Result<ProviderStatus, String> {
    Ok(state.inner.lock().await.status_snapshot())
}

#[cfg(test)]
mod lifecycle_tests;
