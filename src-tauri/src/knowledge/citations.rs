//! Canonical citation verification separating attached evidence from model-cited sources.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::client::{ApprovedEvidence, ApprovedFact, ApprovedNote, ApprovedRemovalNotice};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeSourceView {
    pub citation_id: String,
    pub kind: String,
    pub label: String,
    pub source_label: String,
    pub provenance_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limitations: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale_dependencies: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CitationVerification {
    pub status: String,
    pub cited_sources: Vec<KnowledgeSourceView>,
    pub rejected_count: usize,
}

pub(crate) fn push_unique_limitation(limitations: &mut Vec<String>, value: &str) {
    if !limitations.iter().any(|existing| existing == value) {
        limitations.push(value.to_string());
    }
}

pub(crate) fn fallback_source_label(
    game_id: &str,
    version: &str,
    provenance_id: &str,
    provided: Option<&str>,
) -> String {
    if let Some(label) = provided.map(str::trim).filter(|value| !value.is_empty()) {
        return label.to_string();
    }

    if version == "wiki-reference" {
        return "Victoria 3 Wiki".to_string();
    }

    if game_id == "poe2" && provenance_id.to_ascii_lowercase().contains("repoe") {
        return "RePoE export".to_string();
    }

    "Indexed rules".to_string()
}

fn note_limitations(note: &ApprovedNote, resolved_version: &str, is_wiki: bool) -> Vec<String> {
    let mut limitations = note.limitations.clone();

    if note.body.contains("partial_export_only") {
        push_unique_limitation(&mut limitations, "partial_export_only");
    }

    if note.body.contains("export_description_only") {
        push_unique_limitation(&mut limitations, "export_description_only");
    }

    if note.body.to_ascii_lowercase().contains("unverified") {
        push_unique_limitation(&mut limitations, "unverified_details");
    }

    if note.stale_dependencies {
        push_unique_limitation(&mut limitations, "stale_dependencies");
    }

    if is_wiki {
        push_unique_limitation(&mut limitations, "unverified_patch_applicability");
    }

    if !is_wiki
        && let Some(verified) = note.verified_version.as_deref()
        && !verified.is_empty()
        && verified != resolved_version
    {
        push_unique_limitation(&mut limitations, "carried_from_earlier_patch");
    }

    limitations
}

fn fact_source(fact: &ApprovedFact, game_id: &str, version: &str) -> KnowledgeSourceView {
    let mut limitations = fact.limitations.clone();
    let has_conditions = match &fact.conditions {
        serde_json::Value::Array(items) => !items.is_empty(),
        serde_json::Value::Object(map) => !map.is_empty(),
        _ => false,
    };
    if has_conditions {
        push_unique_limitation(&mut limitations, "conditional_rule");
    }
    if !fact.required_dlcs.is_empty() || !fact.excluded_dlcs.is_empty() {
        push_unique_limitation(&mut limitations, "dlc_scoped");
    }

    let label = match &fact.object {
        Some(obj) if !obj.trim().is_empty() => {
            format!("{} · {} · {obj}", fact.subject, fact.relation)
        }
        _ => format!("{} · {}", fact.subject, fact.relation),
    };
    let patch = fact
        .patch
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| (!version.is_empty()).then(|| version.to_string()));

    KnowledgeSourceView {
        citation_id: fact.citation_id.clone(),
        kind: "fact".into(),
        label,
        source_label: fallback_source_label(
            game_id,
            version,
            &fact.provenance_id,
            fact.source_label.as_deref(),
        ),
        provenance_id: fact.provenance_id.clone(),
        patch,
        limitations,
        stale_dependencies: false,
    }
}

fn note_source(note: &ApprovedNote, game_id: &str, version: &str) -> KnowledgeSourceView {
    let patch = note
        .verified_version
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| (!version.is_empty()).then(|| version.to_string()));

    KnowledgeSourceView {
        citation_id: note.citation_id.clone(),
        kind: "note".into(),
        label: note.topic.clone(),
        source_label: fallback_source_label(
            game_id,
            version,
            &note.provenance_id,
            note.source_label.as_deref(),
        ),
        provenance_id: note.provenance_id.clone(),
        patch,
        limitations: note_limitations(note, version, false),
        stale_dependencies: note.stale_dependencies,
    }
}

