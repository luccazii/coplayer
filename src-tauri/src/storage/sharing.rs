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

        Ok(json!(campaigns))
    }

    fn capture_choices(&self, campaign: &str) -> Result<Vec<CaptureChoice>, String> {
        let mut query = self
            .connection
            .prepare(
                "SELECT a.id, a.name, a.created_at_ms FROM attachments a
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
                })
            })
            .map_err(failure)?
            .collect::<Result<_, _>>()
            .map_err(failure)
    }

    pub fn shared_capture(&self, campaign: &str, id: &str) -> Result<(Value, CaptureRead), String> {
        let (mime, hash, origin): (String, String, VerifiedEvidenceOrigin) = self.connection.query_row(
            "SELECT a.mime, a.sha256, a.created_at_ms, c.id, a.message_id,
                    coalesce(m.configuration_id,
                        (SELECT cfg.id FROM campaign_configurations cfg
                         WHERE cfg.campaign_id=c.campaign_id AND cfg.created_at_ms<=a.created_at_ms
                         ORDER BY cfg.created_at_ms DESC,cfg.rowid DESC LIMIT 1),
                        c.configuration_id)
             FROM attachments a JOIN chats c ON c.id=a.owner_chat_id
             LEFT JOIN messages m ON m.id=a.message_id AND m.chat_id=c.id WHERE c.campaign_id=?1 AND a.id=?2 AND a.deleted=0 AND a.source='capture'",
            [campaign,id], |row| Ok((row.get(0)?,row.get(1)?,VerifiedEvidenceOrigin {
                observed_at_ms:row.get(2)?, chat_id:row.get(3)?, message_id:row.get(4)?,
                configuration_id:row.get(5)?, player_text:None,
            }))
        ).map_err(|_| "Captura indisponível.")?;
        let bytes = read_image(&self.path(id, &mime)?)?;
        if digest(&bytes) != hash {
            return Err("O arquivo da captura foi alterado.".into());
        }

        let created = origin.observed_at_ms;
        let read = CaptureRead {
            campaign: campaign.into(),
            id: id.into(),
            revision: self.memory_revision(campaign)?,
            origin,
        };
        let content = json!([{"type":"text","text":format!("Saved capture {id}, recorded at Unix time {created} ms. Inspect the image for campaign memory. Submit grounded updates with propose_capture_memory using captureId and evidenceId {id} and evidenceSource historical_image. Use an empty proposals array if there is no evidence. Mark uncertain readings uncertain and distinguish inference from observation.")},
            {"type":"image","mimeType":mime,"data":STANDARD.encode(bytes)}]);

        Ok((content, read))
    }

    pub(crate) fn propose_capture_memory(
        &mut self,
        read: &CaptureRead,
        proposals: &[RawMemoryProposal],
    ) -> Result<MemoryCommitOutcome, String> {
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
        let changes =
            validate_and_classify_proposals(&game.preset.memory, proposals, &evidence, &existing)?;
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

    fn pending_confirmations_count(&self, campaign: &str) -> Result<usize, String> {
        let count: i64 = self
            .connection
            .query_row(
                "SELECT COUNT(*) FROM campaign_pending_confirmations
                 WHERE campaign_id=?1 AND status='pending'",
                [campaign],
                |row| row.get(0),
            )
            .map_err(failure)?;

        Ok(count.max(0) as usize)
    }

    pub fn shared_context(&self, campaign: &str) -> Result<Value, String> {
        self.shared_context_at(campaign, super::campaigns::now())
    }

    pub(crate) fn shared_context_at(&self, campaign: &str, now_ms: i64) -> Result<Value, String> {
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
        let pending_confirmations_count = self.pending_confirmations_count(campaign)?;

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
        let latest_capture_at_ms = captures.first().map(|capture| capture.created_at_ms);
        let latest_capture_age_ms = latest_capture_at_ms.map(|ts| (now_ms - ts).max(0));
        let has_captures = !captures.is_empty();
        let capture_is_stale =
            latest_capture_age_ms.is_some_and(|age| age >= CAPTURE_STALE_AFTER_MS);

        let mut suggested_actions = Vec::new();
        if !has_captures {
            suggested_actions.push(FreshnessAction {
                code: "missing_capture",
                guidance: "No captures have been saved for this campaign yet. If the player asks about the current game state, ask them to take a screenshot in Coplayer or describe their current situation.".into(),
            });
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
                guidance: format!("{pending_confirmations_count} memory proposal(s) are awaiting player confirmation in Coplayer. Do not treat unconfirmed changes as settled; remind the player if relevant."),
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
            json!({"name":name,"game":game,"configuration":config,"activeItems":memory.active_items,
            "currentObservations":memory.current_observations,"historicalObservations":memory.historical_observations,
            "captures":captures,"freshness":freshness}),
        )
    }

    pub fn shared_rules_plan(
        &self,
        campaign: &str,
        question: String,
    ) -> Result<RetrievalPlan, String> {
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
            game_id,
            game_version: config.game_version,
            active_dlcs: config.active_dlcs,
            no_dlcs_confirmed: config.no_dlcs_confirmed,
            player_text: question,
            settings: self.knowledge_settings()?,
        })
    }
}
