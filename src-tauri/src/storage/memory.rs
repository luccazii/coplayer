use super::campaigns::{entity_id, now};
use super::*;
use crate::campaign::{Configuration, NewCampaign, Workspace, bounded_text};
use crate::memory::{
    BranchCampaignInput, CampaignKnowledgeSnapshot, CampaignMemoryView, CampaignSummaryView,
    CorrectMemoryInput, ExistingCampaignFacts, MemoryProvenance, MemoryRecordView,
    PendingConfirmationView, ProposalDisposition, ProposalValue, UpdateCampaignConfiguration,
    ValidatedChangeSet, ValidatedProposal, build_summary,
};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryCommitOutcome {
    pub already_committed: bool,
    pub applied_count: usize,
    pub pending_count: usize,
    pub revision: i64,
}

fn format_stored_value(value_type: &str, value_json: &str, unit: Option<&str>) -> (Value, String) {
    let parsed: Value = serde_json::from_str(value_json).unwrap_or_else(|_| json!(value_json));
    let base = match value_type {
        "configuration" => {
            let dlcs = parsed["activeDlcs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let list = if dlcs.is_empty() {
                "nenhuma DLC ativa"
            } else {
                &dlcs
            };

            format!(
                "Versão {} · {}",
                parsed["gameVersion"].as_str().unwrap_or_default(),
                list
            )
        }
        "text" => parsed
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| parsed.to_string()),
        "number" => parsed
            .as_f64()
            .map(|v| {
                if v.fract().abs() < 1e-9 {
                    format!("{}", v as i64)
                } else {
                    format!("{v:.2}")
                }
            })
            .unwrap_or_else(|| parsed.to_string()),
        "boolean" => {
            if parsed.as_bool() == Some(true) {
                "Sim".into()
            } else {
                "Não".into()
            }
        }
        "list" => parsed
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" → ")
            })
            .unwrap_or_else(|| parsed.to_string()),
        _ => parsed.to_string(),
    };

    let display = match unit.map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) if !base.contains(u) => format!("{base} {u}"),
        _ => base,
    };

    (parsed, display)
}