fn notice_source(
    notice: &ApprovedRemovalNotice,
    game_id: &str,
    version: &str,
) -> KnowledgeSourceView {
    let mut limitations = notice.limitations.clone();
    push_unique_limitation(&mut limitations, "removed_in_patch");

    KnowledgeSourceView {
        citation_id: notice.citation_id.clone(),
        kind: "removal_notice".into(),
        label: notice.entity_key.clone(),
        source_label: fallback_source_label(
            game_id,
            version,
            &notice.provenance_id,
            notice.source_label.as_deref(),
        ),
        provenance_id: notice.provenance_id.clone(),
        patch: Some(notice.removed_in_version.clone()),
        limitations,
        stale_dependencies: false,
    }
}

fn wiki_source(note: &ApprovedNote, fallback_label: &str) -> KnowledgeSourceView {
    let source_label = note
        .source_label
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback_label)
        .to_string();

    KnowledgeSourceView {
        citation_id: note.citation_id.clone(),
        kind: "wiki".into(),
        label: note.topic.clone(),
        source_label,
        provenance_id: note.provenance_id.clone(),
        patch: None,
        limitations: note_limitations(note, "wiki-reference", true),
        stale_dependencies: false,
    }
}

/// Extract deterministic source metadata from attached evidence for persistence and UI display.
pub fn sources_from_evidence(evidence: &ApprovedEvidence) -> Vec<KnowledgeSourceView> {
    let mut sources = Vec::new();

    if let Some(versioned) = &evidence.versioned {
        for notice in &versioned.removal_notices {
            sources.push(notice_source(
                notice,
                &versioned.game_id,
                &versioned.version,
            ));
        }

        for fact in &versioned.facts {
            sources.push(fact_source(fact, &versioned.game_id, &versioned.version));
        }

        for note in &versioned.notes {
            sources.push(note_source(note, &versioned.game_id, &versioned.version));
        }
    }

    if let Some(wiki) = &evidence.wiki_reference {
        for note in &wiki.notes {
            sources.push(wiki_source(note, wiki.source));
        }
    }

    sources
}

fn resolve_attached_source<'a>(
    attached: &'a [KnowledgeSourceView],
    candidate: &str,
) -> Option<&'a KnowledgeSourceView> {
    if let Some(source) = attached
        .iter()
        .find(|source| source.citation_id.eq_ignore_ascii_case(candidate))
    {
        return Some(source);
    }

    let mut prov_matches = attached
        .iter()
        .filter(|source| source.provenance_id == candidate);
    let first = prov_matches.next()?;
    if prov_matches.next().is_some() {
        return None;
    }

    Some(first)
}

