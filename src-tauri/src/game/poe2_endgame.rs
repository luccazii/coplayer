//! Local PoE2 Atlas route planner and map-modifier hazard analyzer.
//! Reads digest-checked `endgame.json` from the local PoE2 data directory when present;
//! never sends pasted waystone lines, Atlas allocations or player defenses to `/v1/search`.
use crate::{game::poe2_comparison::CharacterTotalsInput, i18n::Locale};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    env, fs,
    path::{Path, PathBuf},
};

const MAX_ENDGAME_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHazardRequest {
    pub map_text: String,
    #[serde(default)]
    pub character_totals: Option<CharacterTotalsInput>,
    #[serde(default)]
    pub relies_on_recovery: bool,
    #[serde(default)]
    pub relies_on_evasion: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapHazardSeverity {
    High,
    Moderate,
    Conditional,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHazardItem {
    pub raw_line: String,
    pub category: String,
    pub threatening_effect: String,
    pub affected_defence: String,
    pub reason: String,
    pub mitigation_check: String,
    pub severity: MapHazardSeverity,
    pub conditional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompoundMapWarning {
    pub categories: Vec<String>,
    pub summary: String,
    pub mitigation_check: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHazardReport {
    pub campaign_id: String,
    pub release_version: String,
    pub build_known: bool,
    pub hazards: Vec<MapHazardItem>,
    pub compound_warnings: Vec<CompoundMapWarning>,
    pub unrecognized_lines: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasRouteRequest {
    #[serde(default = "default_atlas_tree_id")]
    pub tree_id: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub allocated: Vec<String>,
    #[serde(default)]
    pub available_points: u32,
    #[serde(default)]
    pub subtree: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub allocation_rules_incomplete: bool,
}

fn default_atlas_tree_id() -> String {
    "atlas".into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtlasRouteStatus {
    Ok,
    UnavailableTree,
    ModeClarificationRequired,
    AdjacentOnly,
    CatalogUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReachableAtlasNodeView {
    pub key: String,
    pub name: String,
    pub subtree: String,
    pub is_keystone: bool,
    pub point_cost: u32,
    pub path_keys: Vec<String>,
    pub path_names: Vec<String>,
    pub effects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedAtlasChoiceView {
    pub key: String,
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasRouteReport {
    pub campaign_id: String,
    pub release_version: String,
    pub status: AtlasRouteStatus,
    pub tree_id: String,
    pub mode: Option<String>,
    pub available_points: u32,
    pub reachable: Vec<ReachableAtlasNodeView>,
    pub blocked_choices: Vec<BlockedAtlasChoiceView>,
    pub missing_prerequisites: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EndgameSummaryFile {
    #[serde(default)]
    tree_audits: Vec<EndgameTreeAuditRecord>,
    #[serde(default)]
    trees: BTreeMap<String, AtlasTreeRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EndgameTreeAuditRecord {
    tree_id: String,
    file: String,
    availability: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct AtlasTreeRecord {
    title: String,
    mode: String,
    availability: String,
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    nodes: BTreeMap<String, AtlasNodeRecord>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct AtlasNodeRecord {
    key: String,
    #[serde(default)]
    source_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    aliases: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    subtree: String,
    #[serde(default)]
    is_root: bool,
    #[serde(default)]
    is_notable: bool,
    #[serde(default)]
    is_keystone: bool,
    #[serde(default)]
    is_free: bool,
    #[serde(default)]
    adjacent: Vec<String>,
    #[serde(default)]
    variants: Vec<String>,
    #[serde(default)]
    effects: Vec<String>,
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

fn load_endgame_from_path(path: &Path, expected_version: &str) -> Option<EndgameSummaryFile> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_ENDGAME_FILE_BYTES {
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
        "tree_audits": root.get("tree_audits").cloned().unwrap_or(Value::Null),
        "trees": root.get("trees").cloned().unwrap_or(Value::Null),
        "waystones": root.get("waystones").cloned().unwrap_or(Value::Null),
        "tablets": root.get("tablets").cloned().unwrap_or(Value::Null),
        "pinnacle_keys": root.get("pinnacle_keys").cloned().unwrap_or(Value::Null),
        "areas": root.get("areas").cloned().unwrap_or(Value::Null),
        "map_mods": root.get("map_mods").cloned().unwrap_or(Value::Null),
    });
    let encoded = serde_json::to_vec(&payload).ok()?;
    if sha256_prefixed(&encoded) != expected_digest {
        return None;
    }

    serde_json::from_value(root).ok()
}

fn load_endgame_summary(release_version: &str) -> Option<EndgameSummaryFile> {
    let dir = poe2_data_dir()?;

    load_endgame_from_path(
        &dir.join(release_version).join("endgame.json"),
        release_version,
    )
}

fn has_build_totals(totals: Option<&CharacterTotalsInput>, req: &MapHazardRequest) -> bool {
    req.relies_on_recovery
        || req.relies_on_evasion
        || totals.is_some_and(|t| {
            t.fire_res.is_some()
                || t.cold_res.is_some()
                || t.lightning_res.is_some()
                || t.chaos_res.is_some()
                || t.level.is_some()
        })
}

fn extract_first_int(line: &str) -> Option<i32> {
    let mut digits = String::new();
    let mut sign = 1;
    let bytes = line.as_bytes();

    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'-' && digits.is_empty() && bytes.get(idx + 1).is_some_and(u8::is_ascii_digit) {
            sign = -1;
        } else if b.is_ascii_digit() {
            digits.push(b as char);
        } else if !digits.is_empty() {
            break;
        }
    }

    digits.parse::<i32>().ok().map(|v| v * sign)
}

pub fn analyze_map_hazards(
    campaign_id: &str,
    release_version: &str,
    req: &MapHazardRequest,
    locale: Locale,
) -> MapHazardReport {
    let pt = matches!(locale, Locale::PtBr);
    let totals = req.character_totals.as_ref();
    let build_known = has_build_totals(totals, req);
    let mut hazards = Vec::new();
    let mut unrecognized_lines = Vec::new();
    let mut seen_categories = BTreeSet::new();

    for line in req
        .map_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        if line.starts_with("---")
            || line.starts_with("Item Class:")
            || line.starts_with("Classe do Item:")
            || line.starts_with("Rarity:")
            || line.starts_with("Raridade:")
            || line.starts_with("Waystone Tier:")
        {
            continue;
        }

        let low = line.to_ascii_lowercase();
        let num = extract_first_int(line);

        if (low.contains("maximum") && low.contains("resistance"))
            || (low.contains("resistência") && low.contains("máxim"))
        {
            let penalty = num.map(i32::abs).unwrap_or(10);
            let (severity, reason) = if let Some(t) = totals.filter(|_| build_known) {
                let min_elem = [t.fire_res, t.cold_res, t.lightning_res]
                    .into_iter()
                    .flatten()
                    .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.min(v))));
                match min_elem {
                    Some(res) => {
                        let eff = (res.min(75.0) - penalty as f64).round() as i32;
                        (
                            MapHazardSeverity::High,
                            if pt {
                                format!(
                                    "Reduz o cap das suas resistências elementais em {penalty}% (menor resistência cai para ~{eff}%), ampliando muito o dano elemental recebido."
                                )
                            } else {
                                format!(
                                    "Lowers your elemental resistance cap by {penalty}% (lowest elemental resistance falls to ~{eff}%), sharply increasing elemental damage taken."
                                )
                            },
                        )
                    }
                    None => (
                        MapHazardSeverity::High,
                        if pt {
                            format!(
                                "Reduz em {penalty}% o máximo de todas as resistências, multiplicando dano elemental."
                            )
                        } else {
                            format!(
                                "Reduces all maximum resistances by {penalty}%, multiplying elemental hits."
                            )
                        },
                    ),
                }
            } else {
                (
                    MapHazardSeverity::Conditional,
                    if pt {
                        format!(
                            "Risco condicional (sem ficha do personagem): -{penalty}% de resistência máxima aumenta fortemente o dano elemental."
                        )
                    } else {
                        format!(
                            "Conditional hazard (no character sheet): -{penalty}% maximum resistances sharply increases elemental damage taken."
                        )
                    },
                )
            };

            seen_categories.insert("max_resistance_reduction".to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: "max_resistance_reduction".into(),
                threatening_effect: if pt {
                    format!("-{penalty}% de Resistência Máxima")
                } else {
                    format!("-{penalty}% Maximum Player Resistances")
                },
                affected_defence: if pt {
                    "Resistências Elementais".into()
                } else {
                    "Elemental Resistances".into()
                },
                reason,
                mitigation_check: if pt {
                    "Re-role o waystone se vier combinado com dano elemental extra ou garanta margem defensiva antes de abrir."
                        .into()
                } else {
                    "Reroll the waystone if paired with extra elemental damage or verify extra defensive layers before running."
                        .into()
                },
                severity,
                conditional: !build_known,
            });
            continue;
        }

        if (low.contains("extra") || low.contains("gain") || low.contains("ganham"))
            && (low.contains("fire")
                || low.contains("cold")
                || low.contains("lightning")
                || low.contains("chaos")
                || low.contains("fogo")
                || low.contains("frio")
                || low.contains("raio")
                || low.contains("caos"))
        {
            let (elem_en, elem_pt, def_en, def_pt, cat, res_val) =
                if low.contains("fire") || low.contains("fogo") {
                    (
                        "Fire",
                        "Fogo",
                        "Fire Resistance",
                        "Resistência a Fogo",
                        "extra_fire_damage",
                        totals.and_then(|t| t.fire_res),
                    )
                } else if low.contains("cold") || low.contains("frio") {
                    (
                        "Cold",
                        "Frio",
                        "Cold Resistance",
                        "Resistência a Frio",
                        "extra_cold_damage",
                        totals.and_then(|t| t.cold_res),
                    )
                } else if low.contains("lightning") || low.contains("raio") {
                    (
                        "Lightning",
                        "Raio",
                        "Lightning Resistance",
                        "Resistência a Raio",
                        "extra_lightning_damage",
                        totals.and_then(|t| t.lightning_res),
                    )
                } else {
                    (
                        "Chaos",
                        "Caos",
                        "Chaos Resistance",
                        "Resistência a Caos",
                        "extra_chaos_damage",
                        totals.and_then(|t| t.chaos_res),
                    )
                };
            let pct = num.map(i32::abs).unwrap_or(20);
            let is_chaos = elem_en == "Chaos";
            let (severity, reason) = match (build_known, res_val) {
                (true, Some(r)) if (is_chaos && r < 30.0) || (!is_chaos && r < 75.0) => (
                    MapHazardSeverity::High,
                    if pt {
                        format!(
                            "Monstros ganham {pct}% de dano extra de {elem_pt} enquanto sua {def_pt} está em {:.0}% (abaixo do cap seguro).",
                            r
                        )
                    } else {
                        format!(
                            "Monsters gain {pct}% extra {elem_en} damage while your {def_en} is {:.0}% (below safe cap).",
                            r
                        )
                    },
                ),
                (true, Some(r)) => (
                    MapHazardSeverity::Moderate,
                    if pt {
                        format!(
                            "Monstros ganham {pct}% de dano extra de {elem_pt}; sua {def_pt} ({:.0}%) mitiga o base se não houver penetração ou -res máxima.",
                            r
                        )
                    } else {
                        format!(
                            "Monsters gain {pct}% extra {elem_en} damage; your {def_en} ({:.0}%) mitigates the base hit unless paired with penetration or -max res.",
                            r
                        )
                    },
                ),
                _ => (
                    MapHazardSeverity::Conditional,
                    if pt {
                        format!(
                            "Risco condicional (sem ficha do personagem): monstros ganham {pct}% de dano extra como {elem_pt}."
                        )
                    } else {
                        format!(
                            "Conditional hazard (no character sheet): monsters gain {pct}% extra damage as {elem_en}."
                        )
                    },
                ),
            };

            seen_categories.insert(cat.to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: cat.into(),
                threatening_effect: if pt {
                    format!("Monstros ganham {pct}% de dano extra como {elem_pt}")
                } else {
                    format!("Monsters gain {pct}% extra damage as {elem_en}")
                },
                affected_defence: if pt { def_pt.into() } else { def_en.into() },
                reason,
                mitigation_check: if pt {
                    format!("Confirme que sua {def_pt} está no cap antes de rodar o mapa.")
                } else {
                    format!("Confirm your {def_en} is capped before running the map.")
                },
                severity,
                conditional: !build_known,
            });
            continue;
        }

        if (low.contains("less recovery") || low.contains("menos recuperação"))
            && (low.contains("life")
                || low.contains("energy shield")
                || low.contains("vida")
                || low.contains("escudo"))
        {
            let pct = num.map(i32::abs).unwrap_or(40);
            let relies = req.relies_on_recovery;
            let severity = if !build_known {
                MapHazardSeverity::Conditional
            } else if relies {
                MapHazardSeverity::High
            } else {
                MapHazardSeverity::Moderate
            };

            seen_categories.insert("reduced_recovery".to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: "reduced_recovery".into(),
                threatening_effect: if pt {
                    format!("{pct}% menos taxa de recuperação de Vida e Escudo de Energia")
                } else {
                    format!("{pct}% less Recovery Rate of Life and Energy Shield")
                },
                affected_defence: if pt {
                    "Recuperação de Vida / Escudo".into()
                } else {
                    "Life / ES Recovery".into()
                },
                reason: if !build_known {
                    if pt {
                        format!("Risco condicional (sem ficha): reduz regeneração, roubo e recarga em {pct}%.")
                    } else {
                        format!("Conditional hazard (no character sheet): reduces regen, leech and recharge by {pct}%.")
                    }
                } else if relies {
                    if pt {
                        format!("Penaliza diretamente o sustento da sua build (regen/ES) em {pct}%.")
                    } else {
                        format!("Directly penalizes your build's recovery/ES sustain by {pct}%.")
                    }
                } else if pt {
                    format!("Reduz taxa de recuperação de vida e escudo de energia em {pct}%.")
                } else {
                    format!("Reduces life and Energy Shield recovery rate by {pct}%.")
                },
                mitigation_check: if pt {
                    "Leve frasco de vida instantâneo ou re-role o mapa se depender de regeneração/recarga."
                        .into()
                } else {
                    "Bring an instant life flask or reroll the map if you rely on continuous regen/recharge."
                        .into()
                },
                severity,
                conditional: !build_known,
            });
            continue;
        }

        if low.contains("critical strike") || low.contains("acerto crítico") {
            seen_categories.insert("monster_critical_strikes".to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: "monster_critical_strikes".into(),
                threatening_effect: if pt {
                    "Chance / Multiplicador de Acerto Crítico de Monstros".into()
                } else {
                    "Increased Monster Critical Strike Chance / Multiplier".into()
                },
                affected_defence: if pt {
                    "Mitigação de Crítico / Vida Efetiva".into()
                } else {
                    "Crit Mitigation / Effective HP".into()
                },
                reason: if build_known {
                    if pt {
                        "Aumenta picos súbitos de dano em acertos de monstros e raros.".into()
                    } else {
                        "Increases spike-damage variance on monster and rare hits.".into()
                    }
                } else if pt {
                    "Risco condicional (sem ficha): aumenta o risco de dano súbito por críticos."
                        .into()
                } else {
                    "Conditional hazard (no character sheet): raises spike-damage risk from crits."
                        .into()
                },
                mitigation_check: if pt {
                    "Evite combinar com dano elemental extra ou -resistência máxima.".into()
                } else {
                    "Avoid stacking with extra elemental damage or -max resistances.".into()
                },
                severity: if build_known {
                    MapHazardSeverity::Moderate
                } else {
                    MapHazardSeverity::Conditional
                },
                conditional: !build_known,
            });
            continue;
        }

        if low.contains("additional projectile")
            || low.contains("projéteis adicionais")
            || low.contains("projétil adicional")
        {
            let relies_ev = req.relies_on_evasion;
            seen_categories.insert("additional_projectiles".to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: "additional_projectiles".into(),
                threatening_effect: if pt {
                    "Monstros disparam Projéteis adicionais".into()
                } else {
                    "Monsters fire additional Projectiles".into()
                },
                affected_defence: if pt {
                    "Evasão / Posicionamento".into()
                } else {
                    "Evasion / Positioning".into()
                },
                reason: if !build_known {
                    if pt {
                        "Risco condicional (sem ficha): rajadas sobrepostas elevam o risco de burst.".into()
                    } else {
                        "Conditional hazard (no character sheet): overlapping projectile volleys increase burst risk.".into()
                    }
                } else if pt {
                    "Rajadas sobrepostas podem furar sequências de evasão e causar burst em corredores.".into()
                } else {
                    "Overlapping projectiles can overwhelm evasion streaks and shotgun in tight corridors.".into()
                },
                mitigation_check: if pt {
                    "Lute em ângulo aberto e evite ficar encostado em paredes.".into()
                } else {
                    "Engage packs at an angle and avoid fighting backed against walls.".into()
                },
                severity: if !build_known {
                    MapHazardSeverity::Conditional
                } else if relies_ev {
                    MapHazardSeverity::High
                } else {
                    MapHazardSeverity::Moderate
                },
                conditional: !build_known,
            });
            continue;
        }

        if low.contains("penetrates") || low.contains("penetram") {
            let pct = num.map(i32::abs).unwrap_or(15);
            seen_categories.insert("resistance_penetration".to_owned());
            hazards.push(MapHazardItem {
                raw_line: line.to_owned(),
                category: "resistance_penetration".into(),
                threatening_effect: if pt {
                    format!("Monstros penetram {pct}% das Resistências Elementais")
                } else {
                    format!("Monsters Penetrate {pct}% Elemental Resistances")
                },
                affected_defence: if pt {
                    "Resistências Elementais".into()
                } else {
                    "Elemental Resistances".into()
                },
                reason: if build_known {
                    if pt {
                        format!("Ignora {pct}% da resistência elemental no acerto (overcap não protege contra penetração).")
                    } else {
                        format!("Bypasses {pct}% elemental resistance on hit (overcapping does not counter penetration).")
                    }
                } else if pt {
                    format!("Risco condicional (sem ficha): penetração de {pct}% ignora parte das resistências.")
                } else {
                    format!("Conditional hazard (no character sheet): {pct}% penetration bypasses elemental resistance.")
                },
                mitigation_check: if pt {
                    "Evite combinar penetração com dano elemental extra ou -resistência máxima.".into()
                } else {
                    "Avoid combining penetration with extra elemental damage or -max resistances.".into()
                },
                severity: if build_known {
                    MapHazardSeverity::High
                } else {
                    MapHazardSeverity::Conditional
                },
                conditional: !build_known,
            });
            continue;
        }

        unrecognized_lines.push(line.to_owned());
    }

    let mut compound_warnings = Vec::new();
    let has_extra_elem = seen_categories.contains("extra_fire_damage")
        || seen_categories.contains("extra_cold_damage")
        || seen_categories.contains("extra_lightning_damage");
    if seen_categories.contains("max_resistance_reduction") && has_extra_elem {
        compound_warnings.push(CompoundMapWarning {
            categories: vec!["max_resistance_reduction".into(), "extra_elemental_damage".into()],
            summary: if pt {
                "Risco composto: -resistência máxima amplifica multiplicativamente o dano elemental extra dos monstros.".into()
            } else {
                "Compounding hazard: -maximum resistances multiplicatively amplifies extra elemental monster damage.".into()
            },
            mitigation_check: if pt {
                "Re-role o waystone a menos que tenha folga significativa de resistência máxima.".into()
            } else {
                "Reroll this waystone unless you have substantial max-resistance headroom.".into()
            },
        });
    }
    if seen_categories.contains("monster_critical_strikes")
        && (has_extra_elem || seen_categories.contains("extra_chaos_damage"))
    {
        compound_warnings.push(CompoundMapWarning {
            categories: vec!["monster_critical_strikes".into(), "extra_damage".into()],
            summary: if pt {
                "Risco composto de burst: dano extra escala diretamente com multiplicador de crítico dos monstros.".into()
            } else {
                "Compounding burst hazard: extra damage scales directly with monster critical strike multiplier.".into()
            },
            mitigation_check: if pt {
                "Evite tankar packs raros parados sem redução de dano crítico.".into()
            } else {
                "Avoid facetanking rare packs without critical-damage mitigation.".into()
            },
        });
    }

    MapHazardReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        build_known,
        hazards,
        compound_warnings,
        unrecognized_lines,
    }
}

fn resolve_atlas_node(tree: &AtlasTreeRecord, query: &str) -> Option<String> {
    let trimmed = query.trim();
    if tree.nodes.contains_key(trimmed) {
        return Some(trimmed.to_owned());
    }

    let low = trimmed.to_ascii_lowercase();
    tree.nodes.values().find_map(|node| {
        if node.source_id.eq_ignore_ascii_case(trimmed)
            || node.name.to_ascii_lowercase() == low
            || node
                .aliases
                .values()
                .flatten()
                .any(|a| a.to_ascii_lowercase() == low)
        {
            Some(node.key.clone())
        } else {
            None
        }
    })
}

fn plan_with_summary(
    campaign_id: &str,
    release_version: &str,
    summary: &EndgameSummaryFile,
    req: &AtlasRouteRequest,
    locale: Locale,
) -> AtlasRouteReport {
    let pt = matches!(locale, Locale::PtBr);
    let tree_id = req.tree_id.trim().to_ascii_lowercase();
    if let Some(audit) = summary.tree_audits.iter().find(|a| a.tree_id == tree_id)
        && audit.availability == "unconfirmed_unused"
    {
        return AtlasRouteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: AtlasRouteStatus::UnavailableTree,
            tree_id,
            mode: req.mode.clone(),
            available_points: req.available_points,
            reachable: Vec::new(),
            blocked_choices: Vec::new(),
            missing_prerequisites: Vec::new(),
            note: if pt {
                format!(
                    "A árvore '{}' está marcada como não confirmada/inativa neste export e fica fora das recomendações.",
                    audit.file
                )
            } else {
                format!(
                    "Tree '{}' is marked unconfirmed/unused in this export and excluded from recommendations.",
                    audit.file
                )
            },
        };
    }

    let Some(tree) = summary.trees.get(&tree_id) else {
        return AtlasRouteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: AtlasRouteStatus::UnavailableTree,
            tree_id,
            mode: req.mode.clone(),
            available_points: req.available_points,
            reachable: Vec::new(),
            blocked_choices: Vec::new(),
            missing_prerequisites: Vec::new(),
            note: if pt {
                "A árvore do Atlas solicitada não está disponível neste snapshot.".into()
            } else {
                "Requested Atlas tree is not available in this snapshot.".into()
            },
        };
    };

    match req.mode.as_deref().map(str::trim) {
        None | Some("") if tree.availability != "active" => {
            return AtlasRouteReport {
                campaign_id: campaign_id.to_owned(),
                release_version: release_version.to_owned(),
                status: AtlasRouteStatus::ModeClarificationRequired,
                tree_id,
                mode: None,
                available_points: req.available_points,
                reachable: Vec::new(),
                blocked_choices: Vec::new(),
                missing_prerequisites: Vec::new(),
                note: if pt {
                    format!(
                        "Confirme a liga/modo antes de rotear '{}': esta árvore pertence ao modo '{}'.",
                        tree.title, tree.mode
                    )
                } else {
                    format!(
                        "Clarify league/mode before routing '{}': this tree is scoped to mode '{}'.",
                        tree.title, tree.mode
                    )
                },
            };
        }
        Some(provided) if !provided.is_empty() && !provided.eq_ignore_ascii_case(&tree.mode) => {
            return AtlasRouteReport {
                campaign_id: campaign_id.to_owned(),
                release_version: release_version.to_owned(),
                status: AtlasRouteStatus::ModeClarificationRequired,
                tree_id,
                mode: Some(provided.to_owned()),
                available_points: req.available_points,
                reachable: Vec::new(),
                blocked_choices: Vec::new(),
                missing_prerequisites: Vec::new(),
                note: if pt {
                    format!(
                        "O modo '{}' não corresponde a '{}' (esperado '{}'). Confirme o modo.",
                        provided, tree.title, tree.mode
                    )
                } else {
                    format!(
                        "Mode '{}' does not match '{}' (expected '{}'). Clarify mode.",
                        provided, tree.title, tree.mode
                    )
                },
            };
        }
        _ => {}
    }

    let mut allocated = BTreeSet::new();
    let mut missing_prerequisites = Vec::new();
    for raw in &req.allocated {
        if let Some(key) = resolve_atlas_node(tree, raw) {
            allocated.insert(key);
        } else {
            missing_prerequisites.push(format!("Unresolved allocated node: {raw}"));
        }
    }

    let mut blocked_keys = BTreeSet::new();
    let mut blocked_choices = Vec::new();
    for node in tree.nodes.values() {
        if node.variants.is_empty() {
            continue;
        }
        if let Some(picked) = node.variants.iter().find(|v| allocated.contains(*v)) {
            let picked_name = tree
                .nodes
                .get(picked)
                .map(|n| n.name.as_str())
                .unwrap_or(picked);
            for sibling in &node.variants {
                if sibling != picked && blocked_keys.insert(sibling.clone()) {
                    let sib_name = tree
                        .nodes
                        .get(sibling)
                        .map(|n| n.name.as_str())
                        .unwrap_or(sibling);
                    blocked_choices.push(BlockedAtlasChoiceView {
                        key: sibling.clone(),
                        name: sib_name.to_owned(),
                        reason: if pt {
                            format!("Escolha exclusiva bloqueada por '{picked_name}'.")
                        } else {
                            format!("Exclusive choice blocked by '{picked_name}'.")
                        },
                    });
                }
            }
        }
    }

    let seeds: Vec<String> = if !allocated.is_empty() {
        allocated.iter().cloned().collect()
    } else {
        tree.roots
            .iter()
            .filter(|root_key| {
                req.subtree.as_deref().is_none_or(|sub| {
                    tree.nodes
                        .get(*root_key)
                        .is_some_and(|n| n.subtree.eq_ignore_ascii_case(sub))
                })
            })
            .cloned()
            .collect()
    };

    if req.allocation_rules_incomplete {
        let mut adjacent_nodes = Vec::new();
        let mut seen = BTreeSet::new();
        for seed in &seeds {
            let Some(node) = tree.nodes.get(seed) else {
                continue;
            };
            for adj in &node.adjacent {
                if allocated.contains(adj)
                    || blocked_keys.contains(adj)
                    || !seen.insert(adj.clone())
                {
                    continue;
                }
                if let Some(target) = tree.nodes.get(adj) {
                    adjacent_nodes.push(ReachableAtlasNodeView {
                        key: target.key.clone(),
                        name: target.name.clone(),
                        subtree: target.subtree.clone(),
                        is_keystone: target.is_keystone,
                        point_cost: 1,
                        path_keys: vec![target.key.clone()],
                        path_names: vec![target.name.clone()],
                        effects: target.effects.clone(),
                    });
                }
            }
        }

        return AtlasRouteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: AtlasRouteStatus::AdjacentOnly,
            tree_id,
            mode: Some(tree.mode.clone()),
            available_points: req.available_points,
            reachable: adjacent_nodes,
            blocked_choices,
            missing_prerequisites,
            note: if pt {
                "Regras de alocação incompletas: listando apenas nós adjacentes sem afirmar rota completa.".into()
            } else {
                "Allocation rules incomplete: listing adjacent nodes without claiming a valid multi-hop route.".into()
            },
        };
    }

    let mut dist = BTreeMap::<String, u32>::new();
    let mut parent = BTreeMap::<String, String>::new();
    let mut queue = VecDeque::new();
    for seed in &seeds {
        dist.insert(seed.clone(), 0);
        queue.push_back(seed.clone());
    }

    while let Some(current) = queue.pop_front() {
        let current_cost = dist[&current];
        let Some(node) = tree.nodes.get(&current) else {
            continue;
        };
        for next_key in node.adjacent.iter().chain(node.variants.iter()) {
            if blocked_keys.contains(next_key) {
                continue;
            }
            let Some(next) = tree.nodes.get(next_key) else {
                continue;
            };
            let step_cost = if next.is_free || next.is_root || allocated.contains(next_key) {
                0
            } else {
                1
            };
            let candidate_cost = current_cost.saturating_add(step_cost);
            if candidate_cost > req.available_points {
                continue;
            }
            if dist.get(next_key).is_none_or(|&old| candidate_cost < old) {
                dist.insert(next_key.clone(), candidate_cost);
                parent.insert(next_key.clone(), current.clone());
                queue.push_back(next_key.clone());
            }
        }
    }

    let target_key = req
        .target
        .as_deref()
        .and_then(|t| resolve_atlas_node(tree, t));
    if let Some(target) = &req.target
        && target_key.is_none()
    {
        missing_prerequisites.push(format!("Target node '{target}' not found in '{tree_id}'."));
    }

    let mut reachable = Vec::new();
    for (key, &cost) in &dist {
        if allocated.contains(key) {
            continue;
        }
        let Some(node) = tree.nodes.get(key) else {
            continue;
        };
        if let Some(ref wanted) = target_key
            && key != wanted
        {
            continue;
        }
        if target_key.is_none() && !node.is_notable && !node.is_keystone {
            continue;
        }
        if let Some(sub) = req.subtree.as_deref()
            && !node.subtree.eq_ignore_ascii_case(sub)
        {
            continue;
        }

        let mut path_keys = vec![key.clone()];
        let mut cursor = key.as_str();
        while let Some(prev) = parent.get(cursor) {
            if !allocated.contains(prev) {
                path_keys.push(prev.clone());
            }
            cursor = prev.as_str();
        }
        path_keys.reverse();
        let path_names = path_keys
            .iter()
            .filter_map(|k| tree.nodes.get(k))
            .map(|n| {
                if n.name.is_empty() {
                    n.source_id.clone()
                } else {
                    n.name.clone()
                }
            })
            .collect();

        reachable.push(ReachableAtlasNodeView {
            key: key.clone(),
            name: node.name.clone(),
            subtree: node.subtree.clone(),
            is_keystone: node.is_keystone,
            point_cost: cost,
            path_keys,
            path_names,
            effects: node.effects.clone(),
        });
    }

    if let Some(ref wanted) = target_key
        && !dist.contains_key(wanted)
    {
        missing_prerequisites.push(if blocked_keys.contains(wanted) {
            "Target node is blocked by an exclusive choice.".into()
        } else {
            format!(
                "Target node is not reachable within {} available points.",
                req.available_points
            )
        });
    }

    reachable.sort_by(|a, b| {
        a.point_cost
            .cmp(&b.point_cost)
            .then_with(|| a.name.cmp(&b.name))
    });

    AtlasRouteReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        status: AtlasRouteStatus::Ok,
        tree_id,
        mode: Some(tree.mode.clone()),
        available_points: req.available_points,
        reachable,
        blocked_choices,
        missing_prerequisites,
        note: if pt {
            format!(
                "Rotas calculadas localmente em '{}' (modo '{}') dentro de {} pontos.",
                tree.title, tree.mode, req.available_points
            )
        } else {
            format!(
                "Computed local routes on '{}' (mode '{}') within {} points.",
                tree.title, tree.mode, req.available_points
            )
        },
    }
}