fn load_config_map(
    conn: &Connection,
    campaign_id: &str,
) -> Result<HashMap<String, Configuration>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, campaign_id, game_version, active_dlcs, dlcs_confirmed,
                    no_dlcs_confirmed, source, created_at_ms
             FROM campaign_configurations WHERE campaign_id=?1",
        )
        .map_err(failure)?;
    let rows = stmt
        .query_map([campaign_id], |row| {
            Ok((
                Configuration {
                    id: row.get(0)?,
                    campaign_id: row.get(1)?,
                    game_version: row.get(2)?,
                    active_dlcs: Vec::new(),
                    dlcs_confirmed: row.get(4)?,
                    no_dlcs_confirmed: row.get(5)?,
                    source: row.get(6)?,
                    created_at_ms: row.get(7)?,
                },
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(failure)?;

    let mut map = HashMap::new();
    for entry in rows {
        let (mut config, dlcs_json) = entry.map_err(failure)?;
        config.active_dlcs = serde_json::from_str(&dlcs_json).map_err(failure)?;
        map.insert(config.id.clone(), config);
    }

    Ok(map)
}

fn current_revision_in_conn(conn: &Connection, campaign_id: &str) -> Result<(i64, i64), String> {
    conn.query_row(
        "SELECT memory_revision, updated_at_ms FROM campaign_memory_state WHERE campaign_id=?1",
        [campaign_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(failure)
    .map(|opt| opt.unwrap_or((0, 0)))
}

fn fetch_records_in_conn(
    conn: &Connection,
    campaign_id: &str,
    current_config_id: &str,
    cutoff_ms: Option<i64>,
) -> Result<(CampaignKnowledgeSnapshot, Vec<MemoryRecordView>), String> {
    let configs = load_config_map(conn, campaign_id)?;

    let mut item_values: HashMap<String, String> = HashMap::new();
    let mut item_stmt = conn
        .prepare(
            "SELECT id, concept, canonical_key, label, value_type, value_json, unit,
                    target_metric, target_deadline, related_objective_key, source_kind,
                    coalesce((SELECT 'mcp_' || h.source FROM mcp_changes h
                              WHERE h.evidence_id=campaign_items.evidence_id AND h.campaign_id=campaign_items.campaign_id),evidence_source),
                    evidence_id, configuration_id, observed_at_ms,
                    observed_in_game_date,
                    CASE WHEN status='active' THEN coalesce((SELECT h.operation FROM mcp_changes h
                         WHERE h.evidence_id=campaign_items.evidence_id AND h.campaign_id=campaign_items.campaign_id
                         AND h.operation IN ('cancel','complete','defer')),status) ELSE status END, replaced_by_id, replaces_id,
                    needs_reevaluation, created_at_ms
             FROM campaign_items WHERE campaign_id=?1 ORDER BY created_at_ms ASC, rowid ASC",
        )
        .map_err(failure)?;

    struct RawItemRow {
        id: String,
        concept: String,
        canonical_key: String,
        label: String,
        value_type: String,
        value_json: String,
        unit: Option<String>,
        target_metric: Option<String>,
        target_deadline: Option<String>,
        related_objective_key: Option<String>,
        source_kind: String,
        evidence_source: String,
        evidence_id: Option<String>,
        configuration_id: String,
        observed_at_ms: i64,
        observed_in_game_date: Option<String>,
        status: String,
        replaced_by_id: Option<String>,
        replaces_id: Option<String>,
        needs_reevaluation: bool,
        created_at_ms: i64,
    }

    let raw_items: Vec<RawItemRow> = item_stmt
        .query_map([campaign_id], |row| {
            Ok(RawItemRow {
                id: row.get(0)?,
                concept: row.get(1)?,
                canonical_key: row.get(2)?,
                label: row.get(3)?,
                value_type: row.get(4)?,
                value_json: row.get(5)?,
                unit: row.get(6)?,
                target_metric: row.get(7)?,
                target_deadline: row.get(8)?,
                related_objective_key: row.get(9)?,
                source_kind: row.get(10)?,
                evidence_source: row.get(11)?,
                evidence_id: row.get(12)?,
                configuration_id: row.get(13)?,
                observed_at_ms: row.get(14)?,
                observed_in_game_date: row.get(15)?,
                status: row.get(16)?,
                replaced_by_id: row.get(17)?,
                replaces_id: row.get(18)?,
                needs_reevaluation: row.get::<_, i64>(19)? != 0,
                created_at_ms: row.get(20)?,
            })
        })
        .map_err(failure)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failure)?;

    let item_created: HashMap<&str, i64> = raw_items
        .iter()
        .map(|row| (row.id.as_str(), row.created_at_ms))
        .collect();
    for row in &raw_items {
        let (_, display) =
            format_stored_value(&row.value_type, &row.value_json, row.unit.as_deref());
        item_values.insert(row.id.clone(), display);
    }

    let mut active_items = Vec::new();
    let mut historical_records = Vec::new();

    for row in &raw_items {
        if let Some(cutoff) = cutoff_ms
            && row.created_at_ms > cutoff
        {
            continue;
        }

        let is_active_at_point = match cutoff_ms {
            None => row.status == "active",
            Some(cutoff) => {
                row.status == "active"
                    || row
                        .replaced_by_id
                        .as_deref()
                        .and_then(|rid| item_created.get(rid))
                        .is_some_and(|rep_ms| *rep_ms > cutoff)
            }
        };

        let (raw_value, display_value) =
            format_stored_value(&row.value_type, &row.value_json, row.unit.as_deref());
        let cfg = configs.get(&row.configuration_id);
        let config_matches = row.configuration_id == current_config_id;
        let corrected_from = row
            .replaces_id
            .as_deref()
            .and_then(|rid| item_values.get(rid))
            .cloned();

        let record = MemoryRecordView {
            id: row.id.clone(),
            target_kind: "item".into(),
            concept: row.concept.clone(),
            key: row.canonical_key.clone(),
            label: row.label.clone(),
            display_value,
            raw_value,
            value_type: row.value_type.clone(),
            unit: row.unit.clone(),
            target_metric: row.target_metric.clone(),
            target_deadline: row.target_deadline.clone(),
            related_objective_key: row.related_objective_key.clone(),
            status: row.status.clone(),
            provenance: MemoryProvenance {
                source_kind: row.source_kind.clone(),
                evidence_source: row.evidence_source.clone(),
                evidence_id: row.evidence_id.clone(),
                observed_at_ms: row.observed_at_ms,
                observed_in_game_date: row.observed_in_game_date.clone(),
                configuration_id: row.configuration_id.clone(),
                game_version: cfg.map(|c| c.game_version.clone()).unwrap_or_default(),
                active_dlcs: cfg.map(|c| c.active_dlcs.clone()).unwrap_or_default(),
                configuration_matches_current: config_matches,
                is_stale: !config_matches || row.needs_reevaluation,
                needs_reevaluation: row.needs_reevaluation,
                corrected_from_value: corrected_from,
                replaces_id: row.replaces_id.clone(),
            },
        };

        if is_active_at_point {
            active_items.push(record);
        } else {
            historical_records.push(record);
        }
    }

    struct RawObsRow {
        id: String,
        indicator_key: String,
        label: String,
        value_type: String,
        value_json: String,
        unit: Option<String>,
        source_kind: String,
        evidence_source: String,
        evidence_id: Option<String>,
        configuration_id: String,
        observed_at_ms: i64,
        observed_in_game_date: Option<String>,
        status: String,
        replaced_by_id: Option<String>,
        replaces_id: Option<String>,
        needs_reevaluation: bool,
        created_at_ms: i64,
    }

    let mut obs_stmt = conn
        .prepare(
            "SELECT id, indicator_key, label, value_type, value_json, unit, source_kind,
                    coalesce((SELECT 'mcp_' || h.source FROM mcp_changes h
                              WHERE h.evidence_id=campaign_observations.evidence_id AND h.campaign_id=campaign_observations.campaign_id),evidence_source),
                    evidence_id, configuration_id, observed_at_ms,
                    observed_in_game_date, status, replaced_by_id, replaces_id,
                    needs_reevaluation, created_at_ms
             FROM campaign_observations WHERE campaign_id=?1 ORDER BY observed_at_ms ASC, rowid ASC",
        )
        .map_err(failure)?;

    let raw_obs: Vec<RawObsRow> = obs_stmt
        .query_map([campaign_id], |row| {
            Ok(RawObsRow {
                id: row.get(0)?,
                indicator_key: row.get(1)?,
                label: row.get(2)?,
                value_type: row.get(3)?,
                value_json: row.get(4)?,
                unit: row.get(5)?,
                source_kind: row.get(6)?,
                evidence_source: row.get(7)?,
                evidence_id: row.get(8)?,
                configuration_id: row.get(9)?,
                observed_at_ms: row.get(10)?,
                observed_in_game_date: row.get(11)?,
                status: row.get(12)?,
                replaced_by_id: row.get(13)?,
                replaces_id: row.get(14)?,
                needs_reevaluation: row.get::<_, i64>(15)? != 0,
                created_at_ms: row.get(16)?,
            })
        })
        .map_err(failure)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failure)?;

    let obs_created: HashMap<&str, i64> = raw_obs
        .iter()
        .map(|row| (row.id.as_str(), row.created_at_ms))
        .collect();
    let mut obs_values: HashMap<String, String> = HashMap::new();
    for row in &raw_obs {
        let (_, display) =
            format_stored_value(&row.value_type, &row.value_json, row.unit.as_deref());
        obs_values.insert(row.id.clone(), display);
    }

    let mut current_observations = Vec::new();
    let mut historical_observations = Vec::new();

    for row in &raw_obs {
        if let Some(cutoff) = cutoff_ms
            && row.created_at_ms > cutoff
        {
            continue;
        }

        let is_current_at_point = match cutoff_ms {
            None => row.status == "current",
            Some(cutoff) => {
                row.status == "current"
                    || (row.status != "historical"
                        && row
                            .replaced_by_id
                            .as_deref()
                            .and_then(|rid| obs_created.get(rid))
                            .is_some_and(|rep_ms| *rep_ms > cutoff))
            }
        };

        let (raw_value, display_value) =
            format_stored_value(&row.value_type, &row.value_json, row.unit.as_deref());
        let cfg = configs.get(&row.configuration_id);
        let config_matches = row.configuration_id == current_config_id;
        let corrected_from = row
            .replaces_id
            .as_deref()
            .and_then(|rid| obs_values.get(rid))
            .cloned();

        let record = MemoryRecordView {
            id: row.id.clone(),
            target_kind: "observation".into(),
            concept: "indicator".into(),
            key: row.indicator_key.clone(),
            label: row.label.clone(),
            display_value,
            raw_value,
            value_type: row.value_type.clone(),
            unit: row.unit.clone(),
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            status: row.status.clone(),
            provenance: MemoryProvenance {
                source_kind: row.source_kind.clone(),
                evidence_source: row.evidence_source.clone(),
                evidence_id: row.evidence_id.clone(),
                observed_at_ms: row.observed_at_ms,
                observed_in_game_date: row.observed_in_game_date.clone(),
                configuration_id: row.configuration_id.clone(),
                game_version: cfg.map(|c| c.game_version.clone()).unwrap_or_default(),
                active_dlcs: cfg.map(|c| c.active_dlcs.clone()).unwrap_or_default(),
                configuration_matches_current: config_matches,
                is_stale: !config_matches || row.needs_reevaluation,
                needs_reevaluation: row.needs_reevaluation,
                corrected_from_value: corrected_from,
                replaces_id: row.replaces_id.clone(),
            },
        };

        if is_current_at_point {
            current_observations.push(record);
        } else {
            historical_observations.push(record.clone());
            historical_records.push(record);
        }
    }

    historical_records.sort_by(|a, b| {
        b.provenance
            .observed_at_ms
            .cmp(&a.provenance.observed_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    Ok((
        CampaignKnowledgeSnapshot {
            active_items,
            current_observations,
            historical_observations,
        },
        historical_records,
    ))
}

fn fetch_pending_in_conn(
    conn: &Connection,
    campaign_id: &str,
) -> Result<Vec<PendingConfirmationView>, String> {
    let configs = load_config_map(conn, campaign_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, chat_id, message_id, configuration_id, concept, canonical_key, label,
                    value_type, value_json, unit, target_metric, target_deadline, reason,
                    rationale, evidence_source, evidence_id, observed_at_ms, created_at_ms
             FROM campaign_pending_confirmations
             WHERE campaign_id=?1 AND status='pending'
             ORDER BY created_at_ms DESC, rowid DESC",
        )
        .map_err(failure)?;

    let rows = stmt
        .query_map([campaign_id], |row| {
            let value_type: String = row.get(7)?;
            let value_json: String = row.get(8)?;
            let unit: Option<String> = row.get(9)?;
            let (_, display_value) = format_stored_value(&value_type, &value_json, unit.as_deref());
            let config_id: String = row.get(3)?;
            let game_version = configs
                .get(&config_id)
                .map(|c| c.game_version.clone())
                .unwrap_or_default();

            Ok(PendingConfirmationView {
                id: row.get(0)?,
                chat_id: row.get(1)?,
                message_id: row.get(2)?,
                concept: row.get(4)?,
                key: row.get(5)?,
                label: row.get(6)?,
                display_value,
                unit,
                target_metric: row.get(10)?,
                target_deadline: row.get(11)?,
                reason: row.get(12)?,
                rationale: row.get(13)?,
                evidence_source: row.get(14)?,
                evidence_id: row.get(15)?,
                observed_at_ms: row.get(16)?,
                game_version,
                created_at_ms: row.get(17)?,
            })
        })
        .map_err(failure)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failure)?;

    Ok(rows)
}

fn current_config_id_in_conn(conn: &Connection, campaign_id: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT id FROM campaign_configurations WHERE campaign_id=?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
        [campaign_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(failure)?
    .ok_or_else(|| "Campanha indisponível.".into())
}

pub(super) fn refresh_summary_in_tx(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    new_revision: i64,
    timestamp: i64,
) -> Result<(), String> {
    let current_cfg_id = current_config_id_in_conn(tx, campaign_id)?;
    let (snapshot, _) = fetch_records_in_conn(tx, campaign_id, &current_cfg_id, None)?;
    let summary = build_summary(&snapshot, timestamp);
    let summary_json = serde_json::to_string(&summary).map_err(failure)?;

    tx.execute(
        "INSERT OR REPLACE INTO campaign_memory_state (campaign_id, memory_revision, updated_at_ms)
         VALUES (?1, ?2, ?3)",
        params![campaign_id, new_revision, timestamp],
    )
    .map_err(failure)?;

    tx.execute(
        "INSERT OR REPLACE INTO campaign_summaries (campaign_id, memory_revision, summary_json, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4)",
        params![campaign_id, new_revision, summary_json, timestamp],
    )
    .map_err(failure)?;

    Ok(())
}

fn insert_pending_in_tx(
    tx: &rusqlite::Transaction<'_>,
    campaign_id: &str,
    proposal: &ValidatedProposal,
    reason: &str,
    timestamp: i64,
) -> Result<bool, String> {
    let value_json = proposal.value.to_json_value().to_string();
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM campaign_pending_confirmations
                WHERE campaign_id=?1 AND status='pending' AND concept=?2
                  AND canonical_key=?3 AND value_json=?4
            )",
            params![
                campaign_id,
                proposal.concept.as_str(),
                proposal.canonical_key,
                value_json
            ],
            |row| row.get(0),
        )
        .map_err(failure)?;

    if exists {
        return Ok(false);
    }

    let target_table = if proposal.concept.is_observation() {
        "observation"
    } else {
        "item"
    };
    let id = entity_id("confirm");

    tx.execute(
        "INSERT INTO campaign_pending_confirmations (
            id, campaign_id, chat_id, message_id, configuration_id, target_table,
            concept, canonical_key, label, proposal_kind, certainty, reason,
            value_type, value_json, unit, target_metric, target_deadline,
            related_objective_key, evidence_source, evidence_id, observed_at_ms,
            observed_in_game_date, rationale, status, created_at_ms, resolved_at_ms
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,'pending',?24,NULL)",
        params![
            id,
            campaign_id,
            proposal.origin_chat_id,
            proposal.origin_message_id,
            proposal.configuration_id,
            target_table,
            proposal.concept.as_str(),
            proposal.canonical_key,
            proposal.label,
            proposal.kind.as_str(),
            proposal.certainty.as_str(),
            reason,
            proposal.value.value_type(),
            value_json,
            proposal.unit,
            proposal.target_metric,
            proposal.target_deadline,
            proposal.related_objective_key,
            proposal.evidence_source.as_str(),
            proposal.evidence_id,
            proposal.observed_at_ms,
            proposal.observed_in_game_date,
            proposal.rationale,
            timestamp
        ],
    )
    .map_err(failure)?;

    Ok(true)
}

impl Store {
    pub(crate) fn memory_revision(&self, campaign_id: &str) -> Result<i64, String> {
        Ok(current_revision_in_conn(&self.connection, campaign_id)?.0)
    }

    pub(crate) fn existing_campaign_facts(
        &self,
        campaign_id: &str,
    ) -> Result<ExistingCampaignFacts, String> {
        let country: Option<(String, String)> = self
            .connection
            .query_row(
                "SELECT value_type, value_json FROM campaign_items
                 WHERE campaign_id=?1 AND concept='country' AND status='active'
                 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                [campaign_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(failure)?;
        let country = country.map(|(vt, vj)| format_stored_value(&vt, &vj, None).1);

        let priority_order_json: Option<String> = self
            .connection
            .query_row(
                "SELECT value_json FROM campaign_items
                 WHERE campaign_id=?1 AND concept='priority_order' AND status='active'
                 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                [campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?;

        Ok(ExistingCampaignFacts {
            country,
            has_priority_order: priority_order_json.is_some(),
            priority_order_json,
        })
    }

    pub fn campaign_memory(&self, campaign_id: &str) -> Result<CampaignMemoryView, String> {
        let current_cfg_id = current_config_id_in_conn(&self.connection, campaign_id)?;
        let (revision, updated_at_ms) = current_revision_in_conn(&self.connection, campaign_id)?;
        let (snapshot, historical_records) =
            fetch_records_in_conn(&self.connection, campaign_id, &current_cfg_id, None)?;
        let pending_confirmations = fetch_pending_in_conn(&self.connection, campaign_id)?;

        let cached_summary: Option<CampaignSummaryView> = self
            .connection
            .query_row(
                "SELECT summary_json FROM campaign_summaries WHERE campaign_id=?1 AND memory_revision=?2",
                params![campaign_id, revision],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(failure)?
            .and_then(|json_str| serde_json::from_str(&json_str).ok());

        let summary = cached_summary.unwrap_or_else(|| build_summary(&snapshot, updated_at_ms));

        Ok(CampaignMemoryView {
            campaign_id: campaign_id.into(),
            memory_revision: revision,
            summary,
            pending_confirmations,
            historical_records,
        })
    }

    pub(crate) fn knowledge_snapshot_for_request(
        &self,
        campaign_id: &str,
        cutoff_ms: Option<i64>,
    ) -> Result<CampaignKnowledgeSnapshot, String> {
        let current_cfg_id = current_config_id_in_conn(&self.connection, campaign_id)?;
        let (snapshot, _) =
            fetch_records_in_conn(&self.connection, campaign_id, &current_cfg_id, cutoff_ms)?;

        Ok(snapshot)
    }

    pub(crate) fn record_memory_commit_status(
        &self,
        message_id: &str,
        campaign_id: &str,
        status: &str,
        detail: &str,
    ) -> Result<(), String> {
        let revision = self.memory_revision(campaign_id)?;
        self.connection
            .execute(
                "INSERT OR IGNORE INTO campaign_memory_commits (
                    message_id, campaign_id, applied_revision, applied_count,
                    pending_count, status, detail, created_at_ms
                 ) VALUES (?1, ?2, ?3, 0, 0, ?4, ?5, ?6)",
                params![message_id, campaign_id, revision, status, detail, now()],
            )
            .map_err(failure)?;

        Ok(())
    }

    /// Atomically commit a validated proposal set keyed by `message_id` and guarded
    /// by `prepared_memory_revision`, rechecking stale conflicts before applying.
    pub(crate) fn commit_analysis_memory(
        &mut self,
        campaign_id: &str,
        message_id: &str,
        prepared_memory_revision: i64,
        changes: &ValidatedChangeSet,
    ) -> Result<MemoryCommitOutcome, String> {
        let existing_commit: Option<(i64, usize, usize)> = self
            .connection
            .query_row(
                "SELECT applied_revision, applied_count, pending_count
                 FROM campaign_memory_commits WHERE message_id=?1",
                [message_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get::<_, i64>(1)? as usize,
                        row.get::<_, i64>(2)? as usize,
                    ))
                },
            )
            .optional()
            .map_err(failure)?;

        if let Some((revision, applied_count, pending_count)) = existing_commit {
            return Ok(MemoryCommitOutcome {
                already_committed: true,
                applied_count,
                pending_count,
                revision,
            });
        }

        let timestamp = now();
        let tx = self.connection.transaction().map_err(failure)?;
        let outcome = Self::apply_memory_changes(
            &tx,
            campaign_id,
            prepared_memory_revision,
            changes,
            timestamp,
        )?;
        let MemoryCommitOutcome {
            revision: new_revision,
            applied_count,
            pending_count,
            ..
        } = outcome;
        let status = if applied_count > 0 || pending_count > 0 {
            "applied"
        } else {
            "unchanged"
        };

        tx.execute(
            "INSERT INTO campaign_memory_commits (
                message_id, campaign_id, applied_revision, applied_count,
                pending_count, status, detail, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7)",
            params![
                message_id,
                campaign_id,
                new_revision,
                applied_count as i64,
                pending_count as i64,
                status,
                timestamp
            ],
        )
        .map_err(failure)?;

        tx.commit().map_err(failure)?;

        Ok(outcome)
    }

    pub(super) fn apply_memory_changes(
        tx: &rusqlite::Transaction<'_>,
        campaign_id: &str,
        prepared_memory_revision: i64,
        changes: &ValidatedChangeSet,
        timestamp: i64,
    ) -> Result<MemoryCommitOutcome, String> {
        let (current_rev, _) = current_revision_in_conn(tx, campaign_id)?;
        let revision_advanced = current_rev > prepared_memory_revision;

        let mut applied_count: usize = 0;
        let mut pending_count: usize = 0;

        for proposal in &changes.auto_apply {
            let value_json = proposal.value.to_json_value().to_string();

            if proposal.concept.is_observation() {
                let existing: Option<(String, i64, String, String)> = tx
                    .query_row(
                        "SELECT id, observed_at_ms, value_json, source_kind
                         FROM campaign_observations
                         WHERE campaign_id=?1 AND indicator_key=?2 AND status='current'
                         ORDER BY observed_at_ms DESC, rowid DESC LIMIT 1",
                        params![campaign_id, proposal.canonical_key],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .optional()
                    .map_err(failure)?;

                let id = entity_id("obs");
                let source_kind = match proposal.kind {
                    crate::memory::ProposalKind::Statement => "statement",
                    _ => "observation",
                };

                if let Some((old_id, old_ts, old_val, old_source)) = existing {
                    if old_val == value_json && old_ts == proposal.observed_at_ms {
                        continue;
                    }

                    // Older saved message or superseded reading must not overwrite newer facts.
                    let is_older = proposal.observed_at_ms < old_ts
                        || (old_source == "correction" && revision_advanced);
                    if is_older {
                        tx.execute(
                            "INSERT INTO campaign_observations (
                                id, campaign_id, indicator_key, label, value_type, value_json,
                                unit, source_kind, evidence_source, evidence_id, origin_chat_id,
                                origin_message_id, configuration_id, observed_at_ms,
                                observed_in_game_date, status, replaced_by_id, replaces_id,
                                needs_reevaluation, created_at_ms
                            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'historical',NULL,NULL,0,?16)",
                            params![
                                id,
                                campaign_id,
                                proposal.canonical_key,
                                proposal.label,
                                proposal.value.value_type(),
                                value_json,
                                proposal.unit,
                                source_kind,
                                proposal.evidence_source.as_str(),
                                proposal.evidence_id,
                                proposal.origin_chat_id,
                                proposal.origin_message_id,
                                proposal.configuration_id,
                                proposal.observed_at_ms,
                                proposal.observed_in_game_date,
                                timestamp
                            ],
                        )
                        .map_err(failure)?;
                        applied_count += 1;
                        continue;
                    }

                    tx.execute(
                        "INSERT INTO campaign_observations (
                            id, campaign_id, indicator_key, label, value_type, value_json,
                            unit, source_kind, evidence_source, evidence_id, origin_chat_id,
                            origin_message_id, configuration_id, observed_at_ms,
                            observed_in_game_date, status, replaced_by_id, replaces_id,
                            needs_reevaluation, created_at_ms
                        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'current',NULL,?16,0,?17)",
                        params![
                            id,
                            campaign_id,
                            proposal.canonical_key,
                            proposal.label,
                            proposal.value.value_type(),
                            value_json,
                            proposal.unit,
                            source_kind,
                            proposal.evidence_source.as_str(),
                            proposal.evidence_id,
                            proposal.origin_chat_id,
                            proposal.origin_message_id,
                            proposal.configuration_id,
                            proposal.observed_at_ms,
                            proposal.observed_in_game_date,
                            old_id,
                            timestamp
                        ],
                    )
                    .map_err(failure)?;

                    tx.execute(
                        "UPDATE campaign_observations SET status='historical', replaced_by_id=?1 WHERE id=?2",
                        params![id, old_id],
                    )
                    .map_err(failure)?;
                    applied_count += 1;
                } else {
                    tx.execute(
                        "INSERT INTO campaign_observations (
                            id, campaign_id, indicator_key, label, value_type, value_json,
                            unit, source_kind, evidence_source, evidence_id, origin_chat_id,
                            origin_message_id, configuration_id, observed_at_ms,
                            observed_in_game_date, status, replaced_by_id, replaces_id,
                            needs_reevaluation, created_at_ms
                        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'current',NULL,NULL,0,?16)",
                        params![
                            id,
                            campaign_id,
                            proposal.canonical_key,
                            proposal.label,
                            proposal.value.value_type(),
                            value_json,
                            proposal.unit,
                            source_kind,
                            proposal.evidence_source.as_str(),
                            proposal.evidence_id,
                            proposal.origin_chat_id,
                            proposal.origin_message_id,
                            proposal.configuration_id,
                            proposal.observed_at_ms,
                            proposal.observed_in_game_date,
                            timestamp
                        ],
                    )
                    .map_err(failure)?;
                    applied_count += 1;
                }
            } else {
                let existing: Option<(String, i64, String, String)> = tx
                    .query_row(
                        "SELECT id, observed_at_ms, value_json, source_kind
                         FROM campaign_items
                         WHERE campaign_id=?1 AND concept=?2 AND canonical_key=?3 AND status='active'
                         ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                        params![campaign_id, proposal.concept.as_str(), proposal.canonical_key],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .optional()
                    .map_err(failure)?;

                if let Some((old_id, old_ts, old_val, old_source)) = existing {
                    if old_val == value_json {
                        continue;
                    }

                    let stale_conflict = revision_advanced
                        || proposal.observed_at_ms < old_ts
                        || old_source == "correction";
                    if stale_conflict {
                        if insert_pending_in_tx(
                            tx,
                            campaign_id,
                            proposal,
                            "stale_conflict",
                            timestamp,
                        )? {
                            pending_count += 1;
                        }
                        continue;
                    }

                    let id = entity_id("item");
                    let source_kind = match proposal.kind {
                        crate::memory::ProposalKind::Suggestion => "inference",
                        other => other.as_str(),
                    };
                    tx.execute(
                        "INSERT INTO campaign_items (
                            id, campaign_id, concept, canonical_key, label, value_type,
                            value_json, unit, target_metric, target_deadline,
                            related_objective_key, source_kind, evidence_source, evidence_id,
                            origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                            observed_in_game_date, status, replaced_by_id, replaces_id,
                            needs_reevaluation, created_at_ms
                        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,'active',NULL,?20,0,?21)",
                        params![
                            id,
                            campaign_id,
                            proposal.concept.as_str(),
                            proposal.canonical_key,
                            proposal.label,
                            proposal.value.value_type(),
                            value_json,
                            proposal.unit,
                            proposal.target_metric,
                            proposal.target_deadline,
                            proposal.related_objective_key,
                            source_kind,
                            proposal.evidence_source.as_str(),
                            proposal.evidence_id,
                            proposal.origin_chat_id,
                            proposal.origin_message_id,
                            proposal.configuration_id,
                            proposal.observed_at_ms,
                            proposal.observed_in_game_date,
                            old_id,
                            timestamp
                        ],
                    )
                    .map_err(failure)?;

                    tx.execute(
                        "UPDATE campaign_items SET status='superseded', replaced_by_id=?1 WHERE id=?2",
                        params![id, old_id],
                    )
                    .map_err(failure)?;
                    applied_count += 1;
                } else {
                    let id = entity_id("item");
                    let source_kind = match proposal.kind {
                        crate::memory::ProposalKind::Suggestion => "inference",
                        other => other.as_str(),
                    };
                    tx.execute(
                        "INSERT INTO campaign_items (
                            id, campaign_id, concept, canonical_key, label, value_type,
                            value_json, unit, target_metric, target_deadline,
                            related_objective_key, source_kind, evidence_source, evidence_id,
                            origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                            observed_in_game_date, status, replaced_by_id, replaces_id,
                            needs_reevaluation, created_at_ms
                        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,'active',NULL,NULL,0,?20)",
                        params![
                            id,
                            campaign_id,
                            proposal.concept.as_str(),
                            proposal.canonical_key,
                            proposal.label,
                            proposal.value.value_type(),
                            value_json,
                            proposal.unit,
                            proposal.target_metric,
                            proposal.target_deadline,
                            proposal.related_objective_key,
                            source_kind,
                            proposal.evidence_source.as_str(),
                            proposal.evidence_id,
                            proposal.origin_chat_id,
                            proposal.origin_message_id,
                            proposal.configuration_id,
                            proposal.observed_at_ms,
                            proposal.observed_in_game_date,
                            timestamp
                        ],
                    )
                    .map_err(failure)?;
                    applied_count += 1;
                }
            }
        }

        for proposal in &changes.pending {
            let reason = match proposal.disposition {
                ProposalDisposition::PendingConfirmation { reason } => reason,
                _ => "uncertain_reading",
            };
            if insert_pending_in_tx(tx, campaign_id, proposal, reason, timestamp)? {
                pending_count += 1;
            }
        }

        let new_revision = if applied_count > 0 || pending_count > 0 {
            let rev = current_rev + 1;
            refresh_summary_in_tx(tx, campaign_id, rev, timestamp)?;
            rev
        } else {
            current_rev
        };

        Ok(MemoryCommitOutcome {
            already_committed: false,
            applied_count,
            pending_count,
            revision: new_revision,
        })
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub fn resolve_confirmation(
        &mut self,
        campaign_id: &str,
        confirmation_id: &str,
        confirm: bool,
    ) -> Result<Workspace, String> {
        self.resolve_confirmation_with_value(campaign_id, confirmation_id, confirm, None)
    }

    pub fn resolve_confirmation_with_value(
        &mut self,
        campaign_id: &str,
        confirmation_id: &str,
        confirm: bool,
        edited_value: Option<String>,
    ) -> Result<Workspace, String> {
        self.apply_confirmation_with_value(
            campaign_id,
            confirmation_id,
            confirm,
            edited_value.as_deref(),
        )?;

        self.workspace()
    }

    pub(super) fn apply_confirmation(
        &mut self,
        campaign_id: &str,
        confirmation_id: &str,
        confirm: bool,
    ) -> Result<i64, String> {
        self.apply_confirmation_with_value(campaign_id, confirmation_id, confirm, None)
    }

    fn apply_confirmation_with_value(
        &mut self,
        campaign_id: &str,
        confirmation_id: &str,
        confirm: bool,
        edited_value: Option<&str>,
    ) -> Result<i64, String> {
        let mut timestamp = now();
        let configuration = if confirm {
            let proposal:Option<(String,String)>=self.connection.query_row(
                "SELECT configuration_id,value_json FROM campaign_pending_confirmations
                 WHERE campaign_id=?1 AND id=?2 AND status='pending' AND concept='game_configuration'",
                params![campaign_id,confirmation_id],|r|Ok((r.get(0)?,r.get(1)?)),
            ).optional().map_err(failure)?;
            if let Some((base, encoded)) = proposal {
                let current = self.current_campaign_configuration(campaign_id)?;
                if current.id != base {
                    return Err(
                        "A configuração mudou. Recuse a proposta antiga e faça uma nova.".into(),
                    );
                }

                timestamp = timestamp.max(current.created_at_ms + 1);
                let value: Value = serde_json::from_str(&encoded).map_err(failure)?;
                let dlcs: Vec<String> =
                    serde_json::from_value(value["activeDlcs"].clone()).map_err(failure)?;

                Some(
                    self.validate_configuration_change(UpdateCampaignConfiguration {
                        campaign_id: campaign_id.into(),
                        game_version: serde_json::from_value(value["gameVersion"].clone())
                            .map_err(failure)?,
                        dlcs_confirmed: true,
                        no_dlcs_confirmed: dlcs.is_empty(),
                        active_dlcs: dlcs,
                    })?,
                )
            } else {
                None
            }
        } else {
            None
        };

        let tx = self.connection.transaction().map_err(failure)?;

        #[allow(clippy::type_complexity)]
        let pending: Option<(
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            String,
            i64,
            Option<String>,
        )> = tx
            .query_row(
                "SELECT chat_id, message_id, configuration_id, target_table, concept,
                        canonical_key, label, value_type, value_json, unit,
                        target_metric, target_deadline, related_objective_key,
                        evidence_source, evidence_id, observed_at_ms, observed_in_game_date
                 FROM campaign_pending_confirmations
                 WHERE id=?1 AND campaign_id=?2 AND status='pending'",
                params![confirmation_id, campaign_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                        row.get(10)?,
                        row.get(11)?,
                        row.get(12)?,
                        row.get(13)?,
                        row.get(14)?,
                        row.get(15)?,
                        row.get(16)?,
                    ))
                },
            )
            .optional()
            .map_err(failure)?;

        let Some((
            chat_id,
            message_id,
            configuration_id,
            target_table,
            concept,
            canonical_key,
            label,
            value_type,
            value_json,
            unit,
            target_metric,
            target_deadline,
            related_objective_key,
            evidence_source,
            evidence_id,
            observed_at_ms,
            observed_in_game_date,
        )) = pending
        else {
            return Err("Confirmação pendente indisponível nesta campanha.".into());
        };

        if confirm {
            let stale:bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM mcp_changes h WHERE h.campaign_id=?1 AND h.evidence_id=?2
                 AND (h.previous_id IS NOT (SELECT id FROM campaign_items WHERE campaign_id=?1 AND concept=?3
                    AND canonical_key=?4 AND status='active' UNION ALL SELECT id FROM campaign_observations
                    WHERE campaign_id=?1 AND ?3='indicator' AND indicator_key=?4 AND status='current' LIMIT 1)
                    OR ?5 != (SELECT id FROM campaign_configurations WHERE campaign_id=?1 ORDER BY created_at_ms DESC,rowid DESC LIMIT 1)))",
                params![campaign_id,evidence_id,concept,canonical_key,configuration_id],|r|r.get(0),
            ).map_err(failure)?;
            if stale {
                return Err(
                    "O registro mudou. Descarte a proposta antiga e solicite uma nova.".into(),
                );
            }
        }

        let next_status = if confirm { "confirmed" } else { "dismissed" };
        let edited_trimmed = edited_value.map(str::trim).filter(|raw| !raw.is_empty());
        let (final_value_type, final_value_json, was_edited) = if confirm
            && configuration.is_none()
            && let Some(raw) = edited_trimmed
        {
            let (next_type, next_json) = encode_edited_confirmation_value(&value_type, raw)?;
            (next_type, next_json, true)
        } else {
            (value_type, value_json, false)
        };

        tx.execute(
            "UPDATE campaign_pending_confirmations SET status=?1, resolved_at_ms=?2 WHERE id=?3",
            params![next_status, timestamp, confirmation_id],
        )
        .map_err(failure)?;

        if let Some(validated) = configuration {
            Self::insert_configuration_change(&tx, campaign_id, &validated, timestamp)?;
        } else if confirm {
            if target_table == "observation" {
                let old_id: Option<String> = tx
                    .query_row(
                        "SELECT id FROM campaign_observations
                         WHERE campaign_id=?1 AND indicator_key=?2 AND status='current'
                         ORDER BY observed_at_ms DESC, rowid DESC LIMIT 1",
                        params![campaign_id, canonical_key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(failure)?;
                let new_id = entity_id("obs");
                let obs_source_kind = if was_edited {
                    "correction"
                } else {
                    "statement"
                };
                tx.execute(
                    "INSERT INTO campaign_observations (
                        id, campaign_id, indicator_key, label, value_type, value_json,
                        unit, source_kind, evidence_source, evidence_id, origin_chat_id,
                        origin_message_id, configuration_id, observed_at_ms,
                        observed_in_game_date, status, replaced_by_id, replaces_id,
                        needs_reevaluation, created_at_ms
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'current',NULL,?16,0,?17)",
                    params![
                        new_id,
                        campaign_id,
                        canonical_key,
                        label,
                        final_value_type,
                        final_value_json,
                        unit,
                        obs_source_kind,
                        evidence_source,
                        evidence_id,
                        chat_id,
                        message_id,
                        configuration_id,
                        observed_at_ms,
                        observed_in_game_date,
                        old_id,
                        timestamp
                    ],
                )
                .map_err(failure)?;
                if let Some(old_id) = old_id {
                    tx.execute(
                        "UPDATE campaign_observations SET status='historical', replaced_by_id=?1 WHERE id=?2",
                        params![new_id, old_id],
                    )
                    .map_err(failure)?;
                }
            } else {
                let old_id: Option<String> = tx
                    .query_row(
                        "SELECT id FROM campaign_items
                         WHERE campaign_id=?1 AND concept=?2 AND canonical_key=?3 AND status='active'
                         ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                        params![campaign_id, concept, canonical_key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(failure)?;
                let new_id = entity_id("item");
                tx.execute(
                    "INSERT INTO campaign_items (
                        id, campaign_id, concept, canonical_key, label, value_type,
                        value_json, unit, target_metric, target_deadline,
                        related_objective_key, source_kind, evidence_source, evidence_id,
                        origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                        observed_in_game_date, status, replaced_by_id, replaces_id,
                        needs_reevaluation, created_at_ms
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'player',?12,?13,?14,?15,?16,?17,?18,'active',NULL,?19,0,?20)",
                    params![
                        new_id,
                        campaign_id,
                        concept,
                        canonical_key,
                        label,
                        final_value_type,
                        final_value_json,
                        unit,
                        target_metric,
                        target_deadline,
                        related_objective_key,
                        evidence_source,
                        evidence_id,
                        chat_id,
                        message_id,
                        configuration_id,
                        observed_at_ms,
                        observed_in_game_date,
                        old_id,
                        timestamp
                    ],
                )
                .map_err(failure)?;
                if let Some(old_id) = old_id {
                    tx.execute(
                        "UPDATE campaign_items SET status='superseded', replaced_by_id=?1 WHERE id=?2",
                        params![new_id, old_id],
                    )
                    .map_err(failure)?;
                }
            }
        }

        let (rev, _) = current_revision_in_conn(&tx, campaign_id)?;
        refresh_summary_in_tx(&tx, campaign_id, rev + 1, timestamp)?;
        tx.commit().map_err(failure)?;

        Ok(rev + 1)
    }

    /// Dismiss or mark an active `open_question` in campaign memory as resolved.
    pub fn resolve_open_question(
        &mut self,
        campaign_id: &str,
        question_id: &str,
    ) -> Result<Workspace, String> {
        let timestamp = now();
        let tx = self.connection.transaction().map_err(failure)?;
        let updated = tx
            .execute(
                "UPDATE campaign_items SET status='superseded'
                 WHERE id=?1 AND campaign_id=?2 AND concept='open_question' AND status='active'",
                params![question_id, campaign_id],
            )
            .map_err(failure)?;

        if updated == 0 {
            return Err(crate::i18n::pick(
                "Open question is no longer active in this campaign.",
                "A dúvida pendente não está mais ativa nesta campanha.",
            )
            .into());
        }

        let (rev, _) = current_revision_in_conn(&tx, campaign_id)?;
        refresh_summary_in_tx(&tx, campaign_id, rev + 1, timestamp)?;
        tx.commit().map_err(failure)?;

        self.workspace()
    }

    /// Correct an active fact or current observation without requiring a new screenshot (H05 / M6.3).
    pub fn correct_memory(&mut self, input: CorrectMemoryInput) -> Result<Workspace, String> {
        let new_text = bounded_text(
            &input.new_value,
            400,
            "Informe o valor corrigido (até 400 bytes).",
        )?;
        let unit = match input.unit.as_deref().map(str::trim) {
            Some(u) if !u.is_empty() => Some(bounded_text(u, 40, "Unidade inválida.")?),
            _ => None,
        };

        let timestamp = now();
        let tx = self.connection.transaction().map_err(failure)?;
        let current_cfg_id = current_config_id_in_conn(&tx, &input.campaign_id)?;

        match input.target_kind.as_str() {
            "observation" => {
                struct CurrentObsRow {
                    key: String,
                    label: String,
                    orig_type: String,
                    orig_unit: Option<String>,
                    in_game_date: Option<String>,
                }
                let row: Option<CurrentObsRow> = tx
                    .query_row(
                        "SELECT indicator_key, label, value_type, unit, observed_in_game_date
                         FROM campaign_observations
                         WHERE id=?1 AND campaign_id=?2 AND status='current'",
                        params![input.record_id, input.campaign_id],
                        |r| {
                            Ok(CurrentObsRow {
                                key: r.get(0)?,
                                label: r.get(1)?,
                                orig_type: r.get(2)?,
                                orig_unit: r.get(3)?,
                                in_game_date: r.get(4)?,
                            })
                        },
                    )
                    .optional()
                    .map_err(failure)?;
                let Some(CurrentObsRow {
                    key,
                    label,
                    orig_type,
                    orig_unit,
                    in_game_date,
                }) = row
                else {
                    return Err("Observação indisponível para correção nesta campanha.".into());
                };

                let (value_type, value_json) = if orig_type == "number" {
                    if let Ok(num) = new_text.replace(',', ".").parse::<f64>()
                        && num.is_finite()
                    {
                        (
                            "number",
                            ProposalValue::Number(num).to_json_value().to_string(),
                        )
                    } else {
                        (
                            "text",
                            ProposalValue::Text(new_text).to_json_value().to_string(),
                        )
                    }
                } else {
                    (
                        "text",
                        ProposalValue::Text(new_text).to_json_value().to_string(),
                    )
                };
                let final_unit = unit.or(orig_unit);
                let new_id = entity_id("obs");

                tx.execute(
                    "INSERT INTO campaign_observations (
                        id, campaign_id, indicator_key, label, value_type, value_json,
                        unit, source_kind, evidence_source, evidence_id, origin_chat_id,
                        origin_message_id, configuration_id, observed_at_ms,
                        observed_in_game_date, status, replaced_by_id, replaces_id,
                        needs_reevaluation, created_at_ms
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,'correction','player_action',?8,NULL,NULL,?9,?10,?11,'current',NULL,?12,0,?13)",
                    params![
                        new_id,
                        input.campaign_id,
                        key,
                        label,
                        value_type,
                        value_json,
                        final_unit,
                        input.record_id,
                        current_cfg_id,
                        timestamp,
                        in_game_date,
                        input.record_id,
                        timestamp
                    ],
                )
                .map_err(failure)?;

                tx.execute(
                    "UPDATE campaign_observations SET status='corrected', replaced_by_id=?1 WHERE id=?2",
                    params![new_id, input.record_id],
                )
                .map_err(failure)?;
            }
            "item" => {
                #[allow(clippy::type_complexity)]
                let row: Option<(
                    String,
                    String,
                    String,
                    String,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                )> = tx
                    .query_row(
                        "SELECT concept, canonical_key, label, value_type, unit,
                                target_metric, target_deadline, related_objective_key,
                                observed_in_game_date
                         FROM campaign_items
                         WHERE id=?1 AND campaign_id=?2 AND status='active'",
                        params![input.record_id, input.campaign_id],
                        |r| {
                            Ok((
                                r.get(0)?,
                                r.get(1)?,
                                r.get(2)?,
                                r.get(3)?,
                                r.get(4)?,
                                r.get(5)?,
                                r.get(6)?,
                                r.get(7)?,
                                r.get(8)?,
                            ))
                        },
                    )
                    .optional()
                    .map_err(failure)?;
                let Some((
                    concept,
                    key,
                    label,
                    orig_type,
                    orig_unit,
                    target_metric,
                    target_deadline,
                    related_objective_key,
                    in_game_date,
                )) = row
                else {
                    return Err("Registro indisponível para correção nesta campanha.".into());
                };

                let (value_type, value_json) = if orig_type == "list" {
                    let parts: Vec<String> = new_text
                        .split([';', ',', '→'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                    if parts.is_empty() {
                        return Err("Informe ao menos um item na lista corrigida.".into());
                    }
                    (
                        "list",
                        ProposalValue::List(parts).to_json_value().to_string(),
                    )
                } else {
                    (
                        "text",
                        ProposalValue::Text(new_text).to_json_value().to_string(),
                    )
                };
                let final_unit = unit.or(orig_unit);
                let new_id = entity_id("item");

                tx.execute(
                    "INSERT INTO campaign_items (
                        id, campaign_id, concept, canonical_key, label, value_type,
                        value_json, unit, target_metric, target_deadline,
                        related_objective_key, source_kind, evidence_source, evidence_id,
                        origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                        observed_in_game_date, status, replaced_by_id, replaces_id,
                        needs_reevaluation, created_at_ms
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'correction','player_action',?12,NULL,NULL,?13,?14,?15,'active',NULL,?16,0,?17)",
                    params![
                        new_id,
                        input.campaign_id,
                        concept,
                        key,
                        label,
                        value_type,
                        value_json,
                        final_unit,
                        target_metric,
                        target_deadline,
                        related_objective_key,
                        input.record_id,
                        current_cfg_id,
                        timestamp,
                        in_game_date,
                        input.record_id,
                        timestamp
                    ],
                )
                .map_err(failure)?;

                tx.execute(
                    "UPDATE campaign_items SET status='corrected', replaced_by_id=?1 WHERE id=?2",
                    params![new_id, input.record_id],
                )
                .map_err(failure)?;
            }
            _ => return Err("Tipo de registro inválido para correção.".into()),
        }

        let (rev, _) = current_revision_in_conn(&tx, &input.campaign_id)?;
        refresh_summary_in_tx(&tx, &input.campaign_id, rev + 1, timestamp)?;
        tx.commit().map_err(failure)?;

        self.workspace()
    }

    /// Update game version/DLCs on an existing campaign by inserting a new immutable
    /// configuration and flagging prior guidance/observations for reevaluation (C06 / M6.4).
    pub fn update_campaign_configuration(
        &mut self,
        input: UpdateCampaignConfiguration,
    ) -> Result<Workspace, String> {
        let campaign_id = input.campaign_id.clone();
        let validated = self.validate_configuration_change(input)?;
        let current = self.current_campaign_configuration(&campaign_id)?;
        if current.game_version != validated.game_version
            || current.active_dlcs != validated.active_dlcs
            || current.no_dlcs_confirmed != validated.no_dlcs_confirmed
        {
            let timestamp = now().max(current.created_at_ms + 1);
            let tx = self.connection.transaction().map_err(failure)?;
            Self::insert_configuration_change(&tx, &campaign_id, &validated, timestamp)?;
            let (rev, _) = current_revision_in_conn(&tx, &campaign_id)?;
            refresh_summary_in_tx(&tx, &campaign_id, rev + 1, timestamp)?;
            tx.commit().map_err(failure)?;
        }

        self.workspace()
    }

    pub(super) fn validate_configuration_change(
        &self,
        input: UpdateCampaignConfiguration,
    ) -> Result<NewCampaign, String> {
        let name: String = self
            .connection
            .query_row(
                "SELECT name FROM campaigns WHERE id=?1",
                [&input.campaign_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(failure)?
            .ok_or("Campanha indisponível.")?;

        NewCampaign {
            game: self.campaign_game(&input.campaign_id)?,
            name,
            game_version: input.game_version,
            active_dlcs: input.active_dlcs,
            dlcs_confirmed: input.dlcs_confirmed,
            no_dlcs_confirmed: input.no_dlcs_confirmed,
        }
        .validate()
    }

    fn insert_configuration_change(
        tx: &Connection,
        campaign_id: &str,
        validated: &NewCampaign,
        timestamp: i64,
    ) -> Result<(), String> {
        let new_config_id = entity_id("configuration");
        super::campaigns::insert_configuration(
            tx,
            campaign_id,
            &new_config_id,
            validated,
            timestamp,
        )?;

        tx.execute(
            "UPDATE campaign_items
             SET needs_reevaluation = 1
             WHERE campaign_id=?1 AND status='active'
               AND concept IN ('decision', 'open_question', 'goal_target')
               AND configuration_id != ?2",
            params![campaign_id, new_config_id],
        )
        .map_err(failure)?;

        tx.execute(
            "UPDATE campaign_observations
             SET needs_reevaluation = 1
             WHERE campaign_id=?1 AND status='current' AND configuration_id != ?2",
            params![campaign_id, new_config_id],
        )
        .map_err(failure)?;

        Ok(())
    }

    /// Return to an earlier save by creating a separate campaign with empty history
    /// and optional copy of active objectives, priorities and confirmed targets (C07 / M6.4).
    pub fn branch_campaign_from_save(
        &mut self,
        input: BranchCampaignInput,
    ) -> Result<Workspace, String> {
        let mut campaign = input.campaign;
        campaign.game = self.campaign_game(&input.source_campaign_id)?;
        let validated = campaign.validate()?;
        let campaign_id = entity_id("campaign");
        let config_id = entity_id("configuration");
        let chat_id = entity_id("chat");
        let timestamp = now();

        let tx = self.connection.transaction().map_err(failure)?;
        super::campaigns::insert_campaign(&tx, &campaign_id, &validated, timestamp)?;
        super::campaigns::insert_configuration(
            &tx,
            &campaign_id,
            &config_id,
            &validated,
            timestamp,
        )?;

        tx.execute(
            "INSERT INTO chats (id,campaign_id,configuration_id,title,created_at_ms)
             VALUES (?1,?2,?3,'Primeira conversa',?4)",
            params![chat_id, campaign_id, config_id, timestamp],
        )
        .map_err(failure)?;
        tx.execute(
            "INSERT OR REPLACE INTO local_selection VALUES (1,?1,?2)",
            params![campaign_id, chat_id],
        )
        .map_err(failure)?;

        if input.copy_objectives {
            #[allow(clippy::type_complexity)]
            let copied: Vec<(
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            )> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT concept, canonical_key, label, value_type, value_json, unit,
                                target_metric, target_deadline, related_objective_key
                         FROM campaign_items
                         WHERE campaign_id=?1 AND status='active'
                           AND concept IN ('objective', 'priority_order', 'goal_target')
                         ORDER BY created_at_ms ASC, rowid ASC",
                    )
                    .map_err(failure)?;
                stmt.query_map([&input.source_campaign_id], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                    ))
                })
                .map_err(failure)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(failure)?
            };

            if !copied.is_empty() {
                for (
                    concept,
                    key,
                    label,
                    value_type,
                    value_json,
                    unit,
                    target_metric,
                    target_deadline,
                    related_objective_key,
                ) in copied
                {
                    let id = entity_id("item");
                    tx.execute(
                        "INSERT INTO campaign_items (
                            id, campaign_id, concept, canonical_key, label, value_type,
                            value_json, unit, target_metric, target_deadline,
                            related_objective_key, source_kind, evidence_source, evidence_id,
                            origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                            observed_in_game_date, status, replaced_by_id, replaces_id,
                            needs_reevaluation, created_at_ms
                        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'player','player_action',?12,NULL,NULL,?13,?14,NULL,'active',NULL,NULL,0,?15)",
                        params![
                            id,
                            campaign_id,
                            concept,
                            key,
                            label,
                            value_type,
                            value_json,
                            unit,
                            target_metric,
                            target_deadline,
                            related_objective_key,
                            input.source_campaign_id,
                            config_id,
                            timestamp,
                            timestamp
                        ],
                    )
                    .map_err(failure)?;
                }
                refresh_summary_in_tx(&tx, &campaign_id, 1, timestamp)?;
            }
        }

        tx.commit().map_err(failure)?;

        self.workspace()
    }

    /// Synchronize PoE2 campaign league & economy mode (`poe2_league`, `poe2_economy_mode`)
    /// into confirmed `campaign_items` so built-in chat and MCP share one source of truth.
    pub(crate) fn sync_poe2_economy_memory(
        &mut self,
        campaign_id: &str,
        league: Option<&str>,
        mode: crate::game::poe2_economy::EconomyMode,
    ) -> Result<i64, String> {
        let current_cfg_id = current_config_id_in_conn(&self.connection, campaign_id)?;
        let (current_rev, _) = current_revision_in_conn(&self.connection, campaign_id)?;
        let timestamp = now();
        let new_revision = current_rev + 1;

        let mut entries: Vec<(&str, &str, String)> = Vec::new();
        if let Some(league_name) = league.map(str::trim).filter(|l| !l.is_empty()) {
            entries.push((
                crate::game::poe2_economy::POE2_LEAGUE_KEY,
                "Liga (PoE2)",
                league_name.to_owned(),
            ));
        }
        entries.push((
            crate::game::poe2_economy::POE2_ECONOMY_MODE_KEY,
            "Modo de economia (PoE2)",
            mode.as_str().to_owned(),
        ));

        let tx = self.connection.transaction().map_err(failure)?;
        for (key, label, value) in entries {
            let value_json = json!(value).to_string();
            let old_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM campaign_items
                     WHERE campaign_id=?1 AND concept='decision' AND canonical_key=?2 AND status='active'
                     ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                    params![campaign_id, key],
                    |row| row.get(0),
                )
                .optional()
                .map_err(failure)?;

            let new_id = entity_id("item");
            tx.execute(
                "INSERT INTO campaign_items (
                    id, campaign_id, concept, canonical_key, label, value_type,
                    value_json, unit, target_metric, target_deadline,
                    related_objective_key, source_kind, evidence_source, evidence_id,
                    origin_chat_id, origin_message_id, configuration_id, observed_at_ms,
                    observed_in_game_date, status, replaced_by_id, replaces_id,
                    needs_reevaluation, created_at_ms
                ) VALUES (?1,?2,'decision',?3,?4,'text',?5,NULL,NULL,NULL,NULL,'player','player_action',?1,NULL,NULL,?6,?7,NULL,'active',NULL,?8,0,?7)",
                params![
                    new_id,
                    campaign_id,
                    key,
                    label,
                    value_json,
                    current_cfg_id,
                    timestamp,
                    old_id
                ],
            )
            .map_err(failure)?;

            if let Some(prev) = old_id {
                tx.execute(
                    "UPDATE campaign_items SET status='superseded', replaced_by_id=?1 WHERE id=?2",
                    params![new_id, prev],
                )
                .map_err(failure)?;
            }
        }

        refresh_summary_in_tx(&tx, campaign_id, new_revision, timestamp)?;
        tx.commit().map_err(failure)?;

        Ok(new_revision)
    }
}

