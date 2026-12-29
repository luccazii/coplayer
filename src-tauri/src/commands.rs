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
        overlay_transparent: cfg!(any(target_os = "macos", target_os = "windows")),
    }
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn app_get_locale(
    state: State<'_, StorageState>,
) -> Result<Option<crate::i18n::Locale>, String> {
    state.0.lock().map_err(|e| e.to_string())?.locale()
}

#[tauri::command]
pub fn app_set_locale(
    app: AppHandle,
    locale: crate::i18n::Locale,
    persist: bool,
    state: State<'_, StorageState>,
) -> Result<crate::i18n::Locale, String> {
    crate::i18n::set_current(locale);

    if persist {
        state
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .set_locale(locale)?;
    }

    if let Some(icon) = app.get_webview_window("coplayer-icon") {
        let _ = icon.set_title(locale.icon_window_title());
    }

    let _ = app.emit("locale-updated", locale);

    Ok(locale)
}

use crate::campaign::{ChatAnalysis, ChatSubmission, NewCampaign, SubmitMessage, Workspace};
use crate::knowledge::{self, ConnectionTestResult, KnowledgeStatus};
use crate::memory::{
    BranchCampaignInput, CorrectMemoryInput, UpdateCampaignConfiguration,
    validate_and_classify_proposals,
};
use crate::provider::{
    ActiveProviderKind, AnalysisInput, AnalysisJob, ProviderState, StructuredParseOutcome,
    structured_analysis_schema,
};
use serde_json::json;
use storage::StorageState;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub fn game_catalog() -> Vec<crate::game::GameCatalogEntry> {
    crate::game::catalog()
}

#[tauri::command]
pub fn campaign_workspace(state: State<'_, StorageState>) -> Result<Workspace, String> {
    state.0.lock().map_err(|e| e.to_string())?.workspace()
}

#[tauri::command]
pub fn campaign_create(
    app: AppHandle,
    input: NewCampaign,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    let workspace = state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .create_campaign(input)?;
    crate::platform::target::campaign_changed(&app);

    Ok(workspace)
}

