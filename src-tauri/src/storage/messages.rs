use super::campaigns::{entity_id, now};
use super::*;
use crate::campaign::{
    ChatAnalysis, ChatSubmission, Configuration, DraftTarget, LocalMessage, SubmitMessage,
    Workspace,
};
use crate::knowledge::{RetrievalPlan, RetrievalRecord, games::resolve_knowledge_game_id};
use crate::memory::{
    AnalysisRequest, ConfigurationSnapshot, CurrentTurnCandidate, EvidenceSource,
    HistoricalAttachmentCandidate, HistoricalExchangeCandidate, MAX_TEXT_SAFETY_BYTES,
    SubmittedEvidenceMap, TokenBudget, VerifiedEvidenceOrigin, VerifiedImageRef,
    assemble_history_window, select_campaign_context,
};

use crate::provider::ActiveProviderKind;

const MAX_HISTORY_SQL_ROWS: i64 = 64;

pub(crate) struct PreparedAnalysis {
    pub request: AnalysisRequest,
    pub evidence_map: SubmittedEvidenceMap,
    pub prepared_memory_revision: i64,
    pub retrieval: RetrievalPlan,
}

impl Store {
    pub fn selected_draft(&self) -> Result<DraftTarget, String> {
        self.connection.query_row(
            "SELECT s.campaign_id, s.chat_id, c.draft_generation FROM local_selection s JOIN chats c ON c.id=s.chat_id AND c.campaign_id=s.campaign_id WHERE singleton=1",
            [], |row| Ok(DraftTarget { campaign_id: row.get(0)?, chat_id: row.get(1)?, generation: row.get(2)? })
        ).optional().map_err(failure)?.ok_or("Selecione uma campanha e um chat antes de capturar.".into())
    }

    pub fn validate_draft(&self, target: &DraftTarget) -> Result<(), String> {
        self.analysis_context(&target.campaign_id, &target.chat_id)?;
        let generation: i64 = self
            .connection
            .query_row(
                "SELECT draft_generation FROM chats WHERE id=?1",
                [&target.chat_id],
                |r| r.get(0),
            )
            .map_err(failure)?;
        if generation != target.generation {
            return Err(
                "O rascunho já foi enviado. Capture novamente para a nova mensagem.".into(),
            );
        }

        Ok(())
    }

    pub fn capture_destination(&self, target: &DraftTarget) -> Result<(), String> {
        self.validate_draft(target)?;
        let rows = self.scoped_rows(None, Some(&target.chat_id), None)?;
        if rows.len() >= MAX_ATTACHMENTS
            || rows.iter().map(|(item, _)| item.bytes).sum::<u64>() >= MAX_TOTAL_BYTES
        {
            return Err(
                "O rascunho atingiu o limite de anexos. Remova um antes de capturar.".into(),
            );
        }

        Ok(())
    }

    pub fn add_chat_capture(
        &mut self,
        target: &DraftTarget,
        pending: PendingAttachment,
    ) -> Result<Attachment, String> {
        self.validate_draft(target)?;
        self.add_scoped(
            Source::Capture,
            Some(&target.chat_id),
            vec![pending],
            false,
            None,
        )?
        .pop()
        .ok_or("Nenhuma captura foi armazenada.".into())
    }

    pub fn remove_chat_attachment(
        &mut self,
        target: &DraftTarget,
        id: &str,
    ) -> Result<Workspace, String> {
        self.validate_draft(target)?;
        self.remove_scoped(None, Some(&target.chat_id), id)?;
        self.workspace()
    }

