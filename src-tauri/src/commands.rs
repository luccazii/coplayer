use crate::storage;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentPolicy {
    max_attachments: usize,
    max_image_bytes: u64,
    max_total_bytes: u64,
    max_dimension: u32,
}

#[tauri::command]
pub fn get_attachment_policy() -> AttachmentPolicy {
    AttachmentPolicy {
        max_attachments: storage::MAX_ATTACHMENTS,
        max_image_bytes: storage::MAX_IMAGE_BYTES,
        max_total_bytes: storage::MAX_TOTAL_BYTES,
        max_dimension: storage::MAX_DIMENSION,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    platform: &'static str,
    architecture: &'static str,
    overlay_transparent: bool,
}

#[tauri::command]
pub fn get_app_info() -> AppInfo {
    AppInfo {
        name: "Coplayer",
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        overlay_transparent: cfg!(target_os = "macos"),
    }
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

use crate::campaign::{
    ANALYSIS_INSTRUCTIONS, ChatAnalysis, ChatSubmission, NewCampaign, SubmitMessage, Workspace,
};
use crate::provider::{AnalysisJob, ProviderState};
use storage::StorageState;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn campaign_workspace(state: State<'_, StorageState>) -> Result<Workspace, String> {
    state.0.lock().map_err(|e| e.to_string())?.workspace()
}
#[tauri::command]
pub fn campaign_create(
    input: NewCampaign,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .create_campaign(input)
}
#[tauri::command]
pub fn campaign_select(
    campaign_id: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .select_campaign(&campaign_id)
}
#[tauri::command]
pub fn chat_create(
    campaign_id: String,
    title: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .create_chat(&campaign_id, &title)
}
#[tauri::command]
pub fn chat_select(
    campaign_id: String,
    chat_id: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .select_chat(&campaign_id, &chat_id)
}
#[tauri::command]
pub fn chat_save_draft(
    campaign_id: String,
    chat_id: String,
    revision: i64,
    draft: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .save_draft(&campaign_id, &chat_id, revision, &draft)
}

#[tauri::command]
pub fn chat_remove_attachment(
    target: crate::campaign::DraftTarget,
    id: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .remove_chat_attachment(&target, &id)
}
#[tauri::command]
pub fn chat_submit_message(
    input: SubmitMessage,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .submit_message(input)
}

#[tauri::command]
pub async fn chat_send(
    source: ChatSubmission,
    model: String,
    app: AppHandle,
    provider: State<'_, ProviderState>,
    storage: State<'_, StorageState>,
) -> Result<Workspace, String> {
    let storage_app = app.clone();
    let selected_model = model.clone();
    let prepared = provider
        .prepare_job(model, move || {
            let prepared = {
                let state = storage_app.state::<StorageState>();
                let mut store = state.0.lock().map_err(|e| e.to_string())?;
                match source {
                    ChatSubmission::Draft(input) => {
                        store.prepare_chat_analysis(input, &selected_model)
                    }
                    ChatSubmission::Saved {
                        campaign_id,
                        chat_id,
                        message_id,
                    } => store.prepare_saved_analysis(
                        &campaign_id,
                        &chat_id,
                        message_id,
                        &selected_model,
                    ),
                }?
            };
            let Some(storage::PreparedAnalysis {
                message_id,
                prompt,
                images,
            }) = prepared
            else {
                return Ok(None);
            };
            Ok(Some(AnalysisJob {
                request_id: message_id,
                prompt,
                images,
                instructions: ANALYSIS_INSTRUCTIONS,
                completion: Some(Box::new(move |result| {
                    storage_app
                        .state::<StorageState>()
                        .0
                        .lock()
                        .map_err(|e| e.to_string())?
                        .finish_chat_analysis(
                            &result.request_id,
                            &result.status,
                            &result.text,
                            &result.message,
                        )
                })),
            }))
        })
        .await?;
    if let Some(prepared) = prepared {
        tauri::async_runtime::spawn(async move {
            // Terminal results, including startup failures, are recorded by the completion callback.
            let _ = app.state::<ProviderState>().run_job(&app, prepared).await;
        });
    }
    storage.0.lock().map_err(|e| e.to_string())?.workspace()
}

#[tauri::command]
pub async fn chat_analysis_status(
    campaign_id: String,
    chat_id: String,
    message_id: String,
    provider: State<'_, ProviderState>,
    storage: State<'_, StorageState>,
) -> Result<ChatAnalysis, String> {
    let mut result = storage.0.lock().map_err(|e| e.to_string())?.chat_analysis(
        &campaign_id,
        &chat_id,
        &message_id,
    )?;
    if result.status == "pending"
        && let Some(progress) = provider.chat_progress(&message_id).await
    {
        result.status = progress.status;
        result.detail = progress.message;
        result.text = progress.text;
    }
    Ok(result)
}

#[tauri::command]
pub async fn chat_cancel_analysis(
    campaign_id: String,
    chat_id: String,
    message_id: String,
    provider: State<'_, ProviderState>,
    storage: State<'_, StorageState>,
) -> Result<(), String> {
    let analysis = storage.0.lock().map_err(|e| e.to_string())?.chat_analysis(
        &campaign_id,
        &chat_id,
        &message_id,
    )?;
    if analysis.status == "pending" {
        provider.cancel(Some(&message_id)).await?;
    }
    Ok(())
}

#[tauri::command]
pub fn chat_message_attachments(
    campaign_id: String,
    chat_id: String,
    message_id: String,
    state: State<'_, StorageState>,
) -> Result<Vec<storage::Attachment>, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .message_attachments(&campaign_id, &chat_id, &message_id)
}
