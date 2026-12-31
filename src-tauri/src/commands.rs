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
    version: String,
    platform: &'static str,
    architecture: &'static str,
    overlay_transparent: bool,
}

#[tauri::command]
pub fn get_app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        name: "Coplayer",
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        overlay_transparent: crate::platform::has_native_overlay(&app),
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
pub async fn game_available_versions(
    storage: State<'_, StorageState>,
    game_id: Option<String>,
    custom_name: Option<String>,
) -> Result<crate::game::versions::AvailableVersionsResponse, String> {
    let (settings, campaign_history) = {
        let store = storage.0.lock().map_err(|e| e.to_string())?;
        let settings = store.knowledge_settings()?;
        let history = store.distinct_game_versions(game_id.as_deref(), custom_name.as_deref())?;

        (settings, history)
    };

    let local_catalog = if game_id.as_deref().map(str::trim) == Some("poe2") {
        knowledge::games::poe2_list_local_versions()
    } else {
        Vec::new()
    };

    let kb_game_id = knowledge::games::resolve_knowledge_game_id_from_parts(
        game_id.as_deref(),
        custom_name.as_deref(),
    );

    let mut remote = Vec::new();
    let mut knowledge_base_checked = false;
    let mut knowledge_base_error = None;

    if settings.enabled
        && !settings.api_url.trim().is_empty()
        && let Some(target_game_id) = kb_game_id
    {
        knowledge_base_checked = true;

        match knowledge::client::fetch_games_authenticated(&settings.api_url).await {
            Ok(games) => {
                if let Some(entry) = games
                    .into_iter()
                    .find(|item| item.game_id == target_game_id)
                {
                    remote = entry
                        .releases
                        .into_iter()
                        .map(|release| crate::game::versions::RemoteVersionEntry {
                            version: release.version,
                            build: release.build,
                        })
                        .collect();
                }
            }
            Err(err) => {
                knowledge_base_error = Some(err);
            }
        }
    }

    let versions =
        crate::game::versions::merge_and_sort_versions(remote, local_catalog, campaign_history);

    Ok(crate::game::versions::AvailableVersionsResponse {
        versions,
        knowledge_base_checked,
        knowledge_base_error,
    })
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
                    store.finish_chat_analysis_with_citations(
                        &result.request_id,
                        &result.status,
                        &result.text,
                        &result.message,
                        &result.citation_status,
                        &result.cited_sources,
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
        result.retrieval_outcome = progress.retrieval_outcome;
        result.citation_status = progress.citation_status;
        result.retrieval_detail = progress.retrieval_detail;
        result.retrieval_snapshot_id = progress.retrieval_snapshot_id;
        result.retrieval_evidence_count = progress.retrieval_evidence_count;
        result.retrieval_sources = progress.retrieval_sources;
        result.cited_sources = progress.cited_sources;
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
    edited_value: Option<String>,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .resolve_confirmation_with_value(&campaign_id, &confirmation_id, confirm, edited_value)
}

#[tauri::command]
pub fn campaign_resolve_open_question(
    campaign_id: String,
    question_id: String,
    state: State<'_, StorageState>,
) -> Result<Workspace, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .resolve_open_question(&campaign_id, &question_id)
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

#[tauri::command]
pub fn poe2_campaign_checklist(
    campaign_id: String,
    current_act: Option<u8>,
    include_future_acts: Option<bool>,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_campaign::CampaignChecklistReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Campaign checklist is available only for Path of Exile 2 campaigns.",
            "O checklist de campanha está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&campaign_id)?;
    let snapshot = store.knowledge_snapshot_for_request(&campaign_id, None)?;
    let locale = crate::i18n::current();

    Ok(crate::game::poe2_campaign::build_checklist(
        &campaign_id,
        &config.game_version,
        &snapshot,
        current_act,
        include_future_acts.unwrap_or(false),
        locale,
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2CompareInput {
    pub campaign_id: String,
    #[serde(default)]
    pub equipped_text: Option<String>,
    #[serde(default)]
    pub candidate_text: Option<String>,
    #[serde(default)]
    pub character: crate::game::poe2_comparison::CharacterTotalsInput,
    #[serde(default)]
    pub threat: Option<crate::game::poe2_comparison::ThreatInput>,
    #[serde(default)]
    pub capture_stale: bool,
    #[serde(default)]
    pub unknown_buffs: bool,
}

#[tauri::command]
pub fn poe2_compare_equipment(
    input: Poe2CompareInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_comparison::EquipmentComparisonReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Equipment comparison is available only for Path of Exile 2 campaigns.",
            "A comparação de equipamentos está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;
    let crafting = crate::game::poe2_comparison::load_local_crafting(&config.game_version);
    let request = crate::game::poe2_comparison::ComparisonRequest {
        campaign_id: input.campaign_id,
        release_version: config.game_version,
        equipped_text: input.equipped_text,
        candidate_text: input.candidate_text,
        character: input.character,
        threat: input.threat,
        capture_stale: input.capture_stale,
        unknown_buffs: input.unknown_buffs,
    };

    Ok(crate::game::poe2_comparison::compare_equipment(
        &request,
        crafting.as_ref(),
        crate::i18n::current(),
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2MapHazardInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_endgame::MapHazardRequest,
}

#[tauri::command]
pub fn poe2_analyze_map_hazards(
    input: Poe2MapHazardInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_endgame::MapHazardReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Map hazard analysis is available only for Path of Exile 2 campaigns.",
            "A análise de riscos de mapa está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;

    Ok(crate::game::poe2_endgame::analyze_map_hazards(
        &input.campaign_id,
        &config.game_version,
        &input.request,
        crate::i18n::current(),
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2AtlasRouteInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_endgame::AtlasRouteRequest,
}

#[tauri::command]
pub fn poe2_atlas_reachable_nodes(
    input: Poe2AtlasRouteInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_endgame::AtlasRouteReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Atlas route planning is available only for Path of Exile 2 campaigns.",
            "O planejamento de rotas do Atlas está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;

    Ok(crate::game::poe2_endgame::plan_atlas_route(
        &input.campaign_id,
        &config.game_version,
        &input.request,
        crate::i18n::current(),
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2EncounterGuideInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_encounters::EncounterGuideRequest,
}

#[tauri::command]
pub fn poe2_encounter_guide(
    input: Poe2EncounterGuideInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_encounters::EncounterGuideReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Encounter guides are available only for Path of Exile 2 campaigns.",
            "Os guias de encontros estão disponíveis apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;
    let snapshot = store
        .knowledge_snapshot_for_request(&input.campaign_id, None)
        .ok();

    Ok(crate::game::poe2_encounters::query_encounter_guide(
        &input.campaign_id,
        &config.game_version,
        &input.request,
        snapshot.as_ref(),
        crate::i18n::current(),
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2BuildPreviewInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_builds::BuildImportRequest,
}

#[tauri::command]
pub fn poe2_preview_build_import(
    input: Poe2BuildPreviewInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_builds::BuildImportPreview, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Build import is available only for Path of Exile 2 campaigns.",
            "A importação de builds está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;

    crate::game::poe2_builds::preview_build_import(
        &input.campaign_id,
        &config.game_version,
        &input.request,
        crate::i18n::current(),
    )
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2SaveBuildInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_builds::SaveBuildRequest,
}

#[tauri::command]
pub fn poe2_save_build_import(
    input: Poe2SaveBuildInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_builds::BuildSnapshot, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Build import is available only for Path of Exile 2 campaigns.",
            "A importação de builds está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let config = store.current_campaign_configuration(&input.campaign_id)?;
    let dir = store.poe2_builds_dir(&input.campaign_id)?;

    crate::game::poe2_builds::confirm_and_save_build(
        &input.campaign_id,
        &config.game_version,
        &dir,
        &input.request,
        crate::i18n::current(),
    )
}

#[tauri::command]
pub fn poe2_get_campaign_builds(
    campaign_id: String,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_builds::CampaignBuildsView, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Campaign builds are available only for Path of Exile 2 campaigns.",
            "As builds de campanha estão disponíveis apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let dir = store.poe2_builds_dir(&campaign_id)?;

    Ok(crate::game::poe2_builds::load_campaign_builds(
        &campaign_id,
        &dir,
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2SimulateBuildInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_builds::SimulationRequest,
}

#[tauri::command]
pub fn poe2_simulate_build_change(
    input: Poe2SimulateBuildInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_builds::SimulationReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Build simulation is available only for Path of Exile 2 campaigns.",
            "A simulação de build está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let dir = store.poe2_builds_dir(&input.campaign_id)?;
    let builds = crate::game::poe2_builds::load_campaign_builds(&input.campaign_id, &dir);
    let baseline = match input.request.role {
        crate::game::poe2_builds::BuildRole::CurrentCharacter => builds.current_character,
        crate::game::poe2_builds::BuildRole::CommunityGuide => builds.community_guide,
    }
    .ok_or_else(|| {
        crate::i18n::pick(
            "No saved build found for this campaign; import and confirm a build first.",
            "Nenhuma build salva nesta campanha; importe e confirme uma build primeiro.",
        )
        .to_owned()
    })?;

    crate::game::poe2_builds::simulate_build_change(
        &input.campaign_id,
        &dir,
        &baseline,
        &input.request,
        None,
        crate::i18n::current(),
    )
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2GuideProgressInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_builds::GuideProgressRequest,
}

#[tauri::command]
pub fn poe2_compare_guide_progress(
    input: Poe2GuideProgressInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_builds::GuideProgressReport, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Guide comparison is available only for Path of Exile 2 campaigns.",
            "A comparação com guia está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let dir = store.poe2_builds_dir(&input.campaign_id)?;
    let builds = crate::game::poe2_builds::load_campaign_builds(&input.campaign_id, &dir);
    let current = builds.current_character.ok_or_else(|| {
        crate::i18n::pick(
            "No saved current character build found.",
            "Nenhuma build do personagem atual salva.",
        )
        .to_owned()
    })?;
    let guide = builds.community_guide.ok_or_else(|| {
        crate::i18n::pick(
            "No saved community guide build found.",
            "Nenhuma build de guia de comunidade salva.",
        )
        .to_owned()
    })?;

    Ok(crate::game::poe2_builds::compare_guide_progress(
        &input.campaign_id,
        &current,
        &guide,
        &input.request,
        None,
        crate::i18n::current(),
    ))
}

#[tauri::command]
pub fn poe2_get_economy_config(
    campaign_id: String,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_economy::CampaignEconomyConfig, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Economy configuration is available only for Path of Exile 2 campaigns.",
            "A configuração de economia está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let economy_dir = store.poe2_economy_dir(&campaign_id)?;
    let snapshot = store
        .knowledge_snapshot_for_request(&campaign_id, None)
        .ok();

    Ok(crate::game::poe2_economy::resolve_economy_config(
        &campaign_id,
        &economy_dir,
        snapshot.as_ref(),
        None,
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2SetEconomyConfigInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_economy::SetEconomyConfigRequest,
}

#[tauri::command]
pub fn poe2_set_economy_config(
    input: Poe2SetEconomyConfigInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_economy::CampaignEconomyConfig, String> {
    let mut store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Economy configuration is available only for Path of Exile 2 campaigns.",
            "A configuração de economia está disponível apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let economy_dir = store.poe2_economy_dir(&input.campaign_id)?;
    let saved = crate::game::poe2_economy::save_explicit_config(
        &economy_dir,
        &input.campaign_id,
        &input.request,
    )?;
    store.sync_poe2_economy_memory(
        &input.campaign_id,
        saved.league.as_deref(),
        saved
            .mode
            .unwrap_or(crate::game::poe2_economy::EconomyMode::Trade),
    )?;

    Ok(saved)
}

#[tauri::command]
pub fn poe2_check_chat_economy_prompt(
    campaign_id: String,
    text: String,
    state: State<'_, StorageState>,
) -> Result<Option<crate::game::poe2_economy::ChatEconomyPrompt>, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Ok(None);
    }

    let economy_dir = store.poe2_economy_dir(&campaign_id)?;
    let cache_dir = store.poe2_economy_cache_dir()?;
    let snapshot = store
        .knowledge_snapshot_for_request(&campaign_id, None)
        .ok();

    Ok(crate::game::poe2_economy::chat_economy_prompt_if_needed(
        &campaign_id,
        &economy_dir,
        &cache_dir,
        snapshot.as_ref(),
        &text,
        crate::i18n::current(),
    ))
}

#[tauri::command]
pub async fn poe2_list_economy_leagues(
    state: State<'_, StorageState>,
) -> Result<Vec<String>, String> {
    let cache_dir = {
        let store = state.0.lock().map_err(|e| e.to_string())?;
        store.poe2_economy_cache_dir()?
    };

    Ok(crate::game::poe2_economy::list_poe2_leagues(&cache_dir).await)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2QuoteEconomyInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_economy::EconomyQuoteRequest,
}

#[tauri::command]
pub async fn poe2_quote_economy(
    input: Poe2QuoteEconomyInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_economy::EconomyQuoteReport, String> {
    let (version, config, cache_dir) = {
        let store = state.0.lock().map_err(|e| e.to_string())?;
        let game = store.campaign_game(&input.campaign_id)?.resolve()?;
        if game.preset.id != "poe2" {
            return Err(crate::i18n::pick(
                "Market quotes are available only for Path of Exile 2 campaigns.",
                "Cotações de mercado estão disponíveis apenas para campanhas de Path of Exile 2.",
            )
            .into());
        }
        let cfg = store.current_campaign_configuration(&input.campaign_id)?;
        let economy_dir = store.poe2_economy_dir(&input.campaign_id)?;
        let cache_dir = store.poe2_economy_cache_dir()?;
        let snapshot = store
            .knowledge_snapshot_for_request(&input.campaign_id, None)
            .ok();
        let resolved = crate::game::poe2_economy::resolve_economy_config(
            &input.campaign_id,
            &economy_dir,
            snapshot.as_ref(),
            None,
        );
        (cfg.game_version, resolved, cache_dir)
    };

    let catalog = crate::game::poe2_economy::load_local_economy(&version);

    Ok(crate::game::poe2_economy::quote_market(
        &input.campaign_id,
        &version,
        &config,
        catalog.as_ref(),
        &cache_dir,
        &input.request,
        crate::i18n::current(),
    )
    .await)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poe2TradeFilterInput {
    pub campaign_id: String,
    #[serde(flatten)]
    pub request: crate::game::poe2_economy::TradeFilterBuildRequest,
}

#[tauri::command]
pub fn poe2_build_trade_filter(
    input: Poe2TradeFilterInput,
    state: State<'_, StorageState>,
) -> Result<crate::game::poe2_economy::RareTradeEvaluation, String> {
    let store = state.0.lock().map_err(|e| e.to_string())?;
    let game = store.campaign_game(&input.campaign_id)?.resolve()?;
    if game.preset.id != "poe2" {
        return Err(crate::i18n::pick(
            "Trade filters are available only for Path of Exile 2 campaigns.",
            "Filtros de Trade estão disponíveis apenas para campanhas de Path of Exile 2.",
        )
        .into());
    }

    let cfg = store.current_campaign_configuration(&input.campaign_id)?;
    let economy_dir = store.poe2_economy_dir(&input.campaign_id)?;
    let snapshot = store
        .knowledge_snapshot_for_request(&input.campaign_id, None)
        .ok();
    let resolved = crate::game::poe2_economy::resolve_economy_config(
        &input.campaign_id,
        &economy_dir,
        snapshot.as_ref(),
        None,
    );
    let catalog = crate::game::poe2_economy::load_local_economy(&cfg.game_version);

    Ok(
        crate::game::poe2_economy::evaluate_rare_and_build_trade_filter(
            &input.campaign_id,
            &cfg.game_version,
            catalog.as_ref(),
            resolved.league.as_deref(),
            &input.request,
            crate::i18n::current(),
        ),
    )
}