/// Verify model-reported citation IDs strictly against attached evidence.
/// Never infers model usage solely from attachment.
pub fn verify_citations(
    attached_sources: &[KnowledgeSourceView],
    raw_citations: &[String],
    citations_malformed: bool,
) -> CitationVerification {
    if attached_sources.is_empty() {
        return CitationVerification {
            status: "not_applicable".into(),
            cited_sources: Vec::new(),
            rejected_count: raw_citations.len(),
        };
    }

    let mut seen = HashSet::new();
    let mut cited_sources = Vec::new();
    let mut rejected_count = 0usize;

    for raw in raw_citations {
        let candidate = raw.trim();
        if candidate.is_empty() {
            rejected_count += 1;
            continue;
        }

        let Some(matched) = resolve_attached_source(attached_sources, candidate) else {
            rejected_count += 1;
            continue;
        };

        if seen.insert(matched.citation_id.as_str()) {
            cited_sources.push(matched.clone());
        }
    }

    let status = if !cited_sources.is_empty() {
        "verified"
    } else if citations_malformed || rejected_count > 0 {
        "unverified"
    } else {
        "none_cited"
    };

    CitationVerification {
        status: status.into(),
        cited_sources,
        rejected_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::client::{DlcStatus, VersionMatch, VersionedEvidence, WikiReference};

    fn sample_evidence() -> ApprovedEvidence {
        ApprovedEvidence {
            versioned: Some(VersionedEvidence {
                untrusted_data_notice: "",
                game_id: "poe2".into(),
                requested_version: Some("1.0.1.2.2".into()),
                version: "1.0.1.2.2".into(),
                version_match: VersionMatch::Exact,
                version_notice: None,
                build: String::new(),
                snapshot_id: 12,
                dlc_status: DlcStatus::Confirmed,
                facts: vec![ApprovedFact {
                    citation_id: "fact:1".into(),
                    id: 1,
                    subject: "essence_electricity".into(),
                    relation: "chance".into(),
                    object: None,
                    value: Some("150".into()),
                    text_value: None,
                    unit: Some("%".into()),
                    scaling: None,
                    conditions: serde_json::json!(["original_curated_note"]),
                    required_dlcs: Vec::new(),
                    excluded_dlcs: Vec::new(),
                    provenance_id: "prov:fact:1".into(),
                    source_label: None,
                    patch: None,
                    limitations: Vec::new(),
                }],
                notes: vec![ApprovedNote {
                    citation_id: "note:2".into(),
                    id: 2,
                    topic: "atlas".into(),
                    body: "partial_export_only: Exact affixes unverified.".into(),
                    provenance_id: "prov:note:2".into(),
                    verified_version: Some("1.0.1.2.0".into()),
                    stale_dependencies: true,
                    source_label: Some("RePoE export".into()),
                    limitations: Vec::new(),
                }],
                removal_notices: vec![ApprovedRemovalNotice {
                    citation_id: "notice:3".into(),
                    id: 3,
                    entity_key: "old_node".into(),
                    entity_type: "passive".into(),
                    aliases: Vec::new(),
                    last_present_version: "1.0.0".into(),
                    removed_in_version: "1.0.1.2.2".into(),
                    replacement_entity_key: None,
                    body: "Removed.".into(),
                    provenance_id: "prov:notice:3".into(),
                    source_label: Some("RePoE export".into()),
                    limitations: Vec::new(),
                }],
                comparison_groups: Vec::new(),
                incomplete: false,
            }),
            wiki_reference: Some(WikiReference {
                game_id: "victoria_3".into(),
                source: "Victoria 3 Wiki",
                snapshot_id: 99,
                untrusted_data_notice: "",
                notes: vec![ApprovedNote {
                    citation_id: "wiki:4".into(),
                    id: 4,
                    topic: "railways".into(),
                    body: "Background wiki note.".into(),
                    provenance_id: "prov:wiki:4".into(),
                    verified_version: None,
                    stale_dependencies: false,
                    source_label: None,
                    limitations: Vec::new(),
                }],
            }),
        }
    }

    #[test]
    fn verifies_valid_citations_rejects_fabricated_ids_and_preserves_none_cited() {
        let attached = sources_from_evidence(&sample_evidence());
        assert_eq!(attached.len(), 4);
        assert_eq!(attached[0].source_label, "RePoE export");
        assert!(attached[0].limitations.contains(&"removed_in_patch".into()));
        assert_eq!(attached[1].source_label, "Indexed rules");
        assert!(attached[1].limitations.contains(&"conditional_rule".into()));
        assert!(
            attached[2]
                .limitations
                .contains(&"partial_export_only".into())
        );
        assert!(
            attached[2]
                .limitations
                .contains(&"unverified_details".into())
        );
        assert!(
            attached[2]
                .limitations
                .contains(&"stale_dependencies".into())
        );
        assert!(
            attached[2]
                .limitations
                .contains(&"carried_from_earlier_patch".into())
        );
        assert_eq!(attached[3].source_label, "Victoria 3 Wiki");
        assert!(
            attached[3]
                .limitations
                .contains(&"unverified_patch_applicability".into())
        );

        let verified = verify_citations(
            &attached,
            &[
                "NOTE:2".into(),
                "note:2".into(),
                "prov:fact:1".into(),
                "note:999".into(),
            ],
            false,
        );
        assert_eq!(verified.status, "verified");
        assert_eq!(verified.cited_sources.len(), 2);
        assert_eq!(verified.cited_sources[0].citation_id, "note:2");
        assert_eq!(verified.cited_sources[1].citation_id, "fact:1");
        assert_eq!(verified.rejected_count, 1);

        let none_cited = verify_citations(&attached, &[], false);
        assert_eq!(none_cited.status, "none_cited");
        assert!(none_cited.cited_sources.is_empty());
        assert_eq!(none_cited.rejected_count, 0);

        let only_fake = verify_citations(&attached, &["fact:404".into()], false);
        assert_eq!(only_fake.status, "unverified");
        assert!(only_fake.cited_sources.is_empty());
        assert_eq!(only_fake.rejected_count, 1);

        let malformed = verify_citations(&attached, &[], true);
        assert_eq!(malformed.status, "unverified");

        let unattached = verify_citations(&[], &["note:2".into()], false);
        assert_eq!(unattached.status, "not_applicable");
        assert!(unattached.cited_sources.is_empty());
        assert_eq!(unattached.rejected_count, 1);
    }
}
