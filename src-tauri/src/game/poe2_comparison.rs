//! Local PoE2 equipment comparison, survivability checks and Phase 3 crafting/socket remedies.
//! Pure Rust domain rules: no SQLite, no HTTP and no outbound transmission of player items or stats.
use crate::i18n::Locale;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

const MAX_CRAFTING_FILE_BYTES: u64 = 4 * 1024 * 1024;
const DEFAULT_RESISTANCE_CAP: f64 = 75.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatScope {
    Local,
    Global,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonVerdict {
    Tradeoff,
    RiskWarning,
    Equal,
    Uncertain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapStatus {
    AboveCap,
    AtCap,
    BelowCap,
    DroppedBelowCap,
    RecoveredToCap,
    NotApplicable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaSeverity {
    Positive,
    Neutral,
    Warning,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatDelivery {
    Hit,
    DamageOverTime,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependentRequirement {
    pub name: String,
    #[serde(default)]
    pub required_level: Option<u32>,
    #[serde(default)]
    pub required_str: Option<u32>,
    #[serde(default)]
    pub required_dex: Option<u32>,
    #[serde(default)]
    pub required_int: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterTotalsInput {
    #[serde(default = "default_true")]
    pub totals_include_equipped: bool,
    #[serde(default)]
    pub fire_res: Option<f64>,
    #[serde(default)]
    pub cold_res: Option<f64>,
    #[serde(default)]
    pub lightning_res: Option<f64>,
    #[serde(default)]
    pub chaos_res: Option<f64>,
    #[serde(default)]
    pub fire_cap: Option<f64>,
    #[serde(default)]
    pub cold_cap: Option<f64>,
    #[serde(default)]
    pub lightning_cap: Option<f64>,
    #[serde(default)]
    pub chaos_cap: Option<f64>,
    #[serde(default)]
    pub strength: Option<f64>,
    #[serde(default)]
    pub dexterity: Option<f64>,
    #[serde(default)]
    pub intelligence: Option<f64>,
    #[serde(default)]
    pub level: Option<u32>,
    #[serde(default)]
    pub active_weapon_set: Option<String>,
    #[serde(default)]
    pub objective: Option<String>,
    #[serde(default)]
    pub dependent_requirements: Vec<DependentRequirement>,
}

impl Default for CharacterTotalsInput {
    fn default() -> Self {
        Self {
            totals_include_equipped: true,
            fire_res: None,
            cold_res: None,
            lightning_res: None,
            chaos_res: None,
            fire_cap: None,
            cold_cap: None,
            lightning_cap: None,
            chaos_cap: None,
            strength: None,
            dexterity: None,
            intelligence: None,
            level: None,
            active_weapon_set: None,
            objective: None,
            dependent_requirements: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreatInput {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub damage_type: Option<String>,
    #[serde(default)]
    pub delivery: ThreatDelivery,
    #[serde(default)]
    pub ailment: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonRequest {
    pub campaign_id: String,
    pub release_version: String,
    #[serde(default)]
    pub equipped_text: Option<String>,
    #[serde(default)]
    pub candidate_text: Option<String>,
    #[serde(default)]
    pub character: CharacterTotalsInput,
    #[serde(default)]
    pub threat: Option<ThreatInput>,
    #[serde(default)]
    pub capture_stale: bool,
    #[serde(default)]
    pub unknown_buffs: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItem {
    pub name: String,
    pub base_name: Option<String>,
    pub item_class: Option<String>,
    pub rarity: Option<String>,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub sockets_total: Option<u8>,
    pub sockets_filled: Option<u8>,
    pub corrupted: bool,
    pub mirrored: bool,
    pub unidentified: bool,
    pub required_level: Option<u32>,
    pub required_str: Option<u32>,
    pub required_dex: Option<u32>,
    pub required_int: Option<u32>,
    pub stats: BTreeMap<String, f64>,
    pub stat_scopes: BTreeMap<String, StatScope>,
    pub conditional_mods: Vec<String>,
    pub unresolved_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItemSummary {
    pub name: String,
    pub item_class: Option<String>,
    pub rarity: Option<String>,
    pub item_level: Option<u32>,
    pub sockets_total: Option<u8>,
    pub sockets_filled: Option<u8>,
    pub corrupted: bool,
    pub unidentified: bool,
}

impl From<&ParsedItem> for ParsedItemSummary {
    fn from(item: &ParsedItem) -> Self {
        Self {
            name: item.name.clone(),
            item_class: item.item_class.clone(),
            rarity: item.rarity.clone(),
            item_level: item.item_level,
            sockets_total: item.sockets_total,
            sockets_filled: item.sockets_filled,
            corrupted: item.corrupted,
            unidentified: item.unidentified,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatDeltaView {
    pub stat_key: String,
    pub label: String,
    pub unit: String,
    pub scope: StatScope,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub cap: Option<f64>,
    pub cap_status: CapStatus,
    pub severity: DeltaSeverity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementAlert {
    pub source_name: String,
    pub attribute: String,
    pub required: u32,
    pub after_value: f64,
    pub shortfall: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurvivabilityReport {
    pub hypothesis: String,
    pub supporting_evidence: Vec<String>,
    pub practical_check: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftingRemedy {
    pub action_name: String,
    pub kind: String,
    pub slot_effect: String,
    pub consumed_resource: String,
    pub risk_level: String,
    pub warnings: Vec<String>,
    pub evidence_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquipmentComparisonReport {
    pub campaign_id: String,
    pub release_version: String,
    pub verdict: ComparisonVerdict,
    pub equipped: Option<ParsedItemSummary>,
    pub candidate: Option<ParsedItemSummary>,
    pub headline_tradeoff: String,
    pub deltas: Vec<StatDeltaView>,
    pub requirement_alerts: Vec<RequirementAlert>,
    pub survivability: Option<SurvivabilityReport>,
    pub crafting_remedies: Vec<CraftingRemedy>,
    pub conditional_mods: Vec<String>,
    pub unresolved_lines: Vec<String>,
    pub missing_inputs: Vec<String>,
    pub chat_summary: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LocalAugmentSlot {
    pub category: String,
    #[serde(default)]
    pub target_classes: Vec<String>,
    #[serde(default)]
    pub stat_text: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LocalAugment {
    pub key: String,
    pub source_id: String,
    pub name: String,
    #[serde(default)]
    pub type_id: String,
    #[serde(default)]
    pub required_level: Option<u32>,
    #[serde(default)]
    pub slots: BTreeMap<String, LocalAugmentSlot>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LocalCurrency {
    pub key: String,
    pub source_id: String,
    pub name: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub rule_coverage: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct LocalCraftingCatalog {
    pub augments: Vec<LocalAugment>,
    pub currencies: Vec<LocalCurrency>,
}

#[derive(Deserialize)]
struct CraftingFile {
    schema_version: u32,
    game_id: String,
    version: String,
    digest: String,
    augments: serde_json::Value,
    currencies: serde_json::Value,
}

fn poe2_data_root() -> Option<PathBuf> {
    if let Some(root) = env::var_os("COPLAYER_POE2_DIR") {
        let path = PathBuf::from(root);

        return path.is_absolute().then_some(path);
    }

    #[cfg(target_os = "macos")]
    let data = env::home_dir()?.join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let data = PathBuf::from(env::var_os("APPDATA")?);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".local/share")))?;

    Some(data.join("Coplayer/poe2"))
}

pub fn load_local_crafting_from(root: &Path, version: &str) -> Option<LocalCraftingCatalog> {
    if !crate::knowledge::games::poe2_patch_supported(version) {
        return None;
    }

    let path = root.join(version).join("crafting.json");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CRAFTING_FILE_BYTES {
        return None;
    }

    let parsed: CraftingFile = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    if parsed.schema_version != 1 || parsed.game_id != "poe2" || parsed.version != version {
        return None;
    }

    let payload = serde_json::json!({"augments": parsed.augments, "currencies": parsed.currencies});
    let hash = Sha256::digest(serde_json::to_vec(&payload).ok()?);
    if parsed.digest != format!("sha256:{hash:x}") {
        return None;
    }

    let augments: Vec<LocalAugment> = serde_json::from_value(parsed.augments).ok()?;
    let currencies: Vec<LocalCurrency> = serde_json::from_value(parsed.currencies).ok()?;

    Some(LocalCraftingCatalog {
        augments,
        currencies,
    })
}

pub fn load_local_crafting(version: &str) -> Option<LocalCraftingCatalog> {
    let root = poe2_data_root()?;

    load_local_crafting_from(&root, version.trim())
}

fn extract_first_number(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        let is_sign =
            matches!(ch, b'+' | b'-') && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit();
        if ch.is_ascii_digit() || is_sign {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || matches!(bytes[i], b'.' | b','))
            {
                i += 1;
            }
            let raw = text[start..i].replace(',', ".");
            if let Ok(value) = raw.parse::<f64>() {
                return Some(value);
            }
        } else {
            i += 1;
        }
    }

    None
}

fn normalize_item_class(raw: &str) -> String {
    let low = raw.trim().to_lowercase();
    match low.as_str() {
        "boots" | "botas" => "Boots".into(),
        "body armours" | "body armour" | "peitorais" | "peitoral" => "Body Armour".into(),
        "helmets" | "helmet" | "elmos" | "elmo" => "Helmet".into(),
        "gloves" | "luvas" => "Gloves".into(),
        "rings" | "ring" | "anéis" | "anel" => "Ring".into(),
        "amulets" | "amulet" | "amuletos" | "amuleto" => "Amulet".into(),
        "belts" | "belt" | "cintos" | "cinto" => "Belt".into(),
        "bows" | "bow" | "arcos" | "arco" => "Bow".into(),
        "crossbows" | "crossbow" | "bestas" | "besta" => "Crossbow".into(),
        "shields" | "shield" | "escudos" | "escudo" => "Shield".into(),
        "foci" | "focus" | "focos" | "foco" => "Focus".into(),
        "wands" | "wand" | "varinhas" | "varinha" => "Wand".into(),
        "staves" | "staff" | "cajados" | "cajado" => "Staff".into(),
        "sceptres" | "sceptre" | "cetros" | "cetro" => "Sceptre".into(),
        "quarterstaves" | "quarterstaff" | "bastões" | "bastão" => "Quarterstaff".into(),
        _ => raw.trim().to_owned(),
    }
}

fn is_conditional_line(low: &str) -> bool {
    [
        "while ",
        "if you",
        "recently",
        "on kill",
        "during ",
        "when hit",
        "on block",
        "enquanto ",
        "se você",
        "se voce",
        "recentemente",
        "ao matar",
        "durante ",
        "ao bloquear",
    ]
    .iter()
    .any(|marker| low.contains(marker))
}

fn add_stat(item: &mut ParsedItem, key: &str, value: f64, scope: StatScope) {
    *item.stats.entry(key.to_owned()).or_insert(0.0) += value;
    item.stat_scopes.entry(key.to_owned()).or_insert(scope);
}

fn parse_modifier_line(item: &mut ParsedItem, line: &str) {
    let clean = line
        .trim()
        .trim_end_matches("(implicit)")
        .trim_end_matches("(implícito)")
        .trim_end_matches("(enchant)")
        .trim_end_matches("(rune)")
        .trim_end_matches("(runa)")
        .trim();
    if clean.is_empty() {
        return;
    }

    let low = clean.to_lowercase();
    if is_conditional_line(&low) {
        item.conditional_mods.push(clean.to_owned());
        return;
    }

    let Some(val) = extract_first_number(clean) else {
        item.unresolved_lines.push(clean.to_owned());
        return;
    };

    let signed = if low.contains("reduced ") || low.contains("reduzid") {
        -val.abs()
    } else {
        val
    };

    if low.contains("all elemental resistances")
        || low.contains("todas as resistências elementais")
        || low.contains("todas as resistencias elementais")
    {
        add_stat(item, "fire_res", signed, StatScope::Global);
        add_stat(item, "cold_res", signed, StatScope::Global);
        add_stat(item, "lightning_res", signed, StatScope::Global);
        return;
    }

    if low.contains("fire resistance")
        || low.contains("resistência a fogo")
        || low.contains("resistencia a fogo")
    {
        add_stat(item, "fire_res", signed, StatScope::Global);
        return;
    }

    if low.contains("cold resistance")
        || low.contains("resistência a frio")
        || low.contains("resistencia a frio")
        || low.contains("resistência a gelo")
    {
        add_stat(item, "cold_res", signed, StatScope::Global);
        return;
    }

    if low.contains("lightning resistance")
        || low.contains("resistência a raio")
        || low.contains("resistencia a raio")
    {
        add_stat(item, "lightning_res", signed, StatScope::Global);
        return;
    }

    if low.contains("chaos resistance")
        || low.contains("resistência a caos")
        || low.contains("resistencia a caos")
    {
        add_stat(item, "chaos_res", signed, StatScope::Global);
        return;
    }

    if low.contains("all attributes") || low.contains("todos os atributos") {
        add_stat(item, "strength", signed, StatScope::Global);
        add_stat(item, "dexterity", signed, StatScope::Global);
        add_stat(item, "intelligence", signed, StatScope::Global);
        return;
    }

    if low.contains("to strength") || low.contains("de força") || low.contains("de forca") {
        add_stat(item, "strength", signed, StatScope::Global);
        return;
    }

    if low.contains("to dexterity") || low.contains("de destreza") {
        add_stat(item, "dexterity", signed, StatScope::Global);
        return;
    }

    if low.contains("to intelligence")
        || low.contains("de inteligência")
        || low.contains("de inteligencia")
    {
        add_stat(item, "intelligence", signed, StatScope::Global);
        return;
    }

    if low.contains("maximum life") || low.contains("vida máxima") || low.contains("vida maxima") {
        if low.contains('%') {
            item.unresolved_lines.push(clean.to_owned());
        } else {
            add_stat(item, "max_life", signed, StatScope::Global);
        }
        return;
    }

    if low.contains("maximum mana") || low.contains("mana máxima") || low.contains("mana maxima") {
        if low.contains('%') {
            item.unresolved_lines.push(clean.to_owned());
        } else {
            add_stat(item, "max_mana", signed, StatScope::Global);
        }
        return;
    }

    if (low.contains("to spirit") || low.contains("de espírito") || low.contains("de espirito"))
        && !low.contains("per ")
        && !low.contains("por ")
    {
        add_stat(item, "spirit", signed, StatScope::Global);
        return;
    }

    if low.contains("movement speed") || low.contains("velocidade de movimento") {
        add_stat(item, "movement_speed", signed, StatScope::Global);
        return;
    }

    // Keep local armour/evasion/ES % lines out of additive totals if base property already includes them.
    item.unresolved_lines.push(clean.to_owned());
}

/// Parse PoE2 clipboard item text in English or Brazilian Portuguese.
pub fn parse_item_text(raw: &str) -> ParsedItem {
    let mut item = ParsedItem::default();
    let sections: Vec<Vec<&str>> = raw
        .split("--------")
        .map(|block| {
            block
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|lines| !lines.is_empty())
        .collect();

    if sections.is_empty() {
        return item;
    }

    // Section 0: item class, rarity, name, base name.
    let mut title_lines = Vec::new();
    for line in &sections[0] {
        if let Some(rest) = line
            .strip_prefix("Item Class:")
            .or_else(|| line.strip_prefix("Classe do Item:"))
        {
            item.item_class = Some(normalize_item_class(rest));
        } else if let Some(rest) = line
            .strip_prefix("Rarity:")
            .or_else(|| line.strip_prefix("Raridade:"))
        {
            item.rarity = Some(rest.trim().to_owned());
        } else {
            title_lines.push(*line);
        }
    }

    if !title_lines.is_empty() {
        item.name = title_lines.join(" — ");
        item.base_name = title_lines.last().map(|s| (*s).to_owned());
    }

    for section in sections.iter().skip(1) {
        let first_low = section[0].to_lowercase();
        if first_low.starts_with("requirements:") || first_low.starts_with("requisitos:") {
            for line in section.iter().skip(1) {
                let low = line.to_lowercase();
                if let Some(val) = extract_first_number(line).map(|v| v.max(0.0) as u32) {
                    if low.starts_with("level:")
                        || low.starts_with("nível:")
                        || low.starts_with("nivel:")
                    {
                        item.required_level = Some(val);
                    } else if low.starts_with("str:") || low.starts_with("for:") {
                        item.required_str = Some(val);
                    } else if low.starts_with("dex:") || low.starts_with("des:") {
                        item.required_dex = Some(val);
                    } else if low.starts_with("int:") {
                        item.required_int = Some(val);
                    }
                }
            }
            continue;
        }

        let mut is_meta_section = false;
        for line in section {
            let low = line.to_lowercase();
            if low == "corrupted" || low == "corrompido" {
                item.corrupted = true;
                is_meta_section = true;
            } else if low == "mirrored" || low == "espelhado" {
                item.mirrored = true;
                is_meta_section = true;
            } else if low == "unidentified"
                || low == "não identificado"
                || low == "nao identificado"
            {
                item.unidentified = true;
                is_meta_section = true;
            } else if low.starts_with("item level:")
                || low.starts_with("nível do item:")
                || low.starts_with("nivel do item:")
            {
                item.item_level = extract_first_number(line).map(|v| v.max(0.0) as u32);
                is_meta_section = true;
            } else if low.starts_with("quality:") || low.starts_with("qualidade:") {
                item.quality = extract_first_number(line).map(|v| v.max(0.0) as u32);
                is_meta_section = true;
            } else if low.starts_with("sockets:") || low.starts_with("encaixes:") {
                if let Some((_, rest)) = line.split_once(':') {
                    let tokens: Vec<_> = rest.split_whitespace().collect();
                    let total = tokens.len().min(6) as u8;
                    let empty = tokens
                        .iter()
                        .filter(|t| t.eq_ignore_ascii_case("S"))
                        .count() as u8;
                    item.sockets_total = Some(total);
                    item.sockets_filled = Some(total.saturating_sub(empty));
                }
                is_meta_section = true;
            } else if low.starts_with("armour:") || low.starts_with("armadura:") {
                if let Some(val) = extract_first_number(line) {
                    add_stat(&mut item, "armour", val, StatScope::Local);
                }
                is_meta_section = true;
            } else if low.starts_with("evasion rating:")
                || low.starts_with("taxa de evasão:")
                || low.starts_with("taxa de evasao:")
            {
                if let Some(val) = extract_first_number(line) {
                    add_stat(&mut item, "evasion", val, StatScope::Local);
                }
                is_meta_section = true;
            } else if low.starts_with("energy shield:") || low.starts_with("escudo de energia:") {
                if let Some(val) = extract_first_number(line) {
                    add_stat(&mut item, "energy_shield", val, StatScope::Local);
                }
                is_meta_section = true;
            } else if low.starts_with("spirit:")
                || low.starts_with("espírito:")
                || low.starts_with("espirito:")
            {
                if let Some(val) = extract_first_number(line) {
                    add_stat(&mut item, "spirit", val, StatScope::Local);
                }
                is_meta_section = true;
            }
        }

        if is_meta_section {
            continue;
        }

        for line in section {
            parse_modifier_line(&mut item, line);
        }
    }

    if item.name.is_empty() {
        item.name = raw
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Unknown item")
            .to_owned();
    }

    item
}

fn stat_label(key: &str, locale: Locale) -> (&'static str, &'static str) {
    match (key, locale) {
        ("fire_res", Locale::PtBr) => ("Resistência a Fogo", "%"),
        ("fire_res", Locale::En) => ("Fire Resistance", "%"),
        ("cold_res", Locale::PtBr) => ("Resistência a Frio", "%"),
        ("cold_res", Locale::En) => ("Cold Resistance", "%"),
        ("lightning_res", Locale::PtBr) => ("Resistência a Raio", "%"),
        ("lightning_res", Locale::En) => ("Lightning Resistance", "%"),
        ("chaos_res", Locale::PtBr) => ("Resistência a Caos", "%"),
        ("chaos_res", Locale::En) => ("Chaos Resistance", "%"),
        ("strength", Locale::PtBr) => ("Força", ""),
        ("strength", Locale::En) => ("Strength", ""),
        ("dexterity", Locale::PtBr) => ("Destreza", ""),
        ("dexterity", Locale::En) => ("Dexterity", ""),
        ("intelligence", Locale::PtBr) => ("Inteligência", ""),
        ("intelligence", Locale::En) => ("Intelligence", ""),
        ("max_life", Locale::PtBr) => ("Vida Máxima", ""),
        ("max_life", Locale::En) => ("Maximum Life", ""),
        ("max_mana", Locale::PtBr) => ("Mana Máxima", ""),
        ("max_mana", Locale::En) => ("Maximum Mana", ""),
        ("spirit", Locale::PtBr) => ("Espírito", ""),
        ("spirit", Locale::En) => ("Spirit", ""),
        ("movement_speed", Locale::PtBr) => ("Velocidade de Movimento", "%"),
        ("movement_speed", Locale::En) => ("Movement Speed", "%"),
        ("armour", Locale::PtBr) => ("Armadura (base)", ""),
        ("armour", Locale::En) => ("Armour (base)", ""),
        ("evasion", Locale::PtBr) => ("Evasão (base)", ""),
        ("evasion", Locale::En) => ("Evasion (base)", ""),
        ("energy_shield", Locale::PtBr) => ("Escudo de Energia (base)", ""),
        ("energy_shield", Locale::En) => ("Energy Shield (base)", ""),
        _ => ("Stat", ""),
    }
}

fn character_total(character: &CharacterTotalsInput, key: &str) -> Option<f64> {
    match key {
        "fire_res" => character.fire_res,
        "cold_res" => character.cold_res,
        "lightning_res" => character.lightning_res,
        "chaos_res" => character.chaos_res,
        "strength" => character.strength,
        "dexterity" => character.dexterity,
        "intelligence" => character.intelligence,
        _ => None,
    }
}

fn resistance_cap(character: &CharacterTotalsInput, key: &str) -> Option<f64> {
    match key {
        "fire_res" => Some(character.fire_cap.unwrap_or(DEFAULT_RESISTANCE_CAP)),
        "cold_res" => Some(character.cold_cap.unwrap_or(DEFAULT_RESISTANCE_CAP)),
        "lightning_res" => Some(character.lightning_cap.unwrap_or(DEFAULT_RESISTANCE_CAP)),
        "chaos_res" => Some(character.chaos_cap.unwrap_or(DEFAULT_RESISTANCE_CAP)),
        _ => None,
    }
}

fn matches_slot_category(item_class: &str, category: &str, targets: &[String]) -> bool {
    let cls = item_class.trim().to_lowercase();
    let cat = category.trim().to_lowercase();

    if cat == "all" || cls == cat {
        return true;
    }

    if targets.iter().any(|t| {
        let low = t.to_lowercase();
        low == cls || low == format!("{cls}s") || low.contains(&cls)
    }) {
        return true;
    }

    let is_armour = matches!(
        cls.as_str(),
        "body armour"
            | "helmet"
            | "gloves"
            | "boots"
            | "shield"
            | "towershield"
            | "buckler"
            | "targe"
            | "crestshield"
    );
    let is_martial = matches!(
        cls.as_str(),
        "bow"
            | "crossbow"
            | "one hand sword"
            | "two hand sword"
            | "one hand axe"
            | "two hand axe"
            | "one hand mace"
            | "two hand mace"
            | "spear"
            | "flail"
            | "dagger"
            | "claw"
            | "warstaff"
            | "quarterstaff"
    );

    (cat == "armour" && is_armour) || (cat == "martial weapon" && is_martial)
}

fn find_phase3_remedies(
    candidate: &ParsedItem,
    deltas: &[StatDeltaView],
    alerts: &[RequirementAlert],
    crafting: Option<&LocalCraftingCatalog>,
    locale: Locale,
) -> Vec<CraftingRemedy> {
    let mut remedies = Vec::new();
    let Some(item_class) = candidate.item_class.as_deref() else {
        return remedies;
    };

    let mut needed_terms: Vec<(&str, &str)> = Vec::new();
    for d in deltas {
        if matches!(
            d.cap_status,
            CapStatus::DroppedBelowCap | CapStatus::BelowCap
        ) {
            let term = match d.stat_key.as_str() {
                "fire_res" => "fire resistance",
                "cold_res" => "cold resistance",
                "lightning_res" => "lightning resistance",
                "chaos_res" => "chaos resistance",
                _ => continue,
            };
            needed_terms.push((d.stat_key.as_str(), term));
        }
    }
    for alert in alerts {
        let term = match alert.attribute.as_str() {
            "Strength" | "Força" => "strength",
            "Dexterity" | "Destreza" => "dexterity",
            "Intelligence" | "Inteligência" => "intelligence",
            _ => continue,
        };
        needed_terms.push((alert.attribute.as_str(), term));
    }

    if needed_terms.is_empty() {
        return remedies;
    }

    if candidate.corrupted || candidate.mirrored {
        remedies.push(CraftingRemedy {
            action_name: match locale {
                Locale::PtBr => "Item corrompido/espelhado".into(),
                Locale::En => "Corrupted / mirrored item".into(),
            },
            kind: "restriction".into(),
            slot_effect: match locale {
                Locale::PtBr => {
                    "Não é possível adicionar encaixes ou aplicar orbs/runas padrão nesta peça."
                        .into()
                }
                Locale::En => {
                    "Cannot add sockets or apply standard orbs/runes to this item.".into()
                }
            },
            consumed_resource: String::new(),
            risk_level: "blocked".into(),
            warnings: vec![match locale {
                Locale::PtBr => "Compense o déficit em outra peça ou na árvore de passivas.".into(),
                Locale::En => {
                    "Compensate the deficit on another gear slot or the passive tree.".into()
                }
            }],
            evidence_id: "corrupted_restriction".into(),
        });
        return remedies;
    }

    let open_sockets = match (candidate.sockets_total, candidate.sockets_filled) {
        (Some(total), Some(filled)) => total.saturating_sub(filled),
        (Some(total), None) => total,
        _ => 0,
    };

    if open_sockets == 0
        && (matches_slot_category(item_class, "Armour", &[])
            || matches_slot_category(item_class, "Martial Weapon", &[]))
    {
        remedies.push(CraftingRemedy {
            action_name: "Artificer's Orb".into(),
            kind: "socket".into(),
            slot_effect: match locale {
                Locale::PtBr => format!("Adiciona 1 encaixe em {item_class} (até o limite da base) preservando os modificadores existentes."),
                Locale::En => format!("Adds 1 socket to {item_class} (up to base cap) while preserving existing modifiers."),
            },
            consumed_resource: "1x Artificer's Orb".into(),
            risk_level: "safe".into(),
            warnings: Vec::new(),
            evidence_id: "Metadata/Items/Currency/CurrencyAddEquipmentSocket".into(),
        });
    }

    let Some(catalog) = crafting else {
        return remedies;
    };

    let mut seen = BTreeSet::new();
    for (_, term) in &needed_terms {
        for augment in &catalog.augments {
            if remedies.len() >= 4 || !seen.insert(augment.source_id.as_str()) {
                continue;
            }

            let matched = augment
                .slots
                .values()
                .find(|eff| eff.category.eq_ignore_ascii_case(item_class))
                .or_else(|| {
                    augment.slots.values().find(|eff| {
                        matches_slot_category(item_class, &eff.category, &eff.target_classes)
                    })
                });
            let Some(slot_eff) = matched else {
                continue;
            };

            let effect_joined = slot_eff.stat_text.join("; ");
            if !effect_joined.to_lowercase().contains(term) {
                continue;
            }

            let mut warnings = vec![match locale {
                Locale::PtBr => "Encaixar consome o item; substituir uma runa/núcleo depois destrói o anterior.".into(),
                Locale::En => "Socketing consumes the augment; overwriting a socketed Rune or Soul Core later destroys it.".into(),
            }];
            if open_sockets == 0 {
                warnings.push(match locale {
                    Locale::PtBr => "Sem encaixe livre detectado: confirme se há encaixe aberto ou use Artificer's Orb primeiro.".into(),
                    Locale::En => "No open socket detected: confirm an open socket or add one with Artificer's Orb first.".into(),
                });
            }

            remedies.push(CraftingRemedy {
                action_name: augment.name.clone(),
                kind: augment.type_id.to_lowercase(),
                slot_effect: format!("{} ({}): {}", item_class, slot_eff.category, effect_joined),
                consumed_resource: format!("1x {}", augment.name),
                risk_level: if open_sockets > 0 {
                    "low".into()
                } else {
                    "caution".into()
                },
                warnings,
                evidence_id: augment.source_id.clone(),
            });
        }
    }

    remedies
}

fn evaluate_survivability(
    threat: &ThreatInput,
    deltas: &[StatDeltaView],
    uncertain_context: bool,
    locale: Locale,
) -> SurvivabilityReport {
    let mut evidence = Vec::new();
    let dmg = threat
        .damage_type
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    let target_res_key = match dmg.as_str() {
        "fire" | "fogo" => Some("fire_res"),
        "cold" | "frio" | "gelo" => Some("cold_res"),
        "lightning" | "raio" => Some("lightning_res"),
        "chaos" | "caos" => Some("chaos_res"),
        _ => None,
    };

    if let Some(res_key) = target_res_key
        && let Some(delta) = deltas.iter().find(|d| d.stat_key == res_key)
    {
        evidence.push(format!(
            "{}: {:.0}% → {:.0}% (cap {:.0}%)",
            delta.label,
            delta.before,
            delta.after,
            delta.cap.unwrap_or(DEFAULT_RESISTANCE_CAP)
        ));
    }

    if threat.delivery == ThreatDelivery::DamageOverTime {
        evidence.push(match locale {
            Locale::PtBr => "Dano ao longo do tempo (DoT) ignora Evasão e Armadura padrão; depende de resistência, pool efetivo e recuperação.".into(),
            Locale::En => "Damage over time bypasses Evasion and standard Armour; mitigation relies on resistance, effective pool and recovery.".into(),
        });
    }

    if let Some(ailment) = threat.ailment.as_deref().filter(|s| !s.trim().is_empty()) {
        evidence.push(match locale {
            Locale::PtBr => format!("Ailment observado: {ailment}."),
            Locale::En => format!("Observed ailment: {ailment}."),
        });
    }

    if uncertain_context {
        evidence.push(match locale {
            Locale::PtBr => "Contexto incompleto (captura antiga ou buffs desconhecidos): hipótese preliminar, não prova a causa da morte.".into(),
            Locale::En => "Incomplete context (stale capture or unknown buffs): preliminary hypothesis, not proof of cause of death.".into(),
        });
    }

    let dropped_matching_res = target_res_key.is_some_and(|key| {
        deltas.iter().any(|d| {
            d.stat_key == key
                && matches!(
                    d.cap_status,
                    CapStatus::DroppedBelowCap | CapStatus::BelowCap
                )
        })
    });

    let (hypothesis, practical_check) = if dropped_matching_res {
        match locale {
            Locale::PtBr => (
                format!("Hipótese principal: a queda de resistência contra dano de {} aumenta diretamente o dano recebido por esta ameaça.", threat.damage_type.as_deref().unwrap_or("elemental")),
                "Feche a resistência até o cap (75%) antes de aceitar a troca ou compense o déficit com uma runa/peça complementar.".into(),
            ),
            Locale::En => (
                format!("Primary hypothesis: dropping {} resistance below cap directly increases incoming damage from this threat.", threat.damage_type.as_deref().unwrap_or("elemental")),
                "Restore resistance to cap (75%) before making the swap or offset the deficit with a matching rune or gear slot.".into(),
            ),
        }
    } else if threat.delivery == ThreatDelivery::DamageOverTime {
        match locale {
            Locale::PtBr => (
                "Hipótese: dano sustentado (DoT) está superando sua resistência e recuperação atual.".into(),
                "Verifique sua resistência do tipo de dano, taxa de recuperação/frasco de vida e imunidade/remoção do ailment observado.".into(),
            ),
            Locale::En => (
                "Hypothesis: sustained damage over time is outpacing your matching resistance and recovery.".into(),
                "Check your matching damage resistance, life recovery/flask uptime, and ailment removal or mitigation.".into(),
            ),
        }
    } else {
        match locale {
            Locale::PtBr => (
                "Hipótese preliminar: valide se a ameaça é golpe único (Hit) ou dano contínuo (DoT) e compare contra suas resistências e vida efetiva.".into(),
                "Confirme suas resistências atuais no painel do personagem e se há modificadores de área ou debuffs ativos durante o encontro.".into(),
            ),
            Locale::En => (
                "Preliminary hypothesis: confirm whether the threat is a single Hit or Damage over Time and check matching resistance and effective life pool.".into(),
                "Verify your current character sheet resistances and whether area modifiers or debuffs were active during the encounter.".into(),
            ),
        }
    };

    SurvivabilityReport {
        hypothesis,
        supporting_evidence: evidence,
        practical_check,
    }
}

/// Compare equipped vs candidate PoE2 items locally against optional character totals and threat.
pub fn compare_equipment(
    req: &ComparisonRequest,
    crafting: Option<&LocalCraftingCatalog>,
    locale: Locale,
) -> EquipmentComparisonReport {
    let mut missing_inputs = Vec::new();
    let equipped_raw = req
        .equipped_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let candidate_raw = req
        .candidate_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let equipped = equipped_raw.map(parse_item_text);
    let candidate = candidate_raw.map(parse_item_text);

    if equipped.is_none() {
        missing_inputs.push(match locale {
            Locale::PtBr => "Cole o texto do item atualmente equipado (Ctrl+C no jogo).".into(),
            Locale::En => "Paste the currently equipped item text (Ctrl+C in game).".into(),
        });
    }
    if candidate.is_none() {
        missing_inputs.push(match locale {
            Locale::PtBr => "Cole o texto do item candidato para calcular os deltas.".into(),
            Locale::En => "Paste the candidate item text to calculate deltas.".into(),
        });
    }

    if equipped.is_none() || candidate.is_none() {
        let headline: String = match locale {
            Locale::PtBr => {
                "Comparação incompleta: faltam os dois itens para calcular o trade-off.".into()
            }
            Locale::En => {
                "Incomplete comparison: both items are required to compute trade-offs.".into()
            }
        };
        let survivability = req
            .threat
            .as_ref()
            .map(|t| evaluate_survivability(t, &[], true, locale));

        return EquipmentComparisonReport {
            campaign_id: req.campaign_id.clone(),
            release_version: req.release_version.clone(),
            verdict: ComparisonVerdict::Uncertain,
            equipped: equipped.as_ref().map(ParsedItemSummary::from),
            candidate: candidate.as_ref().map(ParsedItemSummary::from),
            headline_tradeoff: headline.clone(),
            deltas: Vec::new(),
            requirement_alerts: Vec::new(),
            survivability,
            crafting_remedies: Vec::new(),
            conditional_mods: Vec::new(),
            unresolved_lines: Vec::new(),
            missing_inputs,
            chat_summary: headline,
        };
    }

    let eq = equipped.unwrap();
    let cand = candidate.unwrap();

    let stat_order = [
        "fire_res",
        "cold_res",
        "lightning_res",
        "chaos_res",
        "strength",
        "dexterity",
        "intelligence",
        "max_life",
        "max_mana",
        "spirit",
        "movement_speed",
        "armour",
        "evasion",
        "energy_shield",
    ];

    let mut deltas = Vec::new();
    let mut after_values = BTreeMap::<String, f64>::new();
    let mut missing_res_totals = false;

    for key in stat_order {
        let eq_val = *eq.stats.get(key).unwrap_or(&0.0);
        let cand_val = *cand.stats.get(key).unwrap_or(&0.0);
        let total = character_total(&req.character, key);

        if eq_val == 0.0 && cand_val == 0.0 && total.is_none() {
            continue;
        }

        let delta = cand_val - eq_val;
        let (before, after) = match total {
            Some(t) if req.character.totals_include_equipped => (t, t - eq_val + cand_val),
            Some(t) => (t + eq_val, t + cand_val),
            None => (eq_val, cand_val),
        };
        after_values.insert(key.to_owned(), after);

        let cap = resistance_cap(&req.character, key);
        let (cap_status, severity) = match (cap, total) {
            (Some(c), Some(_)) => {
                if before >= c && after < c {
                    (CapStatus::DroppedBelowCap, DeltaSeverity::Critical)
                } else if before < c && after >= c {
                    (CapStatus::RecoveredToCap, DeltaSeverity::Positive)
                } else if after < c {
                    (
                        CapStatus::BelowCap,
                        if delta < 0.0 {
                            DeltaSeverity::Critical
                        } else if delta > 0.0 {
                            DeltaSeverity::Positive
                        } else {
                            DeltaSeverity::Warning
                        },
                    )
                } else if (after - c).abs() < f64::EPSILON {
                    (CapStatus::AtCap, DeltaSeverity::Neutral)
                } else {
                    (CapStatus::AboveCap, DeltaSeverity::Neutral)
                }
            }
            (Some(_), None) => {
                if delta < 0.0 {
                    missing_res_totals = true;
                }
                (
                    CapStatus::NotApplicable,
                    if delta > 0.0 {
                        DeltaSeverity::Positive
                    } else if delta < 0.0 {
                        DeltaSeverity::Warning
                    } else {
                        DeltaSeverity::Neutral
                    },
                )
            }
            (None, _) => (
                CapStatus::NotApplicable,
                if delta > 0.0 {
                    DeltaSeverity::Positive
                } else if delta < 0.0 {
                    DeltaSeverity::Warning
                } else {
                    DeltaSeverity::Neutral
                },
            ),
        };

        let (label, unit) = stat_label(key, locale);
        let scope = cand
            .stat_scopes
            .get(key)
            .or_else(|| eq.stat_scopes.get(key))
            .copied()
            .unwrap_or(StatScope::Global);

        deltas.push(StatDeltaView {
            stat_key: key.to_owned(),
            label: label.to_owned(),
            unit: unit.to_owned(),
            scope,
            before,
            after,
            delta,
            cap,
            cap_status,
            severity,
        });
    }

    if missing_res_totals {
        missing_inputs.push(match locale {
            Locale::PtBr => "Informe suas resistências totais atuais para confirmar se a perda derruba abaixo do cap (75%).".into(),
            Locale::En => "Provide current resistance totals to check whether the loss drops below cap (75%).".into(),
        });
    }

    // Check attribute & level requirements on the candidate and all dependent skills/items.
    let mut requirement_alerts = Vec::new();
    let mut checks = Vec::new();
    checks.push(DependentRequirement {
        name: cand.name.clone(),
        required_level: cand.required_level,
        required_str: cand.required_str,
        required_dex: cand.required_dex,
        required_int: cand.required_int,
    });
    checks.extend(req.character.dependent_requirements.iter().cloned());

    for dep in &checks {
        if let (Some(req_lvl), Some(char_lvl)) = (dep.required_level, req.character.level)
            && char_lvl < req_lvl
        {
            requirement_alerts.push(RequirementAlert {
                source_name: dep.name.clone(),
                attribute: match locale {
                    Locale::PtBr => "Nível".into(),
                    Locale::En => "Level".into(),
                },
                required: req_lvl,
                after_value: f64::from(char_lvl),
                shortfall: f64::from(req_lvl - char_lvl),
            });
        }

        for (attr_key, req_opt) in [
            ("strength", dep.required_str),
            ("dexterity", dep.required_dex),
            ("intelligence", dep.required_int),
        ] {
            let Some(req_val) = req_opt else {
                continue;
            };
            if req.character.strength.is_none() && attr_key == "strength"
                || req.character.dexterity.is_none() && attr_key == "dexterity"
                || req.character.intelligence.is_none() && attr_key == "intelligence"
            {
                continue;
            }
            if let Some(&after_val) = after_values.get(attr_key)
                && after_val < f64::from(req_val)
            {
                let (label, _) = stat_label(attr_key, locale);
                requirement_alerts.push(RequirementAlert {
                    source_name: dep.name.clone(),
                    attribute: label.to_owned(),
                    required: req_val,
                    after_value: after_val,
                    shortfall: f64::from(req_val) - after_val,
                });
            }
        }
    }

    let uncertain_context =
        req.capture_stale || req.unknown_buffs || eq.unidentified || cand.unidentified;
    if req.capture_stale {
        missing_inputs.push(match locale {
            Locale::PtBr => {
                "Captura marcada como antiga: confirme os valores atuais antes de decidir.".into()
            }
            Locale::En => {
                "Capture is marked stale: confirm current values before making a decision.".into()
            }
        });
    }
    if req.unknown_buffs {
        missing_inputs.push(match locale {
            Locale::PtBr => {
                "Buffs ativos desconhecidos: valores totais podem variar fora de combate.".into()
            }
            Locale::En => {
                "Unknown active buffs: character totals may differ outside combat.".into()
            }
        });
    }
    if eq.unidentified || cand.unidentified {
        missing_inputs.push(match locale {
            Locale::PtBr => {
                "Item não identificado: identifique o item antes de comparar modificadores.".into()
            }
            Locale::En => "Unidentified item: identify the item before comparing modifiers.".into(),
        });
    }

    let all_zero = deltas.iter().all(|d| d.delta.abs() < f64::EPSILON)
        && eq.stats == cand.stats
        && eq.conditional_mods == cand.conditional_mods
        && eq.unresolved_lines == cand.unresolved_lines;
    let has_critical = !requirement_alerts.is_empty()
        || deltas.iter().any(|d| d.severity == DeltaSeverity::Critical);

    let verdict = if uncertain_context {
        ComparisonVerdict::Uncertain
    } else if has_critical {
        ComparisonVerdict::RiskWarning
    } else if all_zero {
        ComparisonVerdict::Equal
    } else {
        ComparisonVerdict::Tradeoff
    };

    let survivability = req
        .threat
        .as_ref()
        .map(|t| evaluate_survivability(t, &deltas, uncertain_context, locale));
    let crafting_remedies =
        find_phase3_remedies(&cand, &deltas, &requirement_alerts, crafting, locale);

    let mut conditional_mods = Vec::new();
    for line in &eq.conditional_mods {
        conditional_mods.push(format!("[{}] {line}", eq.name));
    }
    for line in &cand.conditional_mods {
        conditional_mods.push(format!("[{}] {line}", cand.name));
    }

    let mut unresolved_lines = Vec::new();
    for line in &eq.unresolved_lines {
        unresolved_lines.push(format!("[{}] {line}", eq.name));
    }
    for line in &cand.unresolved_lines {
        unresolved_lines.push(format!("[{}] {line}", cand.name));
    }

    let headline_tradeoff = build_headline(verdict, &deltas, &requirement_alerts, locale);
    let chat_summary = build_chat_summary(
        &eq,
        &cand,
        &headline_tradeoff,
        &deltas,
        &requirement_alerts,
        &crafting_remedies,
        locale,
    );

    EquipmentComparisonReport {
        campaign_id: req.campaign_id.clone(),
        release_version: req.release_version.clone(),
        verdict,
        equipped: Some(ParsedItemSummary::from(&eq)),
        candidate: Some(ParsedItemSummary::from(&cand)),
        headline_tradeoff,
        deltas,
        requirement_alerts,
        survivability,
        crafting_remedies,
        conditional_mods,
        unresolved_lines,
        missing_inputs,
        chat_summary,
    }
}

fn build_headline(
    verdict: ComparisonVerdict,
    deltas: &[StatDeltaView],
    alerts: &[RequirementAlert],
    locale: Locale,
) -> String {
    if verdict == ComparisonVerdict::Equal {
        return match locale {
            Locale::PtBr => "Sem diferença aditiva entre os dois itens (delta zero).".into(),
            Locale::En => "No additive difference between both items (zero delta).".into(),
        };
    }

    if verdict == ComparisonVerdict::Uncertain {
        return match locale {
            Locale::PtBr => "Resultado incerto: confirme os dados faltantes ou captura atualizada antes de trocar.".into(),
            Locale::En => "Uncertain outcome: confirm missing data or a fresh capture before swapping.".into(),
        };
    }

    if let Some(alert) = alerts.first() {
        return match locale {
            Locale::PtBr => format!(
                "Alerta: a troca quebra o requisito de {} em {} (faltam {:.0}).",
                alert.attribute, alert.source_name, alert.shortfall
            ),
            Locale::En => format!(
                "Warning: swap breaks {} requirement for {} (short by {:.0}).",
                alert.attribute, alert.source_name, alert.shortfall
            ),
        };
    }

    if let Some(cap_drop) = deltas
        .iter()
        .find(|d| d.cap_status == CapStatus::DroppedBelowCap)
    {
        return match locale {
            Locale::PtBr => format!(
                "Alerta de cap: {} cai de {:.0}% para {:.0}% (abaixo do cap de {:.0}%).",
                cap_drop.label,
                cap_drop.before,
                cap_drop.after,
                cap_drop.cap.unwrap_or(DEFAULT_RESISTANCE_CAP)
            ),
            Locale::En => format!(
                "Cap warning: {} drops from {:.0}% to {:.0}% (below {:.0}% cap).",
                cap_drop.label,
                cap_drop.before,
                cap_drop.after,
                cap_drop.cap.unwrap_or(DEFAULT_RESISTANCE_CAP)
            ),
        };
    }

    let gains: Vec<String> = deltas
        .iter()
        .filter(|d| d.delta > 0.0)
        .take(3)
        .map(|d| format!("+{:.0}{} {}", d.delta, d.unit, d.label))
        .collect();
    let losses: Vec<String> = deltas
        .iter()
        .filter(|d| d.delta < 0.0)
        .take(2)
        .map(|d| format!("{:.0}{} {}", d.delta, d.unit, d.label))
        .collect();

    match locale {
        Locale::PtBr => format!(
            "Trade-off calculado — Ganhos: {}. Perdas: {}.",
            if gains.is_empty() {
                "nenhum aditivo".into()
            } else {
                gains.join(", ")
            },
            if losses.is_empty() {
                "nenhuma aditiva".into()
            } else {
                losses.join(", ")
            }
        ),
        Locale::En => format!(
            "Calculated trade-off — Gains: {}. Losses: {}.",
            if gains.is_empty() {
                "none additive".into()
            } else {
                gains.join(", ")
            },
            if losses.is_empty() {
                "none additive".into()
            } else {
                losses.join(", ")
            }
        ),
    }
}

fn build_chat_summary(
    eq: &ParsedItem,
    cand: &ParsedItem,
    headline: &str,
    deltas: &[StatDeltaView],
    alerts: &[RequirementAlert],
    remedies: &[CraftingRemedy],
    locale: Locale,
) -> String {
    let delta_lines: Vec<String> = deltas
        .iter()
        .filter(|d| d.delta.abs() >= f64::EPSILON)
        .take(6)
        .map(|d| {
            let sign = if d.delta > 0.0 { "+" } else { "" };
            format!(
                "{}: {sign}{:.0}{} ({:.0} -> {:.0})",
                d.label, d.delta, d.unit, d.before, d.after
            )
        })
        .collect();
    let mut summary = match locale {
        Locale::PtBr => format!(
            "Estou comparando trocar {} por {}. Resumo local: {} Deltas: {}.",
            eq.name,
            cand.name,
            headline,
            if delta_lines.is_empty() {
                "nenhum".into()
            } else {
                delta_lines.join("; ")
            }
        ),
        Locale::En => format!(
            "I am comparing swapping {} for {}. Local summary: {} Deltas: {}.",
            eq.name,
            cand.name,
            headline,
            if delta_lines.is_empty() {
                "none".into()
            } else {
                delta_lines.join("; ")
            }
        ),
    };
    if !alerts.is_empty() {
        let items: Vec<String> = alerts
            .iter()
            .map(|a| format!("{} ({} -{:.0})", a.source_name, a.attribute, a.shortfall))
            .collect();
        summary.push_str(&format!(" Requisitos quebrados: {}.", items.join(", ")));
    }
    if let Some(remedy) = remedies.first() {
        summary.push_str(&format!(
            " Remédio Fase 3: {} ({}).",
            remedy.action_name, remedy.slot_effect
        ));
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BOOTS_EQUIPPED: &str = "\
Item Class: Boots
Rarity: Rare
Storm Stride
Laced Boots
--------
Evasion Rating: 84
--------
Requirements:
Level: 28
Dex: 44
--------
Sockets: S
--------
Item Level: 42
--------
+24% to Fire Resistance
+18 to Dexterity
+40 to maximum Life
+15% increased Movement Speed";

    const BOOTS_CANDIDATE: &str = "\
Item Class: Boots
Rarity: Rare
Gale Tread
Laced Boots
--------
Evasion Rating: 112
--------
Requirements:
Level: 32
Dex: 48
--------
Sockets: S S
--------
Item Level: 48
--------
+8% to Fire Resistance
+4 to Dexterity
+82 to maximum Life
+25% increased Movement Speed
+10% increased Attack Speed if you've killed recently";

    #[test]
    fn hand_calculated_cap_drop_broken_requirement_and_phase3_remedy() {
        let dir = tempfile::tempdir().unwrap();
        let augments = json!([{
            "key": "augment_desert_rune",
            "source_id": "Metadata/Items/SoulCores/RuneFire",
            "name": "Desert Rune",
            "type_id": "Rune",
            "required_level": 31,
            "slots": {
                "Armour": {
                    "category": "Armour",
                    "target_classes": ["Armours"],
                    "stat_text": ["+14% to Fire Resistance"]
                }
            }
        }]);
        let currencies = json!([]);
        let payload = json!({"augments": augments, "currencies": currencies});
        let digest = format!(
            "sha256:{:x}",
            Sha256::digest(serde_json::to_vec(&payload).unwrap())
        );
        let crafting_path = dir.path().join("1.0.1.2.2").join("crafting.json");
        fs::create_dir_all(crafting_path.parent().unwrap()).unwrap();
        fs::write(
            &crafting_path,
            serde_json::to_vec(&json!({
                "schema_version": 1,
                "game_id": "poe2",
                "version": "1.0.1.2.2",
                "digest": digest,
                "augments": payload["augments"],
                "currencies": payload["currencies"]
            }))
            .unwrap(),
        )
        .unwrap();

        let catalog = load_local_crafting_from(dir.path(), "1.0.1.2.2").unwrap();
        let req = ComparisonRequest {
            campaign_id: "camp_poe2".into(),
            release_version: "1.0.1.2.2".into(),
            equipped_text: Some(BOOTS_EQUIPPED.into()),
            candidate_text: Some(BOOTS_CANDIDATE.into()),
            character: CharacterTotalsInput {
                totals_include_equipped: true,
                fire_res: Some(78.0),
                dexterity: Some(112.0),
                dependent_requirements: vec![DependentRequirement {
                    name: "Lightning Arrow".into(),
                    required_level: None,
                    required_str: None,
                    required_dex: Some(105),
                    required_int: None,
                }],
                ..Default::default()
            },
            threat: Some(ThreatInput {
                description: "Igniting fire slam".into(),
                damage_type: Some("fire".into()),
                delivery: ThreatDelivery::Hit,
                ailment: Some("Ignite".into()),
            }),
            capture_stale: false,
            unknown_buffs: false,
        };

        let report = compare_equipment(&req, Some(&catalog), Locale::PtBr);

        assert_eq!(report.verdict, ComparisonVerdict::RiskWarning);

        // Fire Res: 78 - 24 + 8 = 62 (delta -16, DroppedBelowCap).
        let fire = report
            .deltas
            .iter()
            .find(|d| d.stat_key == "fire_res")
            .unwrap();
        assert_eq!(fire.before, 78.0);
        assert_eq!(fire.after, 62.0);
        assert_eq!(fire.delta, -16.0);
        assert_eq!(fire.cap_status, CapStatus::DroppedBelowCap);
        assert_eq!(fire.severity, DeltaSeverity::Critical);

        // Dex: 112 - 18 + 4 = 98 (< 105 required by Lightning Arrow -> shortfall 7).
        assert_eq!(report.requirement_alerts.len(), 1);
        assert_eq!(report.requirement_alerts[0].source_name, "Lightning Arrow");
        assert_eq!(report.requirement_alerts[0].shortfall, 7.0);

        // Conditional mod stays separate from additive deltas.
        assert_eq!(report.conditional_mods.len(), 1);
        assert!(report.conditional_mods[0].contains("killed recently"));

        // Phase 3 verified rune remedy surfaced for open socket on Boots.
        assert!(
            report
                .crafting_remedies
                .iter()
                .any(|r| r.action_name == "Desert Rune")
        );

        // Tampered digest is rejected.
        fs::write(&crafting_path, b"{\"schema_version\":1,\"game_id\":\"poe2\",\"version\":\"1.0.1.2.2\",\"digest\":\"sha256:bad\",\"augments\":[],\"currencies\":[]}").unwrap();
        assert!(load_local_crafting_from(dir.path(), "1.0.1.2.2").is_none());
    }

    #[test]
    fn self_swap_is_zero_and_stale_or_missing_input_is_uncertain() {
        let same = compare_equipment(
            &ComparisonRequest {
                campaign_id: "c1".into(),
                release_version: "1.0.1.2.2".into(),
                equipped_text: Some(BOOTS_EQUIPPED.into()),
                candidate_text: Some(BOOTS_EQUIPPED.into()),
                character: CharacterTotalsInput {
                    fire_res: Some(80.0),
                    ..Default::default()
                },
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(same.verdict, ComparisonVerdict::Equal);
        assert!(same.deltas.iter().all(|d| d.delta == 0.0));

        let stale = compare_equipment(
            &ComparisonRequest {
                campaign_id: "c1".into(),
                release_version: "1.0.1.2.2".into(),
                equipped_text: Some(BOOTS_EQUIPPED.into()),
                candidate_text: Some(BOOTS_CANDIDATE.into()),
                capture_stale: true,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(stale.verdict, ComparisonVerdict::Uncertain);

        let missing = compare_equipment(
            &ComparisonRequest {
                campaign_id: "c1".into(),
                release_version: "1.0.1.2.2".into(),
                equipped_text: Some(BOOTS_EQUIPPED.into()),
                candidate_text: None,
                ..Default::default()
            },
            None,
            Locale::En,
        );
        assert_eq!(missing.verdict, ComparisonVerdict::Uncertain);
        assert!(!missing.missing_inputs.is_empty());
    }

    #[test]
    fn parses_brazilian_portuguese_item_text_with_all_elemental_resistances() {
        let pt_ring = "\
Classe do Item: Anéis
Raridade: Raro
Anel Solar
Anel de Ferro
--------
Nível do Item: 50
--------
+12% a todas as Resistências Elementais
+65 de Vida máxima
+14 de Força";

        let parsed = parse_item_text(pt_ring);
        assert_eq!(parsed.item_class.as_deref(), Some("Ring"));
        assert_eq!(parsed.item_level, Some(50));
        assert_eq!(parsed.stats["fire_res"], 12.0);
        assert_eq!(parsed.stats["cold_res"], 12.0);
        assert_eq!(parsed.stats["lightning_res"], 12.0);
        assert_eq!(parsed.stats["max_life"], 65.0);
        assert_eq!(parsed.stats["strength"], 14.0);
    }
}
