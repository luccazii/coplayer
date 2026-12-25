use super::{ConfigurationSnapshot, budget::estimate_text_tokens, proposals::slugify};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryProvenance {
    pub source_kind: String,
    pub evidence_source: String,
    pub evidence_id: Option<String>,
    pub observed_at_ms: i64,
    pub observed_in_game_date: Option<String>,
    pub configuration_id: String,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub configuration_matches_current: bool,
    pub is_stale: bool,
    pub needs_reevaluation: bool,
    pub corrected_from_value: Option<String>,
    pub replaces_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecordView {
    pub id: String,
    pub target_kind: String,
    pub concept: String,
    pub key: String,
    pub label: String,
    pub display_value: String,
    pub raw_value: Value,
    pub value_type: String,
    pub unit: Option<String>,
    pub target_metric: Option<String>,
    pub target_deadline: Option<String>,
    pub related_objective_key: Option<String>,
    pub status: String,
    pub provenance: MemoryProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingConfirmationView {
    pub id: String,
    pub chat_id: String,
    pub message_id: String,
    pub concept: String,
    pub key: String,
    pub label: String,
    pub display_value: String,
    pub unit: Option<String>,
    pub target_metric: Option<String>,
    pub target_deadline: Option<String>,
    pub reason: String,
    pub rationale: String,
    pub evidence_source: String,
    pub evidence_id: String,
    pub observed_at_ms: i64,
    pub game_version: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignSummaryView {
    pub country: Option<MemoryRecordView>,
    pub in_game_date: Option<MemoryRecordView>,
    pub main_objective: Option<MemoryRecordView>,
    pub objectives: Vec<MemoryRecordView>,
    pub priorities: Vec<String>,
    pub priority_record: Option<MemoryRecordView>,
    pub confirmed_targets: Vec<MemoryRecordView>,
    pub known_situation: Vec<MemoryRecordView>,
    pub decisions: Vec<MemoryRecordView>,
    pub open_questions: Vec<MemoryRecordView>,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignMemoryView {
    pub campaign_id: String,
    pub memory_revision: i64,
    pub summary: CampaignSummaryView,
    pub pending_confirmations: Vec<PendingConfirmationView>,
    pub historical_records: Vec<MemoryRecordView>,
}

#[derive(Clone, Debug, Default)]
pub struct CampaignKnowledgeSnapshot {
    pub active_items: Vec<MemoryRecordView>,
    pub current_observations: Vec<MemoryRecordView>,
    pub historical_observations: Vec<MemoryRecordView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousObservationRef {
    pub display_value: String,
    pub observed_at_ms: i64,
    pub observed_in_game_date: Option<String>,
    pub game_version: String,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextFactEntry {
    pub concept: String,
    pub key: String,
    pub label: String,
    pub value: String,
    pub source_kind: String,
    pub observed_at_ms: i64,
    pub observed_in_game_date: Option<String>,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub configuration_matches_current: bool,
    pub is_stale: bool,
    pub needs_reevaluation: bool,
    pub corrected_from_value: Option<String>,
    pub previous_observation: Option<PreviousObservationRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignContextPacket {
    pub country: Option<ContextFactEntry>,
    pub in_game_date: Option<ContextFactEntry>,
    pub priorities: Vec<String>,
    pub objectives: Vec<ContextFactEntry>,
    pub confirmed_targets: Vec<ContextFactEntry>,
    pub relevant_facts: Vec<ContextFactEntry>,
    pub omitted_fact_count: usize,
}

pub fn build_summary(
    snapshot: &CampaignKnowledgeSnapshot,
    updated_at_ms: i64,
) -> CampaignSummaryView {
    let mut country = None;
    let mut in_game_date = None;
    let mut objectives = Vec::new();
    let mut priorities = Vec::new();
    let mut priority_record = None;
    let mut confirmed_targets = Vec::new();
    let mut decisions = Vec::new();
    let mut open_questions = Vec::new();

    for item in &snapshot.active_items {
        match item.concept.as_str() {
            "country" => country = Some(item.clone()),
            "in_game_date" => in_game_date = Some(item.clone()),
            "objective" => objectives.push(item.clone()),
            "priority_order" => {
                if let Some(arr) = item.raw_value.as_array() {
                    priorities = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                } else {
                    priorities = vec![item.display_value.clone()];
                }
                priority_record = Some(item.clone());
            }
            "goal_target" => confirmed_targets.push(item.clone()),
            "decision" => decisions.push(item.clone()),
            "open_question" => open_questions.push(item.clone()),
            _ => {}
        }
    }

    let main_objective = objectives.first().cloned();
    let mut known_situation = snapshot.current_observations.clone();
    known_situation.sort_by(|a, b| {
        b.provenance
            .observed_at_ms
            .cmp(&a.provenance.observed_at_ms)
            .then_with(|| a.key.cmp(&b.key))
            .then_with(|| a.id.cmp(&b.id))
    });

    CampaignSummaryView {
        country,
        in_game_date,
        main_objective,
        objectives,
        priorities,
        priority_record,
        confirmed_targets,
        known_situation,
        decisions,
        open_questions,
        updated_at_ms,
    }
}

fn to_context_entry(
    record: &MemoryRecordView,
    previous_observation: Option<PreviousObservationRef>,
) -> ContextFactEntry {
    ContextFactEntry {
        concept: record.concept.clone(),
        key: record.key.clone(),
        label: record.label.clone(),
        value: record.display_value.clone(),
        source_kind: record.provenance.source_kind.clone(),
        observed_at_ms: record.provenance.observed_at_ms,
        observed_in_game_date: record.provenance.observed_in_game_date.clone(),
        game_version: record.provenance.game_version.clone(),
        active_dlcs: record.provenance.active_dlcs.clone(),
        configuration_matches_current: record.provenance.configuration_matches_current,
        is_stale: record.provenance.is_stale,
        needs_reevaluation: record.provenance.needs_reevaluation,
        corrected_from_value: record.provenance.corrected_from_value.clone(),
        previous_observation,
    }
}

fn entry_tokens(entry: &ContextFactEntry) -> usize {
    serde_json::to_string(entry)
        .map(|s| estimate_text_tokens(&s) + 8)
        .unwrap_or(64)
}

fn tokenize(text: &str) -> HashSet<String> {
    slugify(text)
        .split('_')
        .filter(|part| part.len() >= 3)
        .map(str::to_string)
        .collect()
}

fn query_has_fiscal_implication(tokens: &HashSet<String>) -> bool {
    const FISCAL_TRIGGERS: &[&str] = &[
        "tratado",
        "treaty",
        "caro",
        "custo",
        "costly",
        "cost",
        "custa",
        "dinheiro",
        "tesouro",
        "treasury",
        "divida",
        "debt",
        "credito",
        "credit",
        "saldo",
        "balance",
        "deficit",
        "imposto",
        "tax",
        "subsid",
        "constru",
        "guerra",
        "war",
        "exercito",
        "army",
        "frota",
        "navy",
        "diploma",
        "alianca",
        "pacto",
        "pagar",
        "pagar",
        "financa",
        "econom",
        "orcamento",
        "budget",
    ];

    tokens.iter().any(|token| {
        FISCAL_TRIGGERS
            .iter()
            .any(|trigger| token.starts_with(trigger) || trigger.starts_with(token.as_str()))
    })
}

fn record_is_fiscal_constraint(record: &MemoryRecordView) -> bool {
    matches!(
        record.key.as_str(),
        "debt" | "treasury" | "weekly_balance" | "weekly_income" | "weekly_expenses" | "gdp"
    ) || slugify(&record.label).contains("divida")
        || slugify(&record.display_value).contains("divida")
        || slugify(&record.display_value).contains("deficit")
}

fn relevance_score(
    question_tokens: &HashSet<String>,
    fiscal_query: bool,
    record: &MemoryRecordView,
) -> i64 {
    let mut score: i64 = 0;

    let mut record_tokens = tokenize(&record.key);
    record_tokens.extend(tokenize(&record.label));
    record_tokens.extend(tokenize(&record.display_value));

    let overlap = question_tokens
        .iter()
        .filter(|q| {
            record_tokens
                .iter()
                .any(|r| r == *q || r.starts_with(q.as_str()) || q.starts_with(r.as_str()))
        })
        .count() as i64;
    score += overlap * 40;

    if fiscal_query && record_is_fiscal_constraint(record) {
        score += 55;
    }

    if record.provenance.source_kind == "correction" {
        score += 25;
    }

    if record.provenance.needs_reevaluation {
        score += 10;
    }

    score
}

/// Deterministically select essential + question-relevant structured campaign context
/// within `max_tokens`, without raw transcripts, screenshots, or a second model call.
pub fn select_campaign_context(
    question: &str,
    _current_config: &ConfigurationSnapshot,
    snapshot: &CampaignKnowledgeSnapshot,
    max_tokens: usize,
) -> CampaignContextPacket {
    let mut packet = CampaignContextPacket::default();
    if max_tokens == 0 {
        packet.omitted_fact_count =
            snapshot.active_items.len() + snapshot.current_observations.len();
        return packet;
    }

    let mut remaining = max_tokens;
    let summary = build_summary(snapshot, 0);

    if let Some(country) = summary.country.as_ref() {
        let entry = to_context_entry(country, None);
        let cost = entry_tokens(&entry);
        if cost <= remaining {
            remaining -= cost;
            packet.country = Some(entry);
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    if let Some(date) = summary.in_game_date.as_ref() {
        let entry = to_context_entry(date, None);
        let cost = entry_tokens(&entry);
        if cost <= remaining {
            remaining -= cost;
            packet.in_game_date = Some(entry);
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    if !summary.priorities.is_empty() {
        let cost = summary
            .priorities
            .iter()
            .map(|p| estimate_text_tokens(p) + 4)
            .sum::<usize>()
            + 12;
        if cost <= remaining {
            remaining -= cost;
            packet.priorities = summary.priorities.clone();
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    for objective in &summary.objectives {
        let entry = to_context_entry(objective, None);
        let cost = entry_tokens(&entry);
        if cost <= remaining {
            remaining -= cost;
            packet.objectives.push(entry);
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    for target in &summary.confirmed_targets {
        let entry = to_context_entry(target, None);
        let cost = entry_tokens(&entry);
        if cost <= remaining {
            remaining -= cost;
            packet.confirmed_targets.push(entry);
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    let mut latest_historical_by_key: HashMap<&str, PreviousObservationRef> = HashMap::new();
    for hist in &snapshot.historical_observations {
        let replace = latest_historical_by_key
            .get(hist.key.as_str())
            .is_none_or(|prev| hist.provenance.observed_at_ms > prev.observed_at_ms);
        if replace {
            latest_historical_by_key.insert(
                hist.key.as_str(),
                PreviousObservationRef {
                    display_value: hist.display_value.clone(),
                    observed_at_ms: hist.provenance.observed_at_ms,
                    observed_in_game_date: hist.provenance.observed_in_game_date.clone(),
                    game_version: hist.provenance.game_version.clone(),
                    is_current: false,
                },
            );
        }
    }

    let question_tokens = tokenize(question);
    let fiscal_query = query_has_fiscal_implication(&question_tokens);

    let mut candidates: Vec<&MemoryRecordView> = Vec::new();
    candidates.extend(summary.known_situation.iter());
    candidates.extend(summary.decisions.iter());
    candidates.extend(summary.open_questions.iter());

    let mut scored: Vec<(i64, bool, i64, &str, &str, &MemoryRecordView)> = candidates
        .into_iter()
        .map(|rec| {
            let score = relevance_score(&question_tokens, fiscal_query, rec);
            let is_correction = rec.provenance.source_kind == "correction";
            (
                score,
                is_correction,
                rec.provenance.observed_at_ms,
                rec.key.as_str(),
                rec.id.as_str(),
                rec,
            )
        })
        .collect();

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.cmp(b.3))
            .then_with(|| a.4.cmp(b.4))
    });

    let mut seen_keys: HashSet<(&str, &str)> = HashSet::new();
    for (_, _, _, _, _, record) in scored {
        if !seen_keys.insert((record.concept.as_str(), record.key.as_str())) {
            continue;
        }

        let prev = if record.target_kind == "observation" {
            latest_historical_by_key.get(record.key.as_str()).cloned()
        } else {
            None
        };
        let mut entry = to_context_entry(record, prev);
        let mut cost = entry_tokens(&entry);

        if cost > remaining && entry.previous_observation.is_some() {
            entry.previous_observation = None;
            cost = entry_tokens(&entry);
        }

        if cost <= remaining {
            remaining -= cost;
            packet.relevant_facts.push(entry);
        } else {
            packet.omitted_fact_count += 1;
        }
    }

    packet
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg() -> ConfigurationSnapshot {
        ConfigurationSnapshot {
            id: "cfg-1".into(),
            game_version: "1.15.0".into(),
            active_dlcs: vec![],
            source: "player".into(),
            created_at_ms: 1,
        }
    }

    fn observation(
        id: &str,
        key: &str,
        label: &str,
        val: &str,
        source_kind: &str,
    ) -> MemoryRecordView {
        MemoryRecordView {
            id: id.into(),
            target_kind: "observation".into(),
            concept: "indicator".into(),
            key: key.into(),
            label: label.into(),
            display_value: val.into(),
            raw_value: json!(val),
            value_type: "text".into(),
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            status: "current".into(),
            provenance: MemoryProvenance {
                source_kind: source_kind.into(),
                evidence_source: "current_image".into(),
                evidence_id: Some("attachment-1".into()),
                observed_at_ms: 500,
                observed_in_game_date: Some("1840-01-01".into()),
                configuration_id: "cfg-1".into(),
                game_version: "1.15.0".into(),
                active_dlcs: vec![],
                configuration_matches_current: true,
                is_stale: false,
                needs_reevaluation: false,
                corrected_from_value: None,
                replaces_id: None,
            },
        }
    }

    #[test]
    fn debt_constraint_is_selected_for_costly_diplomacy_treaty_question() {
        let snapshot = CampaignKnowledgeSnapshot {
            active_items: vec![],
            current_observations: vec![
                observation("o1", "literacy", "Alfabetização", "32%", "observation"),
                observation(
                    "o2",
                    "debt",
                    "Dívida nacional",
                    "85% do limite de crédito",
                    "observation",
                ),
            ],
            historical_observations: vec![],
        };

        let packet = select_campaign_context(
            "Vale a pena assinar esse tratado diplomático caro agora?",
            &cfg(),
            &snapshot,
            1_000,
        );

        assert_eq!(packet.relevant_facts[0].key, "debt");
        assert_eq!(packet.relevant_facts[0].source_kind, "observation");
    }

    #[test]
    fn exhausted_budget_drops_lower_ranked_details_deterministically() {
        let snapshot = CampaignKnowledgeSnapshot {
            active_items: vec![],
            current_observations: vec![
                observation("o1", "literacy", "Alfabetização", "32%", "observation"),
                observation("o2", "debt", "Dívida", "Alto déficit", "correction"),
            ],
            historical_observations: vec![],
        };

        let packet_a =
            select_campaign_context("Posso assinar tratado caro?", &cfg(), &snapshot, 180);
        let packet_b =
            select_campaign_context("Posso assinar tratado caro?", &cfg(), &snapshot, 180);

        assert_eq!(packet_a, packet_b);
        assert_eq!(packet_a.relevant_facts.len(), 1);
        assert_eq!(packet_a.relevant_facts[0].key, "debt");
        assert_eq!(packet_a.omitted_fact_count, 1);
    }
}
