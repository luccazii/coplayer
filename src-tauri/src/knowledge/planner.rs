//! The model selects indices. Only reviewed canonical labels can cross the host boundary.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::LazyLock};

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
    pub(super) terms: Vec<String>,
    pub(super) groups: Vec<Vec<usize>>,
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

pub(crate) fn catalog() -> Vec<Value> {
    TOPICS
        .iter()
        .enumerate()
        .map(|(id, t)| json!([id, t.term, t.aliases]))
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

    let mut used = HashSet::new();
    for group in &plan.comparison_groups {
        if !(1..=4).contains(&group.len())
            || group
                .iter()
                .any(|&index| index >= plan.topics.len() || !used.insert(index))
        {
            return None;
        }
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
        terms,
        groups: plan.comparison_groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
