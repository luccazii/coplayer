use super::campaigns::{entity_id, now};
use super::memory::refresh_summary_in_tx;
use super::*;
use crate::memory::proposals::{MemoryConcept, ProposalCertainty};
use crate::memory::{
    EvidenceSource, ProposalDisposition, ProposalKind, RawMemoryProposal, SubmittedEvidenceMap,
    ValidatedChangeSet, VerifiedEvidenceOrigin, validate_and_classify_proposals,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Objective,
    Constraint,
    Priority,
    Decision,
    Event,
    Indicator,
    GoalTarget,
    Country,
    InGameDate,
    Preference,
    Plan,
}

impl Category {
    fn concept(self) -> MemoryConcept {
        match self {
            Self::Objective | Self::Constraint | Self::Preference => MemoryConcept::Objective,
            Self::Priority => MemoryConcept::PriorityOrder,
            Self::Decision | Self::Event | Self::Plan => MemoryConcept::Decision,
            Self::Indicator => MemoryConcept::Indicator,
            Self::GoalTarget => MemoryConcept::GoalTarget,
            Self::Country => MemoryConcept::Country,
            Self::InGameDate => MemoryConcept::InGameDate,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub automatic: bool,
    pub active_only: bool,
}

// Old category grants cannot authorize both write paths.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredPolicy {
    Current(Policy),
    Legacy {
        #[serde(rename = "activeOnly")]
        active_only: bool,
        #[serde(rename = "mode")]
        _mode: String,
    },
}

fn require_review(changes: &mut ValidatedChangeSet, reason: &'static str) {
    for proposal in &mut changes.auto_apply {
        proposal.disposition = ProposalDisposition::PendingConfirmation { reason };
    }

    changes.pending.append(&mut changes.auto_apply);
}

impl Policy {
    pub fn require_updates(&self) -> Result<(), String> {
        if !self.automatic {
            return Err("Atualização automática da campanha desativada.".into());
        }

        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Add,
    Edit,
    Defer,
    Complete,
    Cancel,
    Supersede,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Origin {
    PlayerStatement,
    PlayerClarification,
    ExternalContext,
    Recommendation,
    Inference,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum InputValue {
    Text(String),
    Number(f64),
    List(Vec<String>),
    Boolean(bool),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    operation: Operation,
    category: Category,
    key: String,
    label: String,
    value: InputValue,
    source: Origin,
    statement: String,
    certainty: ProposalCertainty,
    game_date: Option<String>,
    unit: Option<String>,
    target_metric: Option<String>,
    target_deadline: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub campaign_id: String,
    configuration_id: String,
    memory_revision: i64,
    request_id: String,
    updates: Vec<Change>,
}

impl Change {
    fn proposal(&self, id: String) -> Result<RawMemoryProposal, String> {
        if matches!(self.category, Category::Country | Category::InGameDate)
            && !matches!(self.value, InputValue::Text(_))
        {
            return Err("Informe o país ou a data do jogo em texto.".into());
        }

        let concept = self.category.concept();
        if self.statement.trim().ends_with('?')
            && !crate::memory::proposals::is_hypothetical_utterance(&self.statement)
            && self.certainty != ProposalCertainty::Hypothetical
            && matches!(
                self.source,
                Origin::PlayerStatement | Origin::PlayerClarification
            )
        {
            return Err("Uma pergunta não comprova uma decisão.".into());
        }

        let mut raw = RawMemoryProposal {
            concept,
            key: self.key.clone(),
            label: self.label.clone(),
            kind: match self.source {
                Origin::Inference => ProposalKind::Inference,
                Origin::Recommendation => ProposalKind::Suggestion,
                _ => ProposalKind::Statement,
            },
            certainty: self.certainty,
            value_type: String::new(),
            text_value: None,
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: self.unit.clone(),
            target_metric: self.target_metric.clone(),
            target_deadline: self.target_deadline.clone(),
            related_objective_key: None,
            evidence_source: EvidenceSource::ExternalStatement,
            evidence_id: id,
            observed_in_game_date: self.game_date.clone(),
            rationale: self.statement.clone(),
        };

        raw.value_type = match &self.value {
            InputValue::Text(t) => {
                raw.text_value = Some(t.clone());
                "text"
            }
            InputValue::Number(n) => {
                raw.number_value = Some(*n);
                "number"
            }
            InputValue::List(l) => {
                raw.list_value = Some(l.clone());
                "list"
            }
            InputValue::Boolean(b) => {
                raw.boolean_value = Some(*b);
                "boolean"
            }
        }
        .into();

        if self.key.trim().is_empty()
            || (self.category == Category::Priority && raw.list_value.is_none())
        {
            return Err("Informe uma chave estável e uma lista para prioridades.".into());
        }

        if let Some(prefix) = match self.operation {
            Operation::Complete => Some("Concluído"),
            Operation::Cancel => Some("Cancelado"),
            Operation::Defer => Some("Adiado"),
            _ => None,
        } {
            if !matches!(
                self.category,
                Category::Objective | Category::Decision | Category::Plan | Category::Constraint
            ) {
                return Err("Operação indisponível para esta categoria.".into());
            }

            let value = raw
                .text_value
                .as_mut()
                .ok_or("Use texto para esta operação.")?;
            *value = format!("{prefix} — {value}");
        }

        Ok(raw)
    }
}

fn current_target(
    conn: &Connection,
    campaign: &str,
    concept: &str,
    key: &str,
) -> Result<Option<(String, Option<String>)>, String> {
    conn.query_row(
        "SELECT item.id,h.category FROM campaign_items item
         LEFT JOIN mcp_changes h ON h.evidence_id=item.evidence_id AND h.campaign_id=item.campaign_id
         WHERE item.campaign_id=?1 AND item.concept=?2 AND item.canonical_key=?3 AND item.status='active'
         UNION ALL SELECT id,NULL FROM campaign_observations
         WHERE campaign_id=?1 AND ?2='indicator' AND indicator_key=?3 AND status='current' LIMIT 1",
        params![campaign,concept,key],|r|Ok((r.get(0)?,r.get(1)?)),
    ).optional().map_err(failure)
}

impl Store {
    pub fn mcp_policy(&self) -> Result<Policy, String> {
        let raw: Option<String> = self
            .connection
            .query_row(
                "SELECT mcp_policy FROM app_settings WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(failure)?
            .flatten();

        match raw
            .map(|s| serde_json::from_str::<StoredPolicy>(&s))
            .transpose()
            .map_err(failure)?
        {
            Some(StoredPolicy::Current(policy)) => Ok(policy),
            Some(StoredPolicy::Legacy { active_only, .. }) => Ok(Policy {
                automatic: false,
                active_only,
            }),
            None => Ok(Policy::default()),
        }
    }

    pub fn save_mcp_policy(&self, policy: Policy) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO app_settings(singleton,mcp_policy) VALUES(1,?1)
            ON CONFLICT(singleton) DO UPDATE SET mcp_policy=excluded.mcp_policy",
                [serde_json::to_string(&policy).map_err(failure)?],
            )
            .map_err(failure)?;

        Ok(())
    }

    pub fn check_scope(&self, campaign: &str) -> Result<Policy, String> {
        let policy = self.mcp_policy()?;
        if policy.active_only && self.selected_draft()?.campaign_id != campaign {
            return Err("Compartilhamento limitado à campanha ativa.".into());
        }

        Ok(policy)
    }

    fn classify_update(
        &self,
        change: &Change,
        request: &Request,
        chat: &str,
        time: i64,
    ) -> Result<ValidatedChangeSet, String> {
        let raw = change.proposal(entity_id("mcp"))?;
        let mut evidence = SubmittedEvidenceMap::default();
        evidence.insert(
            raw.evidence_source,
            raw.evidence_id.clone(),
            VerifiedEvidenceOrigin {
                observed_at_ms: time,
                configuration_id: request.configuration_id.clone(),
                chat_id: chat.into(),
                message_id: None,
                player_text: Some(change.statement.clone()),
            },
        );
        let game = self.campaign_game(&request.campaign_id)?.resolve()?;
        let facts = self.existing_campaign_facts(&request.campaign_id)?;
        let mut changes =
            validate_and_classify_proposals(&game.preset.memory, &[raw], &evidence, &facts)?;

        if change.certainty == ProposalCertainty::Uncertain {
            for proposal in &mut changes.pending {
                if matches!(
                    proposal.disposition,
                    ProposalDisposition::PendingConfirmation {
                        reason: "uncertain_reading"
                    }
                ) {
                    proposal.disposition = ProposalDisposition::PendingConfirmation {
                        reason: "mcp_uncertain",
                    };
                }
            }
        }

        if matches!(change.category, Category::Country | Category::InGameDate)
            || change.source == Origin::ExternalContext
            || (matches!(change.operation, Operation::Supersede | Operation::Cancel)
                && change.source != Origin::PlayerClarification)
        {
            require_review(&mut changes, "mcp_sensitive");
        }

        Ok(changes)
    }

    fn replay_update(&self, request: &Request, hash: &str) -> Result<Option<Value>, String> {
        let campaign = &request.campaign_id;
        let previous:Option<(String,String)>=self.connection
            .query_row(
                "SELECT payload_hash,receipt FROM mcp_requests WHERE campaign_id=?1 AND request_id=?2",
                params![campaign,request.request_id],
                |r|Ok((r.get(0)?,r.get(1)?)),
            )
            .optional()
            .map_err(failure)?;

        if let Some((old, receipt)) = previous {
            if old != hash {
                return Err("Identificador já usado para outro lote.".into());
            }

            let mut result: Value = serde_json::from_str(&receipt).map_err(failure)?;
            result["alreadyCommitted"] = json!(true);

            return Ok(Some(result));
        }

        Ok(None)
    }

    fn persist_updates(
        tx: &rusqlite::Transaction<'_>,
        request: &Request,
        batches: Vec<ValidatedChangeSet>,
        time: i64,
    ) -> Result<Value, String> {
        let campaign = &request.campaign_id;
        let mut revision = request.memory_revision;
        let mut outcomes = Vec::new();
        let mut targets = HashSet::new();

        for (change, batch) in request.updates.iter().zip(batches) {
            let Some(p) = batch.auto_apply.first().or(batch.pending.first()) else {
                outcomes
                    .push(json!({"key":change.key,"status":"rejected","reason":"hypothetical"}));
                continue;
            };
            let concept = p.concept.as_str();
            let key = &p.canonical_key;
            if !targets.insert((concept, key.clone())) {
                return Err("Alvo repetido no lote.".into());
            }

            let previous = current_target(tx, campaign, concept, key)?;
            if (change.operation == Operation::Add) != previous.is_none() {
                outcomes.push(json!({"key":key,"status":"rejected","reason":"targetMismatch"}));
                continue;
            }

            let category = json!(change.category);
            if let Some((_, prior_category)) = &previous {
                let prior = prior_category.as_deref().unwrap_or(match concept {
                    "priority_order" => "priority",
                    other => other,
                });
                if category != prior {
                    return Err("A categoria difere do registro original.".into());
                }
            }

            let outcome = Self::apply_memory_changes(tx, campaign, revision, &batch, time)?;
            revision = outcome.revision;
            let status = if outcome.applied_count > 0 {
                "applied"
            } else if outcome.pending_count > 0 {
                "pending"
            } else {
                "unchanged"
            };
            if status != "unchanged" {
                tx.execute(
                    "INSERT INTO mcp_changes(evidence_id,campaign_id,request_id,operation,category,source,statement,previous_id,created_at_ms)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![p.evidence_id,campaign,request.request_id,json!(change.operation).as_str(),
                        category.as_str(),json!(change.source).as_str(),change.statement,previous.map(|pair|pair.0),time],
                ).map_err(failure)?;
            }

            outcomes.push(json!({"key":key,"status":status}));
        }

        if revision != request.memory_revision {
            refresh_summary_in_tx(tx, campaign, revision, time)?;
        }

        Ok(
            json!({"requestId":request.request_id,"revision":revision,"outcomes":outcomes,"alreadyCommitted":false}),
        )
    }

    pub fn update_campaign_memory(&mut self, request: &Request) -> Result<Value, String> {
        let campaign = &request.campaign_id;
        self.check_scope(campaign)?.require_updates()?;
        let target = self.selected_draft()?;
        if target.campaign_id != *campaign {
            return Err("Selecione a campanha correta.".into());
        }

        if request.updates.is_empty()
            || request.updates.len() > 32
            || request.request_id.trim().is_empty()
            || request.request_id.len() > 128
        {
            return Err("Lote ou identificador inválido.".into());
        }

        let hash = digest(&serde_json::to_vec(request).map_err(failure)?);
        if let Some(receipt) = self.replay_update(request, &hash)? {
            return Ok(receipt);
        }

        // The storage mutex and exclusive SQLite connection cover validation through commit.
        if self.memory_revision(campaign)? != request.memory_revision
            || self.current_campaign_configuration(campaign)?.id != request.configuration_id
        {
            return Err("Campanha desatualizada. Consulte campaign_context novamente.".into());
        }

        let time = now();
        let batches = request
            .updates
            .iter()
            .map(|change| self.classify_update(change, request, &target.chat_id, time))
            .collect::<Result<Vec<_>, _>>()?;
        let tx = self.connection.transaction().map_err(failure)?;
        let result = Self::persist_updates(&tx, request, batches, time)?;
        tx.execute(
            "INSERT INTO mcp_requests VALUES(?1,?2,?3,?4)",
            params![campaign, request.request_id, hash, result.to_string()],
        )
        .map_err(failure)?;
        tx.commit().map_err(failure)?;

        Ok(result)
    }
}

impl Store {
    pub fn mcp_history(&self) -> Result<Value, String> {
        let Ok(target) = self.selected_draft() else {
            return Ok(json!([]));
        };
        let mut stmt=self.connection.prepare(
            "SELECT h.evidence_id,h.operation,h.category,h.source,h.statement,h.created_at_ms,
                COALESCE(i.label,o.label,p.label), h.undone_at_ms IS NOT NULL,
                i.status IS 'active' OR o.status IS 'current',p.status,coalesce(i.value_json,o.value_json,p.value_json)
             FROM mcp_changes h
             LEFT JOIN campaign_items i ON i.evidence_id=h.evidence_id AND i.campaign_id=h.campaign_id
             LEFT JOIN campaign_observations o ON o.evidence_id=h.evidence_id AND o.campaign_id=h.campaign_id
             LEFT JOIN campaign_pending_confirmations p ON p.evidence_id=h.evidence_id AND p.campaign_id=h.campaign_id
             WHERE h.campaign_id=?1 ORDER BY h.created_at_ms DESC,h.rowid DESC LIMIT 50").map_err(failure)?;
        let rows=stmt.query_map([&target.campaign_id],|r| Ok(json!({
            "id":r.get::<_,String>(0)?,"campaignId":target.campaign_id,"operation":r.get::<_,String>(1)?,
            "category":r.get::<_,String>(2)?,"source":r.get::<_,String>(3)?,"statement":r.get::<_,String>(4)?,
            "at":r.get::<_,i64>(5)?,"label":r.get::<_,Option<String>>(6)?,"undone":r.get::<_,bool>(7)?,
            "current":r.get::<_,bool>(8)?,"review":r.get::<_,Option<String>>(9)?,"value":r.get::<_,Option<String>>(10)?
        }))).map_err(failure)?.collect::<Result<Vec<_>,_>>().map_err(failure)?;

        Ok(json!(rows))
    }

    pub fn undo_mcp_change(&mut self, campaign: &str, id: &str) -> Result<(), String> {
        if self.selected_draft()?.campaign_id != campaign {
            return Err("Campanha alterada. Atualize o histórico.".into());
        }

        let time = now();
        let revision = self.memory_revision(campaign)?;
        let tx = self.connection.transaction().map_err(failure)?;
        let changed=tx.execute("UPDATE mcp_changes SET undone_at_ms=?3 WHERE campaign_id=?1 AND evidence_id=?2 AND undone_at_ms IS NULL",params![campaign,id,time]).map_err(failure)?;
        if changed != 1 {
            return Err("Alteração indisponível.".into());
        }

        for (table, status) in [
            ("campaign_items", "active"),
            ("campaign_observations", "current"),
        ] {
            let row:Option<(String,Option<String>)>=tx.query_row(
                &format!("SELECT id,replaces_id FROM {table} WHERE campaign_id=?1 AND evidence_id=?2 AND status=?3"),
                params![campaign,id,status], |r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(failure)?;
            if let Some((current, previous)) = row {
                tx.execute(
                    &format!("UPDATE {table} SET status='corrected' WHERE id=?1"),
                    [&current],
                )
                .map_err(failure)?;
                if let Some(old) = previous {
                    tx.execute(&format!("UPDATE {table} SET status=?1,replaced_by_id=NULL WHERE id=?2 AND campaign_id=?3 AND replaced_by_id=?4"),
                        params![status,old,campaign,current]).map_err(failure)?;
                }

                refresh_summary_in_tx(&tx, campaign, revision + 1, time)?;
                tx.commit().map_err(failure)?;

                return Ok(());
            }
        }

        Err("Só é possível desfazer a versão atual.".into())
    }
}