fn encode_edited_confirmation_value(
    value_type: &str,
    raw: &str,
) -> Result<(String, String), String> {
    let text = bounded_text(
        raw,
        400,
        crate::i18n::pick(
            "Enter the corrected value (up to 400 bytes).",
            "Informe o valor corrigido (até 400 bytes).",
        ),
    )?;

    if value_type == "number" {
        let normalized = text.replace(',', ".");
        if let Ok(number) = normalized.parse::<f64>()
            && number.is_finite()
        {
            return Ok(("number".into(), json!(number).to_string()));
        }

        return Ok(("text".into(), json!(text).to_string()));
    }

    if value_type == "boolean" {
        let lowered = text.to_ascii_lowercase();
        let parsed = match lowered.as_str() {
            "true" | "sim" | "yes" | "1" => Some(true),
            "false" | "nao" | "não" | "no" | "0" => Some(false),
            _ => None,
        };
        if let Some(flag) = parsed {
            return Ok(("boolean".into(), json!(flag).to_string()));
        }

        return Ok(("text".into(), json!(text).to_string()));
    }

    if value_type == "list" {
        let items: Vec<String> = text
            .split([',', '\n'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        if !items.is_empty() {
            return Ok(("list".into(), json!(items).to_string()));
        }
    }

    Ok(("text".into(), json!(text).to_string()))
}
