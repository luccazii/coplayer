//! Local PoE2 build import adapter, campaign-local build storage, community guide
//! milestone evaluator and single-change reproducible simulator.
//! Strictly data-only: enforces input/expanded byte limits, rejects external references
//! and embedded scripts, never executes imported code, keeps private imports campaign-local,
//! and requires explicit confirmation before modifying a campaign's saved build.
use crate::{
    game::poe2_comparison::{
        self, CharacterTotalsInput, ComparisonRequest, EquipmentComparisonReport,
    },
    i18n::Locale,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    env, fs,
    path::{Path, PathBuf},
};

pub const ENGINE_REVISION: &str = "coplayer-poe2-sim-v1";
pub const MAX_BUILD_INPUT_BYTES: usize = 256 * 1024;
pub const MAX_BUILD_EXPANDED_BYTES: usize = 512 * 1024;
const MAX_TREE_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildRole {
    #[default]
    CurrentCharacter,
    CommunityGuide,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildAttribution {
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub guide_revision: Option<String>,
    #[serde(default)]
    pub progression_stage: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildItemSlot {
    pub raw_text: String,
    #[serde(default)]
    pub mandatory: bool,
    #[serde(default)]
    pub substitutions: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildSkillSetup {
    pub active_gem: String,
    #[serde(default = "default_gem_level")]
    pub level: u32,
    #[serde(default)]
    pub quality: u32,
    #[serde(default)]
    pub supports: Vec<String>,
    #[serde(default)]
    pub weapon_set: Option<u8>,
    #[serde(default)]
    pub base_hit_damage: Option<f64>,
    #[serde(default)]
    pub increased_damage_pct: f64,
    #[serde(default)]
    pub more_damage_multipliers_pct: Vec<f64>,
}

fn default_gem_level() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationConfig {
    #[serde(default = "default_enemy_preset")]
    pub enemy_preset: String,
    #[serde(default = "default_skill_component")]
    pub skill_component: String,
    #[serde(default = "default_uptime")]
    pub uptime_pct: f64,
    #[serde(default)]
    pub charges: BTreeMap<String, u32>,
    #[serde(default)]
    pub buffs: Vec<String>,
    #[serde(default = "default_calc_version")]
    pub calculation_version: String,
}

fn default_enemy_preset() -> String {
    "standard_boss".into()
}

fn default_skill_component() -> String {
    "primary_hit".into()
}

fn default_uptime() -> f64 {
    100.0
}

fn default_calc_version() -> String {
    ENGINE_REVISION.into()
}

impl Default for SimulationConfig {
    fn default() -> Self {
        Self {
            enemy_preset: default_enemy_preset(),
            skill_component: default_skill_component(),
            uptime_pct: default_uptime(),
            charges: BTreeMap::new(),
            buffs: Vec::new(),
            calculation_version: default_calc_version(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideMilestone {
    pub id: String,
    pub stage: String,
    pub title: String,
    #[serde(default)]
    pub required_level: Option<u32>,
    #[serde(default)]
    pub target_nodes: Vec<String>,
    #[serde(default)]
    pub mandatory_slots: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildSnapshot {
    pub role: BuildRole,
    #[serde(default)]
    pub attribution: Option<BuildAttribution>,
    pub release_version: String,
    pub snapshot_digest: String,
    pub engine_revision: String,
    pub build_digest: String,
    pub source_format: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub ascendancy: Option<String>,
    #[serde(default = "default_gem_level")]
    pub level: u32,
    #[serde(default = "default_weapon_set")]
    pub active_weapon_set: u8,
    #[serde(default)]
    pub allocated_nodes: Vec<String>,
    #[serde(default)]
    pub weapon_set_nodes: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub items: BTreeMap<String, BuildItemSlot>,
    #[serde(default)]
    pub skills: Vec<BuildSkillSetup>,
    #[serde(default)]
    pub configuration: SimulationConfig,
    #[serde(default)]
    pub milestones: Vec<GuideMilestone>,
    #[serde(default)]
    pub totals: CharacterTotalsInput,
    #[serde(default)]
    pub unsupported_mechanics: Vec<String>,
}

fn default_weapon_set() -> u8 {
    1
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildImportRequest {
    pub raw_export: String,
    #[serde(default)]
    pub role: Option<BuildRole>,
    #[serde(default)]
    pub attribution: Option<BuildAttribution>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildImportPreview {
    pub campaign_id: String,
    pub campaign_release_version: String,
    pub preview_digest: String,
    pub requires_confirmation: bool,
    pub incompatible_version: bool,
    pub unresolved_ids: Vec<String>,
    pub unsupported_mechanics: Vec<String>,
    pub snapshot: BuildSnapshot,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBuildRequest {
    pub raw_export: String,
    #[serde(default)]
    pub role: Option<BuildRole>,
    #[serde(default)]
    pub attribution: Option<BuildAttribution>,
    pub preview_digest: String,
    pub confirmed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignBuildsView {
    pub campaign_id: String,
    pub current_character: Option<BuildSnapshot>,
    pub community_guide: Option<BuildSnapshot>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BuildChange {
    ItemSwap {
        slot: String,
        candidate_text: String,
    },
    AllocatePassive {
        node: String,
    },
    ToggleSupport {
        skill_index: usize,
        support_name: String,
        add: bool,
        #[serde(default)]
        more_damage_pct: Option<f64>,
        #[serde(default)]
        increased_damage_pct: Option<f64>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationRequest {
    #[serde(default)]
    pub role: BuildRole,
    pub change: BuildChange,
    #[serde(default)]
    pub candidate_config: Option<SimulationConfig>,
    #[serde(default)]
    pub incoming_elemental_hit: Option<f64>,
    #[serde(default)]
    pub incoming_element: Option<String>,
    #[serde(default)]
    pub available_points: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceFormulaCheck {
    pub metric: String,
    pub formula: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub tolerance_pct: f64,
    pub engine_revision: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationReport {
    pub campaign_id: String,
    pub release_version: String,
    pub engine_revision: String,
    pub cache_key: String,
    pub cache_hit: bool,
    pub is_noop: bool,
    pub ranking_suppressed: bool,
    pub suppression_reason: Option<String>,
    pub assumptions: SimulationConfig,
    pub item_comparison: Option<EquipmentComparisonReport>,
    pub passive_point_cost: Option<u32>,
    pub passive_effects: Vec<String>,
    pub reference_checks: Vec<ReferenceFormulaCheck>,
    pub tradeoffs: Vec<String>,
    pub unknown_effects: Vec<String>,
    pub summary: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideProgressRequest {
    #[serde(default)]
    pub available_points: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MandatoryGearGap {
    pub slot: String,
    pub status: String,
    pub substitutions: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideProgressReport {
    pub campaign_id: String,
    pub release_version: String,
    pub guide_title: String,
    pub next_milestone: Option<GuideMilestone>,
    pub reachable_target_nodes: Vec<String>,
    pub missing_prerequisites: Vec<String>,
    pub gear_gaps: Vec<MandatoryGearGap>,
    pub skill_mismatches: Vec<String>,
    pub unsupported_mechanics: Vec<String>,
    pub summary: String,
}

#[derive(Clone, Debug, Deserialize)]
struct RawJsonBuild {
    schema_version: Option<u32>,
    #[serde(alias = "schemaVersion")]
    schema_version_camel: Option<u32>,
    game_id: Option<String>,
    #[serde(alias = "gameId")]
    game_id_camel: Option<String>,
    #[serde(alias = "releaseVersion")]
    release_version: Option<String>,
    #[serde(default)]
    role: Option<BuildRole>,
    #[serde(default)]
    attribution: Option<BuildAttribution>,
    #[serde(default)]
    character: Option<RawJsonCharacter>,
    #[serde(default)]
    items: BTreeMap<String, BuildItemSlot>,
    #[serde(default)]
    skills: Vec<BuildSkillSetup>,
    #[serde(default)]
    configuration: Option<SimulationConfig>,
    #[serde(default)]
    milestones: Vec<GuideMilestone>,
    #[serde(default)]
    totals: Option<CharacterTotalsInput>,
    #[serde(default, alias = "unsupportedMechanics")]
    unsupported_mechanics: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawJsonCharacter {
    #[serde(default)]
    name: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    ascendancy: Option<String>,
    #[serde(default = "default_gem_level")]
    level: u32,
    #[serde(default = "default_weapon_set")]
    active_weapon_set: u8,
    #[serde(default)]
    allocated_nodes: Vec<String>,
    #[serde(default)]
    weapon_set_nodes: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LocalTreeSummary {
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    nodes: BTreeMap<String, LocalTreeNode>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct LocalTreeNode {
    key: String,
    #[serde(default)]
    source_id: String,
    #[serde(default)]
    hash: Option<u32>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    aliases: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    is_free: bool,
    #[serde(default)]
    adjacent: Vec<String>,
    #[serde(default)]
    variants: Vec<String>,
    #[serde(default)]
    effects: Vec<String>,
}

fn sha256_prefixed(bytes: &[u8]) -> String {
    let mut out = String::from("sha256:");
    for b in Sha256::digest(bytes) {
        out.push_str(&format!("{b:02x}"));
    }

    out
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

fn load_tree_from_path(path: &Path, expected_version: &str) -> Option<(LocalTreeSummary, String)> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_TREE_FILE_BYTES {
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

    let expected_digest = root.get("digest").and_then(Value::as_str)?.to_owned();
    let payload = json!({
        "roots": root.get("roots").cloned().unwrap_or(Value::Null),
        "ascendancies": root.get("ascendancies").cloned().unwrap_or(Value::Null),
        "nodes": root.get("nodes").cloned().unwrap_or(Value::Null),
    });
    let encoded = serde_json::to_vec(&payload).ok()?;
    if sha256_prefixed(&encoded) != expected_digest {
        return None;
    }

    let parsed: LocalTreeSummary = serde_json::from_value(root).ok()?;

    Some((parsed, expected_digest))
}

fn load_local_tree(release_version: &str) -> Option<(LocalTreeSummary, String)> {
    let dir = poe2_data_dir()?;

    load_tree_from_path(
        &dir.join(release_version).join("tree.json"),
        release_version,
    )
}

fn check_forbidden_payload(text: &str) -> Result<(), String> {
    let low = text.to_ascii_lowercase();
    for forbidden in [
        "<!doctype",
        "<!entity",
        "file://",
        "xlink:href",
        "<script",
        "loadstring(",
        "dofile(",
        "os.execute(",
    ] {
        if low.contains(forbidden) {
            return Err(format!(
                "Rejected unsafe build payload containing disallowed construct '{forbidden}'."
            ));
        }
    }

    Ok(())
}

fn xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;

    Some(&rest[..end])
}

fn parse_pob_xml(xml: &str) -> Result<BuildSnapshot, String> {
    check_forbidden_payload(xml)?;
    if !xml.contains("<PathOfBuilding") {
        return Err("Unsupported XML root; expected <PathOfBuilding>.".into());
    }

    let build_tag = xml
        .find("<Build")
        .and_then(|s| xml[s..].find('>').map(|e| &xml[s..s + e + 1]))
        .ok_or("Malformed PoB2 XML: missing <Build> element.")?;

    if let Some(target_ver) = xml_attr(build_tag, "targetVersion")
        && target_ver.starts_with("3_")
    {
        return Err(format!(
            "Wrong game: PoB export targets Path of Exile 1 ({target_ver}), not Path of Exile 2."
        ));
    }

    let class = xml_attr(build_tag, "className")
        .unwrap_or_default()
        .to_owned();
    let ascendancy = xml_attr(build_tag, "ascendClassName")
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("None"))
        .map(str::to_owned);
    let level = xml_attr(build_tag, "level")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let release_version = xml_attr(build_tag, "releaseVersion")
        .or_else(|| xml_attr(build_tag, "poe2Version"))
        .unwrap_or("1.0.1.2.2")
        .to_owned();

    let mut allocated_nodes = Vec::new();
    if let Some(spec_start) = xml.find("<Spec")
        && let Some(spec_end) = xml[spec_start..].find('>')
    {
        let spec_tag = &xml[spec_start..spec_start + spec_end + 1];
        if let Some(nodes_attr) = xml_attr(spec_tag, "nodes") {
            allocated_nodes = nodes_attr
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }

    let mut skills = Vec::new();
    let mut cursor = xml;
    while let Some(pos) = cursor.find("<Skill") {
        let rest = &cursor[pos..];
        let after_tag = rest.as_bytes().get(6).copied();
        if !matches!(after_tag, Some(b' ' | b'>')) {
            cursor = &rest[6..];
            continue;
        }
        let Some(end) = rest.find("</Skill>") else {
            break;
        };
        let block = &rest[..end];
        let mut active_gem = String::new();
        let mut level_val = 1u32;
        let mut quality_val = 0u32;
        let mut supports = Vec::new();
        let mut gcur = block;
        while let Some(gpos) = gcur.find("<Gem ") {
            let grest = &gcur[gpos..];
            let Some(gend) = grest.find('>') else {
                break;
            };
            let gtag = &grest[..gend + 1];
            if let Some(name) = xml_attr(gtag, "nameSpec").filter(|s| !s.is_empty()) {
                let is_support = xml_attr(gtag, "skillId").is_some_and(|id| id.contains("Support"))
                    || name.contains("Support");
                if active_gem.is_empty() && !is_support {
                    active_gem = name.to_owned();
                    level_val = xml_attr(gtag, "level")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(1);
                    quality_val = xml_attr(gtag, "quality")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0);
                } else {
                    supports.push(name.to_owned());
                }
            }
            gcur = &grest[gend + 1..];
        }
        if !active_gem.is_empty() {
            skills.push(BuildSkillSetup {
                active_gem,
                level: level_val,
                quality: quality_val,
                supports,
                weapon_set: None,
                base_hit_damage: None,
                increased_damage_pct: 0.0,
                more_damage_multipliers_pct: Vec::new(),
            });
        }
        cursor = &rest[end + 8..];
    }

    let mut items = BTreeMap::new();
    let mut icur = xml;
    let mut item_idx = 0usize;
    while let Some(pos) = icur.find("<Item ") {
        let rest = &icur[pos..];
        let Some(open_end) = rest.find('>') else {
            break;
        };
        let Some(close) = rest.find("</Item>") else {
            break;
        };
        let tag = &rest[..open_end + 1];
        let slot = xml_attr(tag, "slot").map(str::to_owned).unwrap_or_else(|| {
            item_idx += 1;
            format!("Slot{item_idx}")
        });
        let raw_text = rest[open_end + 1..close].trim().to_owned();
        if !raw_text.is_empty() {
            items.insert(
                slot,
                BuildItemSlot {
                    raw_text,
                    mandatory: false,
                    substitutions: Vec::new(),
                },
            );
        }
        icur = &rest[close + 7..];
    }

    let mut config = SimulationConfig::default();
    if let Some(cfg_start) = xml.find("<Config")
        && let Some(cfg_end) = xml[cfg_start..].find("</Config>")
    {
        let cfg_block = &xml[cfg_start..cfg_start + cfg_end];
        if cfg_block.contains("enemyIsBoss") && cfg_block.contains("Pinnacle") {
            config.enemy_preset = "pinnacle_boss".into();
        }
    }

    Ok(BuildSnapshot {
        role: BuildRole::CurrentCharacter,
        attribution: None,
        release_version,
        snapshot_digest: String::new(),
        engine_revision: ENGINE_REVISION.into(),
        build_digest: String::new(),
        source_format: "pob2_xml".into(),
        name: class.clone(),
        class,
        ascendancy,
        level,
        active_weapon_set: 1,
        allocated_nodes,
        weapon_set_nodes: BTreeMap::new(),
        items,
        skills,
        configuration: config,
        milestones: Vec::new(),
        totals: CharacterTotalsInput::default(),
        unsupported_mechanics: Vec::new(),
    })
}

pub fn decode_build_export(raw_input: &str) -> Result<BuildSnapshot, String> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return Err("Build export is empty.".into());
    }
    if trimmed.len() > MAX_BUILD_INPUT_BYTES {
        return Err(format!(
            "Build export exceeds the {} byte input limit.",
            MAX_BUILD_INPUT_BYTES
        ));
    }

    check_forbidden_payload(trimmed)?;

    let mut snapshot = if trimmed.starts_with('{') {
        let parsed: RawJsonBuild = serde_json::from_str(trimmed)
            .map_err(|e| format!("Malformed JSON build export: {e}"))?;
        let schema = parsed.schema_version.or(parsed.schema_version_camel);
        if schema != Some(1) {
            return Err("Unsupported build schema version; expected schemaVersion = 1.".into());
        }
        let game = parsed
            .game_id
            .or(parsed.game_id_camel)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if game != "poe2" {
            return Err(format!(
                "Wrong game '{game}'; expected 'poe2' build export."
            ));
        }

        let ch = parsed.character.unwrap_or_default();
        BuildSnapshot {
            role: parsed.role.unwrap_or(BuildRole::CurrentCharacter),
            attribution: parsed.attribution,
            release_version: parsed.release_version.unwrap_or_else(|| "1.0.1.2.2".into()),
            snapshot_digest: String::new(),
            engine_revision: ENGINE_REVISION.into(),
            build_digest: String::new(),
            source_format: "coplayer_json_v1".into(),
            name: ch.name,
            class: ch.class,
            ascendancy: ch.ascendancy,
            level: ch.level,
            active_weapon_set: ch.active_weapon_set,
            allocated_nodes: ch.allocated_nodes,
            weapon_set_nodes: ch.weapon_set_nodes,
            items: parsed.items,
            skills: parsed.skills,
            configuration: parsed.configuration.unwrap_or_default(),
            milestones: parsed.milestones,
            totals: parsed.totals.unwrap_or_default(),
            unsupported_mechanics: parsed.unsupported_mechanics,
        }
    } else if trimmed.starts_with('<') {
        parse_pob_xml(trimmed)?
    } else {
        // Attempt data-only base64 decode for plain XML/JSON exports.
        let normalized_b64 = trimmed.replace('-', "+").replace('_', "/");
        let decoded = STANDARD
            .decode(normalized_b64.as_bytes())
            .map_err(|_| "Unsupported build export format; supply JSON or plain PoB2 XML.")?;
        if decoded.len() > MAX_BUILD_EXPANDED_BYTES {
            return Err(format!(
                "Decoded build export exceeds the {} byte expanded limit.",
                MAX_BUILD_EXPANDED_BYTES
            ));
        }
        if decoded.first() == Some(&0x78) {
            return Err(
                "Compressed PoB2 share codes are not expanded automatically; paste the unpacked PoB2 XML or JSON build export."
                    .into(),
            );
        }
        let text = String::from_utf8(decoded)
            .map_err(|_| "Decoded build payload is not valid UTF-8 text.")?;
        if text.trim_start().starts_with('<') {
            parse_pob_xml(&text)?
        } else {
            return Err("Unsupported decoded build payload; expected PoB2 XML or JSON.".into());
        }
    };

    let encoded = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
    snapshot.build_digest = sha256_prefixed(&encoded);

    Ok(snapshot)
}

fn resolve_tree_node(tree: &LocalTreeSummary, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if tree.nodes.contains_key(trimmed) {
        return Some(trimmed.to_owned());
    }

    let hash_num = trimmed.parse::<u32>().ok();
    let low = trimmed.to_ascii_lowercase();

    tree.nodes.values().find_map(|node| {
        if hash_num.is_some_and(|h| node.hash == Some(h))
            || node.source_id.eq_ignore_ascii_case(trimmed)
            || (!node.name.is_empty() && node.name.to_ascii_lowercase() == low)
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

fn preview_with_tree(
    campaign_id: &str,
    campaign_release_version: &str,
    req: &BuildImportRequest,
    tree_bundle: Option<&(LocalTreeSummary, String)>,
    locale: Locale,
) -> Result<BuildImportPreview, String> {
    let pt = matches!(locale, Locale::PtBr);
    let mut snapshot = decode_build_export(&req.raw_export)?;
    if let Some(role) = req.role {
        snapshot.role = role;
    }
    if let Some(attr) = &req.attribution {
        snapshot.attribution = Some(attr.clone());
    }

    let incompatible_version = !campaign_release_version.is_empty()
        && snapshot.release_version != campaign_release_version;
    let mut unresolved_ids = Vec::new();

    if let Some((tree, tree_digest)) = tree_bundle {
        snapshot.snapshot_digest = tree_digest.clone();
        let mut resolved = Vec::with_capacity(snapshot.allocated_nodes.len());
        for raw in &snapshot.allocated_nodes {
            if let Some(key) = resolve_tree_node(tree, raw) {
                resolved.push(key);
            } else {
                unresolved_ids.push(raw.clone());
                resolved.push(raw.clone());
            }
        }
        snapshot.allocated_nodes = resolved;
    } else {
        snapshot.snapshot_digest = format!("unverified_local:{}", snapshot.release_version);
        for raw in &snapshot.allocated_nodes {
            if !raw.starts_with("passive_") {
                unresolved_ids.push(raw.clone());
            }
        }
    }

    let encoded = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
    let preview_digest = sha256_prefixed(&encoded);
    snapshot.build_digest = preview_digest.clone();

    let note = if incompatible_version {
        if pt {
            format!(
                "Versão incompatível: o export é da versão {} mas a campanha usa {}. Confirme a versão da campanha antes de salvar.",
                snapshot.release_version, campaign_release_version
            )
        } else {
            format!(
                "Incompatible version: export targets {} while campaign is pinned to {}. Update campaign release before saving.",
                snapshot.release_version, campaign_release_version
            )
        }
    } else if !unresolved_ids.is_empty() {
        if pt {
            format!(
                "Preview pronto com {} ID(s) não resolvidos. Confirme explicitamente para salvar na campanha.",
                unresolved_ids.len()
            )
        } else {
            format!(
                "Preview ready with {} unresolved ID(s). Explicit confirmation is required to save.",
                unresolved_ids.len()
            )
        }
    } else if pt {
        "Preview validado localmente. Confirme explicitamente para salvar esta build na campanha."
            .into()
    } else {
        "Preview validated locally. Explicit confirmation is required to save this build to the campaign."
            .into()
    };

    Ok(BuildImportPreview {
        campaign_id: campaign_id.to_owned(),
        campaign_release_version: campaign_release_version.to_owned(),
        preview_digest,
        requires_confirmation: true,
        incompatible_version,
        unresolved_ids,
        unsupported_mechanics: snapshot.unsupported_mechanics.clone(),
        snapshot,
        note,
    })
}

pub fn preview_build_import(
    campaign_id: &str,
    campaign_release_version: &str,
    req: &BuildImportRequest,
    locale: Locale,
) -> Result<BuildImportPreview, String> {
    let tree = load_local_tree(campaign_release_version);

    preview_with_tree(
        campaign_id,
        campaign_release_version,
        req,
        tree.as_ref(),
        locale,
    )
}

fn role_file_name(role: BuildRole) -> &'static str {
    match role {
        BuildRole::CurrentCharacter => "current.json",
        BuildRole::CommunityGuide => "guide.json",
    }
}

fn atomic_write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        crate::storage::private_directory(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

pub fn load_campaign_builds(campaign_id: &str, builds_dir: &Path) -> CampaignBuildsView {
    let read_role = |role: BuildRole| -> Option<BuildSnapshot> {
        let raw = fs::read(builds_dir.join(role_file_name(role))).ok()?;
        serde_json::from_slice(&raw).ok()
    };

    CampaignBuildsView {
        campaign_id: campaign_id.to_owned(),
        current_character: read_role(BuildRole::CurrentCharacter),
        community_guide: read_role(BuildRole::CommunityGuide),
    }
}

pub fn confirm_and_save_build(
    campaign_id: &str,
    campaign_release_version: &str,
    builds_dir: &Path,
    req: &SaveBuildRequest,
    locale: Locale,
) -> Result<BuildSnapshot, String> {
    if !req.confirmed {
        return Err(match locale {
            Locale::PtBr => {
                "Confirmação explícita obrigatória antes de salvar uma build na campanha.".into()
            }
            Locale::En => {
                "Explicit confirmation is required before saving a build to the campaign.".into()
            }
        });
    }

    let preview = preview_build_import(
        campaign_id,
        campaign_release_version,
        &BuildImportRequest {
            raw_export: req.raw_export.clone(),
            role: req.role,
            attribution: req.attribution.clone(),
        },
        locale,
    )?;

    if preview.incompatible_version {
        return Err(preview.note);
    }
    if preview.preview_digest != req.preview_digest {
        return Err(match locale {
            Locale::PtBr => {
                "O digest do preview não confere; gere um novo preview antes de confirmar.".into()
            }
            Locale::En => {
                "Preview digest mismatch; generate a fresh preview before confirming.".into()
            }
        });
    }

    atomic_write_json(
        &builds_dir.join(role_file_name(preview.snapshot.role)),
        &preview.snapshot,
    )?;

    Ok(preview.snapshot)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SimulationCacheFile {
    entries: BTreeMap<String, SimulationReport>,
}

fn load_sim_cache(builds_dir: &Path) -> SimulationCacheFile {
    fs::read(builds_dir.join("sim-cache.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_sim_cache(builds_dir: &Path, mut cache: SimulationCacheFile) {
    while cache.entries.len() > MAX_CACHE_ENTRIES {
        if let Some(first) = cache.entries.keys().next().cloned() {
            cache.entries.remove(&first);
        } else {
            break;
        }
    }
    let _ = atomic_write_json(&builds_dir.join("sim-cache.json"), &cache);
}

fn compute_skill_hit(base: f64, inc_pct: f64, more_pcts: &[f64]) -> f64 {
    let mut val = base * (1.0 + inc_pct / 100.0);
    for &m in more_pcts {
        val *= 1.0 + m / 100.0;
    }

    (val * 100.0).round() / 100.0
}

fn bfs_passive_cost(
    tree: &LocalTreeSummary,
    allocated: &BTreeSet<String>,
    target_key: &str,
    max_points: u32,
) -> Option<u32> {
    if allocated.contains(target_key) {
        return Some(0);
    }

    let seeds: Vec<String> = if allocated.is_empty() {
        tree.roots.clone()
    } else {
        allocated.iter().cloned().collect()
    };

    let mut dist = BTreeMap::<String, u32>::new();
    let mut queue = VecDeque::new();
    for s in seeds {
        dist.insert(s.clone(), 0);
        queue.push_back(s);
    }

    while let Some(cur) = queue.pop_front() {
        let cur_cost = dist[&cur];
        let Some(node) = tree.nodes.get(&cur) else {
            continue;
        };
        for next in node.adjacent.iter().chain(node.variants.iter()) {
            let Some(next_node) = tree.nodes.get(next) else {
                continue;
            };
            let step = if next_node.is_free || allocated.contains(next) {
                0
            } else {
                1
            };
            let cost = cur_cost.saturating_add(step);
            if cost > max_points {
                continue;
            }
            if dist.get(next).is_none_or(|&old| cost < old) {
                dist.insert(next.clone(), cost);
                if next == target_key {
                    return Some(cost);
                }
                queue.push_back(next.clone());
            }
        }
    }

    None
}

pub fn simulate_build_change(
    campaign_id: &str,
    builds_dir: &Path,
    baseline: &BuildSnapshot,
    req: &SimulationRequest,
    tree_override: Option<&LocalTreeSummary>,
    locale: Locale,
) -> Result<SimulationReport, String> {
    let pt = matches!(locale, Locale::PtBr);

    // Never silently compare across mismatched enemy presets or configurations.
    if let Some(cand_cfg) = &req.candidate_config
        && cand_cfg != &baseline.configuration
    {
        return Err(if pt {
            format!(
                "Configurações diferentes não podem ser comparadas silenciosamente (inimigo/config '{}' vs '{}').",
                baseline.configuration.enemy_preset, cand_cfg.enemy_preset
            )
        } else {
            format!(
                "Different enemy presets or configurations cannot be compared silently ('{}' vs '{}').",
                baseline.configuration.enemy_preset, cand_cfg.enemy_preset
            )
        });
    }

    let change_bytes = serde_json::to_vec(&req.change).map_err(|e| e.to_string())?;
    let cfg_bytes = serde_json::to_vec(&baseline.configuration).map_err(|e| e.to_string())?;
    let cache_key = sha256_prefixed(
        format!(
            "{}|{}|{}|{}|{}|{:?}|{:?}",
            baseline.snapshot_digest,
            baseline.build_digest,
            sha256_prefixed(&change_bytes),
            sha256_prefixed(&cfg_bytes),
            ENGINE_REVISION,
            req.incoming_elemental_hit,
            req.incoming_element,
        )
        .as_bytes(),
    );

    let mut cache = load_sim_cache(builds_dir);
    if let Some(mut cached) = cache.entries.get(&cache_key).cloned() {
        cached.cache_hit = true;
        return Ok(cached);
    }

    let mut is_noop = false;
    let mut item_comparison = None;
    let mut passive_point_cost = None;
    let mut passive_effects = Vec::new();
    let mut reference_checks = Vec::new();
    let mut tradeoffs = Vec::new();
    let mut unknown_effects = baseline.unsupported_mechanics.clone();

    match &req.change {
        BuildChange::ItemSwap {
            slot,
            candidate_text,
        } => {
            let equipped_text = baseline
                .items
                .get(slot)
                .map(|i| i.raw_text.clone())
                .unwrap_or_default();
            if equipped_text.trim() == candidate_text.trim() && !equipped_text.trim().is_empty() {
                is_noop = true;
            }

            let crafting = poe2_comparison::load_local_crafting(&baseline.release_version);
            let cmp = poe2_comparison::compare_equipment(
                &ComparisonRequest {
                    campaign_id: campaign_id.to_owned(),
                    release_version: baseline.release_version.clone(),
                    equipped_text: if equipped_text.is_empty() {
                        None
                    } else {
                        Some(equipped_text)
                    },
                    candidate_text: Some(candidate_text.clone()),
                    character: baseline.totals.clone(),
                    threat: None,
                    capture_stale: false,
                    unknown_buffs: false,
                },
                crafting.as_ref(),
                locale,
            );

            for cond in &cmp.conditional_mods {
                unknown_effects.push(cond.clone());
            }
            for unres in &cmp.unresolved_lines {
                unknown_effects.push(unres.clone());
            }

            // Optional verified elemental hit mitigation check.
            if let Some(hit) = req.incoming_elemental_hit
                && hit > 0.0
            {
                let elem = req
                    .incoming_element
                    .as_deref()
                    .unwrap_or("fire")
                    .to_ascii_lowercase();
                let stat_key = match elem.as_str() {
                    "cold" => "cold_res",
                    "lightning" => "lightning_res",
                    "chaos" => "chaos_res",
                    _ => "fire_res",
                };
                if let Some(row) = cmp.deltas.iter().find(|d| d.stat_key == stat_key) {
                    let cap = row.cap.unwrap_or(75.0);
                    let eff_before = row.before.min(cap);
                    let eff_after = row.after.min(cap);
                    let taken_before = (hit * (1.0 - eff_before / 100.0) * 100.0).round() / 100.0;
                    let taken_after = (hit * (1.0 - eff_after / 100.0) * 100.0).round() / 100.0;
                    reference_checks.push(ReferenceFormulaCheck {
                        metric: format!("{elem}_hit_taken"),
                        formula: "incoming_hit * (1 - min(res, cap) / 100)".into(),
                        before: taken_before,
                        after: taken_after,
                        delta: ((taken_after - taken_before) * 100.0).round() / 100.0,
                        tolerance_pct: 0.1,
                        engine_revision: ENGINE_REVISION.into(),
                    });
                }
            }

            tradeoffs.push(cmp.headline_tradeoff.clone());
            item_comparison = Some(cmp);
        }
        BuildChange::AllocatePassive { node } => {
            let loaded;
            let tree = match tree_override {
                Some(t) => Some(t),
                None => {
                    loaded = load_local_tree(&baseline.release_version);
                    loaded.as_ref().map(|(t, _)| t)
                }
            };
            let allocated: BTreeSet<String> = baseline.allocated_nodes.iter().cloned().collect();
            if let Some(tree) = tree {
                let target_key = resolve_tree_node(tree, node)
                    .ok_or_else(|| format!("Passive node '{node}' was not found in snapshot."))?;
                if allocated.contains(&target_key) {
                    is_noop = true;
                    passive_point_cost = Some(0);
                } else {
                    let budget = req.available_points.unwrap_or(20);
                    let cost = bfs_passive_cost(tree, &allocated, &target_key, budget).ok_or_else(
                        || {
                            format!(
                                "Passive node '{node}' is not reachable within {budget} points."
                            )
                        },
                    )?;
                    passive_point_cost = Some(cost);
                }
                if let Some(record) = tree.nodes.get(&target_key) {
                    passive_effects = record.effects.clone();
                    tradeoffs.push(format!(
                        "{}: {} point(s) — {}",
                        record.name,
                        passive_point_cost.unwrap_or(0),
                        record.effects.join("; ")
                    ));
                }
            } else {
                return Err(format!(
                    "Local character tree.json is unavailable for release {}.",
                    baseline.release_version
                ));
            }
        }
        BuildChange::ToggleSupport {
            skill_index,
            support_name,
            add,
            more_damage_pct,
            increased_damage_pct,
        } => {
            let skill = baseline
                .skills
                .get(*skill_index)
                .ok_or("Skill setup index out of range.")?;
            let already = skill
                .supports
                .iter()
                .any(|s| s.eq_ignore_ascii_case(support_name));
            if (*add && already) || (!*add && !already) {
                is_noop = true;
            }
            if let Some(base) = skill.base_hit_damage {
                let before = compute_skill_hit(
                    base,
                    skill.increased_damage_pct,
                    &skill.more_damage_multipliers_pct,
                );
                let after = if is_noop {
                    before
                } else {
                    let mut more = skill.more_damage_multipliers_pct.clone();
                    let mut inc = skill.increased_damage_pct;
                    if *add {
                        if let Some(m) = more_damage_pct {
                            more.push(*m);
                        }
                        if let Some(i) = increased_damage_pct {
                            inc += *i;
                        }
                    } else {
                        if let Some(m) = more_damage_pct
                            && let Some(idx) = more.iter().position(|v| (*v - *m).abs() < 1e-6)
                        {
                            more.remove(idx);
                        }
                        if let Some(i) = increased_damage_pct {
                            inc -= *i;
                        }
                    }
                    compute_skill_hit(base, inc, &more)
                };
                reference_checks.push(ReferenceFormulaCheck {
                    metric: format!("{}_hit_damage", skill.active_gem),
                    formula: "base_hit * (1 + sum_increased/100) * prod(1 + more/100)".into(),
                    before,
                    after,
                    delta: ((after - before) * 100.0).round() / 100.0,
                    tolerance_pct: 0.5,
                    engine_revision: ENGINE_REVISION.into(),
                });
                tradeoffs.push(format!(
                    "{}: {:.2} -> {:.2} ({:+.2})",
                    skill.active_gem,
                    before,
                    after,
                    after - before
                ));
            }
        }
    }

    let ranking_suppressed = !unknown_effects.is_empty();
    let suppression_reason = if ranking_suppressed {
        Some(if pt {
            "Ranking suprimido: mecânicas não suportadas ou modificadores condicionais podem inverter o resultado."
                .into()
        } else {
            "Ranking suppressed: unsupported mechanics or conditional modifiers may reverse the outcome."
                .into()
        })
    } else {
        None
    };

    let summary = if is_noop {
        if pt {
            "Sem alteração efetiva (no-op): delta zero.".into()
        } else {
            "No-op change: zero delta.".into()
        }
    } else if ranking_suppressed {
        if pt {
            "Simulação concluída com ressalvas: ranking suprimido por mecânicas não suportadas."
                .into()
        } else {
            "Simulation completed with caveats: ranking suppressed due to unsupported mechanics."
                .into()
        }
    } else if pt {
        "Simulação reproduzível concluída sob a mesma configuração de inimigo e snapshot.".into()
    } else {
        "Reproducible simulation completed under identical enemy configuration and snapshot.".into()
    };

    let report = SimulationReport {
        campaign_id: campaign_id.to_owned(),
        release_version: baseline.release_version.clone(),
        engine_revision: ENGINE_REVISION.into(),
        cache_key: cache_key.clone(),
        cache_hit: false,
        is_noop,
        ranking_suppressed,
        suppression_reason,
        assumptions: baseline.configuration.clone(),
        item_comparison,
        passive_point_cost,
        passive_effects,
        reference_checks,
        tradeoffs,
        unknown_effects,
        summary,
    };

    cache.entries.insert(cache_key, report.clone());
    save_sim_cache(builds_dir, cache);

    Ok(report)
}

pub fn compare_guide_progress(
    campaign_id: &str,
    current: &BuildSnapshot,
    guide: &BuildSnapshot,
    req: &GuideProgressRequest,
    tree_override: Option<&LocalTreeSummary>,
    locale: Locale,
) -> GuideProgressReport {
    let pt = matches!(locale, Locale::PtBr);
    let allocated: BTreeSet<String> = current.allocated_nodes.iter().cloned().collect();
    let loaded;
    let tree = match tree_override {
        Some(t) => Some(t),
        None => {
            loaded = load_local_tree(&current.release_version);
            loaded.as_ref().map(|(t, _)| t)
        }
    };

    // Find next milestone whose target nodes or required level are not yet complete.
    let next_milestone = guide
        .milestones
        .iter()
        .find(|m| {
            let level_missing = m.required_level.is_some_and(|lvl| current.level < lvl);
            let node_missing = m.target_nodes.iter().any(|n| !allocated.contains(n));
            level_missing || node_missing
        })
        .cloned();

    let mut reachable_target_nodes = Vec::new();
    let mut missing_prerequisites = Vec::new();

    if let Some(m) = &next_milestone {
        if let Some(req_lvl) = m.required_level
            && current.level < req_lvl
        {
            missing_prerequisites.push(if pt {
                format!(
                    "Nível atual {} abaixo do marco ({}).",
                    current.level, req_lvl
                )
            } else {
                format!(
                    "Current level {} is below milestone requirement ({}).",
                    current.level, req_lvl
                )
            });
        }
        for target in &m.target_nodes {
            if allocated.contains(target) {
                continue;
            }
            if let Some(tree) = tree {
                if let Some(key) = resolve_tree_node(tree, target) {
                    if let Some(cost) =
                        bfs_passive_cost(tree, &allocated, &key, req.available_points)
                    {
                        let label = tree
                            .nodes
                            .get(&key)
                            .map(|n| n.name.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&key);
                        reachable_target_nodes.push(format!("{label} ({cost} pts)"));
                    } else {
                        missing_prerequisites.push(format!(
                            "Node '{target}' requires more than {} points or intermediate pathing.",
                            req.available_points
                        ));
                    }
                } else {
                    missing_prerequisites.push(format!("Unresolved milestone node '{target}'."));
                }
            } else {
                missing_prerequisites
                    .push(format!("Target node '{target}' pending local tree.json."));
            }
        }
    }

    let mut gear_gaps = Vec::new();
    for (slot, guide_item) in &guide.items {
        if !guide_item.mandatory {
            continue;
        }
        let has_slot = current
            .items
            .get(slot)
            .is_some_and(|cur| !cur.raw_text.trim().is_empty());
        if !has_slot {
            gear_gaps.push(MandatoryGearGap {
                slot: slot.clone(),
                status: "missing_mandatory_slot".into(),
                substitutions: guide_item.substitutions.clone(),
            });
        }
    }

    let mut skill_mismatches = Vec::new();
    for gskill in &guide.skills {
        let cur_skill = current
            .skills
            .iter()
            .find(|s| s.active_gem.eq_ignore_ascii_case(&gskill.active_gem));
        match cur_skill {
            None => skill_mismatches.push(format!(
                "Missing guide active skill '{}'.",
                gskill.active_gem
            )),
            Some(cur) => {
                for sup in &gskill.supports {
                    if !cur.supports.iter().any(|s| s.eq_ignore_ascii_case(sup)) {
                        skill_mismatches
                            .push(format!("{}: missing support '{}'.", gskill.active_gem, sup));
                    }
                }
            }
        }
    }

    let mut unsupported_mechanics = guide.unsupported_mechanics.clone();
    for m in &current.unsupported_mechanics {
        if !unsupported_mechanics.contains(m) {
            unsupported_mechanics.push(m.clone());
        }
    }

    let guide_title = guide
        .attribution
        .as_ref()
        .map(|a| a.title.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| guide.name.clone());

    let summary = if pt {
        format!(
            "Progresso vs guia '{}': {} nó(s) alcançáveis, {} lacuna(s) de equipamento obrigatório e {} divergência(s) de gemas.",
            guide_title,
            reachable_target_nodes.len(),
            gear_gaps.len(),
            skill_mismatches.len()
        )
    } else {
        format!(
            "Progress vs guide '{}': {} reachable milestone node(s), {} mandatory gear gap(s), {} skill mismatch(es).",
            guide_title,
            reachable_target_nodes.len(),
            gear_gaps.len(),
            skill_mismatches.len()
        )
    };

    GuideProgressReport {
        campaign_id: campaign_id.to_owned(),
        release_version: current.release_version.clone(),
        guide_title,
        next_milestone,
        reachable_target_nodes,
        missing_prerequisites,
        gear_gaps,
        skill_mismatches,
        unsupported_mechanics,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_tree() -> (LocalTreeSummary, String) {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            "passive_start".into(),
            LocalTreeNode {
                key: "passive_start".into(),
                source_id: "ranger_start".into(),
                hash: Some(100),
                name: "Ranger".into(),
                is_free: true,
                adjacent: vec!["passive_step".into()],
                ..Default::default()
            },
        );
        nodes.insert(
            "passive_step".into(),
            LocalTreeNode {
                key: "passive_step".into(),
                source_id: "dex_travel".into(),
                hash: Some(101),
                name: "Dexterity".into(),
                adjacent: vec!["passive_start".into(), "passive_notable".into()],
                effects: vec!["+10 to Dexterity".into()],
                ..Default::default()
            },
        );
        nodes.insert(
            "passive_notable".into(),
            LocalTreeNode {
                key: "passive_notable".into(),
                source_id: "lightning_rod".into(),
                hash: Some(102),
                name: "Lightning Rod".into(),
                adjacent: vec!["passive_step".into()],
                effects: vec!["20% increased Lightning Damage".into()],
                ..Default::default()
            },
        );

        (
            LocalTreeSummary {
                roots: vec!["passive_start".into()],
                nodes,
            },
            "sha256:synthetic_tree".into(),
        )
    }

    fn sample_build_json() -> String {
        json!({
            "schemaVersion": 1,
            "gameId": "poe2",
            "releaseVersion": "1.0.1.2.2",
            "role": "current_character",
            "character": {
                "name": "RangerMain",
                "class": "Ranger",
                "ascendancy": "Deadeye",
                "level": 68,
                "activeWeaponSet": 1,
                "allocatedNodes": ["100", "101"]
            },
            "items": {
                "Boots": {
                    "rawText": "Item Class: Boots\nRarity: Rare\nStorm Stride\nLaced Boots\n--------\n+40 to maximum Life\n+30% to Fire Resistance",
                    "mandatory": false,
                    "substitutions": []
                }
            },
            "skills": [{
                "activeGem": "Lightning Arrow",
                "level": 14,
                "quality": 0,
                "supports": ["Pierce I"],
                "baseHitDamage": 100.0,
                "increasedDamagePct": 50.0,
                "moreDamageMultipliersPct": [20.0]
            }],
            "totals": {
                "totalsIncludeEquipped": true,
                "fireRes": 75.0,
                "coldRes": 75.0,
                "lightningRes": 75.0,
                "dexterity": 112.0,
                "level": 68
            }
        })
        .to_string()
    }

    #[test]
    fn round_trips_json_and_pob_xml_and_rejects_malformed_oversized_wrong_game_and_scripts() {
        let json_snap = decode_build_export(&sample_build_json()).unwrap();
        assert_eq!(json_snap.class, "Ranger");
        assert_eq!(json_snap.ascendancy.as_deref(), Some("Deadeye"));
        assert_eq!(json_snap.allocated_nodes, vec!["100", "101"]);

        let pob_xml = r#"
            <PathOfBuilding>
                <Build className="Ranger" ascendClassName="Deadeye" level="72" poe2Version="1.0.1.2.2"/>
                <Tree><Spec nodes="100,101,102"/></Tree>
                <Skills>
                    <Skill>
                        <Gem nameSpec="Lightning Arrow" level="15" quality="10"/>
                        <Gem nameSpec="Multishot I" skillId="SupportGemScattershot" level="1"/>
                    </Skill>
                </Skills>
                <Items><Item slot="Boots">Item Class: Boots
+50 to maximum Life</Item></Items>
            </PathOfBuilding>
        "#;
        let xml_snap = decode_build_export(pob_xml).unwrap();
        assert_eq!(xml_snap.source_format, "pob2_xml");
        assert_eq!(xml_snap.level, 72);
        assert_eq!(xml_snap.allocated_nodes.len(), 3);
        assert_eq!(xml_snap.skills[0].active_gem, "Lightning Arrow");
        assert_eq!(xml_snap.skills[0].supports, vec!["Multishot I"]);

        // Oversized rejected
        let huge = "a".repeat(MAX_BUILD_INPUT_BYTES + 16);
        assert!(decode_build_export(&huge).is_err());

        // Wrong game rejected
        let wrong_game = json!({"schemaVersion": 1, "gameId": "victoria_3"}).to_string();
        assert!(decode_build_export(&wrong_game).is_err());
        let poe1_xml =
            r#"<PathOfBuilding><Build targetVersion="3_0" className="Witch"/></PathOfBuilding>"#;
        assert!(decode_build_export(poe1_xml).is_err());

        // Script injection / XXE rejected
        let xxe = r#"<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><PathOfBuilding/>"#;
        assert!(decode_build_export(xxe).is_err());
        let lua = r#"{"schemaVersion":1,"gameId":"poe2","note":"loadstring('bad')"}"#;
        assert!(decode_build_export(lua).is_err());
    }

    #[test]
    fn requires_confirmation_rejects_incompatible_version_and_preserves_previous_build_on_failure()
    {
        let dir = std::env::temp_dir().join(format!(
            "coplayer-poe2-builds-save-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&dir).unwrap();

        let raw = sample_build_json();
        let preview = preview_build_import(
            "camp",
            "1.0.1.2.2",
            &BuildImportRequest {
                raw_export: raw.clone(),
                role: None,
                attribution: None,
            },
            Locale::En,
        )
        .unwrap();
        assert!(preview.requires_confirmation);
        assert!(!preview.incompatible_version);

        // Unconfirmed save fails
        assert!(
            confirm_and_save_build(
                "camp",
                "1.0.1.2.2",
                &dir,
                &SaveBuildRequest {
                    raw_export: raw.clone(),
                    role: None,
                    attribution: None,
                    preview_digest: preview.preview_digest.clone(),
                    confirmed: false,
                },
                Locale::En,
            )
            .is_err()
        );

        // Confirmed save succeeds
        let saved = confirm_and_save_build(
            "camp",
            "1.0.1.2.2",
            &dir,
            &SaveBuildRequest {
                raw_export: raw,
                role: None,
                attribution: None,
                preview_digest: preview.preview_digest,
                confirmed: true,
            },
            Locale::En,
        )
        .unwrap();
        assert_eq!(saved.name, "RangerMain");

        // Failed subsequent import (incompatible version) keeps previous build intact
        let bad_ver = sample_build_json().replace("1.0.1.2.2", "0.9.0");
        assert!(
            confirm_and_save_build(
                "camp",
                "1.0.1.2.2",
                &dir,
                &SaveBuildRequest {
                    raw_export: bad_ver,
                    role: None,
                    attribution: None,
                    preview_digest: "sha256:bad".into(),
                    confirmed: true,
                },
                Locale::En,
            )
            .is_err()
        );
        let reloaded = load_campaign_builds("camp", &dir);
        assert_eq!(reloaded.current_character.unwrap().name, "RangerMain");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn simulates_noop_item_swap_reference_formula_preset_mismatch_ranking_suppression_and_cache() {
        let dir = std::env::temp_dir().join(format!(
            "coplayer-poe2-builds-sim-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&dir).unwrap();

        let tree_bundle = synthetic_tree();
        let preview = preview_with_tree(
            "camp",
            "1.0.1.2.2",
            &BuildImportRequest {
                raw_export: sample_build_json(),
                role: None,
                attribution: None,
            },
            Some(&tree_bundle),
            Locale::En,
        )
        .unwrap();
        let baseline = preview.snapshot;

        // 1. No-op swap has zero delta
        let noop = simulate_build_change(
            "camp",
            &dir,
            &baseline,
            &SimulationRequest {
                role: BuildRole::CurrentCharacter,
                change: BuildChange::ItemSwap {
                    slot: "Boots".into(),
                    candidate_text: baseline.items["Boots"].raw_text.clone(),
                },
                candidate_config: None,
                incoming_elemental_hit: None,
                incoming_element: None,
                available_points: None,
            },
            Some(&tree_bundle.0),
            Locale::En,
        )
        .unwrap();
        assert!(noop.is_noop);
        assert!(
            noop.item_comparison
                .as_ref()
                .unwrap()
                .deltas
                .iter()
                .all(|d| d.delta.abs() < 1e-6)
        );

        // 2. One-item swap matches hand calculation (+42 Life, -16% Fire Res -> 59% eff res -> 1000 hit: 250 -> 410)
        let swap_req = SimulationRequest {
            role: BuildRole::CurrentCharacter,
            change: BuildChange::ItemSwap {
                slot: "Boots".into(),
                candidate_text: "Item Class: Boots\nRarity: Rare\nGale Tread\nLaced Boots\n--------\n+82 to maximum Life\n+14% to Fire Resistance".into(),
            },
            candidate_config: None,
            incoming_elemental_hit: Some(1000.0),
            incoming_element: Some("fire".into()),
            available_points: None,
        };
        let swap = simulate_build_change(
            "camp",
            &dir,
            &baseline,
            &swap_req,
            Some(&tree_bundle.0),
            Locale::En,
        )
        .unwrap();
        assert!(!swap.is_noop);
        assert!(!swap.cache_hit);
        let check = &swap.reference_checks[0];
        assert!((check.before - 250.0).abs() < 0.01);
        assert!((check.after - 410.0).abs() < 0.01);

        // Second identical run hits cache
        let cached = simulate_build_change(
            "camp",
            &dir,
            &baseline,
            &swap_req,
            Some(&tree_bundle.0),
            Locale::En,
        )
        .unwrap();
        assert!(cached.cache_hit);

        // 3. Different enemy preset cannot be compared silently
        let mut diff_cfg = baseline.configuration.clone();
        diff_cfg.enemy_preset = "pinnacle_boss".into();
        assert!(
            simulate_build_change(
                "camp",
                &dir,
                &baseline,
                &SimulationRequest {
                    candidate_config: Some(diff_cfg),
                    ..swap_req
                },
                Some(&tree_bundle.0),
                Locale::En,
            )
            .is_err()
        );

        // 4. Reference skill hit formula parity: base 100 * (1 + 0.5) * 1.2 = 180; adding 30% more -> 234.0
        let sup = simulate_build_change(
            "camp",
            &dir,
            &baseline,
            &SimulationRequest {
                role: BuildRole::CurrentCharacter,
                change: BuildChange::ToggleSupport {
                    skill_index: 0,
                    support_name: "Elemental Focus".into(),
                    add: true,
                    more_damage_pct: Some(30.0),
                    increased_damage_pct: None,
                },
                candidate_config: None,
                incoming_elemental_hit: None,
                incoming_element: None,
                available_points: None,
            },
            Some(&tree_bundle.0),
            Locale::En,
        )
        .unwrap();
        assert!((sup.reference_checks[0].before - 180.0).abs() < 0.01);
        assert!((sup.reference_checks[0].after - 234.0).abs() < 0.01);

        // 5. Unsupported mechanic suppresses ranking
        let mut unsup_base = baseline.clone();
        unsup_base
            .unsupported_mechanics
            .push("Custom Trigger Cooldown Loop".into());
        unsup_base.build_digest = "sha256:changed_build".into();
        let suppressed = simulate_build_change(
            "camp",
            &dir,
            &unsup_base,
            &SimulationRequest {
                role: BuildRole::CurrentCharacter,
                change: BuildChange::AllocatePassive {
                    node: "Lightning Rod".into(),
                },
                candidate_config: None,
                incoming_elemental_hit: None,
                incoming_element: None,
                available_points: Some(3),
            },
            Some(&tree_bundle.0),
            Locale::En,
        )
        .unwrap();
        assert!(suppressed.ranking_suppressed);
        assert_eq!(suppressed.passive_point_cost, Some(1));

        // 6. Community guide milestone & mandatory gear gap
        let mut guide = baseline.clone();
        guide.role = BuildRole::CommunityGuide;
        guide.attribution = Some(BuildAttribution {
            author: "TestAuthor".into(),
            title: "LA Deadeye Starter".into(),
            ..Default::default()
        });
        guide.milestones.push(GuideMilestone {
            id: "m1".into(),
            stage: "Early Maps".into(),
            title: "Take Lightning Rod".into(),
            required_level: Some(70),
            target_nodes: vec!["passive_notable".into()],
            mandatory_slots: vec!["Bow".into()],
            notes: None,
        });
        guide.items.insert(
            "Bow".into(),
            BuildItemSlot {
                raw_text: "Mandatory High DPS Bow".into(),
                mandatory: true,
                substitutions: vec!["Crafted Dualstring Bow".into()],
            },
        );
        let progress = compare_guide_progress(
            "camp",
            &baseline,
            &guide,
            &GuideProgressRequest {
                available_points: 2,
            },
            Some(&tree_bundle.0),
            Locale::En,
        );
        assert_eq!(
            progress.reachable_target_nodes,
            vec!["Lightning Rod (1 pts)"]
        );
        assert_eq!(progress.gear_gaps.len(), 1);
        assert_eq!(progress.gear_gaps[0].slot, "Bow");

        let _ = fs::remove_dir_all(&dir);
    }
}