    pub(super) fn messages(&self, chat_id: &str) -> Result<Vec<LocalMessage>, String> {
        let mut statement = self.connection.prepare(
            "SELECT m.id, m.campaign_id, m.chat_id, m.configuration_id, m.text,
                    CASE WHEN a.message_id IS NULL THEN m.status ELSE 'analysis_requested' END, m.created_at_ms,
                    (SELECT count(*) FROM attachments WHERE message_id=m.id),
                    a.status, a.provider, a.model, a.response, a.detail,
                    a.retrieval_status, a.retrieval_detail, a.retrieval_snapshot_id, a.retrieval_evidence_count,
                    a.retrieval_outcome, a.citation_status, a.retrieval_sources_json, a.cited_sources_json,
                    e.author,e.kind
             FROM messages m LEFT JOIN chat_analyses a ON a.message_id=m.id
             LEFT JOIN external_messages e ON e.message_id=m.id
             WHERE m.chat_id=?1 ORDER BY m.created_at_ms, m.rowid",
        ).map_err(failure)?;
        let messages = statement
            .query_map([chat_id], |row| {
                let analysis = row
                    .get::<_, Option<String>>(8)?
                    .map(|status| {
                        let retrieval_sources_json: String = row.get(19)?;
                        let cited_sources_json: String = row.get(20)?;

                        Ok::<_, rusqlite::Error>(ChatAnalysis {
                            status,
                            provider: row.get(9)?,
                            model: row.get(10)?,
                            text: row.get(11)?,
                            reasoning: String::new(),
                            detail: row.get(12)?,
                            retrieval_status: row.get(13)?,
                            retrieval_detail: row.get(14)?,
                            retrieval_snapshot_id: row.get(15)?,
                            retrieval_evidence_count: row.get(16)?,
                            retrieval_outcome: row.get(17)?,
                            citation_status: row.get(18)?,
                            retrieval_sources: decode_sources_json(&retrieval_sources_json),
                            cited_sources: decode_sources_json(&cited_sources_json),
                        })
                    })
                    .transpose()?;
                Ok(LocalMessage {
                    external_author: row.get(21)?,
                    external_kind: row.get(22)?,
                    id: row.get(0)?,
                    campaign_id: row.get(1)?,
                    chat_id: row.get(2)?,
                    configuration_id: row.get(3)?,
                    text: row.get(4)?,
                    status: row.get(5)?,
                    created_at_ms: row.get(6)?,
                    attachment_count: row.get(7)?,
                    analysis,
                })
            })
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)?;