pub fn plan_atlas_route(
    campaign_id: &str,
    release_version: &str,
    req: &AtlasRouteRequest,
    locale: Locale,
) -> AtlasRouteReport {
    let Some(summary) = load_endgame_summary(release_version) else {
        return AtlasRouteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            status: AtlasRouteStatus::CatalogUnavailable,
            tree_id: req.tree_id.clone(),
            mode: req.mode.clone(),
            available_points: req.available_points,
            reachable: Vec::new(),
            blocked_choices: Vec::new(),
            missing_prerequisites: Vec::new(),
            note: match locale {
                Locale::PtBr => format!(
                    "Arquivo local endgame.json ausente ou inválido para a versão {release_version}. Sincronize o RePoE antes de calcular rotas do Atlas."
                ),
                Locale::En => format!(
                    "Local endgame.json is missing or invalid for release {release_version}. Sync RePoE before planning Atlas routes."
                ),
            },
        };
    };

    plan_with_summary(campaign_id, release_version, &summary, req, locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_conditional_vs_matched_build_map_hazards_and_compound_rules() {
        let map_text = "Players have -12% to all Maximum Resistances\nMonsters gain 25% of Damage as Extra Fire Damage";

        let unknown = analyze_map_hazards(
            "camp_1",
            "1.0.1.2.2",
            &MapHazardRequest {
                map_text: map_text.into(),
                ..Default::default()
            },
            Locale::PtBr,
        );
        assert!(!unknown.build_known);
        assert_eq!(unknown.hazards.len(), 2);
        assert!(unknown.hazards.iter().all(|h| h.conditional));
        assert_eq!(unknown.compound_warnings.len(), 1);

        let matched = analyze_map_hazards(
            "camp_1",
            "1.0.1.2.2",
            &MapHazardRequest {
                map_text: map_text.into(),
                character_totals: Some(CharacterTotalsInput {
                    fire_res: Some(70.0),
                    cold_res: Some(75.0),
                    lightning_res: Some(75.0),
                    level: Some(80),
                    ..Default::default()
                }),
                relies_on_recovery: false,
                relies_on_evasion: false,
            },
            Locale::En,
        );
        assert!(matched.build_known);
        assert!(
            matched
                .hazards
                .iter()
                .all(|h| !h.conditional && h.severity == MapHazardSeverity::High)
        );
        assert_eq!(matched.compound_warnings.len(), 1);
    }

    #[test]
    fn loads_digest_checked_endgame_json_and_enforces_budget_exclusive_choices_and_inactive_tree() {
        let dir = std::env::temp_dir().join(format!(
            "coplayer-desktop-endgame-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&dir).unwrap();

        let payload = json!({
            "tree_audits": [
                {"tree_id": "endgame_map", "file": "EndgameMap.json", "title": "Atlas", "mode": "unconfirmed", "scope": "endgame_map_layout", "availability": "unconfirmed_unused"}
            ],
            "trees": {
                "atlas": {
                    "tree_id": "atlas", "title": "Atlas Skills", "mode": "standard_endgame", "scope": "atlas_skill_tree", "availability": "active",
                    "roots": ["root"],
                    "nodes": {
                        "root": {"key": "root", "source_id": "Root", "name": "", "subtree": "Generic", "is_root": true, "is_free": true, "adjacent": ["sel"]},
                        "sel": {"key": "sel", "source_id": "Sel", "name": "Selector", "subtree": "Generic", "adjacent": ["root"], "variants": ["v1", "v2"]},
                        "v1": {"key": "v1", "source_id": "V1", "name": "Choice One", "subtree": "Generic", "is_notable": true},
                        "v2": {"key": "v2", "source_id": "V2", "name": "Choice Two", "subtree": "Generic", "is_notable": true}
                    }
                }
            },
            "waystones": [], "tablets": [], "pinnacle_keys": [], "areas": {}, "map_mods": {}
        });
        let digest = sha256_prefixed(&serde_json::to_vec(&payload).unwrap());
        let file = json!({
            "schema_version": 1, "game_id": "poe2", "version": "1.0.1.2.2", "digest": digest,
            "tree_audits": payload["tree_audits"], "trees": payload["trees"],
            "waystones": [], "tablets": [], "pinnacle_keys": [], "areas": {}, "map_mods": {}
        });
        let path = dir.join("endgame.json");
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

        let loaded = load_endgame_from_path(&path, "1.0.1.2.2").unwrap();
        let inactive = plan_with_summary(
            "camp",
            "1.0.1.2.2",
            &loaded,
            &AtlasRouteRequest {
                tree_id: "endgame_map".into(),
                available_points: 5,
                ..Default::default()
            },
            Locale::En,
        );
        assert_eq!(inactive.status, AtlasRouteStatus::UnavailableTree);

        let blocked = plan_with_summary(
            "camp",
            "1.0.1.2.2",
            &loaded,
            &AtlasRouteRequest {
                tree_id: "atlas".into(),
                mode: Some("standard_endgame".into()),
                allocated: vec!["root".into(), "sel".into(), "v1".into()],
                available_points: 5,
                target: Some("v2".into()),
                ..Default::default()
            },
            Locale::PtBr,
        );
        assert!(blocked.reachable.is_empty());
        assert_eq!(blocked.blocked_choices.len(), 1);
        assert_eq!(blocked.blocked_choices[0].key, "v2");

        // Corrupt file fails digest check cleanly.
        fs::write(&path, b"{\"schema_version\":1,\"game_id\":\"poe2\",\"version\":\"1.0.1.2.2\",\"digest\":\"sha256:bad\"}").unwrap();
        assert!(load_endgame_from_path(&path, "1.0.1.2.2").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
