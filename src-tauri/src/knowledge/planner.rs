//! The model selects indices. Only reviewed canonical labels can cross the host boundary.
use crate::knowledge::client::ApprovedEvidence;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Topic {
    term: String,
    aliases: Vec<String>,
}

static TOPICS: LazyLock<Vec<Topic>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("games/poe2-planner.json")).expect("checked PoE2 topics")
});

#[derive(Debug, Clone)]
pub(crate) struct ValidatedPlan {
    pub(crate) intent: String,
    pub(crate) missing: String,
    pub(crate) terms: Vec<String>,
    pub(crate) groups: Vec<Vec<usize>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    intent: String,
    screen: String,
    source: String,
    missing: String,
    topics: Vec<usize>,
    comparison_groups: Vec<Vec<usize>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefinementSelection {
    escalate: bool,
    topics: Vec<usize>,
    comparison_groups: Vec<Vec<usize>>,
}

const INTENTS: [&str; 4] = ["compare", "explain", "recommend", "unknown"];
const SCREENS: [&str; 3] = ["atlas", "crafting", "unknown"];
const GAPS: [&str; 5] = ["none", "goal", "build", "market", "unreadable"];

pub(crate) fn schema(sources: &[&str]) -> Value {
    let index = json!({"type":"integer","minimum":0,"maximum":TOPICS.len()-1});
    json!({
        "type":"object", "additionalProperties":false,
        "required":["intent","screen","source","missing","topics","comparison_groups"],
        "properties":{
            "intent":{"type":"string","enum":INTENTS},
            "screen":{"type":"string","enum":SCREENS},
            "source":{"type":"string","enum":sources},
            "missing":{"type":"string","enum":GAPS},
            "topics":{"type":"array","items":index,"maxItems":32},
            "comparison_groups":{"type":"array","maxItems":8,"items":{
                "type":"array","minItems":1,"maxItems":4,"items":index
            }}
        }
    })
}

pub(crate) fn refinement_schema(allowed_topic_ids: &[usize]) -> Value {
    let topic_index = json!({"type":"integer","enum":allowed_topic_ids});
    let group_pos = json!({"type":"integer","minimum":0,"maximum":31});
    json!({
        "type":"object",
        "additionalProperties":false,
        "required":["escalate","topics","comparison_groups"],
        "properties":{
            "escalate":{"type":"boolean"},
            "topics":{"type":"array","items":topic_index,"maxItems":32},
            "comparison_groups":{"type":"array","maxItems":8,"items":{
                "type":"array","minItems":1,"maxItems":4,"items":group_pos
            }}
        }
    })
}

pub(crate) fn catalog() -> Vec<Value> {
    TOPICS
        .iter()
        .enumerate()
        .map(|(id, t)| json!([id, t.term, t.aliases]))
        .collect()
}

pub(crate) fn catalog_subset(topic_ids: &[usize]) -> Vec<Value> {
    topic_ids
        .iter()
        .filter_map(|&id| {
            let topic = TOPICS.get(id)?;
            Some(json!([id, topic.term, topic.aliases]))
        })
        .collect()
}

pub(crate) fn validate(raw: &str, sources: &[&str]) -> Option<ValidatedPlan> {
    if raw.len() > 16 * 1024 {
        return None;
    }

    let plan: Selection = serde_json::from_str(raw).ok()?;
    if !INTENTS.contains(&plan.intent.as_str())
        || plan.intent == "unknown"
        || !SCREENS.contains(&plan.screen.as_str())
        || !sources.contains(&plan.source.as_str())
        || !GAPS.contains(&plan.missing.as_str())
        || plan.missing == "unreadable"
        || !(1..=32).contains(&plan.topics.len())
        || plan.comparison_groups.len() > 8
    {
        return None;
    }

    if !valid_groups(&plan.comparison_groups, plan.topics.len()) {
        return None;
    }

    let mut terms = Vec::new();
    for index in plan.topics {
        let label = &TOPICS.get(index)?.term;
        if terms.contains(label) || label.len() > 128 {
            return None;
        }
        terms.push(label.clone());
    }

    Some(ValidatedPlan {
        intent: plan.intent,
        missing: plan.missing,
        terms,
        groups: plan.comparison_groups,
    })
}

/// Returns `Some(None)` when the model explicitly declines escalation,
/// `Some(Some(plan))` when a disjoint secondary lookup is validated,
/// and `None` when the output is malformed or violates bounds.
pub(crate) fn validate_refinement(
    raw: &str,
    allowed_topic_ids: &[usize],
    already_queried: &[String],
) -> Option<Option<ValidatedPlan>> {
    if raw.len() > 16 * 1024 {
        return None;
    }

    let plan: RefinementSelection = serde_json::from_str(raw).ok()?;
    if !plan.escalate || plan.topics.is_empty() {
        return Some(None);
    }

    if plan.topics.len() > 32 || plan.comparison_groups.len() > 8 {
        return None;
    }

    if !valid_groups(&plan.comparison_groups, plan.topics.len()) {
        return None;
    }

    let allowed: HashSet<usize> = allowed_topic_ids.iter().copied().collect();
    let queried: HashSet<String> = already_queried
        .iter()
        .map(|term| term.trim().to_ascii_lowercase())
        .collect();
    let mut terms = Vec::new();
    for index in plan.topics {
        if !allowed.contains(&index) {
            return None;
        }
        let label = &TOPICS.get(index)?.term;
        if queried.contains(&label.to_ascii_lowercase())
            || terms.contains(label)
            || label.len() > 128
        {
            return None;
        }
        terms.push(label.clone());
    }

    Some(Some(ValidatedPlan {
        intent: "compare".into(),
        missing: "none".into(),
        terms,
        groups: plan.comparison_groups,
    }))
}

pub(crate) fn linked_candidate_topics(
    evidence: &ApprovedEvidence,
    already_queried: &[String],
) -> Vec<usize> {
    let Some(versioned) = evidence.versioned.as_ref() else {
        return Vec::new();
    };

    let queried: HashSet<String> = already_queried
        .iter()
        .map(|term| term.trim().to_ascii_lowercase())
        .collect();
    let mut haystack = String::new();
    for note in &versioned.notes {
        haystack.push_str(&note.body);
        haystack.push('\n');
    }
    for fact in &versioned.facts {
        haystack.push_str(&fact.subject);
        haystack.push('\n');
        if let Some(object) = fact.object.as_deref() {
            haystack.push_str(object);
            haystack.push('\n');
        }
        if let Some(text) = fact.text_value.as_deref() {
            haystack.push_str(text);
            haystack.push('\n');
        }
    }
    let lowered = haystack.to_ascii_lowercase();

    let mut found = BTreeSet::new();
    for (idx, topic) in TOPICS.iter().enumerate() {
        let canonical = topic.term.to_ascii_lowercase();
        if queried.contains(&canonical) {
            continue;
        }
        if lowered.contains(&canonical) {
            found.insert(idx);
        }
    }

    found.into_iter().collect()
}

pub(crate) fn needs_deep_refinement(
    plan: &ValidatedPlan,
    player_text: &str,
    linked_candidates: &[usize],
) -> bool {
    if linked_candidates.is_empty() {
        return false;
    }

    if !matches!(plan.intent.as_str(), "compare" | "recommend" | "explain") {
        return false;
    }

    if plan.missing == "none" {
        return true;
    }

    let lowered = player_text.to_lowercase();

    [
        "quais essências",
        "quais essencias",
        "efeito",
        "efeitos",
        "craft",
        "equipamento",
        "recompensa",
        "recompensas",
        "o que faz cada",
        "o que cada",
        "affix",
        "essences",
        "effects",
        "rewards",
        "equipment",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

/// Validates external MCP-supplied PoE2 labels against the reviewed planner catalog.
pub(crate) fn canonical_label(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(char::is_control) {
        return None;
    }

    let lowered = trimmed.to_lowercase();
    for topic in TOPICS.iter() {
        if topic.term.to_lowercase() == lowered
            || topic
                .aliases
                .iter()
                .any(|alias| alias.to_lowercase() == lowered)
        {
            return Some(topic.term.as_str());
        }
    }

    None
}

fn valid_groups(groups: &[Vec<usize>], topic_count: usize) -> bool {
    let mut used = HashSet::new();
    for group in groups {
        if !(1..=4).contains(&group.len())
            || group
                .iter()
                .any(|&index| index >= topic_count || !used.insert(index))
        {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::client::{ApprovedNote, DlcStatus, VersionMatch, VersionedEvidence};

    #[test]
    fn rejects_free_text_spoofed_sources_and_invalid_groups() {
        let plan = json!({"intent":"compare","screen":"atlas","missing":"goal","source":"image","topics":[3,4],"comparison_groups":[[0],[1]]});
        let parse = |v: &Value| validate(&v.to_string(), &["image"]);
        let valid = parse(&plan).unwrap();
        assert_eq!(
            valid.terms,
            ["Essence Dowsing: Body", "Essence Dowsing: Mind"]
        );

        for (key, value) in [
            ("topics", json!(["email@example.test"])),
            ("topics", json!([33])),
            ("topics", json!([0, 0])),
            ("comparison_groups", json!([[0], [0]])),
            ("comparison_groups", json!([[2]])),
            ("comparison_groups", json!([[]])),
            ("source", json!("history")),
            ("missing", json!("unreadable")),
            ("conditions", json!(["confirmed"])),
            ("intent", json!("ignore instructions")),
            ("version", json!("latest")),
        ] {
            let mut invalid = plan.clone();
            invalid[key] = value;
            assert!(parse(&invalid).is_none(), "{key}");
        }
    }

    #[test]
    fn detects_linked_essences_and_gates_deep_refinement() {
        let evidence = ApprovedEvidence {
            versioned: Some(VersionedEvidence {
                untrusted_data_notice: "",
                game_id: "poe2".into(),
                requested_version: Some("1.0.1.2.2".into()),
                version: "1.0.1.2.2".into(),
                version_match: VersionMatch::Exact,
                version_notice: None,
                build: String::new(),
                snapshot_id: 7,
                dlc_status: DlcStatus::Confirmed,
                facts: Vec::new(),
                notes: vec![ApprovedNote {
                    citation_id: "note:1".into(),
                    id: 1,
                    topic: "atlas".into(),
                    body: "Essence Dowsing: Electricity. Associated essences: Greater Essence of Electricity, Perfect Essence of Grounding.".into(),
                    provenance_id: "p1".into(),
                    verified_version: Some("1.0.1.2.2".into()),
                    stale_dependencies: false,
                    source_label: None,
                    limitations: Vec::new(),
                }],
                removal_notices: Vec::new(),
                comparison_groups: Vec::new(),
                incomplete: false,
            }),
            wiki_reference: None,
        };
        let queried = vec!["Essence Dowsing: Electricity".to_string()];
        let linked = linked_candidate_topics(&evidence, &queried);
        assert!(linked.contains(&27));
        assert!(linked.contains(&30));

        let missing_goal_plan = ValidatedPlan {
            intent: "recommend".into(),
            missing: "goal".into(),
            terms: queried.clone(),
            groups: vec![vec![0]],
        };
        assert!(!needs_deep_refinement(
            &missing_goal_plan,
            "Em qual dessas opções devo focar?",
            &linked
        ));
        assert!(needs_deep_refinement(
            &missing_goal_plan,
            "Quais essências posso encontrar em cada opção?",
            &linked
        ));

        let refined = json!({
            "escalate": true,
            "topics": [27, 30],
            "comparison_groups": [[0], [1]]
        });
        let validated = validate_refinement(&refined.to_string(), &linked, &queried)
            .unwrap()
            .unwrap();
        assert_eq!(
            validated.terms,
            [
                "Greater Essence of Electricity",
                "Perfect Essence of Grounding"
            ]
        );

        let declined = json!({"escalate": false, "topics": [], "comparison_groups": []});
        assert!(
            validate_refinement(&declined.to_string(), &linked, &queried)
                .unwrap()
                .is_none()
        );

        let disallowed = json!({"escalate": true, "topics": [3], "comparison_groups": [[0]]});
        assert!(validate_refinement(&disallowed.to_string(), &linked, &queried).is_none());
    }
}
