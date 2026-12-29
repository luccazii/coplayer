//! Local PoE2 campaign permanent-reward checklist derived strictly from confirmed
//! campaign memory. Keeps future acts hidden by default, never transfers rewards across
//! mismatched releases, and never sends player progress to the knowledge service.
use crate::{
    i18n::Locale,
    memory::{CampaignKnowledgeSnapshot, MemoryRecordView},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecklistStatus {
    Visited,
    Defeated,
    Completed,
    Claimed,
    ExcludedByChoice,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActCoverage {
    Reviewed,
    Partial,
    Unreviewed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardDefinition {
    pub id: String,
    pub release_version: String,
    pub act: u8,
    pub area_key: String,
    pub area_name_en: String,
    pub area_name_pt: String,
    pub encounter_key: String,
    pub encounter_name_en: String,
    pub encounter_name_pt: String,
    pub reward_key: String,
    pub reward_summary_en: String,
    pub reward_summary_pt: String,
    pub claim_step_en: String,
    pub claim_step_pt: String,
    pub choice_group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecklistItemView {
    pub id: String,
    pub act: u8,
    pub area_key: String,
    pub area_name: String,
    pub encounter_key: String,
    pub encounter_name: String,
    pub reward_key: String,
    pub reward_summary: String,
    pub status: ChecklistStatus,
    pub choice_group: Option<String>,
    pub next_step: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignChecklistReport {
    pub campaign_id: String,
    pub release_version: String,
    pub current_act: u8,
    pub include_future_acts: bool,
    pub hidden_future_acts_count: usize,
    pub act_coverage: ActCoverage,
    pub items: Vec<ChecklistItemView>,
    pub coverage_gaps: Vec<String>,
}

/// Verified Act 1 pilot permanent rewards bound strictly to release 1.0.0.
/// Never transfer these definitions to another release without independent evidence.
pub fn pilot_reward_definitions() -> Vec<RewardDefinition> {
    vec![
        RewardDefinition {
            id: "act1_clearfell_beira_cold_res".into(),
            release_version: "1.0.0".into(),
            act: 1,
            area_key: "clearfell".into(),
            area_name_en: "Clearfell".into(),
            area_name_pt: "Clearfell".into(),
            encounter_key: "beira".into(),
            encounter_name_en: "Beira of the Rotten Pack".into(),
            encounter_name_pt: "Beira da Matilha Podre".into(),
            reward_key: "cold_resistance".into(),
            reward_summary_en: "+10% Cold Resistance".into(),
            reward_summary_pt: "+10% de Resistência a Frio".into(),
            claim_step_en: "Defeat Beira of the Rotten Pack in Clearfell and use the Head of the Winter Wolf.".into(),
            claim_step_pt: "Derrote Beira da Matilha Podre em Clearfell e use a Cabeça do Lobo Invernal (Head of the Winter Wolf).".into(),
            choice_group: None,
        },
        RewardDefinition {
            id: "act1_freythorn_king_spirit".into(),
            release_version: "1.0.0".into(),
            act: 1,
            area_key: "freythorn".into(),
            area_name_en: "Freythorn".into(),
            area_name_pt: "Freythorn".into(),
            encounter_key: "king_in_the_mists".into(),
            encounter_name_en: "The King in the Mists".into(),
            encounter_name_pt: "O Rei nas Brumas".into(),
            reward_key: "spirit".into(),
            reward_summary_en: "+30 Maximum Spirit".into(),
            reward_summary_pt: "+30 de Espírito Máximo".into(),
            claim_step_en: "Complete the rituals in Freythorn, defeat The King in the Mists, and use the Gembloom Skull.".into(),
            claim_step_pt: "Complete os rituais em Freythorn, derrote O Rei nas Brumas e use o Crânio Florescência de Gema (Gembloom Skull).".into(),
            choice_group: None,
        },
        RewardDefinition {
            id: "act1_hunting_grounds_crowbell_passives".into(),
            release_version: "1.0.0".into(),
            act: 1,
            area_key: "hunting_grounds".into(),
            area_name_en: "Hunting Grounds".into(),
            area_name_pt: "Campos de Caça".into(),
            encounter_key: "crowbell".into(),
            encounter_name_en: "The Crowbell".into(),
            encounter_name_pt: "O Sinorvo".into(),
            reward_key: "passive_skill_points".into(),
            reward_summary_en: "+2 Weapon Set Passive Skill Points".into(),
            reward_summary_pt: "+2 Pontos de Passiva de Conjunto de Armas".into(),
            claim_step_en: "Defeat The Crowbell in Hunting Grounds and use the Book of Specialisation.".into(),
            claim_step_pt: "Derrote O Sinorvo em Campos de Caça e use o Livro de Especialização (Book of Specialisation).".into(),
            choice_group: None,
        },
    ]
}

fn infer_act_from_memory(snapshot: &CampaignKnowledgeSnapshot) -> Option<u8> {
    let records = snapshot
        .active_items
        .iter()
        .chain(&snapshot.current_observations);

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

fn confirmed_records<'a>(
    snapshot: &'a CampaignKnowledgeSnapshot,
    release_version: &str,
) -> Vec<&'a MemoryRecordView> {
    snapshot
        .active_items
        .iter()
        .chain(&snapshot.current_observations)
        .filter(|r| {
            r.status == "confirmed"
                && !r.provenance.is_stale
                && r.provenance.configuration_matches_current
                && r.provenance.game_version == release_version
        })
        .collect()
}

fn record_matches_target(record: &MemoryRecordView, target: &str) -> bool {
    let needle = target.to_lowercase();

    record.key.to_lowercase() == needle
        || record.key.to_lowercase().ends_with(&format!("_{needle}"))
        || record.display_value.to_lowercase().contains(&needle)
}

fn classify_record_state(
    record: &MemoryRecordView,
    def: &RewardDefinition,
) -> Option<ChecklistStatus> {
    let concept = record.concept.to_lowercase();
    let val = record.display_value.to_lowercase();

    let is_claim = concept.contains("reward_claimed")
        || concept.contains("claimed")
        || val.contains("claimed")
        || val.contains("resgatad")
        || val.contains("usado")
        || val.contains("consumed");
    if is_claim
        && (record_matches_target(record, &def.id)
            || record_matches_target(record, &def.reward_key)
            || record_matches_target(record, &def.encounter_key))
    {
        return Some(ChecklistStatus::Claimed);
    }

    let is_completed =
        concept.contains("completed") || val.contains("completed") || val.contains("conclu");
    if is_completed
        && (record_matches_target(record, &def.id)
            || record_matches_target(record, &def.encounter_key))
    {
        return Some(ChecklistStatus::Completed);
    }

    let is_defeated =
        concept.contains("defeated") || val.contains("defeated") || val.contains("derrotad");
    if is_defeated && record_matches_target(record, &def.encounter_key) {
        return Some(ChecklistStatus::Defeated);
    }

    let is_visited =
        concept.contains("visited") || val.contains("visited") || val.contains("visitad");
    if is_visited && record_matches_target(record, &def.area_key) {
        return Some(ChecklistStatus::Visited);
    }

    None
}

fn status_rank(status: ChecklistStatus) -> u8 {
    match status {
        ChecklistStatus::Unknown => 0,
        ChecklistStatus::Visited => 1,
        ChecklistStatus::Defeated => 2,
        ChecklistStatus::Completed => 3,
        ChecklistStatus::Claimed => 4,
        ChecklistStatus::ExcludedByChoice => 5,
    }
}

pub fn build_checklist(
    campaign_id: &str,
    release_version: &str,
    snapshot: &CampaignKnowledgeSnapshot,
    requested_act: Option<u8>,
    include_future_acts: bool,
    locale: Locale,
) -> CampaignChecklistReport {
    let definitions = pilot_reward_definitions();

    evaluate_with_definitions(
        campaign_id,
        release_version,
        snapshot,
        &definitions,
        requested_act,
        include_future_acts,
        locale,
    )
}

pub fn evaluate_with_definitions(
    campaign_id: &str,
    release_version: &str,
    snapshot: &CampaignKnowledgeSnapshot,
    definitions: &[RewardDefinition],
    requested_act: Option<u8>,
    include_future_acts: bool,
    locale: Locale,
) -> CampaignChecklistReport {
    let mut coverage_gaps = Vec::new();
    let inferred = infer_act_from_memory(snapshot);
    let current_act = requested_act.or(inferred).unwrap_or_else(|| {
        coverage_gaps.push(match locale {
            Locale::En => {
                "Current act is unconfirmed; defaulting to Act 1 to avoid spoilers.".into()
            }
            Locale::PtBr => {
                "Ato atual não confirmado; usando Ato 1 por padrão para evitar spoilers.".into()
            }
        });

        1
    });

    let matching_release: Vec<&RewardDefinition> = definitions
        .iter()
        .filter(|def| def.release_version == release_version)
        .collect();

    if matching_release.is_empty() {
        coverage_gaps.push(match locale {
            Locale::En => format!(
                "No verified permanent-reward checklist exists for PoE2 release {release_version}. Rewards from other releases are not carried over."
            ),
            Locale::PtBr => format!(
                "Nenhum checklist verificado de bônus permanentes existe para a versão {release_version} do PoE2. Recompensas de outras versões não são herdadas."
            ),
        });

        return CampaignChecklistReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            current_act,
            include_future_acts,
            hidden_future_acts_count: 0,
            act_coverage: ActCoverage::Unreviewed,
            items: Vec::new(),
            coverage_gaps,
        };
    }

    let records = confirmed_records(snapshot, release_version);
    let mut status_by_id = BTreeMap::<&str, ChecklistStatus>::new();
    let mut claimed_groups = BTreeSet::<&str>::new();

    for def in &matching_release {
        let mut best = ChecklistStatus::Unknown;
        for record in &records {
            if let Some(candidate) = classify_record_state(record, def)
                && status_rank(candidate) > status_rank(best)
            {
                best = candidate;
            }
        }

        if best == ChecklistStatus::Claimed
            && let Some(group) = def.choice_group.as_deref()
        {
            claimed_groups.insert(group);
        }
        status_by_id.insert(def.id.as_str(), best);
    }

    // Selecting an exclusive reward suppresses incompatible alternatives in the same choice group.
    for def in &matching_release {
        if let Some(group) = def.choice_group.as_deref()
            && claimed_groups.contains(group)
            && status_by_id[def.id.as_str()] != ChecklistStatus::Claimed
        {
            status_by_id.insert(def.id.as_str(), ChecklistStatus::ExcludedByChoice);
        }
    }

    let mut hidden_future_acts = BTreeSet::new();
    let mut items = Vec::new();
    let mut visible_acts_present = BTreeSet::new();

    for def in &matching_release {
        if !include_future_acts && def.act > current_act {
            hidden_future_acts.insert(def.act);
            continue;
        }
        visible_acts_present.insert(def.act);

        let status = status_by_id[def.id.as_str()];
        let claim_step = match locale {
            Locale::En => &def.claim_step_en,
            Locale::PtBr => &def.claim_step_pt,
        };
        let next_step = match status {
            ChecklistStatus::Claimed | ChecklistStatus::ExcludedByChoice => None,
            ChecklistStatus::Visited => Some(match locale {
                Locale::En => {
                    format!("Area visited, but reward not confirmed claimed. Check: {claim_step}")
                }
                Locale::PtBr => format!(
                    "Área visitada, mas o bônus ainda não foi confirmado como resgatado. Verifique: {claim_step}"
                ),
            }),
            ChecklistStatus::Defeated | ChecklistStatus::Completed => Some(match locale {
                Locale::En => format!(
                    "Encounter completed; confirm whether the reward item was used: {claim_step}"
                ),
                Locale::PtBr => format!(
                    "Encontro concluído; confirme se o item de recompensa foi usado: {claim_step}"
                ),
            }),
            ChecklistStatus::Unknown => Some(claim_step.clone()),
        };

        items.push(ChecklistItemView {
            id: def.id.clone(),
            act: def.act,
            area_key: def.area_key.clone(),
            area_name: match locale {
                Locale::En => def.area_name_en.clone(),
                Locale::PtBr => def.area_name_pt.clone(),
            },
            encounter_key: def.encounter_key.clone(),
            encounter_name: match locale {
                Locale::En => def.encounter_name_en.clone(),
                Locale::PtBr => def.encounter_name_pt.clone(),
            },
            reward_key: def.reward_key.clone(),
            reward_summary: match locale {
                Locale::En => def.reward_summary_en.clone(),
                Locale::PtBr => def.reward_summary_pt.clone(),
            },
            status,
            choice_group: def.choice_group.clone(),
            next_step,
        });
    }

    let act_coverage = if !visible_acts_present.contains(&current_act) {
        coverage_gaps.push(match locale {
            Locale::En => format!("Act {current_act} has no verified permanent-reward records for release {release_version}."),
            Locale::PtBr => format!("O Ato {current_act} não possui registros verificados de bônus permanentes para a versão {release_version}."),
        });
        ActCoverage::Unreviewed
    } else if current_act == 1 && release_version == "1.0.0" {
        coverage_gaps.push(match locale {
            Locale::En => "Act 1 coverage is partial (pilot covers Clearfell, Freythorn and Hunting Grounds; remaining bonuses pending verification).".into(),
            Locale::PtBr => "A cobertura do Ato 1 é parcial (o piloto cobre Clearfell, Freythorn e Campos de Caça; demais bônus pendentes de verificação).".into(),
        });
        ActCoverage::Partial
    } else {
        ActCoverage::Reviewed
    };

    CampaignChecklistReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        current_act,
        include_future_acts,
        hidden_future_acts_count: hidden_future_acts.len(),
        act_coverage,
        items,
        coverage_gaps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryProvenance;
    use serde_json::json;

    fn make_record(concept: &str, key: &str, value: &str, version: &str) -> MemoryRecordView {
        MemoryRecordView {
            id: format!("rec_{key}"),
            target_kind: "observation".into(),
            concept: concept.into(),
            key: key.into(),
            label: key.into(),
            display_value: value.into(),
            raw_value: json!(value),
            value_type: "string".into(),
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            status: "confirmed".into(),
            provenance: MemoryProvenance {
                source_kind: "player_message".into(),
                evidence_source: "chat".into(),
                evidence_id: None,
                observed_at_ms: 1000,
                observed_in_game_date: None,
                configuration_id: "cfg_1".into(),
                game_version: version.into(),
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
    fn visiting_freythorn_never_marks_spirit_reward_claimed_and_mismatched_release_stays_empty() {
        let snapshot = CampaignKnowledgeSnapshot {
            active_items: vec![make_record(
                "poe2_area_visited",
                "freythorn",
                "visited",
                "1.0.0",
            )],
            ..Default::default()
        };

        let report = build_checklist("camp_a", "1.0.0", &snapshot, Some(1), false, Locale::PtBr);
        assert_eq!(report.act_coverage, ActCoverage::Partial);
        let freythorn = report
            .items
            .iter()
            .find(|item| item.area_key == "freythorn")
            .unwrap();
        assert_eq!(freythorn.status, ChecklistStatus::Visited);
        assert!(freythorn.next_step.is_some());

        // Mismatched release 1.0.1.2.2 cannot inherit 1.0.0 pilot rewards.
        let mismatch =
            build_checklist("camp_a", "1.0.1.2.2", &snapshot, Some(1), false, Locale::En);
        assert_eq!(mismatch.act_coverage, ActCoverage::Unreviewed);
        assert!(mismatch.items.is_empty());
    }

    #[test]
    fn exclusive_choice_suppresses_alternatives_spoilers_stay_hidden_and_campaigns_stay_isolated() {
        let mut defs = pilot_reward_definitions();
        defs.push(RewardDefinition {
            id: "act2_choice_a".into(),
            release_version: "1.0.0".into(),
            act: 2,
            area_key: "valley".into(),
            area_name_en: "Valley".into(),
            area_name_pt: "Vale".into(),
            encounter_key: "altar".into(),
            encounter_name_en: "Altar".into(),
            encounter_name_pt: "Altar".into(),
            reward_key: "charm_bonus".into(),
            reward_summary_en: "Charm bonus".into(),
            reward_summary_pt: "Bônus de Amuleto".into(),
            claim_step_en: "Choose option A.".into(),
            claim_step_pt: "Escolha a opção A.".into(),
            choice_group: Some("valley_altar".into()),
        });
        defs.push(RewardDefinition {
            id: "act2_choice_b".into(),
            release_version: "1.0.0".into(),
            act: 2,
            area_key: "valley".into(),
            area_name_en: "Valley".into(),
            area_name_pt: "Vale".into(),
            encounter_key: "altar".into(),
            encounter_name_en: "Altar".into(),
            encounter_name_pt: "Altar".into(),
            reward_key: "mana_bonus".into(),
            reward_summary_en: "Mana bonus".into(),
            reward_summary_pt: "Bônus de Mana".into(),
            claim_step_en: "Choose option B.".into(),
            claim_step_pt: "Escolha a opção B.".into(),
            choice_group: Some("valley_altar".into()),
        });

        let camp_a = CampaignKnowledgeSnapshot {
            active_items: vec![make_record(
                "poe2_reward_claimed",
                "act2_choice_a",
                "claimed",
                "1.0.0",
            )],
            ..Default::default()
        };
        let camp_b = CampaignKnowledgeSnapshot::default();

        // Act 1 hides Act 2 by default (spoiler boundary).
        let act1_view = evaluate_with_definitions(
            "camp_a",
            "1.0.0",
            &camp_a,
            &defs,
            Some(1),
            false,
            Locale::En,
        );
        assert_eq!(act1_view.hidden_future_acts_count, 1);
        assert!(act1_view.items.iter().all(|i| i.act == 1));

        // Act 2 shows choice A Claimed and choice B ExcludedByChoice in camp_a,
        // while camp_b on the same release remains Unknown.
        let act2_a = evaluate_with_definitions(
            "camp_a",
            "1.0.0",
            &camp_a,
            &defs,
            Some(2),
            false,
            Locale::En,
        );
        let choice_a = act2_a
            .items
            .iter()
            .find(|i| i.id == "act2_choice_a")
            .unwrap();
        let choice_b = act2_a
            .items
            .iter()
            .find(|i| i.id == "act2_choice_b")
            .unwrap();
        assert_eq!(choice_a.status, ChecklistStatus::Claimed);
        assert_eq!(choice_b.status, ChecklistStatus::ExcludedByChoice);

        let act2_b = evaluate_with_definitions(
            "camp_b",
            "1.0.0",
            &camp_b,
            &defs,
            Some(2),
            false,
            Locale::En,
        );
        assert!(
            act2_b
                .items
                .iter()
                .all(|i| i.status == ChecklistStatus::Unknown)
        );
    }
}
