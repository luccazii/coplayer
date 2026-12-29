//! Local PoE2 boss & encounter guide resolver.
//! Reads digest-checked `encounters.json` from the local PoE2 data directory when present,
//! disambiguates shared boss variants (e.g., Act 1 vs Endgame Citadel), enforces campaign
//! spoiler boundaries, separates brief in-fight cues from detailed evidence, and adds
//! personal defense checks from Phase 4 character totals.
use crate::{
    game::poe2_comparison::CharacterTotalsInput, i18n::Locale, memory::CampaignKnowledgeSnapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

const MAX_ENCOUNTERS_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterGuideRequest {
    pub query: String,
    #[serde(default)]
    pub area_or_variant: Option<String>,
    #[serde(default)]
    pub current_act: Option<u8>,
    #[serde(default)]
    pub include_spoilers: bool,
    #[serde(default)]
    pub character_totals: Option<CharacterTotalsInput>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncounterGuideStatus {
    Ok,
    DisambiguationRequired,
    SpoilerHidden,
    UnreviewedMissingCue,
    InvalidatedAdvice,
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefInFightCueView {
    pub phase_name: String,
    pub attack_name: String,
    pub cue: String,
    pub response: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailedAttackView {
    pub attack_id: String,
    pub phase_name: String,
    pub attack_name: String,
    pub damage_type: String,
    pub delivery: String,
    pub long_explanation: String,
    pub confidence: String,
    pub invalidated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalidation_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterVariantOptionView {
    pub key: String,
    pub name: String,
    pub variant_label: String,
    pub scope: String,
    pub act: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterGuideReport {
    pub campaign_id: String,
    pub release_version: String,
    pub status: EncounterGuideStatus,
    pub query: String,
    pub encounter_key: Option<String>,
    pub encounter_name: Option<String>,
    pub variant_label: Option<String>,
    pub brief_in_fight: Vec<BriefInFightCueView>,
    pub detailed_evidence: Vec<DetailedAttackView>,
    pub build_defense_checks: Vec<String>,
    pub disambiguation_options: Vec<EncounterVariantOptionView>,
    pub linked_reward_id: Option<String>,
    pub exported_facts_summary: String,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EncountersSummaryFile {
    #[serde(default)]
    records: BTreeMap<String, EncounterRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EncounterAttackRecord {
    attack_id: String,
    name_en: String,
    name_pt: String,
    observable_cue_en: String,
    observable_cue_pt: String,
    damage_type: String,
    delivery: String,
    brief_response_en: String,
    brief_response_pt: String,
    long_explanation_en: String,
    long_explanation_pt: String,
    confidence: String,
    #[serde(default)]
    invalidated: bool,
    #[serde(default)]
    invalidation_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EncounterPhaseRecord {
    phase_id: String,
    name_en: String,
    name_pt: String,
    #[serde(default)]
    attacks: Vec<EncounterAttackRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EncounterRecord {
    key: String,
    name_en: String,
    name_pt: String,
    #[serde(default)]
    aliases_en: Vec<String>,
    #[serde(default)]
    aliases_pt: Vec<String>,
    #[serde(default)]
    variant_group: Option<String>,
    variant_label_en: String,
    variant_label_pt: String,
    scope: String,
    #[serde(default)]
    act: Option<u8>,
    area_source_id: String,
    area_name_en: String,
    area_name_pt: String,
    #[serde(default)]
    monster_metadata_ids: Vec<String>,
    #[serde(default)]
    linked_reward_id: Option<String>,
    review_status: String,
    source_revision: String,
    #[serde(default)]
    phases: Vec<EncounterPhaseRecord>,
    #[serde(default)]
    area_level_exported: Option<u32>,
    #[serde(default)]
    invalidated: bool,
    #[serde(default)]
    invalidation_reason: Option<String>,
}

fn poe2_data_dir() -> Option<PathBuf> {
    if let Some(root) = env::var_os("COPLAYER_POE2_DIR") {
        let path = PathBuf::from(root);
        if path.is_absolute() {
            return Some(path);
        }

        return None;
    }

    let home = env::var_os("HOME").map(PathBuf::from)?;
    let root = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("APPDATA")?)
    } else if let Some(dir) = env::var_os("XDG_DATA_HOME") {
        PathBuf::from(dir)
    } else {
        home.join(".local/share")
    };

    Some(root.join("Coplayer/poe2"))
}

fn sha256_prefixed(bytes: &[u8]) -> String {
    let mut out = String::from("sha256:");
    for b in Sha256::digest(bytes) {
        out.push_str(&format!("{b:02x}"));
    }

    out
}

fn load_encounters_from_path(
    path: &Path,
    expected_version: &str,
) -> Option<BTreeMap<String, EncounterRecord>> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_ENCOUNTERS_FILE_BYTES {
        return None;
    }

    let raw = fs::read(path).ok()?;
    let root: Value = serde_json::from_slice(&raw).ok()?;
    if root.get("schema_version").and_then(Value::as_u64) != Some(1)
        || root.get("game_id").and_then(Value::as_str) != Some("poe2")
        || root.get("version").and_then(Value::as_str) != Some(expected_version)
    {
        return None;
    }

    let expected_digest = root.get("digest").and_then(Value::as_str)?;
    let payload = json!({
        "area_bosses": root.get("area_bosses").cloned().unwrap_or(Value::Null),
        "records": root.get("records").cloned().unwrap_or(Value::Null),
    });
    let encoded = serde_json::to_vec(&payload).ok()?;
    if sha256_prefixed(&encoded) != expected_digest {
        return None;
    }

    let parsed: EncountersSummaryFile = serde_json::from_value(root).ok()?;

    Some(parsed.records)
}

fn infer_act_from_snapshot(snapshot: Option<&CampaignKnowledgeSnapshot>) -> Option<u8> {
    let snap = snapshot?;
    let records = snap.active_items.iter().chain(&snap.current_observations);

    for record in records {
        if record.concept == "in_game_date" || record.key.contains("act") {
            let text = record.display_value.to_lowercase();
            for act in (1..=6u8).rev() {
                if text.contains(&format!("act {act}")) || text.contains(&format!("ato {act}")) {
                    return Some(act);
                }
            }
        }
    }

    None
}

fn matches_record(record: &EncounterRecord, query_low: &str) -> bool {
    record.key.to_ascii_lowercase() == query_low
        || record.name_en.to_ascii_lowercase() == query_low
        || record.name_pt.to_ascii_lowercase() == query_low
        || record
            .aliases_en
            .iter()
            .chain(&record.aliases_pt)
            .any(|a| a.to_ascii_lowercase() == query_low)
        || record.name_en.to_ascii_lowercase().contains(query_low)
        || record.name_pt.to_ascii_lowercase().contains(query_low)
}

fn matches_hint(record: &EncounterRecord, hint_low: &str) -> bool {
    record.area_source_id.to_ascii_lowercase() == hint_low
        || record.area_name_en.to_ascii_lowercase().contains(hint_low)
        || record.area_name_pt.to_ascii_lowercase().contains(hint_low)
        || record
            .variant_label_en
            .to_ascii_lowercase()
            .contains(hint_low)
        || record
            .variant_label_pt
            .to_ascii_lowercase()
            .contains(hint_low)
        || record.scope.to_ascii_lowercase() == hint_low
}

fn defense_checks(
    attacks: &[&EncounterAttackRecord],
    totals: Option<&CharacterTotalsInput>,
    pt: bool,
) -> Vec<String> {
    let Some(t) = totals else {
        return Vec::new();
    };
    let mut checks = Vec::new();
    let mut seen = BTreeSet::new();

    for attack in attacks {
        let dmg = attack.damage_type.to_ascii_lowercase();
        if dmg.contains("cold")
            && let Some(r) = t.cold_res
            && r < 75.0
            && seen.insert("cold")
        {
            checks.push(if pt {
                format!("Sua Resistência a Frio está em {:.0}% (abaixo do cap de 75%) contra ataques de Frio deste chefe.", r)
            } else {
                format!("Your Cold Resistance is {:.0}% (below 75% cap) against this boss's Cold attacks.", r)
            });
        }
        if dmg.contains("fire")
            && let Some(r) = t.fire_res
            && r < 75.0
            && seen.insert("fire")
        {
            checks.push(if pt {
                format!("Sua Resistência a Fogo está em {:.0}% (abaixo do cap de 75%) contra ataques de Fogo deste chefe.", r)
            } else {
                format!("Your Fire Resistance is {:.0}% (below 75% cap) against this boss's Fire attacks.", r)
            });
        }
        if dmg.contains("chaos")
            && let Some(r) = t.chaos_res
            && r < 25.0
            && seen.insert("chaos")
        {
            checks.push(if pt {
                format!("Sua Resistência a Caos ({:.0}%) está baixa para os perigos de Caos deste encontro.", r)
            } else {
                format!("Your Chaos Resistance ({:.0}%) is low for this encounter's Chaos hazards.", r)
            });
        }
    }

    checks
}

fn resolve_with_records(
    campaign_id: &str,
    release_version: &str,
    records: &BTreeMap<String, EncounterRecord>,
    req: &EncounterGuideRequest,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    locale: Locale,
) -> EncounterGuideReport {
    let pt = matches!(locale, Locale::PtBr);
    let trimmed = req.query.trim();
    let query_low = trimmed.to_ascii_lowercase();
    let empty_report = |status: EncounterGuideStatus, note: String| EncounterGuideReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        status,
        query: trimmed.to_owned(),
        encounter_key: None,
        encounter_name: None,
        variant_label: None,
        brief_in_fight: Vec::new(),
        detailed_evidence: Vec::new(),
        build_defense_checks: Vec::new(),
        disambiguation_options: Vec::new(),
        linked_reward_id: None,
        exported_facts_summary: String::new(),
        note,
    };

    if query_low.is_empty() {
        return empty_report(
            EncounterGuideStatus::NotFound,
            if pt {
                "Informe o nome do chefe ou encontro.".into()
            } else {
                "Provide a boss or encounter name.".into()
            },
        );
    }

    let mut matches: Vec<&EncounterRecord> = records
        .values()
        .filter(|r| matches_record(r, &query_low))
        .collect();

    if let Some(hint) = req
        .area_or_variant
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let hint_low = hint.to_ascii_lowercase();
        let filtered: Vec<&EncounterRecord> = matches
            .iter()
            .copied()
            .filter(|r| matches_hint(r, &hint_low))
            .collect();
        if !filtered.is_empty() {
            matches = filtered;
        }
    }

    if matches.is_empty() {
        return empty_report(
            EncounterGuideStatus::NotFound,
            if pt {
                "Nenhum encontro revisado corresponde a esta consulta nesta versão.".into()
            } else {
                "No reviewed encounter matches this query for this release.".into()
            },
        );
    }

    if matches.len() > 1 {
        let options = matches
            .iter()
            .map(|r| EncounterVariantOptionView {
                key: r.key.clone(),
                name: if pt {
                    r.name_pt.clone()
                } else {
                    r.name_en.clone()
                },
                variant_label: if pt {
                    r.variant_label_pt.clone()
                } else {
                    r.variant_label_en.clone()
                },
                scope: r.scope.clone(),
                act: r.act,
            })
            .collect();

        let mut rep = empty_report(
            EncounterGuideStatus::DisambiguationRequired,
            if pt {
                "Múltiplas variantes compartilham este nome; informe o Ato ou a área (ex.: Ato 1 vs Endgame).".into()
            } else {
                "Multiple encounter variants share this name; specify the Act or area (e.g., Act 1 vs Endgame).".into()
            },
        );
        rep.disambiguation_options = options;

        return rep;
    }

    let record = matches[0];
    let name = if pt { &record.name_pt } else { &record.name_en };
    let variant_label = if pt {
        &record.variant_label_pt
    } else {
        &record.variant_label_en
    };
    let area_name = if pt {
        &record.area_name_pt
    } else {
        &record.area_name_en
    };

    let max_act = req
        .current_act
        .or_else(|| infer_act_from_snapshot(snapshot));
    if !req.include_spoilers
        && let Some(act_limit) = max_act
    {
        let future_campaign =
            record.scope == "campaign" && record.act.is_some_and(|a| a > act_limit);
        let hidden_endgame = record.scope == "endgame" && act_limit < 6;
        if future_campaign || hidden_endgame {
            let mut rep = empty_report(
                EncounterGuideStatus::SpoilerHidden,
                if pt {
                    format!(
                        "Encontro oculto pelo limite de spoilers do Ato {act_limit}. Defina includeSpoilers=true para exibir."
                    )
                } else {
                    format!(
                        "Encounter hidden by Act {act_limit} spoiler boundary. Set includeSpoilers=true to reveal it."
                    )
                },
            );
            rep.encounter_key = Some(record.key.clone());
            rep.encounter_name = Some(name.clone());
            rep.variant_label = Some(variant_label.clone());

            return rep;
        }
    }

    let exported_facts_summary = format!(
        "Area: {area_name} ({}), revision: {}, exported area level: {:?}, monster refs: {}.",
        record.area_source_id,
        record.source_revision,
        record.area_level_exported,
        record.monster_metadata_ids.len()
    );

    if record.invalidated {
        return EncounterGuideReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: EncounterGuideStatus::InvalidatedAdvice,
            query: trimmed.to_owned(),
            encounter_key: Some(record.key.clone()),
            encounter_name: Some(name.clone()),
            variant_label: Some(variant_label.clone()),
            brief_in_fight: Vec::new(),
            detailed_evidence: Vec::new(),
            build_defense_checks: Vec::new(),
            disambiguation_options: Vec::new(),
            linked_reward_id: record.linked_reward_id.clone(),
            exported_facts_summary,
            note: record.invalidation_reason.clone().unwrap_or_else(|| {
                "Encounter source changed upstream; tactical advice withheld pending review.".into()
            }),
        };
    }

    let all_attacks: Vec<(&str, &EncounterAttackRecord)> = record
        .phases
        .iter()
        .flat_map(|p| {
            let phase_name = if pt {
                p.name_pt.as_str()
            } else {
                p.name_en.as_str()
            };
            p.attacks.iter().map(move |a| (phase_name, a))
        })
        .collect();

    if record.review_status != "reviewed" || all_attacks.is_empty() {
        return EncounterGuideReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: EncounterGuideStatus::UnreviewedMissingCue,
            query: trimmed.to_owned(),
            encounter_key: Some(record.key.clone()),
            encounter_name: Some(name.clone()),
            variant_label: Some(variant_label.clone()),
            brief_in_fight: Vec::new(),
            detailed_evidence: Vec::new(),
            build_defense_checks: Vec::new(),
            disambiguation_options: Vec::new(),
            linked_reward_id: record.linked_reward_id.clone(),
            exported_facts_summary,
            note: if pt {
                "Sem cues revisados para este encontro; retornando apenas fatos exportados sem inventar tempos de ataque.".into()
            } else {
                "No reviewed attack cues exist yet; returning only exported facts without inferring attack timings.".into()
            },
        };
    }

    let mut brief_in_fight = Vec::new();
    let mut detailed_evidence = Vec::new();
    let mut valid_attacks = Vec::new();
    let mut any_invalidated = false;

    for (phase_name, attack) in all_attacks {
        let attack_name = if pt { &attack.name_pt } else { &attack.name_en };
        if attack.invalidated {
            any_invalidated = true;
        } else {
            valid_attacks.push(attack);
            brief_in_fight.push(BriefInFightCueView {
                phase_name: phase_name.to_owned(),
                attack_name: attack_name.clone(),
                cue: if pt {
                    attack.observable_cue_pt.clone()
                } else {
                    attack.observable_cue_en.clone()
                },
                response: if pt {
                    attack.brief_response_pt.clone()
                } else {
                    attack.brief_response_en.clone()
                },
            });
        }

        detailed_evidence.push(DetailedAttackView {
            attack_id: attack.attack_id.clone(),
            phase_name: phase_name.to_owned(),
            attack_name: attack_name.clone(),
            damage_type: attack.damage_type.clone(),
            delivery: attack.delivery.clone(),
            long_explanation: if attack.invalidated {
                attack
                    .invalidation_reason
                    .clone()
                    .unwrap_or_else(|| "Attack changed upstream; advice withheld.".into())
            } else if pt {
                attack.long_explanation_pt.clone()
            } else {
                attack.long_explanation_en.clone()
            },
            confidence: attack.confidence.clone(),
            invalidated: attack.invalidated,
            invalidation_reason: attack.invalidation_reason.clone(),
        });
    }

    let build_defense_checks = defense_checks(&valid_attacks, req.character_totals.as_ref(), pt);
    let status = if brief_in_fight.is_empty() && any_invalidated {
        EncounterGuideStatus::InvalidatedAdvice
    } else {
        EncounterGuideStatus::Ok
    };

    EncounterGuideReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        status,
        query: trimmed.to_owned(),
        encounter_key: Some(record.key.clone()),
        encounter_name: Some(name.clone()),
        variant_label: Some(variant_label.clone()),
        brief_in_fight,
        detailed_evidence,
        build_defense_checks,
        disambiguation_options: Vec::new(),
        linked_reward_id: record.linked_reward_id.clone(),
        exported_facts_summary,
        note: if pt {
            "Cues rápidos para combate separados da explicação completa e dos fatos exportados."
                .into()
        } else {
            "Brief in-fight cues separated from detailed explanation and exported facts.".into()
        },
    }
}

pub fn query_encounter_guide(
    campaign_id: &str,
    release_version: &str,
    req: &EncounterGuideRequest,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    locale: Locale,
) -> EncounterGuideReport {
    let records = poe2_data_dir()
        .and_then(|dir| {
            load_encounters_from_path(
                &dir.join(release_version).join("encounters.json"),
                release_version,
            )
        })
        .unwrap_or_default();

    resolve_with_records(
        campaign_id,
        release_version,
        &records,
        req,
        snapshot,
        locale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_records() -> BTreeMap<String, EncounterRecord> {
        let raw = r#"{
            "count_geonor_act1": {
                "key": "count_geonor_act1",
                "name_en": "Count Geonor, the Putrid Wolf",
                "name_pt": "Conde Geonor, o Lobo Pútrido",
                "aliases_en": ["Count Geonor"],
                "aliases_pt": ["Conde Geonor"],
                "variant_group": "count_geonor",
                "variant_label_en": "Act 1 — Ogham Manor",
                "variant_label_pt": "Ato 1 — Mansão Ogham",
                "scope": "campaign",
                "act": 1,
                "area_source_id": "G1_15",
                "area_name_en": "Ogham Manor",
                "area_name_pt": "Mansão Ogham",
                "monster_metadata_ids": ["Metadata/Monsters/Baron/BaronBossHumanForm"],
                "review_status": "reviewed",
                "source_revision": "1.0.1.2.2",
                "phases": [{
                    "phase_id": "p1",
                    "name_en": "Phase 1",
                    "name_pt": "Fase 1",
                    "attacks": [{
                        "attack_id": "ice_slam",
                        "name_en": "Ice Slam",
                        "name_pt": "Golpe Gélido",
                        "observable_cue_en": "Frost swirls on blade.",
                        "observable_cue_pt": "Gelo gira na lâmina.",
                        "damage_type": "Cold",
                        "delivery": "hit",
                        "brief_response_en": "Roll sideways.",
                        "brief_response_pt": "Role para o lado.",
                        "long_explanation_en": "Long Cold explanation.",
                        "long_explanation_pt": "Explicação longa de Frio.",
                        "confidence": "reviewed_observation"
                    }]
                }]
            },
            "count_geonor_citadel": {
                "key": "count_geonor_citadel",
                "name_en": "Count Geonor (The Iron Citadel)",
                "name_pt": "Conde Geonor (A Cidadela de Ferro)",
                "aliases_en": ["Count Geonor"],
                "aliases_pt": ["Conde Geonor"],
                "variant_group": "count_geonor",
                "variant_label_en": "Endgame — The Iron Citadel",
                "variant_label_pt": "Endgame — A Cidadela de Ferro",
                "scope": "endgame",
                "act": null,
                "area_source_id": "MapUberBoss_IronCitadel",
                "area_name_en": "The Iron Citadel",
                "area_name_pt": "A Cidadela de Ferro",
                "monster_metadata_ids": ["Metadata/Monsters/Baron/BaronBossHumanFormMap"],
                "review_status": "reviewed",
                "source_revision": "1.0.1.2.2",
                "phases": [{
                    "phase_id": "p_cit",
                    "name_en": "Citadel Phase",
                    "name_pt": "Fase Cidadela",
                    "attacks": [{
                        "attack_id": "beams",
                        "name_en": "Beams",
                        "name_pt": "Raios",
                        "observable_cue_en": "Pillars lock on.",
                        "observable_cue_pt": "Pilares travam.",
                        "damage_type": "Cold",
                        "delivery": "hit",
                        "brief_response_en": "Move in an arc.",
                        "brief_response_pt": "Mova-se em arco.",
                        "long_explanation_en": "Citadel long.",
                        "long_explanation_pt": "Cidadela longo.",
                        "confidence": "reviewed_observation",
                        "invalidated": true,
                        "invalidation_reason": "Attack changed upstream."
                    }]
                }]
            },
            "rathbreaker": {
                "key": "rathbreaker",
                "name_en": "Rathbreaker",
                "name_pt": "Quebra-Rath",
                "aliases_en": ["Rathbreaker"],
                "aliases_pt": ["Quebra-Rath"],
                "variant_label_en": "Act 2 — Vastiri Outskirts",
                "variant_label_pt": "Ato 2 — Arredores de Vastiri",
                "scope": "campaign",
                "act": 2,
                "area_source_id": "G2_1",
                "area_name_en": "Vastiri Outskirts",
                "area_name_pt": "Arredores de Vastiri",
                "monster_metadata_ids": ["Metadata/Monsters/HyenaMonster/RathbreakerBoss"],
                "review_status": "pending_review",
                "source_revision": "1.0.1.2.2",
                "phases": []
            }
        }"#;

        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn resolves_bilingual_cues_disambiguates_variants_enforces_spoilers_and_checks_defenses() {
        let records = sample_records();

        let ambig = resolve_with_records(
            "camp",
            "1.0.1.2.2",
            &records,
            &EncounterGuideRequest {
                query: "Count Geonor".into(),
                include_spoilers: true,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(ambig.status, EncounterGuideStatus::DisambiguationRequired);
        assert_eq!(ambig.disambiguation_options.len(), 2);

        let act1_pt = resolve_with_records(
            "camp",
            "1.0.1.2.2",
            &records,
            &EncounterGuideRequest {
                query: "Conde Geonor".into(),
                area_or_variant: Some("Mansão Ogham".into()),
                current_act: Some(1),
                include_spoilers: false,
                character_totals: Some(CharacterTotalsInput {
                    cold_res: Some(45.0),
                    ..Default::default()
                }),
            },
            None,
            Locale::PtBr,
        );
        assert_eq!(act1_pt.status, EncounterGuideStatus::Ok);
        assert_eq!(act1_pt.brief_in_fight[0].response, "Role para o lado.");
        assert_eq!(act1_pt.build_defense_checks.len(), 1);

        let spoiler = resolve_with_records(
            "camp",
            "1.0.1.2.2",
            &records,
            &EncounterGuideRequest {
                query: "Rathbreaker".into(),
                current_act: Some(1),
                include_spoilers: false,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(spoiler.status, EncounterGuideStatus::SpoilerHidden);

        let missing = resolve_with_records(
            "camp",
            "1.0.1.2.2",
            &records,
            &EncounterGuideRequest {
                query: "Rathbreaker".into(),
                current_act: Some(2),
                include_spoilers: false,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(missing.status, EncounterGuideStatus::UnreviewedMissingCue);
        assert!(missing.brief_in_fight.is_empty());

        let invalidated = resolve_with_records(
            "camp",
            "1.0.1.2.2",
            &records,
            &EncounterGuideRequest {
                query: "Count Geonor".into(),
                area_or_variant: Some("Iron Citadel".into()),
                include_spoilers: true,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(invalidated.status, EncounterGuideStatus::InvalidatedAdvice);
        assert!(invalidated.brief_in_fight.is_empty());
    }
}