        Ok(messages)
    }

    pub fn message_attachments(
        &self,
        campaign_id: &str,
        chat_id: &str,
        message_id: &str,
    ) -> Result<Vec<Attachment>, String> {
        self.analysis_context(campaign_id, chat_id)?;
        let belongs: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE campaign_id=?1 AND chat_id=?2 AND id=?3)",
                params![campaign_id, chat_id, message_id],
                |r| r.get(0),
            )
            .map_err(failure)?;
        if !belongs {
            return Err("Mensagem indisponível neste chat.".into());
        }

        self.previews(self.scoped_rows(None, Some(chat_id), Some(message_id))?)
    }

    pub fn submit_message(&mut self, input: SubmitMessage) -> Result<Workspace, String> {
        self.record_message(input, None)?;
        self.workspace()
    }

    pub(crate) fn prepare_submission(
        &mut self,
        source: ChatSubmission,
        provider: ActiveProviderKind,
        model: &str,
        budget: TokenBudget,
    ) -> Result<Option<PreparedAnalysis>, String> {
        match source {
            ChatSubmission::Draft(input) => {
                self.prepare_chat_analysis_with_provider(input, provider, model, budget)
            }
            ChatSubmission::Saved {
                campaign_id,
                chat_id,
                message_id,
            } => self.prepare_saved_analysis_with_provider(
                &campaign_id,
                &chat_id,
                message_id,
                provider,
                model,
                budget,
            ),
        }
    }

    #[cfg(test)]
    pub(super) fn prepare_chat_analysis(
        &mut self,
        input: SubmitMessage,
        model: &str,
    ) -> Result<Option<PreparedAnalysis>, String> {
        self.prepare_chat_analysis_with_provider(
            input,
            ActiveProviderKind::Chatgpt,
            model,
            TokenBudget::for_model(model),
        )
    }

    #[cfg(test)]
    pub(super) fn prepare_saved_analysis(
        &self,
        campaign_id: &str,
        chat_id: &str,
        message_id: String,
        model: &str,
    ) -> Result<Option<PreparedAnalysis>, String> {
        self.prepare_saved_analysis_with_provider(
            campaign_id,
            chat_id,
            message_id,
            ActiveProviderKind::Chatgpt,
            model,
            TokenBudget::for_model(model),
        )
    }

    pub(super) fn prepare_chat_analysis_with_provider(
        &mut self,
        input: SubmitMessage,
        provider: ActiveProviderKind,
        model: &str,
        budget: TokenBudget,
    ) -> Result<Option<PreparedAnalysis>, String> {
        self.record_message(input, Some((provider, model, budget)))
    }

    pub(super) fn prepare_saved_analysis_with_provider(
        &self,
        campaign_id: &str,
        chat_id: &str,
        message_id: String,
        provider: ActiveProviderKind,
        model: &str,
        budget: TokenBudget,
    ) -> Result<Option<PreparedAnalysis>, String> {
        self.analysis_context(campaign_id, chat_id)?;
        let saved: Option<(i64, i64, String, String, bool)> = self
            .connection
            .query_row(
                "SELECT m.rowid, m.created_at_ms, m.configuration_id, m.text,
                        EXISTS(SELECT 1 FROM chat_analyses WHERE message_id=m.id)
                 FROM messages m
                 WHERE m.id=?1 AND m.campaign_id=?2 AND m.chat_id=?3",
                params![message_id, campaign_id, chat_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()
            .map_err(failure)?;
        let Some((target_rowid, created_at_ms, config_id, text, analyzed)) = saved else {
            return Err("Mensagem indisponível neste chat.".into());
        };
        if analyzed {
            return Ok(None);
        }

        let configuration = self.configuration_by_id(campaign_id, &config_id)?;
        let rows = self.scoped_rows(None, Some(chat_id), Some(&message_id))?;
        let verified_images = self.verified_image_refs(&rows)?;

        let job = self.prepare_request_with_budget(
            campaign_id,
            chat_id,
            message_id,
            created_at_ms,
            &configuration,
            &text,
            verified_images,
            Some((created_at_ms, target_rowid)),
            budget,
        )?;

        self.connection
            .execute(
                "INSERT INTO chat_analyses (message_id, provider, model, status) VALUES (?1,?2,?3,'pending')",
                params![job.request.message_id, provider.as_str(), model],
            )
            .map_err(failure)?;

        Ok(Some(job))
    }

    fn verified_image_refs(
        &self,
        rows: &[(Attachment, String)],
    ) -> Result<Vec<VerifiedImageRef>, String> {
        rows.iter()
            .map(|(attachment, hash)| {
                self.verified_bytes(attachment, hash)?;
                let path = self.path(&attachment.id, &attachment.mime)?;
                Ok(VerifiedImageRef {
                    id: attachment.id.clone(),
                    name: attachment.name.clone(),
                    mime: attachment.mime.clone(),
                    bytes: attachment.bytes,
                    width: attachment.width,
                    height: attachment.height,
                    created_at_ms: attachment.created_at_ms,
                    path,
                })
            })
            .collect()
    }

    fn historical_attachments_for_message(
        &self,
        chat_id: &str,
        message_id: &str,
    ) -> Result<Vec<HistoricalAttachmentCandidate>, String> {
        let mut stmt = self
            .connection
            .prepare(
                "SELECT id, name, mime, byte_count, width, height, created_at_ms, sha256, deleted
                 FROM attachments
                 WHERE owner_chat_id=?1 AND message_id=?2
                 ORDER BY created_at_ms ASC, rowid ASC",
            )
            .map_err(failure)?;

        let rows: Vec<(Attachment, String, bool)> = stmt
            .query_map(params![chat_id, message_id], |row| {
                Ok((
                    Attachment {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        mime: row.get(2)?,
                        bytes: row.get::<_, i64>(3)? as u64,
                        width: row.get(4)?,
                        height: row.get(5)?,
                        created_at_ms: row.get(6)?,
                        available: false,
                        preview_data_url: String::new(),
                    },
                    row.get::<_, String>(7)?,
                    row.get::<_, i64>(8)? != 0,
                ))
            })
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)?;

        let mut candidates = Vec::with_capacity(rows.len());
        for (attachment, hash, deleted) in rows {
            if deleted {
                candidates.push(HistoricalAttachmentCandidate::Unavailable);
                continue;
            }

            if self.verified_bytes(&attachment, &hash).is_ok()
                && let Ok(path) = self.path(&attachment.id, &attachment.mime)
            {
                candidates.push(HistoricalAttachmentCandidate::Available(VerifiedImageRef {
                    id: attachment.id,
                    name: attachment.name,
                    mime: attachment.mime,
                    bytes: attachment.bytes,
                    width: attachment.width,
                    height: attachment.height,
                    created_at_ms: attachment.created_at_ms,
                    path,
                }));
            } else {
                candidates.push(HistoricalAttachmentCandidate::Unavailable);
            }
        }

        Ok(candidates)
    }

    fn prior_completed_exchanges(
        &self,
        campaign_id: &str,
        chat_id: &str,
        before_position: Option<(i64, i64)>,
    ) -> Result<(Vec<HistoricalExchangeCandidate>, usize, usize), String> {
        let (total_count, total_attachment_count): (i64, i64) = match before_position {
            Some((ts, rowid)) => self
                .connection
                .query_row(
                    "SELECT count(*),
                            COALESCE(SUM((SELECT count(*) FROM attachments att WHERE att.owner_chat_id=m.chat_id AND att.message_id=m.id)), 0)
                     FROM messages m
                     JOIN chat_analyses a ON a.message_id=m.id
                     WHERE m.campaign_id=?1 AND m.chat_id=?2 AND a.status='completed'
                       AND (m.created_at_ms < ?3 OR (m.created_at_ms = ?3 AND m.rowid < ?4))",
                    params![campaign_id, chat_id, ts, rowid],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(failure)?,
            None => self
                .connection
                .query_row(
                    "SELECT count(*),
                            COALESCE(SUM((SELECT count(*) FROM attachments att WHERE att.owner_chat_id=m.chat_id AND att.message_id=m.id)), 0)
                     FROM messages m
                     JOIN chat_analyses a ON a.message_id=m.id
                     WHERE m.campaign_id=?1 AND m.chat_id=?2 AND a.status='completed'",
                    params![campaign_id, chat_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(failure)?,
        };

        let raw_rows: Vec<(String, i64, String, String, String)> = match before_position {
            Some((ts, rowid)) => {
                let mut stmt = self
                    .connection
                    .prepare(
                        "SELECT m.id, m.created_at_ms, m.configuration_id, m.text, a.response
                         FROM messages m
                         JOIN chat_analyses a ON a.message_id=m.id
                         WHERE m.campaign_id=?1 AND m.chat_id=?2 AND a.status='completed'
                           AND (m.created_at_ms < ?3 OR (m.created_at_ms = ?3 AND m.rowid < ?4))
                         ORDER BY m.created_at_ms DESC, m.rowid DESC
                         LIMIT ?5",
                    )
                    .map_err(failure)?;
                stmt.query_map(
                    params![campaign_id, chat_id, ts, rowid, MAX_HISTORY_SQL_ROWS],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .map_err(failure)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(failure)?
            }
            None => {
                let mut stmt = self
                    .connection
                    .prepare(
                        "SELECT m.id, m.created_at_ms, m.configuration_id, m.text, a.response
                         FROM messages m
                         JOIN chat_analyses a ON a.message_id=m.id
                         WHERE m.campaign_id=?1 AND m.chat_id=?2 AND a.status='completed'
                         ORDER BY m.created_at_ms DESC, m.rowid DESC
                         LIMIT ?3",
                    )
                    .map_err(failure)?;
                stmt.query_map(params![campaign_id, chat_id, MAX_HISTORY_SQL_ROWS], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })
                .map_err(failure)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(failure)?
            }
        };

        let mut loaded_attachments = 0usize;
        let mut candidates = Vec::with_capacity(raw_rows.len());
        for (msg_id, created_at_ms, config_id, player_text, assistant_reply) in raw_rows {
            let cfg = self.configuration_by_id(campaign_id, &config_id)?;
            let attachments = self.historical_attachments_for_message(chat_id, &msg_id)?;
            loaded_attachments += attachments.len();
            candidates.push(HistoricalExchangeCandidate {
                message_id: msg_id,
                created_at_ms,
                configuration: ConfigurationSnapshot::from(&cfg),
                player_text,
                assistant_reply,
                attachments,
            });
        }

        let extra_omitted_images =
            (total_attachment_count as usize).saturating_sub(loaded_attachments);
        Ok((candidates, total_count as usize, extra_omitted_images))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_request_with_budget(
        &self,
        campaign_id: &str,
        chat_id: &str,
        message_id: String,
        created_at_ms: i64,
        configuration: &Configuration,
        text: &str,
        images: Vec<VerifiedImageRef>,
        before_position: Option<(i64, i64)>,
        budget: TokenBudget,
    ) -> Result<PreparedAnalysis, String> {
        let current_cfg = ConfigurationSnapshot::from(configuration);
        let prepared_memory_revision = self.memory_revision(campaign_id)?;
        let cutoff_ms = before_position.map(|(ts, _)| ts);
        let knowledge = self.knowledge_snapshot_for_request(campaign_id, cutoff_ms)?;
        let game = self.campaign_game(campaign_id)?.resolve()?;
        let mut session_report: Option<serde_json::Value> = None;
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if cutoff_ms.is_none() {
            session_report = self.last_session_report(campaign_id)?;
        }

        let mut available = budget.reserved_campaign_context_tokens;
        if let Some(report) = &session_report {
            let cost = crate::memory::budget::estimate_text_tokens(&report.to_string());
            if cost <= available / 2 {
                available -= cost;
            } else {
                session_report = None;
            }
        }

        let mut campaign_context =
            select_campaign_context(text, &game.preset.memory, &knowledge, available);
        campaign_context.last_closed_session = session_report;

        let (candidates, total_prior, extra_omitted_images) =
            self.prior_completed_exchanges(campaign_id, chat_id, before_position)?;

        let assembled = assemble_history_window(
            budget,
            &current_cfg,
            CurrentTurnCandidate {
                message_id: message_id.clone(),
                created_at_ms,
                text: text.to_owned(),
                attachments: images,
            },
            candidates,
            total_prior,
            extra_omitted_images,
        )?;

        let mut evidence_map = SubmittedEvidenceMap::default();
        evidence_map.insert(
            EvidenceSource::CurrentMessage,
            message_id.clone(),
            VerifiedEvidenceOrigin {
                observed_at_ms: created_at_ms,
                configuration_id: configuration.id.clone(),
                chat_id: chat_id.to_owned(),
                message_id: Some(message_id.clone()),
                player_text: Some(text.to_owned()),
            },
        );
        for img in &assembled.current.attachments {
            evidence_map.insert(
                EvidenceSource::CurrentImage,
                img.id.clone(),
                VerifiedEvidenceOrigin {
                    observed_at_ms: img.created_at_ms,
                    configuration_id: configuration.id.clone(),
                    chat_id: chat_id.to_owned(),
                    message_id: Some(message_id.clone()),
                    player_text: None,
                },
            );
        }
        for ex in &assembled.history {
            evidence_map.insert(
                EvidenceSource::HistoricalMessage,
                ex.message_id.clone(),
                VerifiedEvidenceOrigin {
                    observed_at_ms: ex.created_at_ms,
                    configuration_id: ex.configuration.id.clone(),
                    chat_id: chat_id.to_owned(),
                    message_id: Some(ex.message_id.clone()),
                    player_text: Some(ex.player_text.clone()),
                },
            );
            for img in &ex.attachments {
                evidence_map.insert(
                    EvidenceSource::HistoricalImage,
                    img.id.clone(),
                    VerifiedEvidenceOrigin {
                        observed_at_ms: img.created_at_ms,
                        configuration_id: ex.configuration.id.clone(),
                        chat_id: chat_id.to_owned(),
                        message_id: Some(ex.message_id.clone()),
                        player_text: None,
                    },
                );
            }
        }

        let retrieval = RetrievalPlan {
            campaign_id: campaign_id.to_owned(),
            expected_snapshot_id: None,
            planning_us: None,
            planned: None,
            poe2_mode: None,
            game_id: resolve_knowledge_game_id(&game),
            game_version: configuration.game_version.clone(),
            active_dlcs: configuration.active_dlcs.clone(),
            no_dlcs_confirmed: configuration.no_dlcs_confirmed,
            player_text: text.to_owned(),
            settings: self.knowledge_settings()?,
        };

        Ok(PreparedAnalysis {
            request: AnalysisRequest {
                game,
                campaign_id: campaign_id.to_owned(),
                chat_id: chat_id.to_owned(),
                message_id,
                configuration: current_cfg,
                campaign_context,
                history: assembled.history,
                history_stats: assembled.stats,
                current: assembled.current,
                poe2_economy_evidence: None,
            },
            evidence_map,
            prepared_memory_revision,
            retrieval,
        })
    }

    fn record_message(
        &mut self,
        input: SubmitMessage,
        analysis: Option<(ActiveProviderKind, &str, TokenBudget)>,
    ) -> Result<Option<PreparedAnalysis>, String> {
        let text = validate_submission_input(&input)?;
        let target = &input.target;
        self.analysis_context(&target.campaign_id, &target.chat_id)?;
        let configuration = self.current_campaign_configuration(&target.campaign_id)?;

        // Recognize a retry before checking whether its draft generation was consumed.
        if self.is_submission_retry(&input, text, analysis.is_some())? {
            return Ok(None);
        }

        let images = self.validate_submission_draft(&input, text)?;
        let id = entity_id("message");
        let timestamp = now();
        let prepared = if let Some((_, _, budget)) = analysis {
            Some(self.prepare_request_with_budget(
                &target.campaign_id,
                &target.chat_id,
                id.clone(),
                timestamp,
                &configuration,
                text,
                images,
                None,
                budget,
            )?)
        } else {
            None
        };

        let analysis_row = analysis.map(|(provider, model, _)| (provider, model));
        self.write_message(
            &input,
            &id,
            &configuration.id,
            text,
            analysis_row,
            timestamp,
        )?;

        Ok(prepared)
    }

    fn is_submission_retry(
        &self,
        input: &SubmitMessage,
        text: &str,
        request_analysis: bool,
    ) -> Result<bool, String> {
        let target = &input.target;
        let existing: Option<(String, String, bool)> = self
            .connection
            .query_row(
                "SELECT id,text,EXISTS(SELECT 1 FROM chat_analyses WHERE message_id=m.id)
                 FROM messages m WHERE chat_id=?1 AND draft_generation=?2",
                params![target.chat_id, target.generation],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(failure)?;

        let Some((id, stored_text, analyzed)) = existing else {
            return Ok(false);
        };
        let rows = self.scoped_rows(None, Some(&target.chat_id), Some(&id))?;
        if analyzed != request_analysis
            || stored_text != text
            || !same_ids(&rows, &input.attachment_ids)
        {
            return Err("Esta versão do rascunho já foi registrada com outro conteúdo.".into());
        }

        Ok(true)
    }

    fn validate_submission_draft(
        &self,
        input: &SubmitMessage,
        text: &str,
    ) -> Result<Vec<VerifiedImageRef>, String> {
        let target = &input.target;
        self.validate_draft(target)?;
        let rows = self.scoped_rows(None, Some(&target.chat_id), None)?;
        if !same_ids(&rows, &input.attachment_ids) {
            return Err(
                "Os anexos mudaram. Revise as capturas antes de registrar a mensagem.".into(),
            );
        }

        if text.is_empty() && rows.is_empty() {
            return Err("Escreva uma mensagem ou adicione uma captura.".into());
        }

        self.verified_image_refs(&rows)
    }

    fn write_message(
        &mut self,
        input: &SubmitMessage,
        id: &str,
        configuration_id: &str,
        text: &str,
        analysis: Option<(ActiveProviderKind, &str)>,
        timestamp: i64,
    ) -> Result<(), String> {
        let target = &input.target;
        let tx = self.connection.transaction().map_err(failure)?;
        let changed = tx
            .execute(
                "UPDATE chats SET draft='', revision=revision+1, draft_generation=draft_generation+1 WHERE id=?1 AND campaign_id=?2 AND revision=?3 AND draft_generation=?4",
                params![
                    target.chat_id,
                    target.campaign_id,
                    input.revision,
                    target.generation
                ],
            )
            .map_err(failure)?;
        if changed != 1 {
            return Err("O rascunho foi alterado. Reabra o chat e revise a mensagem.".into());
        }

        if target.generation == 0 {
            let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let title = if title.is_empty() {
                "Análise de captura"
            } else {
                &title[..title.floor_char_boundary(120)]
            };

            tx.execute(
                "UPDATE chats SET title=?1 WHERE id=?2 AND title IN ('Nova conversa', 'Primeira conversa')",
                params![title.trim_end(), target.chat_id],
            )
            .map_err(failure)?;
        }

        tx.execute(
            "INSERT INTO messages VALUES (?1,?2,?3,?4,?5,?6,'local_only',?7)",
            params![
                id,
                target.campaign_id,
                target.chat_id,
                configuration_id,
                target.generation,
                text,
                timestamp
            ],
        )
        .map_err(failure)?;

        for attachment in &input.attachment_ids {
            tx.execute(
                "UPDATE attachments SET message_id=?1 WHERE id=?2 AND owner_chat_id=?3 AND message_id IS NULL AND mcp_capture=0 AND deleted=0",
                params![id, attachment, target.chat_id],
            )
            .map_err(failure)?;
        }

        if let Some((provider, model)) = analysis {
            tx.execute(
                "INSERT INTO chat_analyses (message_id, provider, model, status) VALUES (?1,?2,?3,'pending')",
                params![id, provider.as_str(), model],
            )
            .map_err(failure)?;
        }

        tx.commit().map_err(failure)
    }

    pub(crate) fn chat_analysis(
        &self,
        campaign_id: &str,
        chat_id: &str,
        message_id: &str,
    ) -> Result<ChatAnalysis, String> {
        self.connection
            .query_row(
                "SELECT a.status, a.provider, a.model, a.response, a.detail,
                        a.retrieval_status, a.retrieval_detail, a.retrieval_snapshot_id, a.retrieval_evidence_count,
                        a.retrieval_outcome, a.citation_status, a.retrieval_sources_json, a.cited_sources_json
                 FROM chat_analyses a JOIN messages m ON m.id=a.message_id
                 WHERE m.id=?1 AND m.campaign_id=?2 AND m.chat_id=?3",
                params![message_id, campaign_id, chat_id],
                |row| {
                    let retrieval_sources_json: String = row.get(11)?;
                    let cited_sources_json: String = row.get(12)?;

                    Ok(ChatAnalysis {
                        status: row.get(0)?,
                        provider: row.get(1)?,
                        model: row.get(2)?,
                        text: row.get(3)?,
                        reasoning: String::new(),
                        detail: row.get(4)?,
                        retrieval_status: row.get(5)?,
                        retrieval_detail: row.get(6)?,
                        retrieval_snapshot_id: row.get(7)?,
                        retrieval_evidence_count: row.get(8)?,
                        retrieval_outcome: row.get(9)?,
                        citation_status: row.get(10)?,
                        retrieval_sources: decode_sources_json(&retrieval_sources_json),
                        cited_sources: decode_sources_json(&cited_sources_json),
                    })
                },
            )
            .optional()
            .map_err(failure)?
            .ok_or("Análise indisponível neste chat.".into())
    }

    pub(crate) fn record_retrieval(
        &self,
        message_id: &str,
        record: &RetrievalRecord,
    ) -> Result<(), String> {
        let outcome = if record.outcome.is_empty() {
            match record.status.as_str() {
                "attached" => "attached",
                "disabled" => "disabled",
                "fallback" => "unavailable",
                _ => "not_used",
            }
        } else {
            record.outcome.as_str()
        };
        let citation_status = if outcome == "attached" {
            "pending"
        } else {
            "not_applicable"
        };
        let sources_json = serde_json::to_string(&record.sources).unwrap_or_else(|_| "[]".into());

        self.connection
            .execute(
                "UPDATE chat_analyses
                 SET retrieval_status=?2,
                     retrieval_outcome=?3,
                     retrieval_detail=?4,
                     retrieval_snapshot_id=?5,
                     retrieval_evidence_count=?6,
                     retrieval_sources_json=?7,
                     citation_status=?8
                 WHERE message_id=?1 AND status='pending'",
                params![
                    message_id,
                    record.status,
                    outcome,
                    record.detail,
                    record.snapshot_id,
                    record.evidence_count,
                    sources_json,
                    citation_status,
                ],
            )
            .map_err(failure)?;

        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn finish_chat_analysis(
        &self,
        message_id: &str,
        status: &str,
        response: &str,
        detail: &str,
    ) -> Result<(), String> {
        self.finish_chat_analysis_with_citations(
            message_id,
            status,
            response,
            detail,
            "not_applicable",
            &[],
        )
    }

    pub(crate) fn finish_chat_analysis_with_citations(
        &self,
        message_id: &str,
        status: &str,
        response: &str,
        detail: &str,
        citation_status: &str,
        cited_sources: &[crate::knowledge::citations::KnowledgeSourceView],
    ) -> Result<(), String> {
        let valid_status = match citation_status {
            "not_applicable" | "pending" | "verified" | "none_cited" | "unverified" => {
                citation_status
            }
            _ => "not_applicable",
        };
        let cited_json = serde_json::to_string(cited_sources).unwrap_or_else(|_| "[]".into());

        self.connection
            .execute(
                "UPDATE chat_analyses
                 SET status=?2, response=?3, detail=?4, citation_status=?5, cited_sources_json=?6
                 WHERE message_id=?1 AND status='pending'",
                params![
                    message_id,
                    status,
                    response,
                    detail,
                    valid_status,
                    cited_json
                ],
            )
            .map_err(failure)?;

        Ok(())
    }

    pub(crate) fn update_chat_analysis_detail(
        &self,
        message_id: &str,
        detail: &str,
    ) -> Result<(), String> {
        self.connection
            .execute(
                "UPDATE chat_analyses SET detail=?2 WHERE message_id=?1",
                params![message_id, detail],
            )
            .map_err(failure)?;
        Ok(())
    }
}

fn validate_submission_input(input: &SubmitMessage) -> Result<&str, String> {
    if input.text.len() > MAX_TEXT_SAFETY_BYTES || input.text.contains('\0') {
        return Err(
            "A mensagem excedeu o limite local de texto ou não pode conter caracteres nulos."
                .into(),
        );
    }

    if input.attachment_ids.len() > MAX_ATTACHMENTS
        || input.attachment_ids.iter().collect::<HashSet<_>>().len() != input.attachment_ids.len()
    {
        return Err("Lista de anexos inválida.".into());
    }

    Ok(input.text.trim())
}

fn same_ids(rows: &[(Attachment, String)], ids: &[String]) -> bool {
    rows.len() == ids.len() && rows.iter().all(|(item, _)| ids.contains(&item.id))
}

fn decode_sources_json(raw: &str) -> Vec<crate::knowledge::citations::KnowledgeSourceView> {
    serde_json::from_str(raw).unwrap_or_default()
}
