use super::memory::MemoryCommitOutcome;
use super::*;
use crate::knowledge::RetrievalPlan;
use crate::memory::{
    EvidenceSource, RawMemoryProposal, SubmittedEvidenceMap, VerifiedEvidenceOrigin,
    validate_and_classify_proposals,
};

pub(crate) struct CaptureRead {
    pub campaign: String,
    pub id: String,
    revision: i64,
    origin: VerifiedEvidenceOrigin,
}
use serde_json::{Value, json};

const CAPTURE_STALE_AFTER_MS: i64 = 30 * 60 * 1000;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptureChoice {
    pub id: String,
    pub name: String,
    pub created_at_ms: i64,
    pub source: Option<String>,
    pub original_at_ms: Option<i64>,
    pub chat_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FreshnessAction {
    code: &'static str,
    guidance: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContextFreshness {
    checked_at_ms: i64,
    latest_capture_at_ms: Option<i64>,
    latest_capture_age_ms: Option<i64>,
    stale_after_ms: i64,
    has_captures: bool,
    capture_is_stale: bool,
    pending_confirmations_count: usize,
    stale_memory_count: usize,
    needs_follow_up: bool,
    suggested_actions: Vec<FreshnessAction>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SharedConfirmation {
    id: String,
    concept: String,
    label: String,
    value: Value,
    operation: Option<String>,
    unit: Option<String>,
    reason: String,
    target_metric: Option<String>,
    target_deadline: Option<String>,
    manual_only: bool,
    requires_refresh: bool,
    can_resolve_by_voice: bool,
}

fn capture_guidance(game: &str, captures: &[CaptureChoice]) -> Value {
    if game == "poe2" {
        return json!({
            "latestCaptureId":captures.first().map(|c|&c.id),
            "manualOnly":true,
            "when":"Ask for a description or one manually triggered screenshot. Never offer or enable voice capture for Path of Exile 2.",
            "afterReady":"Refresh context and read only the newly saved capture.",
            "screen":"Ask for the relevant tooltip, passive tree, character sheet or quest panel as applicable."
        });
    }

    let mut guidance = json!({
        "latestCaptureId":captures.first().map(|c|&c.id),
        "when":"Only when current observable facts are missing, outdated or contradictory. Offer to capture one specific view yourself with capture_game_screen if canCapture. Otherwise explain how to enable it in MCP local, or offer manual capture or speech.",
        "afterReady":"After your capture offer and a readiness reply use capture_game_screen once with requested_view_ready. For a manual screenshot refresh context and read only the new ID. Never substitute an older image.",
        "screen":"Ask for the panel that displays the missing information."
    });
    if game == "victoria3" {
        guidance["screens"] = json!({
            "overview":"Tela principal com país e data",
            "finances":"Orçamento com receitas, despesas e saldo semanal",
            "production":"Construção com fila e custos dos insumos",
            "prices":"Mercado com oferta, demanda e preços",
            "military":"Militar com tropas e frentes",
            "politics":"Política com leis e grupos de interesse"
        });
    }

    guidance
}

impl Store {
    pub fn shared_campaigns(&self) -> Result<Value, String> {
        let mut query = self.connection.prepare("SELECT c.id,c.name,coalesce(c.game_id,c.custom_game_name),s.campaign_id IS c.id FROM campaigns c LEFT JOIN local_selection s ON s.singleton=1 ORDER BY c.created_at_ms,c.id").map_err(failure)?;
        let campaigns = query
            .query_map([], |row| {
                Ok(json!({
                    "id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?,
                    "game":row.get::<_,String>(2)?, "active":row.get::<_,bool>(3)?
                }))
            })
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)?;

        if self.mcp_policy()?.active_only {
            return Ok(json!(
                campaigns
                    .into_iter()
                    .filter(|c| c["active"] == true)
                    .collect::<Vec<_>>()
            ));
        }

        Ok(json!(campaigns))
    }

    fn capture_choices(&self, campaign: &str) -> Result<Vec<CaptureChoice>, String> {
        let mut query = self
            .connection
            .prepare(
                "SELECT a.id, a.name, a.created_at_ms,i.source,i.original_at_ms,a.owner_chat_id FROM attachments a LEFT JOIN imported_captures i ON i.capture_id=a.id
             JOIN chats c ON c.id=a.owner_chat_id WHERE c.campaign_id=?1
             AND a.source='capture' AND a.deleted=0 ORDER BY a.created_at_ms DESC, a.id",
            )
            .map_err(failure)?;

        query
            .query_map([campaign], |row| {
                Ok(CaptureChoice {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    source: row.get(3)?,
                    original_at_ms: row.get(4)?,
                    chat_id: row.get(5)?,
                })
            })
            .map_err(failure)?
            .collect::<Result<_, _>>()
            .map_err(failure)
    }

    pub fn shared_capture(&self, campaign: &str, id: &str) -> Result<(Value, CaptureRead), String> {
        let policy = self.check_scope(campaign)?;

        let (mime, hash, origin): (String, String, VerifiedEvidenceOrigin) = self.connection.query_row(
            "SELECT a.mime, a.sha256, coalesce(i.original_at_ms,a.created_at_ms), c.id, a.message_id,
                    coalesce(m.configuration_id,
                        (SELECT cfg.id FROM campaign_configurations cfg
                         WHERE cfg.campaign_id=c.campaign_id AND cfg.created_at_ms<=a.created_at_ms
                         ORDER BY cfg.created_at_ms DESC,cfg.rowid DESC LIMIT 1),
                        c.configuration_id)
             FROM attachments a JOIN chats c ON c.id=a.owner_chat_id
             LEFT JOIN imported_captures i ON i.capture_id=a.id LEFT JOIN messages m ON m.id=a.message_id AND m.chat_id=c.id WHERE c.campaign_id=?1 AND a.id=?2 AND a.deleted=0 AND a.source='capture'",
            [campaign,id], |row| Ok((row.get(0)?,row.get(1)?,VerifiedEvidenceOrigin {
                observed_at_ms:row.get(2)?, chat_id:row.get(3)?, message_id:row.get(4)?,
                configuration_id:row.get(5)?, player_text:None,
            }))
        ).map_err(|_| "Captura indisponível.")?;
        let bytes = read_image(&self.path(id, &mime)?)?;
        if digest(&bytes) != hash {
            return Err("O arquivo da captura foi alterado.".into());
        }

        let external=self.connection.query_row(
            "SELECT i.source,i.original_at_ms,a.created_at_ms FROM imported_captures i JOIN attachments a ON a.id=i.capture_id WHERE a.id=?1",
            [id],|r|Ok(json!({"source":r.get::<_,String>(0)?,"originalAtMs":r.get::<_,Option<i64>>(1)?,"importedAtMs":r.get::<_,i64>(2)?}))
        ).optional().map_err(failure)?;
        let created = origin.observed_at_ms;
        let description = match external {
            Some(meta) => format!(
                "External image {id} {meta}. Import time does not establish when the image was taken."
            ),
            None => format!("Saved capture {id}, recorded at Unix time {created} ms."),
        };
        let read = CaptureRead {
            campaign: campaign.into(),
            id: id.into(),
            revision: self.memory_revision(campaign)?,
            origin,
        };
        let instruction = if policy.automatic {
            format!(
                "Submit grounded updates with propose_capture_memory using captureId and evidenceId {id} and evidenceSource historical_image. Use an empty proposals array if there is no evidence. Mark uncertain readings uncertain and distinguish inference from observation."
            )
        } else {
            "Read only. Do not submit memory proposals for this image.".into()
        };
        let content = json!([{"type":"text","text":format!("{description} {instruction}")},
            {"type":"image","mimeType":mime,"data":STANDARD.encode(bytes)}]);

        Ok((content, read))
    }

    pub(crate) fn propose_capture_memory(
        &mut self,
        read: &CaptureRead,
        proposals: &[RawMemoryProposal],
    ) -> Result<MemoryCommitOutcome, String> {
        self.check_scope(&read.campaign)?.require_updates()?;

        let available = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM attachments a JOIN chats c ON c.id=a.owner_chat_id
             WHERE a.id=?1 AND c.campaign_id=?2 AND a.deleted=0 AND a.source='capture')",
                params![read.id, read.campaign],
                |row| row.get::<_, bool>(0),
            )
            .map_err(failure)?;
        if !available {
            return Err("Captura indisponível nesta campanha.".into());
        }

        let mut evidence = SubmittedEvidenceMap::default();
        evidence.insert(
            EvidenceSource::HistoricalImage,
            read.id.clone(),
            read.origin.clone(),
        );
        let game = self.campaign_game(&read.campaign)?.resolve()?;
        let existing = self.existing_campaign_facts(&read.campaign)?;
        let mut changes =
            validate_and_classify_proposals(&game.preset.memory, proposals, &evidence, &existing)?;
        let (identity, other) = changes.auto_apply.into_iter().partition::<Vec<_>, _>(|p| {
            matches!(
                p.concept,
                crate::memory::proposals::MemoryConcept::Country
                    | crate::memory::proposals::MemoryConcept::InGameDate
            )
        });
        changes.auto_apply = other;
        for mut proposal in identity {
            proposal.disposition = crate::memory::ProposalDisposition::PendingConfirmation {
                reason: "context_confirmation",
            };
            changes.pending.push(proposal);
        }

        let hash = digest(&serde_json::to_vec(proposals).map_err(failure)?);
        let tx = self.connection.transaction().map_err(failure)?;
        let previous = tx.query_row(
            "SELECT applied_count, pending_count, applied_revision FROM capture_memory_commits WHERE capture_id=?1 AND batch_hash=?2",
            params![read.id, hash],
            |row| Ok(MemoryCommitOutcome {
                already_committed: true,
                applied_count: row.get::<_, u32>(0)? as usize,
                pending_count: row.get::<_, u32>(1)? as usize,
                revision: row.get(2)?,
            }),
        ).optional().map_err(failure)?;
        if let Some(previous) = previous {
            return Ok(previous);
        }

        let outcome = Self::apply_memory_changes(
            &tx,
            &read.campaign,
            read.revision,
            &changes,
            super::campaigns::now(),
        )?;
        tx.execute("INSERT INTO capture_memory_commits (capture_id,batch_hash,applied_revision,applied_count,pending_count)
            VALUES (?1,?2,?3,?4,?5)",params![read.id,hash,outcome.revision,outcome.applied_count as i64,outcome.pending_count as i64]).map_err(failure)?;
        tx.commit().map_err(failure)?;

        Ok(outcome)
    }

    fn shared_pending(
        &self,
        campaign: &str,
        config: &str,
        automatic: bool,
    ) -> Result<Vec<SharedConfirmation>, String> {
        let active = automatic
            && self
                .selected_draft()
                .is_ok_and(|target| target.campaign_id == campaign);
        let mut query=self.connection.prepare(
            "SELECT id, concept, label, value_json, unit, reason, configuration_id, target_metric, target_deadline,
                    (SELECT h.operation FROM mcp_changes h WHERE h.campaign_id=p.campaign_id AND h.evidence_id=p.evidence_id)
             FROM campaign_pending_confirmations p WHERE campaign_id=?1 AND status='pending'
             ORDER BY created_at_ms DESC, rowid DESC"
        ).map_err(failure)?;

        query
            .query_map([campaign], |row| {
                let concept: String = row.get(1)?;
                let reason: String = row.get(5)?;
                let manual_only = !matches!(
                    concept.as_str(),
                    "country"
                        | "game_configuration"
                        | "objective"
                        | "decision"
                        | "priority_order"
                        | "goal_target"
                        | "indicator"
                        | "in_game_date"
                        | "open_question"
                );
                let requires_refresh = row.get::<_, String>(6)? != config;

                Ok(SharedConfirmation {
                    id: row.get(0)?,
                    concept,
                    label: row.get(2)?,
                    value: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or(Value::Null),
                    operation: row.get(9)?,
                    unit: row.get(4)?,
                    reason,
                    target_metric: row.get(7)?,
                    target_deadline: row.get(8)?,
                    manual_only,
                    requires_refresh,
                    can_resolve_by_voice: active && !manual_only,
                })
            })
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)
    }

    pub(crate) fn resolve_spoken_confirmation(
        &mut self,
        campaign: &str,
        id: &str,
        revision: i64,
        confirm: bool,
    ) -> Result<i64, String> {
        let policy = self.check_scope(campaign)?;
        policy.require_updates()?;

        if self.memory_revision(campaign)? != revision {
            return Err(
                "A memória mudou. Consulte campaign_context e peça nova confirmação.".into(),
            );
        }

        let config = self.current_campaign_configuration(campaign)?;
        let pending = self
            .shared_pending(campaign, &config.id, policy.automatic)?
            .into_iter()
            .find(|item| item.id == id)
            .ok_or("Pendência inexistente ou já resolvida.")?;
        if !pending.can_resolve_by_voice {
            return Err("Verifique a campanha ativa e resolva esta pendência no Coplayer.".into());
        }

        if confirm && pending.requires_refresh {
            return Err("A configuração mudou. Recuse a proposta antiga e peça uma nova.".into());
        }

        self.apply_confirmation(campaign, id, confirm)
    }

    pub fn shared_context(&self, campaign: &str) -> Result<Value, String> {
        self.shared_context_at(campaign, super::campaigns::now())
    }

    pub(crate) fn shared_context_at(&self, campaign: &str, now_ms: i64) -> Result<Value, String> {
        let policy = self.check_scope(campaign)?;
        let (name, game): (String, String) = self
            .connection
            .query_row(
                "SELECT name, coalesce(game_id,custom_game_name) FROM campaigns WHERE id=?1",
                [campaign],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(failure)?;
        let config = self.current_campaign_configuration(campaign)?;
        let memory = self.knowledge_snapshot_for_request(campaign, None)?;
        let captures = self.capture_choices(campaign)?;
        let pending = self.shared_pending(campaign, &config.id, policy.automatic)?;
        let pending_confirmations_count = pending.len();

        let stale_memory_count = memory
            .active_items
            .iter()
            .filter(|item| item.provenance.is_stale)
            .count()
            + memory
                .current_observations
                .iter()
                .filter(|item| item.provenance.is_stale)
                .count();
        let latest_capture_at_ms = captures.first().and_then(|capture| {
            if capture.source.is_some() {
                capture.original_at_ms
            } else {
                Some(capture.created_at_ms)
            }
        });
        let latest_capture_age_ms = latest_capture_at_ms.map(|ts| (now_ms - ts).max(0));
        let has_captures = !captures.is_empty();
        let capture_is_stale =
            has_captures && latest_capture_age_ms.is_none_or(|age| age >= CAPTURE_STALE_AFTER_MS);

        let mut suggested_actions = Vec::new();
        if !has_captures {
            suggested_actions.push(FreshnessAction {
                code: "missing_capture",
                guidance: "No captures have been saved for this campaign yet. If the player asks about the current game state, use captureGuidance to suggest a specific screen or accept a spoken description.".into(),
            });
        } else if latest_capture_age_ms.is_none() {
            suggested_actions.push(FreshnessAction{code:"unknown_capture_time",guidance:"External image with unknown original time. Confirm freshness before relying on it.".into()});
        } else if capture_is_stale {
            let age_minutes = latest_capture_age_ms.unwrap_or(0) / 60_000;
            suggested_actions.push(FreshnessAction {
                code: "stale_capture",
                guidance: format!("The latest capture is {age_minutes} minutes old. If the player's question depends on the current game state, ask for a fresh screenshot in Coplayer or confirm recent changes before relying on older observations."),
            });
        }

        if pending_confirmations_count > 0 {
            suggested_actions.push(FreshnessAction {
                code: "pending_confirmations",
                guidance: format!("{pending_confirmations_count} memory proposal(s) are awaiting review. Ask about one relevant canResolveByVoice item at a time. Keep manualOnly items in Coplayer."),
            });
        }

        if stale_memory_count > 0 {
            suggested_actions.push(FreshnessAction {
                code: "stale_memory",
                guidance: format!("{stale_memory_count} saved memory record(s) belong to a previous campaign configuration or need re-evaluation. Confirm whether they still hold before relying on them."),
            });
        }

        let freshness = ContextFreshness {
            checked_at_ms: now_ms,
            latest_capture_at_ms,
            latest_capture_age_ms,
            stale_after_ms: CAPTURE_STALE_AFTER_MS,
            has_captures,
            capture_is_stale,
            pending_confirmations_count,
            stale_memory_count,
            needs_follow_up: !suggested_actions.is_empty(),
            suggested_actions,
        };

        Ok(
            json!({"memoryPolicy":policy,"campaignId":campaign,"memoryRevision":self.memory_revision(campaign)?,
            "name":name,"game":game,"configuration":config,"activeItems":memory.active_items,
            "currentObservations":memory.current_observations,"historicalObservations":memory.historical_observations,
            "pendingConfirmations":pending,"captureGuidance":capture_guidance(&game,&captures),"captures":captures,"freshness":freshness}),
        )
    }

    pub fn shared_rules_plan(
        &self,
        campaign: &str,
        question: String,
    ) -> Result<RetrievalPlan, String> {
        self.check_scope(campaign)?;

        let config = self.current_campaign_configuration(campaign)?;
        let game_id = self
            .connection
            .query_row(
                "SELECT game_id FROM campaigns WHERE id=?1",
                [campaign],
                |row| row.get(0),
            )
            .map_err(failure)?;

        Ok(RetrievalPlan {
            campaign_id: campaign.to_owned(),
            expected_snapshot_id: None,
            planning_us: None,
            planned: None,
            poe2_mode: None,
            game_id,
            game_version: config.game_version,
            active_dlcs: config.active_dlcs,
            no_dlcs_confirmed: config.no_dlcs_confirmed,
            player_text: question,
            settings: self.knowledge_settings()?,
        })
    }
}