#[tauri::command]
pub fn campaign_select(
    app: AppHandle,
    campaign_id: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    let workspace = state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .select_campaign(&campaign_id)?;
    crate::platform::target::campaign_changed(&app);

    Ok(workspace)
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
pub async fn chat_fork(
    campaign_id: String,
    chat_id: String,
    app: AppHandle,
) -> Result<Workspace, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<StorageState>()
            .0
            .lock()
            .map_err(|e| e.to_string())?
            .fork_chat(&campaign_id, &chat_id)
    })
    .await
    .map_err(|e| e.to_string())?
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
        .prepare_chat_job(&app, model, move |active_provider, budget| {
            let prepared = {
                let state = storage_app.state::<StorageState>();
                let mut store = state.0.lock().map_err(|e| e.to_string())?;
                store.prepare_submission(source, active_provider, &selected_model, budget)?
            };

            let Some(storage::PreparedAnalysis {
                request,
                evidence_map,
                prepared_memory_revision,
                retrieval,
            }) = prepared
            else {
                return Ok(None);
            };

            let campaign_id = request.campaign_id.clone();
            let chat_id = request.chat_id.clone();
            let message_id = request.message_id.clone();
            let image_count = request.current.attachments.len()
                + request.history_stats.included_historical_images;
            let instructions =
                crate::game::compose_instructions(&request.game, crate::i18n::current());
            let memory_profile = &request.game.preset.memory;
            let retrieval_app = storage_app.clone();
            let retrieval_message_id = message_id.clone();
            let completion_prefix = match active_provider {
                ActiveProviderKind::Chatgpt => crate::i18n::pick(
                    "Reply completed via subscription",
                    "Resposta concluída pela assinatura",
                ),
                ActiveProviderKind::OpencodeGo => crate::i18n::pick(
                    "Reply completed via OpenCode Go subscription",
                    "Resposta concluída pela assinatura OpenCode Go",
                ),
            };

            Ok(Some(AnalysisJob {
                request_id: message_id.clone(),
                input: AnalysisInput::Structured {
                    request: Box::new(request),
                    output_schema: structured_analysis_schema(),
                    image_count,
                },
                instructions,
                retrieval: Some(retrieval),
                on_retrieval: Some(Box::new(move |record| {
                    retrieval_app
                        .state::<StorageState>()
                        .0
                        .lock()
                        .map_err(|e| e.to_string())?
                        .record_retrieval(&retrieval_message_id, record)
                })),
                completion: Some(Box::new(move |result| {
                    let state = storage_app.state::<StorageState>();
                    let mut store = state.0.lock().map_err(|e| e.to_string())?;
                    store.finish_chat_analysis(
                        &result.request_id,
                        &result.status,
                        &result.text,
                        &result.message,
                    )?;

                    if result.status == "completed" {
                        match &result.structured_outcome {
                            Some(StructuredParseOutcome::Valid { proposals, .. }) => {
                                let existing = store.existing_campaign_facts(&campaign_id)?;
                                match validate_and_classify_proposals(
                                    memory_profile,
                                    proposals,
                                    &evidence_map,
                                    &existing,
                                ) {
                                    Ok(change_set) => {
                                        if let Err(err) = store.commit_analysis_memory(
                                            &campaign_id,
                                            &result.request_id,
                                            prepared_memory_revision,
                                            &change_set,
                                        ) {
                                            let detail = match crate::i18n::current() {
                                                crate::i18n::Locale::En => format!(
                                                    "{completion_prefix}, but campaign memory could not be updated ({err})."
                                                ),
                                                crate::i18n::Locale::PtBr => format!(
                                                    "{completion_prefix}, mas não foi possível atualizar a memória da campanha ({err})."
                                                ),
                                            };
                                            let _ = store.record_memory_commit_status(
                                                &result.request_id,
                                                &campaign_id,
                                                "failed",
                                                &detail,
                                            );
                                            let _ = store.update_chat_analysis_detail(
                                                &result.request_id,
                                                &detail,
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        let detail = match crate::i18n::current() {
                                            crate::i18n::Locale::En => format!(
                                                "{completion_prefix}. Campaign memory kept unchanged (invalid proposals discarded)."
                                            ),
                                            crate::i18n::Locale::PtBr => format!(
                                                "{completion_prefix}. Memória da campanha mantida sem alterações (propostas inválidas descartadas)."
                                            ),
                                        };
                                        let _ = store.record_memory_commit_status(
                                            &result.request_id,
                                            &campaign_id,
                                            "discarded",
                                            &err,
                                        );
                                        let _ = store.update_chat_analysis_detail(
                                            &result.request_id,
                                            &detail,
                                        );
                                    }
                                }
                            }
                            Some(StructuredParseOutcome::MalformedProposals { reason, .. }) => {
                                let _ = store.record_memory_commit_status(
                                    &result.request_id,
                                    &campaign_id,
                                    "discarded",
                                    reason,
                                );
                            }
                            _ => {}
                        }
                    }

                    let _ = storage_app.emit(
                        "campaign-memory-updated",
                        json!({
                            "campaignId": campaign_id,
                            "chatId": chat_id,
                            "messageId": message_id,
                        }),
                    );

                    Ok(())
                })),
            }))
        })
        .await?;

    if let Some(prepared) = prepared {
        tauri::async_runtime::spawn(async move {
            // Terminal results, including startup failures, are recorded by the completion callback.
            let _ = app
                .state::<ProviderState>()
                .run_chat_job(&app, prepared)
                .await;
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
        result.reasoning = progress.reasoning;
        result.retrieval_status = progress.retrieval_status;
        result.retrieval_detail = progress.retrieval_detail;
        result.retrieval_snapshot_id = progress.retrieval_snapshot_id;
        result.retrieval_evidence_count = progress.retrieval_evidence_count;
    }

    Ok(result)
}

#[tauri::command]
pub async fn knowledge_status(
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .knowledge_settings()?;
    let login = auth.snapshot().await;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_save_settings(
    enabled: bool,
    api_url: String,
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .save_knowledge_settings(enabled, &api_url)?;
    let login = auth.snapshot().await;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_save_token(
    token: String,
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    knowledge::save_search_token(&token)?;

    knowledge_status(storage, auth).await
}

#[tauri::command]
pub async fn knowledge_clear_token(
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    knowledge::clear_search_token()?;

    knowledge_status(storage, auth).await
}

#[tauri::command]
pub async fn knowledge_start_login(
    api_url: Option<String>,
    app: AppHandle,
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = {
        let mut store = storage.0.lock().map_err(|e| e.to_string())?;
        let current = store.knowledge_settings()?;
        match api_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            Some(raw) if raw != current.api_url => {
                store.save_knowledge_settings(current.enabled, raw)?
            }
            _ => current,
        }
    };

    let login = auth.start_login(&settings.api_url, Some(app), true).await?;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_cancel_login(
    app: AppHandle,
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .knowledge_settings()?;
    let login = auth.cancel_login(Some(&app)).await;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_disconnect(
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .knowledge_settings()?;

    knowledge::auth::disconnect(&settings.api_url, &auth).await?;
    let login = auth.snapshot().await;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_refresh_account(
    storage: State<'_, StorageState>,
    auth: State<'_, knowledge::auth::KnowledgeAuthState>,
) -> Result<KnowledgeStatus, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .knowledge_settings()?;

    let _ = knowledge::auth::fetch_me(&settings.api_url).await?;
    let login = auth.snapshot().await;

    Ok(knowledge::build_status(settings, login))
}

#[tauri::command]
pub async fn knowledge_test_connection(
    storage: State<'_, StorageState>,
) -> Result<ConnectionTestResult, String> {
    let settings = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .knowledge_settings()?;

    if settings.api_url.trim().is_empty() {
        return Ok(ConnectionTestResult {
            ok: false,
            message: crate::i18n::pick(
                "Enter and save the knowledge base URL before testing.",
                "Informe e salve o endereço da base de conhecimento antes de testar.",
            )
            .into(),
            games: Vec::new(),
        });
    }

    match knowledge::client::fetch_games_authenticated(&settings.api_url).await {
        Ok(games) => {
            let count = games.len();
            let message = if count == 0 {
                crate::i18n::pick(
                    "Connection verified, but no game with an active snapshot was found.",
                    "Conexão validada, mas nenhum jogo com snapshot ativo foi encontrado.",
                )
                .into()
            } else {
                match crate::i18n::current() {
                    crate::i18n::Locale::En => {
                        format!("Connection verified: {count} game(s) with an active snapshot.")
                    }
                    crate::i18n::Locale::PtBr => {
                        format!("Conexão validada: {count} jogo(s) com snapshot ativo.")
                    }
                }
            };

            Ok(ConnectionTestResult {
                ok: true,
                message,
                games,
            })
        }
        Err(message) => Ok(ConnectionTestResult {
            ok: false,
            message,
            games: Vec::new(),
        }),
    }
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

#[tauri::command]
pub fn campaign_resolve_confirmation(
    campaign_id: String,
    confirmation_id: String,
    confirm: bool,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .resolve_confirmation(&campaign_id, &confirmation_id, confirm)
}

#[tauri::command]
pub fn campaign_correct_memory(
    input: CorrectMemoryInput,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .correct_memory(input)
}

#[tauri::command]
pub fn campaign_update_configuration(
    input: UpdateCampaignConfiguration,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .update_campaign_configuration(input)
}

#[tauri::command]
pub fn campaign_branch_from_save(
    app: AppHandle,
    input: BranchCampaignInput,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    let workspace = state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .branch_campaign_from_save(input)?;
    crate::platform::target::campaign_changed(&app);

    Ok(workspace)
}
