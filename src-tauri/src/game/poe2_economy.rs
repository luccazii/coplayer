//! Local PoE2 economy engine: 1-hour cached poe.ninja quotes for fungible items and baseline uniques,
//! campaign league/SSF state synchronized with campaign memory, and 100% local rare tier grading +
//! official Trade2 filter generation. Never quotes currency prices for multi-affix rare items and
//! never sends player item text or stats in outbound network requests.
use crate::{
    game::poe2_comparison::{self, ParsedItem},
    i18n::Locale,
    memory::{
        CampaignContextPacket, CampaignKnowledgeSnapshot, MemoryRecordView,
        proposals::is_hypothetical_utterance,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, OpenOptions},
    future::Future,
    io::Write,
    path::{Path, PathBuf},
    pin::Pin,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const POE2_LEAGUE_KEY: &str = "poe2_league";
pub const POE2_ECONOMY_MODE_KEY: &str = "poe2_economy_mode";
pub const FRESH_TTL_MS: i64 = 3_600_000;
const LEAGUES_TTL_MS: i64 = 21_600_000;
const MAX_ECONOMY_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_MARKET_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const POE_NINJA_USER_AGENT: &str =
    "CoplayerDesktop/0.1 (+https://github.com/luccazii/coplayer; local-1h-cache)";
const LOW_LIQUIDITY_MIN_LISTINGS: u64 = 5;
const LOW_LIQUIDITY_MIN_VOLUME_DIV: f64 = 0.05;

pub const FALLBACK_LEAGUES: &[&str] = &[
    "Conquerors of Wraeclast",
    "HC Conquerors of Wraeclast",
    "Standard",
    "Hardcore",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NinjaEndpoint {
    Exchange,
    UniqueStash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NinjaCategory {
    Currency,
    Runes,
    SoulCores,
    Essences,
    Ritual,
    Breach,
    Fragments,
    Delirium,
    Expedition,
    UncutGems,
    LineageSupportGems,
    Idols,
    UniqueWeapons,
    UniqueArmours,
    UniqueAccessories,
    UniqueFlasks,
    UniqueJewels,
}

impl NinjaCategory {
    pub fn as_query_str(self) -> &'static str {
        match self {
            Self::Currency => "Currency",
            Self::Runes => "Runes",
            Self::SoulCores => "SoulCores",
            Self::Essences => "Essences",
            Self::Ritual => "Ritual",
            Self::Breach => "Breach",
            Self::Fragments => "Fragments",
            Self::Delirium => "Delirium",
            Self::Expedition => "Expedition",
            Self::UncutGems => "UncutGems",
            Self::LineageSupportGems => "LineageSupportGems",
            Self::Idols => "Idols",
            Self::UniqueWeapons => "UniqueWeapons",
            Self::UniqueArmours => "UniqueArmours",
            Self::UniqueAccessories => "UniqueAccessories",
            Self::UniqueFlasks => "UniqueFlasks",
            Self::UniqueJewels => "UniqueJewels",
        }
    }

    pub fn endpoint(self) -> NinjaEndpoint {
        match self {
            Self::UniqueWeapons
            | Self::UniqueArmours
            | Self::UniqueAccessories
            | Self::UniqueFlasks
            | Self::UniqueJewels => NinjaEndpoint::UniqueStash,
            _ => NinjaEndpoint::Exchange,
        }
    }

    fn cache_stem(self) -> &'static str {
        match self {
            Self::Currency => "currency",
            Self::Runes => "runes",
            Self::SoulCores => "soul_cores",
            Self::Essences => "essences",
            Self::Ritual => "ritual",
            Self::Breach => "breach",
            Self::Fragments => "fragments",
            Self::Delirium => "delirium",
            Self::Expedition => "expedition",
            Self::UncutGems => "uncut_gems",
            Self::LineageSupportGems => "lineage_support_gems",
            Self::Idols => "idols",
            Self::UniqueWeapons => "unique_weapons",
            Self::UniqueArmours => "unique_armours",
            Self::UniqueAccessories => "unique_accessories",
            Self::UniqueFlasks => "unique_flasks",
            Self::UniqueJewels => "unique_jewels",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradableEntry {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub base_type: Option<String>,
    #[serde(default)]
    pub item_class: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub aliases: BTreeMap<String, Vec<String>>,
    pub endpoint: NinjaEndpoint,
    pub category: NinjaCategory,
    #[serde(default = "default_one")]
    pub variant_count: u32,
}

fn default_one() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomyBaseEntry {
    pub key: String,
    pub source_id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: BTreeMap<String, Vec<String>>,
    pub item_class: String,
    pub trade_category: String,
    pub drop_level: u32,
    #[serde(default)]
    pub pool_index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactTier {
    pub tier: u32,
    pub mod_id: String,
    pub required_level: u32,
    pub min: i64,
    pub max: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactStatLadder {
    pub stat_key: String,
    pub generation_type: String,
    pub english_template: String,
    pub tiers: Vec<CompactTier>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactAffixPool {
    pub ladders: Vec<CompactStatLadder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomyCatalog {
    #[serde(default)]
    pub tradables: Vec<TradableEntry>,
    #[serde(default)]
    pub bases: Vec<EconomyBaseEntry>,
    #[serde(default)]
    pub affix_pools: Vec<CompactAffixPool>,
}

#[derive(Deserialize)]
struct EconomySummaryFile {
    schema_version: u32,
    game_id: String,
    version: String,
    digest: String,
    #[serde(default)]
    affix_pools: Value,
    #[serde(default)]
    bases: Value,
    #[serde(default)]
    tradables: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomyMode {
    Trade,
    Ssf,
}

impl EconomyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trade => "trade",
            Self::Ssf => "ssf",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        let folded = fold_label(raw);
        if folded.is_empty() {
            return None;
        }
        if folded == "ssf"
            || folded.contains("solo self found")
            || folded.contains("solo_self_found")
        {
            return Some(Self::Ssf);
        }
        if folded == "trade" || folded.contains("troca") || folded.contains("comercio") {
            return Some(Self::Trade);
        }

        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomyConfigSource {
    Unconfigured,
    CampaignMemory,
    ExplicitConfig,
    CurrentMessage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignEconomyConfig {
    pub campaign_id: String,
    pub league: Option<String>,
    pub mode: Option<EconomyMode>,
    pub live_prices_enabled: bool,
    pub source: EconomyConfigSource,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredEconomyConfig {
    schema_version: u32,
    campaign_id: String,
    league: Option<String>,
    mode: EconomyMode,
    live_prices_enabled: bool,
    updated_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetEconomyConfigRequest {
    #[serde(default)]
    pub league: Option<String>,
    pub mode: EconomyMode,
    #[serde(default)]
    pub live_prices_enabled: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceBasis {
    CurrencyExchangeAggregate,
    UniqueAskingListingAggregate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EconomyWarning {
    LowLiquidity,
    UniqueAskingPriceNotRealizedSale,
    MultiVariantOrRollSensitive,
    CorruptedVariantExcluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteVerdict {
    Quoted,
    MissingLeague,
    SuppressedSsf,
    LivePricesDisabled,
    RareNotFungible,
    AmbiguousItem,
    ItemNotFound,
    StaleOrUnavailable,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasketItemInput {
    pub item: String,
    #[serde(default = "default_one")]
    pub quantity: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyQuoteRequest {
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub items: Vec<BasketItemInput>,
    #[serde(default)]
    pub item_text: Option<String>,
    #[serde(default)]
    pub league_override: Option<String>,
    #[serde(default)]
    pub include_corrupted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemMarketQuote {
    pub query: String,
    pub canonical_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_type: Option<String>,
    pub category: NinjaCategory,
    pub quantity: u32,
    pub price_basis: PriceBasis,
    pub divine_value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exalted_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chaos_value: Option<f64>,
    pub total_divine: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_exalted: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_divine_per_hour: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_7d_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<EconomyWarning>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceCountLine {
    pub item: String,
    pub canonical_name: Option<String>,
    pub quantity: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollQualityBand {
    HighTier,
    MidTier,
    LowOrMixed,
    UnknownBase,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradedStatRoll {
    pub stat_key: String,
    pub english_template: String,
    pub observed_value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_tier_at_ilvl: Option<u32>,
    pub total_tiers: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier_min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier_max: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier_percentile: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeFilterMode {
    #[default]
    ComparableItem,
    UpgradeDeficit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeStatFilter {
    pub stat_key: String,
    pub english_label: String,
    pub min: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default)]
    pub pseudo: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetStatRequirement {
    pub stat_key: String,
    pub min: f64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeFilterBuildRequest {
    #[serde(default)]
    pub item_text: Option<String>,
    #[serde(default)]
    pub base_name_or_class: Option<String>,
    #[serde(default)]
    pub item_level: Option<u32>,
    #[serde(default)]
    pub corrupted: Option<bool>,
    #[serde(default)]
    pub target_stats: Vec<TargetStatRequirement>,
    #[serde(default)]
    pub league_override: Option<String>,
    #[serde(default)]
    pub relax_factor: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeFilterSpec {
    pub mode: TradeFilterMode,
    pub trade_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_item_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrupted: Option<bool>,
    pub stat_filters: Vec<TradeStatFilter>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RareTradeEvaluation {
    pub campaign_id: String,
    pub release_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed_item_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_level: Option<u32>,
    pub corrupted: bool,
    pub quality_band: RollQualityBand,
    pub graded_stats: Vec<GradedStatRoll>,
    pub trade_filter: TradeFilterSpec,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyQuoteReport {
    pub campaign_id: String,
    pub release_version: String,
    pub verdict: QuoteVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<EconomyMode>,
    pub source_attribution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_seconds: Option<i64>,
    pub cache_hit: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quotes: Vec<ItemMarketQuote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basket_total_divine: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basket_total_exalted: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_counts: Vec<ResourceCountLine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous_candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_leagues: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rare_evaluation: Option<RareTradeEvaluation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_prompt_action: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedMarketEnvelope {
    schema_version: u32,
    source: String,
    league: String,
    category: String,
    captured_at_ms: i64,
    digest: String,
    payload: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedLeaguesEnvelope {
    schema_version: u32,
    captured_at_ms: i64,
    digest: String,
    leagues: Vec<String>,
}

#[derive(Clone, Debug)]
struct NormalizedMarketLine {
    name: String,
    base_type: Option<String>,
    corrupted: bool,
    divine_value: f64,
    exalted_value: Option<f64>,
    chaos_value: Option<f64>,
    volume_divine_per_hour: Option<f64>,
    listing_count: Option<u64>,
    change_7d_pct: Option<f64>,
    price_basis: PriceBasis,
}

pub trait MarketFetcher: Send + Sync {
    fn fetch_json<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;
}

pub struct LivePoeNinjaFetcher;

impl MarketFetcher for LivePoeNinjaFetcher {
    fn fetch_json<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>> {
        Box::pin(async move {
            if !url.starts_with("https://poe.ninja/poe2/api/economy/") {
                return Err("Refused non-allowlisted PoE2 economy URL.".into());
            }

            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(10))
                .user_agent(POE_NINJA_USER_AGENT)
                .build()
                .map_err(|_| "Failed to build HTTP client for PoE2 economy lookup.".to_owned())?;

            let response = client
                .get(url)
                .send()
                .await
                .map_err(|_| "PoE2 economy feed unavailable.".to_owned())?;

            if !response.status().is_success() {
                return Err(format!(
                    "PoE2 economy feed returned HTTP {}.",
                    response.status().as_u16()
                ));
            }

            if response
                .content_length()
                .is_some_and(|len| len as usize > MAX_MARKET_RESPONSE_BYTES)
            {
                return Err("PoE2 economy response exceeded safety size limit.".into());
            }

            let bytes = response
                .bytes()
                .await
                .map_err(|_| "Failed reading PoE2 economy response.".to_owned())?;
            if bytes.len() > MAX_MARKET_RESPONSE_BYTES {
                return Err("PoE2 economy response exceeded safety size limit.".into());
            }

            serde_json::from_slice(&bytes)
                .map_err(|_| "Invalid JSON from PoE2 economy feed.".to_owned())
        })
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        crate::storage::private_directory(parent)?;
    }

    let tmp = path.with_extension(format!("tmp-{}-{}", std::process::id(), now_ms()));
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("Failed creating local economy file: {e}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Failed committing local economy file: {e}")
        })
}

fn poe2_data_root() -> Option<PathBuf> {
    if let Some(root) = env::var_os("COPLAYER_POE2_DIR") {
        let path = PathBuf::from(root);
        return path.is_absolute().then_some(path);
    }

    let root = if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("APPDATA")?)
    } else if let Some(dir) = env::var_os("XDG_DATA_HOME") {
        PathBuf::from(dir)
    } else {
        PathBuf::from(env::var_os("HOME")?).join(".local/share")
    };

    Some(root.join("Coplayer/poe2"))
}

pub fn load_local_economy(version: &str) -> Option<EconomyCatalog> {
    let root = poe2_data_root()?;
    load_local_economy_from(&root, version)
}

pub fn load_local_economy_from(root: &Path, version: &str) -> Option<EconomyCatalog> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return None;
    }

    let path = root.join(trimmed).join("economy.json");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > MAX_ECONOMY_FILE_BYTES {
        return None;
    }

    let raw = fs::read(&path).ok()?;
    let summary: EconomySummaryFile = serde_json::from_slice(&raw).ok()?;
    if summary.schema_version != 1 || summary.game_id != "poe2" || summary.version != trimmed {
        return None;
    }

    let payload = json!({
        "affix_pools": summary.affix_pools,
        "bases": summary.bases,
        "tradables": summary.tradables,
    });
    let expected = sha256_hex(&serde_json::to_vec(&payload).ok()?);
    if summary.digest != expected {
        return None;
    }

    let affix_pools: Vec<CompactAffixPool> = serde_json::from_value(summary.affix_pools).ok()?;
    let bases: Vec<EconomyBaseEntry> = serde_json::from_value(summary.bases).ok()?;
    let tradables: Vec<TradableEntry> = serde_json::from_value(summary.tradables).ok()?;

    Some(EconomyCatalog {
        tradables,
        bases,
        affix_pools,
    })
}

fn fallback_core_tradables() -> Vec<TradableEntry> {
    let core: &[(&str, &str, &str, NinjaCategory)] = &[
        (
            "currency_divine_orb",
            "Divine Orb",
            "Orbe Divino",
            NinjaCategory::Currency,
        ),
        (
            "currency_exalted_orb",
            "Exalted Orb",
            "Orbe Exaltado",
            NinjaCategory::Currency,
        ),
        (
            "currency_chaos_orb",
            "Chaos Orb",
            "Orbe do Caos",
            NinjaCategory::Currency,
        ),
        (
            "currency_orb_of_alchemy",
            "Orb of Alchemy",
            "Orbe da Alquimia",
            NinjaCategory::Currency,
        ),
        (
            "currency_regal_orb",
            "Regal Orb",
            "Orbe Régio",
            NinjaCategory::Currency,
        ),
        (
            "currency_vaal_orb",
            "Vaal Orb",
            "Orbe Vaal",
            NinjaCategory::Currency,
        ),
        (
            "currency_orb_of_annulment",
            "Orb of Annulment",
            "Orbe de Anulação",
            NinjaCategory::Currency,
        ),
        (
            "currency_orb_of_chance",
            "Orb of Chance",
            "Orbe da Chance",
            NinjaCategory::Currency,
        ),
        (
            "currency_artificers_orb",
            "Artificer's Orb",
            "Orbe do Artífice",
            NinjaCategory::Currency,
        ),
        (
            "currency_lesser_jewellers_orb",
            "Lesser Jeweller's Orb",
            "Orbe de Joalheiro Menor",
            NinjaCategory::Currency,
        ),
        (
            "currency_greater_jewellers_orb",
            "Greater Jeweller's Orb",
            "Orbe de Joalheiro Maior",
            NinjaCategory::Currency,
        ),
        (
            "currency_perfect_jewellers_orb",
            "Perfect Jeweller's Orb",
            "Orbe de Joalheiro Perfeito",
            NinjaCategory::Currency,
        ),
        (
            "currency_gemcutters_prism",
            "Gemcutter's Prism",
            "Prisma de Lapidador",
            NinjaCategory::Currency,
        ),
        (
            "augment_desert_rune",
            "Desert Rune",
            "Runa do Deserto",
            NinjaCategory::Runes,
        ),
    ];

    core.iter()
        .map(|&(key, en, pt, category)| TradableEntry {
            key: key.into(),
            name: en.into(),
            base_type: None,
            item_class: None,
            kind: if category == NinjaCategory::Runes {
                "augment".into()
            } else {
                "currency".into()
            },
            aliases: BTreeMap::from([
                ("en".into(), vec![en.into()]),
                ("pt-BR".into(), vec![pt.into()]),
            ]),
            endpoint: category.endpoint(),
            category,
            variant_count: 1,
        })
        .collect()
}

pub fn fold_label(input: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;

    for ch in input.chars().flat_map(char::to_lowercase) {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '’' | '‘' => '\'',
            other => other,
        };

        if mapped.is_ascii_alphanumeric() || mapped == '\'' {
            out.push(mapped);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }

    out.trim().to_owned()
}

pub fn validate_league_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'-'))
    {
        return Err("Invalid PoE2 league name.".into());
    }

    Ok(trimmed.to_owned())
}

fn league_slug(league: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for b in league.bytes() {
        if b.is_ascii_alphanumeric() {
            slug.push((b as char).to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "unknown".into()
    } else {
        trimmed.to_owned()
    }
}

fn encode_url_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }

    out
}

fn encode_url_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }

    out
}

pub fn build_poe_ninja_url(league: &str, category: NinjaCategory) -> Result<String, String> {
    let clean = validate_league_name(league)?;
    let encoded_league = encode_url_query_value(&clean);
    let query_type = category.as_query_str();

    match category.endpoint() {
        NinjaEndpoint::Exchange => Ok(format!(
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={encoded_league}&type={query_type}"
        )),
        NinjaEndpoint::UniqueStash => Ok(format!(
            "https://poe.ninja/poe2/api/economy/stash/current/item/overview?league={encoded_league}&type={query_type}"
        )),
    }
}

fn parse_league_and_mode_string(raw: &str) -> (Option<String>, Option<EconomyMode>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (None, None);
    }

    let folded = fold_label(trimmed);
    let is_ssf = folded == "ssf"
        || folded.starts_with("ssf ")
        || folded.ends_with(" ssf")
        || folded.contains(" ssf ")
        || folded.contains("solo self found");

    let cleaned = if is_ssf {
        trimmed
            .split_whitespace()
            .filter(|w| !w.eq_ignore_ascii_case("ssf"))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        trimmed.to_owned()
    };

    let league = validate_league_name(&cleaned).ok();
    let mode = if is_ssf {
        Some(EconomyMode::Ssf)
    } else {
        EconomyMode::parse_label(trimmed)
    };

    (league, mode)
}

fn load_explicit_config(economy_dir: &Path) -> Option<StoredEconomyConfig> {
    let path = economy_dir.join("config.json");
    let raw = fs::read(&path).ok()?;
    let stored: StoredEconomyConfig = serde_json::from_slice(&raw).ok()?;
    if stored.schema_version != 1 {
        return None;
    }

    Some(stored)
}

pub fn save_explicit_config(
    economy_dir: &Path,
    campaign_id: &str,
    request: &SetEconomyConfigRequest,
) -> Result<CampaignEconomyConfig, String> {
    let (league, parsed_mode) = match request.league.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            let (l, m) = parse_league_and_mode_string(raw);
            let validated = l.ok_or_else(|| "Invalid PoE2 league name.".to_owned())?;
            (Some(validated), m)
        }
        _ => (None, None),
    };

    let mode = if parsed_mode == Some(EconomyMode::Ssf) {
        EconomyMode::Ssf
    } else {
        request.mode
    };
    let live_prices_enabled = match mode {
        EconomyMode::Ssf => false,
        EconomyMode::Trade => request.live_prices_enabled.unwrap_or(league.is_some()),
    };
    let ts = now_ms();

    let stored = StoredEconomyConfig {
        schema_version: 1,
        campaign_id: campaign_id.to_owned(),
        league: league.clone(),
        mode,
        live_prices_enabled,
        updated_at_ms: ts,
    };
    let bytes = serde_json::to_vec(&stored).map_err(|_| "Failed encoding economy config.")?;
    atomic_write_private(&economy_dir.join("config.json"), &bytes)?;

    Ok(CampaignEconomyConfig {
        campaign_id: campaign_id.to_owned(),
        league,
        mode: Some(mode),
        live_prices_enabled,
        source: EconomyConfigSource::ExplicitConfig,
        updated_at_ms: ts,
    })
}

fn extract_memory_economy(
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    context: Option<&CampaignContextPacket>,
) -> (Option<String>, Option<EconomyMode>, i64) {
    let mut league: Option<(String, i64)> = None;
    let mut mode: Option<(EconomyMode, i64)> = None;

    let mut consider = |key: &str, value: &str, ts: i64| {
        if key == POE2_LEAGUE_KEY {
            let (parsed_league, parsed_mode) = parse_league_and_mode_string(value);
            if let Some(l) = parsed_league
                && league.as_ref().is_none_or(|(_, old_ts)| ts >= *old_ts)
            {
                league = Some((l, ts));
            }
            if let Some(m) = parsed_mode
                && mode.as_ref().is_none_or(|(_, old_ts)| ts >= *old_ts)
            {
                mode = Some((m, ts));
            }
        } else if key == POE2_ECONOMY_MODE_KEY
            && let Some(m) = EconomyMode::parse_label(value)
            && mode.as_ref().is_none_or(|(_, old_ts)| ts >= *old_ts)
        {
            mode = Some((m, ts));
        }
    };

    if let Some(snap) = snapshot {
        for record in snap
            .active_items
            .iter()
            .chain(snap.current_observations.iter())
        {
            consider_record(record, &mut consider);
        }
    } else if let Some(ctx) = context {
        for fact in &ctx.relevant_facts {
            consider(&fact.key, &fact.value, fact.observed_at_ms);
        }
    }

    let ts = league
        .as_ref()
        .map(|(_, t)| *t)
        .unwrap_or(0)
        .max(mode.as_ref().map(|(_, t)| *t).unwrap_or(0));

    (league.map(|(l, _)| l), mode.map(|(m, _)| m), ts)
}

fn consider_record(record: &MemoryRecordView, mut f: impl FnMut(&str, &str, i64)) {
    if !matches!(
        record.concept.as_str(),
        "decision" | "indicator" | "preference" | "constraint"
    ) {
        return;
    }

    f(
        &record.key,
        &record.display_value,
        record.provenance.observed_at_ms,
    );
}

pub fn resolve_economy_config(
    campaign_id: &str,
    economy_dir: &Path,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    context: Option<&CampaignContextPacket>,
) -> CampaignEconomyConfig {
    let explicit = load_explicit_config(economy_dir);
    let (mem_league, mem_mode, mem_ts) = extract_memory_economy(snapshot, context);

    let use_memory = match (&explicit, mem_league.is_some() || mem_mode.is_some()) {
        (Some(exp), true) => mem_ts > exp.updated_at_ms,
        (None, true) => true,
        _ => false,
    };

    if use_memory {
        let mode = mem_mode.or_else(|| mem_league.as_ref().map(|_| EconomyMode::Trade));
        let live_prices_enabled = mode == Some(EconomyMode::Trade) && mem_league.is_some();

        return CampaignEconomyConfig {
            campaign_id: campaign_id.to_owned(),
            league: mem_league,
            mode,
            live_prices_enabled,
            source: EconomyConfigSource::CampaignMemory,
            updated_at_ms: mem_ts,
        };
    }

    if let Some(exp) = explicit {
        let effective_live =
            exp.mode == EconomyMode::Trade && exp.league.is_some() && exp.live_prices_enabled;

        return CampaignEconomyConfig {
            campaign_id: campaign_id.to_owned(),
            league: exp.league,
            mode: Some(exp.mode),
            live_prices_enabled: effective_live,
            source: EconomyConfigSource::ExplicitConfig,
            updated_at_ms: exp.updated_at_ms,
        };
    }

    CampaignEconomyConfig {
        campaign_id: campaign_id.to_owned(),
        league: None,
        mode: None,
        live_prices_enabled: false,
        source: EconomyConfigSource::Unconfigured,
        updated_at_ms: 0,
    }
}

pub async fn list_poe2_leagues_with_fetcher(
    cache_dir: &Path,
    fetcher: &dyn MarketFetcher,
    current_ms: i64,
) -> Vec<String> {
    let cache_path = cache_dir.join("leagues.json");
    if let Ok(raw) = fs::read(&cache_path)
        && let Ok(env) = serde_json::from_slice::<CachedLeaguesEnvelope>(&raw)
        && env.schema_version == 1
        && current_ms.saturating_sub(env.captured_at_ms) <= LEAGUES_TTL_MS
        && serde_json::to_vec(&env.leagues)
            .ok()
            .is_some_and(|b| sha256_hex(&b) == env.digest)
        && !env.leagues.is_empty()
    {
        return env.leagues;
    }

    if let Ok(value) = fetcher
        .fetch_json("https://poe.ninja/poe2/api/economy/leagues")
        .await
        && let Some(arr) = value.as_array()
    {
        let leagues: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.get("name")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
            })
            .filter_map(|name| validate_league_name(name).ok())
            .collect();

        if !leagues.is_empty() {
            if let Ok(payload_bytes) = serde_json::to_vec(&leagues) {
                let env = CachedLeaguesEnvelope {
                    schema_version: 1,
                    captured_at_ms: current_ms,
                    digest: sha256_hex(&payload_bytes),
                    leagues: leagues.clone(),
                };
                if let Ok(bytes) = serde_json::to_vec(&env) {
                    let _ = atomic_write_private(&cache_path, &bytes);
                }
            }
            return leagues;
        }
    }

    FALLBACK_LEAGUES.iter().map(|s| (*s).to_owned()).collect()
}

pub async fn list_poe2_leagues(cache_dir: &Path) -> Vec<String> {
    list_poe2_leagues_with_fetcher(cache_dir, &LivePoeNinjaFetcher, now_ms()).await
}

fn read_cached_leagues_or_fallback(cache_dir: &Path) -> Vec<String> {
    let cache_path = cache_dir.join("leagues.json");
    if let Ok(raw) = fs::read(&cache_path)
        && let Ok(env) = serde_json::from_slice::<CachedLeaguesEnvelope>(&raw)
        && env.schema_version == 1
        && serde_json::to_vec(&env.leagues)
            .ok()
            .is_some_and(|b| sha256_hex(&b) == env.digest)
        && !env.leagues.is_empty()
    {
        return env.leagues;
    }

    FALLBACK_LEAGUES.iter().map(|s| (*s).to_owned()).collect()
}

async fn load_or_fetch_market_sheet(
    cache_dir: &Path,
    league: &str,
    category: NinjaCategory,
    fetcher: &dyn MarketFetcher,
    current_ms: i64,
) -> Result<(Vec<NormalizedMarketLine>, i64, bool), String> {
    let clean_league = validate_league_name(league)?;
    let path = cache_dir
        .join(league_slug(&clean_league))
        .join(format!("{}.json", category.cache_stem()));

    if let Ok(raw) = fs::read(&path)
        && let Ok(env) = serde_json::from_slice::<CachedMarketEnvelope>(&raw)
        && env.schema_version == 1
        && env.league == clean_league
        && env.category == category.as_query_str()
        && serde_json::to_vec(&env.payload)
            .ok()
            .is_some_and(|bytes| sha256_hex(&bytes) == env.digest)
    {
        let age = current_ms.saturating_sub(env.captured_at_ms);
        if age <= FRESH_TTL_MS {
            let parsed = parse_market_payload(category.endpoint(), &env.payload)?;
            return Ok((parsed, env.captured_at_ms, true));
        }
    }

    let url = build_poe_ninja_url(&clean_league, category)?;
    let payload = fetcher.fetch_json(&url).await?;
    let parsed = parse_market_payload(category.endpoint(), &payload)?;

    if let Ok(payload_bytes) = serde_json::to_vec(&payload) {
        let env = CachedMarketEnvelope {
            schema_version: 1,
            source: "poe.ninja".into(),
            league: clean_league,
            category: category.as_query_str().into(),
            captured_at_ms: current_ms,
            digest: sha256_hex(&payload_bytes),
            payload,
        };
        if let Ok(bytes) = serde_json::to_vec(&env) {
            let _ = atomic_write_private(&path, &bytes);
        }
    }

    Ok((parsed, current_ms, false))
}

fn parse_market_payload(
    endpoint: NinjaEndpoint,
    payload: &Value,
) -> Result<Vec<NormalizedMarketLine>, String> {
    let rates = payload.pointer("/core/rates");
    let div_to_ex = rates
        .and_then(|r| r.get("exalted"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);
    let div_to_chaos = rates
        .and_then(|r| r.get("chaos"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);

    match endpoint {
        NinjaEndpoint::Exchange => {
            let mut names_by_id = BTreeMap::<String, String>::new();
            if let Some(items) = payload.get("items").and_then(Value::as_array) {
                for item in items {
                    if let (Some(id), Some(name)) = (
                        item.get("id").and_then(Value::as_str),
                        item.get("name").and_then(Value::as_str),
                    ) {
                        names_by_id.insert(id.to_owned(), name.to_owned());
                    }
                }
            }
            if let Some(core_items) = payload.pointer("/core/items").and_then(Value::as_array) {
                for item in core_items {
                    if let (Some(id), Some(name)) = (
                        item.get("id").and_then(Value::as_str),
                        item.get("name").and_then(Value::as_str),
                    ) {
                        names_by_id
                            .entry(id.to_owned())
                            .or_insert_with(|| name.to_owned());
                    }
                }
            }

            let lines = payload
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| "Missing exchange lines in PoE2 market response.".to_owned())?;

            let mut out = Vec::with_capacity(lines.len());
            for line in lines {
                let Some(id) = line.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let Some(primary_value) = line
                    .get("primaryValue")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                else {
                    continue;
                };
                let name = names_by_id
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.replace('-', " "));
                let exalted_value = if id == "exalted" {
                    Some(1.0)
                } else {
                    div_to_ex.map(|r| round_price(primary_value * r))
                };
                let chaos_value = if id == "chaos" {
                    Some(1.0)
                } else {
                    div_to_chaos.map(|r| round_price(primary_value * r))
                };

                out.push(NormalizedMarketLine {
                    name,
                    base_type: None,
                    corrupted: false,
                    divine_value: round_price(primary_value),
                    exalted_value,
                    chaos_value,
                    volume_divine_per_hour: line
                        .get("volumePrimaryValue")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v >= 0.0),
                    listing_count: None,
                    change_7d_pct: line
                        .pointer("/sparkline/totalChange")
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite()),
                    price_basis: PriceBasis::CurrencyExchangeAggregate,
                });
            }

            Ok(out)
        }
        NinjaEndpoint::UniqueStash => {
            let lines = payload
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| "Missing unique stash lines in PoE2 market response.".to_owned())?;

            let mut out = Vec::with_capacity(lines.len());
            for line in lines {
                let Some(name) = line.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let Some(primary_value) = line
                    .get("primaryValue")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                else {
                    continue;
                };
                out.push(NormalizedMarketLine {
                    name: name.to_owned(),
                    base_type: line
                        .get("baseType")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    corrupted: line
                        .get("corrupted")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    divine_value: round_price(primary_value),
                    exalted_value: div_to_ex.map(|r| round_price(primary_value * r)),
                    chaos_value: div_to_chaos.map(|r| round_price(primary_value * r)),
                    volume_divine_per_hour: None,
                    listing_count: line.get("listingCount").and_then(Value::as_u64),
                    change_7d_pct: line
                        .pointer("/sparkLine/totalChange")
                        .or_else(|| line.pointer("/sparkline/totalChange"))
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite()),
                    price_basis: PriceBasis::UniqueAskingListingAggregate,
                });
            }

            Ok(out)
        }
    }
}

fn round_price(value: f64) -> f64 {
    if value >= 100.0 {
        (value * 10.0).round() / 10.0
    } else if value >= 1.0 {
        (value * 100.0).round() / 100.0
    } else {
        (value * 10_000.0).round() / 10_000.0
    }
}

enum LocalTradableMatch {
    Found(TradableEntry),
    Ambiguous(Vec<TradableEntry>),
    NotFound,
}

fn resolve_tradable(catalog: Option<&EconomyCatalog>, query: &str) -> LocalTradableMatch {
    let needle = fold_label(query);
    if needle.is_empty() {
        return LocalTradableMatch::NotFound;
    }

    let fallback = fallback_core_tradables();
    let entries: Vec<&TradableEntry> = match catalog {
        Some(cat) if !cat.tradables.is_empty() => cat.tradables.iter().collect(),
        _ => fallback.iter().collect(),
    };

    let mut exact = Vec::new();
    for entry in &entries {
        let matches = fold_label(&entry.key) == needle
            || fold_label(&entry.name) == needle
            || entry
                .aliases
                .values()
                .flatten()
                .any(|alias| fold_label(alias) == needle);
        if matches {
            exact.push((*entry).clone());
        }
    }

    // Fallback check against core currencies if custom/partial catalog omitted them.
    if exact.is_empty() && catalog.is_some() {
        for entry in &fallback {
            let matches = fold_label(&entry.key) == needle
                || fold_label(&entry.name) == needle
                || entry
                    .aliases
                    .values()
                    .flatten()
                    .any(|alias| fold_label(alias) == needle);
            if matches {
                exact.push(entry.clone());
            }
        }
    }

    match exact.len() {
        1 => LocalTradableMatch::Found(exact.pop().unwrap()),
        n if n > 1 => LocalTradableMatch::Ambiguous(exact),
        _ => LocalTradableMatch::NotFound,
    }
}

fn missing_league_action(locale: Locale, leagues: &[String]) -> (String, String) {
    let sample = leagues
        .iter()
        .take(4)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");

    let message = match locale {
        Locale::PtBr => format!(
            "A liga e o modo de economia (Trade ou SSF) ainda não estão definidos nesta campanha de PoE2. Pergunte ao jogador em qual liga está jogando (ex.: {sample}) e se é Trade ou SSF antes de cotar preços."
        ),
        Locale::En => format!(
            "No PoE2 league and economy mode (Trade or SSF) are set for this campaign yet. Ask the player which league they play (e.g., {sample}) and whether it is Trade or SSF before quoting prices."
        ),
    };
    let action = format!(
        "Ask the player in chat which PoE2 league ({sample}) and mode (Trade or SSF) they are playing, then save poe2_league and poe2_economy_mode (via confirmed decision proposals in chat or configure_poe2_economy in MCP)."
    );

    (message, action)
}

#[allow(clippy::too_many_arguments)]
pub async fn quote_market_with_fetcher(
    campaign_id: &str,
    release_version: &str,
    config: &CampaignEconomyConfig,
    catalog: Option<&EconomyCatalog>,
    cache_dir: &Path,
    request: &EconomyQuoteRequest,
    fetcher: &dyn MarketFetcher,
    current_ms: i64,
    locale: Locale,
) -> EconomyQuoteReport {
    let mut basket: Vec<BasketItemInput> = request.items.clone();
    if let Some(single) = request
        .item
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        basket.insert(
            0,
            BasketItemInput {
                item: single.to_owned(),
                quantity: 1,
            },
        );
    }

    // If a pasted tooltip was supplied, check whether it is a Rare (never priced) or a Unique.
    if let Some(text) = request
        .item_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let parsed = poe2_comparison::parse_item_text(text);
        let rarity_low = fold_label(parsed.rarity.as_deref().unwrap_or_default());
        if matches!(
            rarity_low.as_str(),
            "rare" | "raro" | "magic" | "magico" | "normal"
        ) || (rarity_low.is_empty() && !parsed.stats.is_empty())
        {
            let eval = evaluate_rare_and_build_trade_filter(
                campaign_id,
                release_version,
                catalog,
                config.league.as_deref(),
                &TradeFilterBuildRequest {
                    item_text: Some(text.to_owned()),
                    league_override: request.league_override.clone(),
                    ..Default::default()
                },
                locale,
            );

            return EconomyQuoteReport {
                campaign_id: campaign_id.to_owned(),
                release_version: release_version.to_owned(),
                verdict: QuoteVerdict::RareNotFungible,
                league: request
                    .league_override
                    .clone()
                    .or_else(|| config.league.clone()),
                mode: config.mode,
                source_attribution: "Local RePoE tier grader & Trade2 filter builder".into(),
                captured_at_ms: None,
                age_seconds: None,
                cache_hit: false,
                quotes: Vec::new(),
                basket_total_divine: None,
                basket_total_exalted: None,
                resource_counts: Vec::new(),
                ambiguous_candidates: Vec::new(),
                known_leagues: Vec::new(),
                rare_evaluation: Some(eval),
                llm_prompt_action: None,
                message: match locale {
                    Locale::PtBr => "Itens raros não possuem cotação fungível confiável; avaliei os tiers localmente e montei o filtro em inglês para consulta manual no Trade oficial.".into(),
                    Locale::En => "Rare items do not have a reliable fungible price feed; graded roll tiers locally and generated an English Trade2 search filter instead.".into(),
                },
            };
        }

        if matches!(rarity_low.as_str(), "unique" | "unico")
            && basket.is_empty()
            && !parsed.name.trim().is_empty()
        {
            basket.push(BasketItemInput {
                item: parsed.name.trim().to_owned(),
                quantity: 1,
            });
        }
    }

    let resource_counts: Vec<ResourceCountLine> = basket
        .iter()
        .map(|entry| {
            let canonical = match resolve_tradable(catalog, &entry.item) {
                LocalTradableMatch::Found(found) => Some(found.name),
                _ => None,
            };
            ResourceCountLine {
                item: entry.item.clone(),
                canonical_name: canonical,
                quantity: entry.quantity.max(1),
            }
        })
        .collect();

    if config.mode == Some(EconomyMode::Ssf) {
        return EconomyQuoteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            verdict: QuoteVerdict::SuppressedSsf,
            league: config.league.clone(),
            mode: Some(EconomyMode::Ssf),
            source_attribution: "Local resource counter (SSF)".into(),
            captured_at_ms: None,
            age_seconds: None,
            cache_hit: false,
            quotes: Vec::new(),
            basket_total_divine: None,
            basket_total_exalted: None,
            resource_counts,
            ambiguous_candidates: Vec::new(),
            known_leagues: Vec::new(),
            rare_evaluation: None,
            llm_prompt_action: None,
            message: match locale {
                Locale::PtBr => "Modo SSF ativo nesta campanha: cotações de mercado foram suprimidas (apenas contagem determinística de recursos).".into(),
                Locale::En => "SSF mode is active for this campaign: live market prices are suppressed (deterministic resource counts only).".into(),
            },
        };
    }

    let effective_league = request
        .league_override
        .as_deref()
        .and_then(|l| validate_league_name(l).ok())
        .or_else(|| config.league.clone());

    let Some(league) = effective_league else {
        let known_leagues = read_cached_leagues_or_fallback(cache_dir);
        let (message, action) = missing_league_action(locale, &known_leagues);

        return EconomyQuoteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            verdict: QuoteVerdict::MissingLeague,
            league: None,
            mode: config.mode,
            source_attribution: "poe.ninja PoE2 Economy".into(),
            captured_at_ms: None,
            age_seconds: None,
            cache_hit: false,
            quotes: Vec::new(),
            basket_total_divine: None,
            basket_total_exalted: None,
            resource_counts,
            ambiguous_candidates: Vec::new(),
            known_leagues,
            rare_evaluation: None,
            llm_prompt_action: Some(action),
            message,
        };
    };

    if request.league_override.is_none() && !config.live_prices_enabled {
        return EconomyQuoteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            verdict: QuoteVerdict::LivePricesDisabled,
            league: Some(league),
            mode: config.mode,
            source_attribution: "poe.ninja PoE2 Economy".into(),
            captured_at_ms: None,
            age_seconds: None,
            cache_hit: false,
            quotes: Vec::new(),
            basket_total_divine: None,
            basket_total_exalted: None,
            resource_counts,
            ambiguous_candidates: Vec::new(),
            known_leagues: Vec::new(),
            rare_evaluation: None,
            llm_prompt_action: None,
            message: match locale {
                Locale::PtBr => "Cotações ao vivo estão desativadas para esta campanha.".into(),
                Locale::En => "Live market prices are disabled for this campaign.".into(),
            },
        };
    }

    if basket.is_empty() {
        return EconomyQuoteReport {
            campaign_id: campaign_id.to_owned(),
            release_version: release_version.to_owned(),
            verdict: QuoteVerdict::ItemNotFound,
            league: Some(league),
            mode: config.mode.or(Some(EconomyMode::Trade)),
            source_attribution: "poe.ninja PoE2 Economy".into(),
            captured_at_ms: None,
            age_seconds: None,
            cache_hit: false,
            quotes: Vec::new(),
            basket_total_divine: None,
            basket_total_exalted: None,
            resource_counts,
            ambiguous_candidates: Vec::new(),
            known_leagues: Vec::new(),
            rare_evaluation: None,
            llm_prompt_action: None,
            message: match locale {
                Locale::PtBr => "Informe o nome de uma moeda, runa, omen, essência ou unique para consultar a cotação.".into(),
                Locale::En => "Provide a currency, rune, omen, essence, or unique item name to quote.".into(),
            },
        };
    }

    let mut resolved_items: Vec<(BasketItemInput, TradableEntry)> = Vec::new();
    for entry in &basket {
        match resolve_tradable(catalog, &entry.item) {
            LocalTradableMatch::Found(tradable) => resolved_items.push((entry.clone(), tradable)),
            LocalTradableMatch::Ambiguous(candidates) => {
                let names: Vec<String> = candidates
                    .into_iter()
                    .map(|c| match c.base_type {
                        Some(base) => format!("{} ({base})", c.name),
                        None => c.name,
                    })
                    .collect();

                return EconomyQuoteReport {
                    campaign_id: campaign_id.to_owned(),
                    release_version: release_version.to_owned(),
                    verdict: QuoteVerdict::AmbiguousItem,
                    league: Some(league),
                    mode: config.mode.or(Some(EconomyMode::Trade)),
                    source_attribution: "poe.ninja PoE2 Economy".into(),
                    captured_at_ms: None,
                    age_seconds: None,
                    cache_hit: false,
                    quotes: Vec::new(),
                    basket_total_divine: None,
                    basket_total_exalted: None,
                    resource_counts,
                    ambiguous_candidates: names,
                    known_leagues: Vec::new(),
                    rare_evaluation: None,
                    llm_prompt_action: None,
                    message: match locale {
                        Locale::PtBr => format!(
                            "Nome ambíguo para '{}'; especifique qual item exato deseja cotar.",
                            entry.item
                        ),
                        Locale::En => format!(
                            "Ambiguous item name '{}'; specify the exact item to quote.",
                            entry.item
                        ),
                    },
                };
            }
            LocalTradableMatch::NotFound => {
                return EconomyQuoteReport {
                    campaign_id: campaign_id.to_owned(),
                    release_version: release_version.to_owned(),
                    verdict: QuoteVerdict::ItemNotFound,
                    league: Some(league),
                    mode: config.mode.or(Some(EconomyMode::Trade)),
                    source_attribution: "poe.ninja PoE2 Economy".into(),
                    captured_at_ms: None,
                    age_seconds: None,
                    cache_hit: false,
                    quotes: Vec::new(),
                    basket_total_divine: None,
                    basket_total_exalted: None,
                    resource_counts,
                    ambiguous_candidates: Vec::new(),
                    known_leagues: Vec::new(),
                    rare_evaluation: None,
                    llm_prompt_action: None,
                    message: match locale {
                        Locale::PtBr => format!(
                            "'{}' não foi encontrado no catálogo de itens fungíveis/uniques desta versão.",
                            entry.item
                        ),
                        Locale::En => format!(
                            "'{}' was not found in the fungible/unique economy catalog for this release.",
                            entry.item
                        ),
                    },
                };
            }
        }
    }

    let mut sheets: BTreeMap<NinjaCategory, (Vec<NormalizedMarketLine>, i64, bool)> =
        BTreeMap::new();
    for (_, tradable) in &resolved_items {
        if sheets.contains_key(&tradable.category) {
            continue;
        }
        match load_or_fetch_market_sheet(cache_dir, &league, tradable.category, fetcher, current_ms)
            .await
        {
            Ok(sheet) => {
                sheets.insert(tradable.category, sheet);
            }
            Err(_) => {
                return EconomyQuoteReport {
                    campaign_id: campaign_id.to_owned(),
                    release_version: release_version.to_owned(),
                    verdict: QuoteVerdict::StaleOrUnavailable,
                    league: Some(league),
                    mode: config.mode.or(Some(EconomyMode::Trade)),
                    source_attribution: "poe.ninja PoE2 Economy".into(),
                    captured_at_ms: None,
                    age_seconds: None,
                    cache_hit: false,
                    quotes: Vec::new(),
                    basket_total_divine: None,
                    basket_total_exalted: None,
                    resource_counts,
                    ambiguous_candidates: Vec::new(),
                    known_leagues: Vec::new(),
                    rare_evaluation: None,
                    llm_prompt_action: None,
                    message: match locale {
                        Locale::PtBr => "Não foi possível obter uma cotação recente (cache expirado ou poe.ninja indisponível). Nenhum preço antigo foi reutilizado como atual.".into(),
                        Locale::En => "Could not retrieve a fresh market snapshot (cache expired or poe.ninja unavailable). No stale price was served as current.".into(),
                    },
                };
            }
        }
    }

    let mut quotes = Vec::with_capacity(resolved_items.len());
    let mut oldest_capture: Option<i64> = None;
    let mut all_cache_hits = true;
    let mut total_div = 0.0;
    let mut total_ex = 0.0;
    let mut has_all_ex = true;

    for (input, tradable) in resolved_items {
        let Some((lines, captured_ms, hit)) = sheets.get(&tradable.category) else {
            continue;
        };
        all_cache_hits &= *hit;
        oldest_capture = Some(match oldest_capture {
            Some(prev) => prev.min(*captured_ms),
            None => *captured_ms,
        });

        let target_name = fold_label(&tradable.name);
        let target_base = tradable.base_type.as_deref().map(fold_label);
        let matched = lines
            .iter()
            .filter(|line| {
                fold_label(&line.name) == target_name
                    && (request.include_corrupted || !line.corrupted)
                    && target_base.as_deref().is_none_or(|b| {
                        line.base_type.as_deref().map(fold_label).as_deref() == Some(b)
                    })
            })
            .min_by_key(|line| usize::from(line.corrupted));

        let Some(line) = matched else {
            return EconomyQuoteReport {
                campaign_id: campaign_id.to_owned(),
                release_version: release_version.to_owned(),
                verdict: QuoteVerdict::ItemNotFound,
                league: Some(league.clone()),
                mode: config.mode.or(Some(EconomyMode::Trade)),
                source_attribution: "poe.ninja PoE2 Economy".into(),
                captured_at_ms: oldest_capture,
                age_seconds: oldest_capture.map(|t| (current_ms - t).max(0) / 1000),
                cache_hit: all_cache_hits,
                quotes,
                basket_total_divine: None,
                basket_total_exalted: None,
                resource_counts,
                ambiguous_candidates: Vec::new(),
                known_leagues: Vec::new(),
                rare_evaluation: None,
                llm_prompt_action: None,
                message: match locale {
                    Locale::PtBr => format!(
                        "'{}' não possui listagem ativa na liga {} neste snapshot.",
                        tradable.name, league
                    ),
                    Locale::En => format!(
                        "'{}' has no active market listing in {} in this snapshot.",
                        tradable.name, league
                    ),
                },
            };
        };

        let qty = input.quantity.max(1);
        let line_div = round_price(line.divine_value * qty as f64);
        let line_ex = line.exalted_value.map(|v| round_price(v * qty as f64));
        total_div += line_div;
        if let Some(ex) = line_ex {
            total_ex += ex;
        } else {
            has_all_ex = false;
        }

        let mut warnings = Vec::new();
        if line.price_basis == PriceBasis::UniqueAskingListingAggregate {
            warnings.push(EconomyWarning::UniqueAskingPriceNotRealizedSale);
            warnings.push(EconomyWarning::MultiVariantOrRollSensitive);
            if !request.include_corrupted {
                warnings.push(EconomyWarning::CorruptedVariantExcluded);
            }
        }
        if tradable.variant_count > 1
            && !warnings.contains(&EconomyWarning::MultiVariantOrRollSensitive)
        {
            warnings.push(EconomyWarning::MultiVariantOrRollSensitive);
        }
        if line
            .listing_count
            .is_some_and(|c| c < LOW_LIQUIDITY_MIN_LISTINGS)
            || line
                .volume_divine_per_hour
                .is_some_and(|v| v < LOW_LIQUIDITY_MIN_VOLUME_DIV)
        {
            warnings.push(EconomyWarning::LowLiquidity);
        }

        quotes.push(ItemMarketQuote {
            query: input.item,
            canonical_name: tradable.name,
            base_type: line.base_type.clone().or(tradable.base_type),
            category: tradable.category,
            quantity: qty,
            price_basis: line.price_basis,
            divine_value: line.divine_value,
            exalted_value: line.exalted_value,
            chaos_value: line.chaos_value,
            total_divine: line_div,
            total_exalted: line_ex,
            volume_divine_per_hour: line.volume_divine_per_hour,
            listing_count: line.listing_count,
            change_7d_pct: line.change_7d_pct,
            warnings,
        });
    }

    let age_seconds = oldest_capture.map(|t| (current_ms - t).max(0) / 1000);
    let message = match locale {
        Locale::PtBr => format!(
            "Cotação de {} item(ns) na liga {} via poe.ninja (idade do snapshot: {}s).",
            quotes.len(),
            league,
            age_seconds.unwrap_or(0)
        ),
        Locale::En => format!(
            "Quoted {} item(s) in {} via poe.ninja (snapshot age: {}s).",
            quotes.len(),
            league,
            age_seconds.unwrap_or(0)
        ),
    };

    EconomyQuoteReport {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        verdict: QuoteVerdict::Quoted,
        league: Some(league),
        mode: config.mode.or(Some(EconomyMode::Trade)),
        source_attribution: "poe.ninja PoE2 Economy".into(),
        captured_at_ms: oldest_capture,
        age_seconds,
        cache_hit: all_cache_hits,
        quotes,
        basket_total_divine: Some(round_price(total_div)),
        basket_total_exalted: has_all_ex.then(|| round_price(total_ex)),
        resource_counts,
        ambiguous_candidates: Vec::new(),
        known_leagues: Vec::new(),
        rare_evaluation: None,
        llm_prompt_action: None,
        message,
    }
}

pub async fn quote_market(
    campaign_id: &str,
    release_version: &str,
    config: &CampaignEconomyConfig,
    catalog: Option<&EconomyCatalog>,
    cache_dir: &Path,
    request: &EconomyQuoteRequest,
    locale: Locale,
) -> EconomyQuoteReport {
    quote_market_with_fetcher(
        campaign_id,
        release_version,
        config,
        catalog,
        cache_dir,
        request,
        &LivePoeNinjaFetcher,
        now_ms(),
        locale,
    )
    .await
}

fn english_label_for_stat_key(stat_key: &str) -> &'static str {
    match stat_key {
        "max_life" => "+# to maximum Life",
        "max_mana" => "+# to maximum Mana",
        "max_es" => "+# to maximum Energy Shield",
        "spirit" => "+# to Spirit",
        "fire_res" => "+#% to Fire Resistance",
        "cold_res" => "+#% to Cold Resistance",
        "lightning_res" => "+#% to Lightning Resistance",
        "all_ele_res" => "+#% to all Elemental Resistances",
        "chaos_res" => "+#% to Chaos Resistance",
        "total_ele_res" => "+#% total Elemental Resistance (pseudo)",
        "strength" => "+# to Strength",
        "dexterity" => "+# to Dexterity",
        "intelligence" => "+# to Intelligence",
        "all_attributes" => "+# to all Attributes",
        "movement_speed" => "#% increased Movement Speed",
        "armour" => "+# to Armour",
        "evasion" => "+# to Evasion Rating",
        "attack_speed" => "#% increased Attack Speed",
        "cast_speed" => "#% increased Cast Speed",
        "crit_chance" => "#% increased Critical Hit Chance",
        "inc_physical_damage" => "#% increased Physical Damage",
        "gem_levels" => "+# to Level of Skill Gems",
        _ => "Custom modifier",
    }
}

fn trade_category_for_item_class(item_class: &str) -> &'static str {
    match item_class.trim().to_ascii_lowercase().as_str() {
        "ring" | "rings" => "accessory.ring",
        "amulet" | "amulets" => "accessory.amulet",
        "belt" | "belts" => "accessory.belt",
        "boots" => "armour.boots",
        "body armour" | "bodyarmour" => "armour.chest",
        "gloves" => "armour.gloves",
        "helmet" | "helmets" => "armour.helmet",
        "shield" | "shields" | "buckler" | "bucklers" => "armour.shield",
        "quiver" | "quivers" => "armour.quiver",
        "focus" | "foci" => "armour.focus",
        "bow" | "bows" => "weapon.bow",
        "crossbow" | "crossbows" => "weapon.crossbow",
        "wand" | "wands" => "weapon.wand",
        "sceptre" | "sceptres" => "weapon.sceptre",
        "staff" | "staves" => "weapon.staff",
        "warstaff" | "quarterstaff" | "quarterstaves" => "weapon.quarterstaff",
        "one hand mace" | "onehandmace" => "weapon.onemace",
        "two hand mace" | "twohandmace" => "weapon.twomace",
        "jewel" | "jewels" => "jewel",
        "life flask" | "mana flask" | "utility flask" | "charm" => "flask",
        _ => "any",
    }
}

fn resolve_base<'a>(catalog: &'a EconomyCatalog, query: &str) -> Option<&'a EconomyBaseEntry> {
    let needle = fold_label(query);
    if needle.is_empty() {
        return None;
    }

    if let Some(exact) = catalog.bases.iter().find(|base| {
        fold_label(&base.name) == needle
            || fold_label(&base.key) == needle
            || fold_label(&base.source_id) == needle
            || base
                .aliases
                .values()
                .flatten()
                .any(|a| fold_label(a) == needle)
    }) {
        return Some(exact);
    }

    let target_cat = trade_category_for_item_class(query);
    catalog
        .bases
        .iter()
        .filter(|base| {
            base.pool_index.is_some()
                && (fold_label(&base.item_class) == needle
                    || (target_cat != "any" && base.trade_category == target_cat))
        })
        .max_by_key(|base| base.drop_level)
}

pub fn evaluate_rare_and_build_trade_filter(
    campaign_id: &str,
    release_version: &str,
    catalog: Option<&EconomyCatalog>,
    campaign_league: Option<&str>,
    request: &TradeFilterBuildRequest,
    locale: Locale,
) -> RareTradeEvaluation {
    let parsed: Option<ParsedItem> = request
        .item_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(poe2_comparison::parse_item_text);

    let mode = if parsed.is_some() && request.target_stats.is_empty() {
        TradeFilterMode::ComparableItem
    } else {
        TradeFilterMode::UpgradeDeficit
    };

    let base_hint = request
        .base_name_or_class
        .clone()
        .or_else(|| parsed.as_ref().and_then(|p| p.base_name.clone()))
        .or_else(|| parsed.as_ref().and_then(|p| p.item_class.clone()));
    let item_level = request
        .item_level
        .or_else(|| parsed.as_ref().and_then(|p| p.item_level));
    let corrupted = request
        .corrupted
        .unwrap_or_else(|| parsed.as_ref().is_some_and(|p| p.corrupted));

    let mut stats = BTreeMap::<String, f64>::new();
    if let Some(item) = &parsed {
        for (k, v) in &item.stats {
            if v.is_finite() && *v > 0.0 {
                stats.insert(k.clone(), *v);
            }
        }
    }
    for req in &request.target_stats {
        if req.min.is_finite() && req.min > 0.0 {
            stats.insert(req.stat_key.clone(), req.min);
        }
    }

    let resolved_base =
        catalog.and_then(|cat| base_hint.as_deref().and_then(|h| resolve_base(cat, h)));
    let pool = catalog.and_then(|cat| {
        resolved_base
            .and_then(|b| b.pool_index)
            .and_then(|idx| cat.affix_pools.get(idx))
    });

    let mut graded_stats = Vec::new();
    let mut high_count = 0usize;
    let mut graded_count = 0usize;

    for (stat_key, &value) in &stats {
        let ladder = pool.and_then(|p| p.ladders.iter().find(|l| l.stat_key == *stat_key));
        let Some(ladder) = ladder else {
            graded_stats.push(GradedStatRoll {
                stat_key: stat_key.clone(),
                english_template: english_label_for_stat_key(stat_key).into(),
                observed_value: value,
                generation_type: None,
                tier: None,
                best_tier_at_ilvl: None,
                total_tiers: 0,
                tier_min: None,
                tier_max: None,
                tier_percentile: None,
            });
            continue;
        };

        let total_tiers = ladder.tiers.len() as u32;
        let best_tier_at_ilvl = item_level.and_then(|ilvl| {
            ladder
                .tiers
                .iter()
                .filter(|t| t.required_level <= ilvl)
                .map(|t| t.tier)
                .min()
        });
        let rounded = value.round() as i64;
        let matched = ladder
            .tiers
            .iter()
            .find(|t| rounded >= t.min && rounded <= t.max)
            .or_else(|| {
                if ladder.tiers.first().is_some_and(|top| rounded > top.max) {
                    ladder.tiers.first()
                } else {
                    ladder
                        .tiers
                        .iter()
                        .min_by_key(|t| (rounded - t.min).abs().min((rounded - t.max).abs()))
                }
            });

        if let Some(t) = matched {
            graded_count += 1;
            if t.tier <= 2 {
                high_count += 1;
            }
            let pct = if t.max > t.min {
                (((value - t.min as f64) / (t.max - t.min) as f64).clamp(0.0, 1.0) * 100.0).round()
            } else {
                100.0
            };
            graded_stats.push(GradedStatRoll {
                stat_key: stat_key.clone(),
                english_template: ladder.english_template.clone(),
                observed_value: value,
                generation_type: Some(ladder.generation_type.clone()),
                tier: Some(t.tier),
                best_tier_at_ilvl,
                total_tiers,
                tier_min: Some(t.min),
                tier_max: Some(t.max),
                tier_percentile: Some(pct),
            });
        }
    }

    let quality_band = if resolved_base.is_none() || graded_count == 0 {
        RollQualityBand::UnknownBase
    } else if high_count >= 2 || (high_count == 1 && graded_count <= 2) {
        RollQualityBand::HighTier
    } else if graded_stats.iter().any(|g| g.tier.is_some_and(|t| t <= 4)) {
        RollQualityBand::MidTier
    } else {
        RollQualityBand::LowOrMixed
    };

    let league = request
        .league_override
        .as_deref()
        .and_then(|l| validate_league_name(l).ok())
        .or_else(|| campaign_league.and_then(|l| validate_league_name(l).ok()));
    let trade_url = match league.as_deref() {
        Some(l) => format!(
            "https://www.pathofexile.com/trade2/search/poe2/{}",
            encode_url_segment(l)
        ),
        None => "https://www.pathofexile.com/trade2/search/poe2".into(),
    };

    let factor = match mode {
        TradeFilterMode::ComparableItem => request.relax_factor.unwrap_or(0.85).clamp(0.5, 1.0),
        TradeFilterMode::UpgradeDeficit => 1.0,
    };

    let mut stat_filters = Vec::new();
    let fire = stats.get("fire_res").copied().unwrap_or(0.0);
    let cold = stats.get("cold_res").copied().unwrap_or(0.0);
    let lightning = stats.get("lightning_res").copied().unwrap_or(0.0);
    let ele_count = [fire, cold, lightning]
        .into_iter()
        .filter(|&v| v > 0.0)
        .count();
    let use_pseudo_ele = mode == TradeFilterMode::ComparableItem && ele_count >= 2;

    if use_pseudo_ele {
        stat_filters.push(TradeStatFilter {
            stat_key: "total_ele_res".into(),
            english_label: english_label_for_stat_key("total_ele_res").into(),
            min: ((fire + cold + lightning) * factor).floor().max(1.0),
            max: None,
            pseudo: true,
        });
    }

    for (stat_key, &raw_value) in &stats {
        if use_pseudo_ele && matches!(stat_key.as_str(), "fire_res" | "cold_res" | "lightning_res")
        {
            continue;
        }
        let min_value = match mode {
            TradeFilterMode::ComparableItem => (raw_value * factor).floor().max(1.0),
            TradeFilterMode::UpgradeDeficit => raw_value.ceil().max(1.0),
        };
        stat_filters.push(TradeStatFilter {
            stat_key: stat_key.clone(),
            english_label: english_label_for_stat_key(stat_key).into(),
            min: min_value,
            max: None,
            pseudo: false,
        });
    }

    let trade_category = resolved_base.map(|b| b.trade_category.clone()).or_else(|| {
        base_hint
            .as_deref()
            .map(trade_category_for_item_class)
            .filter(|&c| c != "any")
            .map(str::to_owned)
    });

    let mut notes = Vec::new();
    if mode == TradeFilterMode::ComparableItem {
        notes.push(match locale {
            Locale::PtBr => format!(
                "Filtro de comparáveis usa piso relaxado de {}% para listar itens equivalentes no pathofexile.com/trade2.",
                (factor * 100.0).round() as u32
            ),
            Locale::En => format!(
                "Comparable filter uses a {}% roll floor so equivalent listings appear on pathofexile.com/trade2.",
                (factor * 100.0).round() as u32
            ),
        });
    } else {
        notes.push(match locale {
            Locale::PtBr => {
                "Filtro de upgrade usa mínimos exatos para cobrir as lacunas do personagem.".into()
            }
            Locale::En => {
                "Upgrade filter uses exact minimums to cover character shortfalls.".into()
            }
        });
    }

    if league.is_none() {
        notes.push(match locale {
            Locale::PtBr => {
                "Defina a liga PoE2 nesta campanha para gerar o link direto da sua liga.".into()
            }
            Locale::En => {
                "Set a PoE2 league on this campaign to scope the trade URL directly to your league."
                    .into()
            }
        });
    }

    let summary = match locale {
        Locale::PtBr => format!(
            "Avaliação local: {} stat(s) analisado(s), {} filtro(s) em inglês pronto(s) para o Trade oficial.",
            graded_stats.len(),
            stat_filters.len()
        ),
        Locale::En => format!(
            "Local evaluation: {} stat(s) graded, {} English Trade2 filter(s) ready.",
            graded_stats.len(),
            stat_filters.len()
        ),
    };

    RareTradeEvaluation {
        campaign_id: campaign_id.to_owned(),
        release_version: release_version.to_owned(),
        parsed_item_name: parsed
            .as_ref()
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty()),
        rarity: parsed.as_ref().and_then(|p| p.rarity.clone()),
        resolved_base: resolved_base.map(|b| b.name.clone()),
        item_class: resolved_base
            .map(|b| b.item_class.clone())
            .or_else(|| parsed.as_ref().and_then(|p| p.item_class.clone())),
        item_level,
        corrupted,
        quality_band,
        graded_stats,
        trade_filter: TradeFilterSpec {
            mode,
            trade_url,
            league,
            trade_category,
            base_type: resolved_base.map(|b| b.name.clone()),
            min_item_level: item_level,
            corrupted: Some(corrupted),
            stat_filters,
            notes,
        },
        summary,
    }
}

pub fn has_economy_intent(text: &str) -> bool {
    let folded = fold_label(text);
    if folded.is_empty() {
        return false;
    }

    const TRIGGERS: &[&str] = &[
        "preco",
        "precos",
        "quanto vale",
        "quanto custa",
        "quanto ta",
        "quanto esta",
        "cotacao",
        "valor de mercado",
        "vale a pena vender",
        "vale vender",
        "comprar no trade",
        "filtro de trade",
        "trade2",
        "faustus",
        "currency exchange",
        "how much is",
        "how much does",
        "worth right now",
        "market price",
        "exchange rate",
        "trade filter",
        "poe ninja",
    ];

    TRIGGERS.iter().any(|trigger| folded.contains(trigger))
}

fn looks_like_pasted_item_tooltip(text: &str) -> bool {
    text.contains("--------")
        && (text.contains("Rarity:")
            || text.contains("Raridade:")
            || text.contains("Item Class:")
            || text.contains("Classe do Item:"))
}

fn extract_stated_league_and_mode(
    text: &str,
    known_leagues: &[String],
) -> (Option<String>, Option<EconomyMode>) {
    if is_hypothetical_utterance(text) {
        return (None, None);
    }

    let folded = fold_label(text);
    let mut matched_league = None;
    let mut sorted_leagues = known_leagues.to_vec();
    // Match longest league name first so "HC Conquerors of Wraeclast" beats "Conquerors of Wraeclast".
    sorted_leagues.sort_by_key(|a| std::cmp::Reverse(a.len()));
    for candidate in &sorted_leagues {
        let folded_candidate = fold_label(candidate);
        if !folded_candidate.is_empty() && folded.contains(&folded_candidate) {
            matched_league = Some(candidate.clone());
            break;
        }
    }

    let mode =
        if folded.split_whitespace().any(|w| w == "ssf") || folded.contains("solo self found") {
            Some(EconomyMode::Ssf)
        } else if folded
            .split_whitespace()
            .any(|w| matches!(w, "trade" | "troca"))
        {
            Some(EconomyMode::Trade)
        } else {
            None
        };

    (matched_league, mode)
}

fn match_tradables_in_text(catalog: Option<&EconomyCatalog>, text: &str) -> Vec<String> {
    let folded = format!(" {} ", fold_label(text));
    if folded.trim().is_empty() {
        return Vec::new();
    }

    let fallback = fallback_core_tradables();
    let entries: Vec<&TradableEntry> = match catalog {
        Some(cat) if !cat.tradables.is_empty() => cat.tradables.iter().collect(),
        _ => fallback.iter().collect(),
    };

    let mut found = BTreeSet::new();
    for entry in entries {
        let mut names = vec![entry.name.as_str()];
        for aliases in entry.aliases.values() {
            for alias in aliases {
                names.push(alias.as_str());
            }
        }
        for label in names {
            let norm = fold_label(label);
            if norm.len() >= 4 && folded.contains(&format!(" {norm} ")) {
                found.insert(entry.name.clone());
                break;
            }
        }
    }

    found.into_iter().take(6).collect()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEconomyPrompt {
    pub known_leagues: Vec<String>,
    pub current_league: Option<String>,
    pub current_mode: Option<EconomyMode>,
    pub missing_league: bool,
    pub missing_mode: bool,
    pub message: String,
}

pub fn extract_explicit_league_and_mode_from_text(
    text: &str,
    cache_dir: &Path,
) -> (Option<String>, Option<EconomyMode>) {
    let known_leagues = read_cached_leagues_or_fallback(cache_dir);

    extract_stated_league_and_mode(text, &known_leagues)
}

pub fn chat_economy_prompt_if_needed(
    campaign_id: &str,
    economy_dir: &Path,
    cache_dir: &Path,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    text: &str,
    locale: Locale,
) -> Option<ChatEconomyPrompt> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    if !has_economy_intent(trimmed) && !looks_like_pasted_item_tooltip(trimmed) {
        return None;
    }

    let known_leagues = read_cached_leagues_or_fallback(cache_dir);
    let (stated_league, stated_mode) = extract_stated_league_and_mode(trimmed, &known_leagues);
    let config = resolve_economy_config(campaign_id, economy_dir, snapshot, None);
    let effective_league = stated_league.or(config.league);
    let effective_mode = stated_mode.or(config.mode);

    if effective_mode == Some(EconomyMode::Ssf) {
        return None;
    }

    let missing_league = effective_league.is_none();
    let missing_mode = effective_mode.is_none();
    let message = match (locale, missing_league, missing_mode) {
        (_, false, false) => return None,
        (Locale::PtBr, true, true) => {
            "Informe a liga e o modo (Trade ou SSF) desta campanha de PoE2 antes de consultar preços."
                .into()
        }
        (Locale::PtBr, true, false) => {
            "Informe a liga desta campanha de PoE2 antes de consultar preços.".into()
        }
        (Locale::PtBr, false, true) => {
            "Confirme se esta campanha de PoE2 é Trade ou SSF antes de consultar preços.".into()
        }
        (Locale::En, true, true) => {
            "Choose the PoE2 league and economy mode (Trade or SSF) for this campaign before quoting prices."
                .into()
        }
        (Locale::En, true, false) => {
            "Choose the PoE2 league for this campaign before quoting prices.".into()
        }
        (Locale::En, false, true) => {
            "Confirm whether this PoE2 campaign is Trade or SSF before quoting prices.".into()
        }
    };

    Some(ChatEconomyPrompt {
        known_leagues,
        current_league: effective_league,
        current_mode: effective_mode,
        missing_league,
        missing_mode,
        message,
    })
}

/// Pre-turn chat economy resolver for Coplayer's built-in chat providers (Codex & OpenCode Go).
/// Returns `None` for non-economy turns so normal gameplay chat pays zero overhead.
#[allow(clippy::too_many_arguments)]
pub async fn resolve_for_chat_turn_with_fetcher(
    request: &crate::memory::AnalysisRequest,
    economy_dir: &Path,
    cache_dir: &Path,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    catalog: Option<&EconomyCatalog>,
    fetcher: &dyn MarketFetcher,
    current_ms: i64,
    locale: Locale,
) -> Option<Value> {
    let current_text = request.current.text.trim();
    if current_text.is_empty() {
        return None;
    }

    let known_leagues = read_cached_leagues_or_fallback(cache_dir);
    let (stated_league, stated_mode) = extract_stated_league_and_mode(current_text, &known_leagues);
    let mut config = resolve_economy_config(
        &request.campaign_id,
        economy_dir,
        snapshot,
        Some(&request.campaign_context),
    );

    if stated_league.is_some() || stated_mode.is_some() {
        if let Some(league) = stated_league.clone() {
            config.league = Some(league);
        }
        if let Some(mode) = stated_mode {
            config.mode = Some(mode);
        }
        config.live_prices_enabled =
            config.mode == Some(EconomyMode::Trade) && config.league.is_some();
        config.source = EconomyConfigSource::CurrentMessage;
    }

    let is_pasted_tooltip = looks_like_pasted_item_tooltip(current_text);
    let current_has_intent = has_economy_intent(current_text);

    let previous_economy_question = request.history.last().and_then(|last| {
        let answered_config = stated_league.is_some() || stated_mode.is_some();
        let prev_is_economy = has_economy_intent(&last.player_text)
            || looks_like_pasted_item_tooltip(&last.player_text);
        if answered_config && prev_is_economy {
            Some(last.player_text.as_str())
        } else {
            None
        }
    });

    if !current_has_intent && !is_pasted_tooltip && previous_economy_question.is_none() {
        return None;
    }

    let tooltip_text = if is_pasted_tooltip {
        Some(current_text)
    } else {
        previous_economy_question.filter(|prev| looks_like_pasted_item_tooltip(prev))
    };

    if let Some(item_text) = tooltip_text {
        let report = quote_market_with_fetcher(
            &request.campaign_id,
            &request.configuration.game_version,
            &config,
            catalog,
            cache_dir,
            &EconomyQuoteRequest {
                item_text: Some(item_text.to_owned()),
                ..Default::default()
            },
            fetcher,
            current_ms,
            locale,
        )
        .await;

        return serde_json::to_value(report).ok();
    }

    let query_text = previous_economy_question.unwrap_or(current_text);
    let matched_items = match_tradables_in_text(catalog, query_text);

    if config.mode == Some(EconomyMode::Ssf) {
        let report = quote_market_with_fetcher(
            &request.campaign_id,
            &request.configuration.game_version,
            &config,
            catalog,
            cache_dir,
            &EconomyQuoteRequest {
                items: matched_items
                    .into_iter()
                    .map(|item| BasketItemInput { item, quantity: 1 })
                    .collect(),
                ..Default::default()
            },
            fetcher,
            current_ms,
            locale,
        )
        .await;

        return serde_json::to_value(report).ok();
    }

    if config.league.is_none() || config.mode.is_none() {
        let (message, action) = missing_league_action(locale, &known_leagues);

        return Some(json!({
            "verdict": "missing_league",
            "league": config.league,
            "mode": config.mode,
            "knownLeagues": known_leagues,
            "llmPromptAction": action,
            "message": message,
        }));
    }

    if matched_items.is_empty() {
        return Some(json!({
            "verdict": "configured_no_specific_item",
            "league": config.league,
            "mode": config.mode,
            "message": "League is configured; specify a fungible currency/rune/omen/unique name or paste a rare tooltip for local tier grading and a Trade2 filter.",
        }));
    }

    let report = quote_market_with_fetcher(
        &request.campaign_id,
        &request.configuration.game_version,
        &config,
        catalog,
        cache_dir,
        &EconomyQuoteRequest {
            items: matched_items
                .into_iter()
                .map(|item| BasketItemInput { item, quantity: 1 })
                .collect(),
            ..Default::default()
        },
        fetcher,
        current_ms,
        locale,
    )
    .await;

    serde_json::to_value(report).ok()
}

pub async fn resolve_for_chat_turn(
    request: &crate::memory::AnalysisRequest,
    economy_dir: &Path,
    cache_dir: &Path,
    snapshot: Option<&CampaignKnowledgeSnapshot>,
    locale: Locale,
) -> Option<Value> {
    let catalog = load_local_economy(&request.configuration.game_version);
    resolve_for_chat_turn_with_fetcher(
        request,
        economy_dir,
        cache_dir,
        snapshot,
        catalog.as_ref(),
        &LivePoeNinjaFetcher,
        now_ms(),
        locale,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{
        AnalysisRequest, ConfigurationSnapshot, CurrentTurnInput, ExistingCampaignFacts,
        HistoryWindowStats, MemoryProvenance, ProposalDisposition, RawMemoryProposal,
        SubmittedEvidenceMap, VerifiedEvidenceOrigin,
        proposals::{EvidenceSource, MemoryConcept, ProposalCertainty, ProposalKind},
        validate_and_classify_proposals,
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    struct MockFetcher {
        calls: Arc<AtomicUsize>,
        urls: Arc<Mutex<Vec<String>>>,
        responses: BTreeMap<String, Value>,
        fail: bool,
    }

    impl MockFetcher {
        fn new(responses: BTreeMap<String, Value>) -> Self {
            Self {
                calls: Arc::new(AtomicUsize::new(0)),
                urls: Arc::new(Mutex::new(Vec::new())),
                responses,
                fail: false,
            }
        }

        fn failing() -> Self {
            Self {
                calls: Arc::new(AtomicUsize::new(0)),
                urls: Arc::new(Mutex::new(Vec::new())),
                responses: BTreeMap::new(),
                fail: true,
            }
        }
    }

    impl MarketFetcher for MockFetcher {
        fn fetch_json<'a>(
            &'a self,
            url: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>> {
            let url_owned = url.to_owned();
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.urls.lock().unwrap().push(url_owned.clone());
                if self.fail {
                    return Err("network offline".into());
                }
                self.responses
                    .get(&url_owned)
                    .cloned()
                    .ok_or_else(|| format!("unexpected URL {url_owned}"))
            })
        }
    }

    fn sample_catalog() -> EconomyCatalog {
        EconomyCatalog {
            tradables: vec![
                TradableEntry {
                    key: "currency_divine".into(),
                    name: "Divine Orb".into(),
                    base_type: None,
                    item_class: Some("StackableCurrency".into()),
                    kind: "currency".into(),
                    aliases: BTreeMap::from([
                        ("en".into(), vec!["Divine Orb".into()]),
                        ("pt-BR".into(), vec!["Orbe Divino".into()]),
                    ]),
                    endpoint: NinjaEndpoint::Exchange,
                    category: NinjaCategory::Currency,
                    variant_count: 1,
                },
                TradableEntry {
                    key: "currency_artificer".into(),
                    name: "Artificer's Orb".into(),
                    base_type: None,
                    item_class: Some("StackableCurrency".into()),
                    kind: "currency".into(),
                    aliases: BTreeMap::from([
                        ("en".into(), vec!["Artificer's Orb".into()]),
                        ("pt-BR".into(), vec!["Orbe do Artífice".into()]),
                    ]),
                    endpoint: NinjaEndpoint::Exchange,
                    category: NinjaCategory::Currency,
                    variant_count: 1,
                },
                TradableEntry {
                    key: "augment_desert_rune".into(),
                    name: "Desert Rune".into(),
                    base_type: None,
                    item_class: Some("Rune".into()),
                    kind: "augment".into(),
                    aliases: BTreeMap::from([
                        ("en".into(), vec!["Desert Rune".into()]),
                        ("pt-BR".into(), vec!["Runa do Deserto".into()]),
                    ]),
                    endpoint: NinjaEndpoint::Exchange,
                    category: NinjaCategory::Runes,
                    variant_count: 1,
                },
                TradableEntry {
                    key: "unique_headhunter".into(),
                    name: "Headhunter".into(),
                    base_type: Some("Heavy Belt".into()),
                    item_class: Some("Belt".into()),
                    kind: "unique".into(),
                    aliases: BTreeMap::from([
                        ("en".into(), vec!["Headhunter".into()]),
                        ("pt-BR".into(), vec!["Caça-cabeças".into()]),
                    ]),
                    endpoint: NinjaEndpoint::UniqueStash,
                    category: NinjaCategory::UniqueAccessories,
                    variant_count: 2,
                },
            ],
            bases: vec![EconomyBaseEntry {
                key: "base_iron_ring".into(),
                source_id: "Metadata/Items/Rings/IronRing".into(),
                name: "Iron Ring".into(),
                aliases: BTreeMap::from([
                    ("en".into(), vec!["Iron Ring".into()]),
                    ("pt-BR".into(), vec!["Anel de Ferro".into()]),
                ]),
                item_class: "Ring".into(),
                trade_category: "accessory.ring".into(),
                drop_level: 1,
                pool_index: Some(0),
            }],
            affix_pools: vec![CompactAffixPool {
                ladders: vec![
                    CompactStatLadder {
                        stat_key: "max_life".into(),
                        generation_type: "prefix".into(),
                        english_template: "+# to maximum Life".into(),
                        tiers: vec![
                            CompactTier {
                                tier: 1,
                                mod_id: "LifeT1".into(),
                                required_level: 60,
                                min: 60,
                                max: 79,
                            },
                            CompactTier {
                                tier: 2,
                                mod_id: "LifeT2".into(),
                                required_level: 1,
                                min: 20,
                                max: 59,
                            },
                        ],
                    },
                    CompactStatLadder {
                        stat_key: "fire_res".into(),
                        generation_type: "suffix".into(),
                        english_template: "+#% to Fire Resistance".into(),
                        tiers: vec![CompactTier {
                            tier: 1,
                            mod_id: "FireT1".into(),
                            required_level: 50,
                            min: 30,
                            max: 45,
                        }],
                    },
                ],
            }],
        }
    }

    fn sample_responses(league: &str) -> BTreeMap<String, Value> {
        let mut map = BTreeMap::new();
        map.insert(
            build_poe_ninja_url(league, NinjaCategory::Currency).unwrap(),
            json!({
                "core": { "primary": "divine", "rates": { "exalted": 350.0, "chaos": 16.0 } },
                "lines": [
                    { "id": "divine", "primaryValue": 1.0, "volumePrimaryValue": 120.0, "sparkline": { "totalChange": 5.2 } },
                    { "id": "artificers", "primaryValue": 0.02, "volumePrimaryValue": 0.02, "sparkline": { "totalChange": -3.1 } }
                ],
                "items": [
                    { "id": "divine", "name": "Divine Orb" },
                    { "id": "artificers", "name": "Artificer's Orb" }
                ]
            }),
        );
        map.insert(
            build_poe_ninja_url(league, NinjaCategory::Runes).unwrap(),
            json!({
                "core": { "primary": "divine", "rates": { "exalted": 350.0, "chaos": 16.0 } },
                "lines": [
                    { "id": "desert-rune", "primaryValue": 0.01, "volumePrimaryValue": 1.5, "sparkline": { "totalChange": 12.0 } }
                ],
                "items": [
                    { "id": "desert-rune", "name": "Desert Rune" }
                ]
            }),
        );
        map.insert(
            build_poe_ninja_url(league, NinjaCategory::UniqueAccessories).unwrap(),
            json!({
                "core": { "primary": "divine", "rates": { "exalted": 350.0, "chaos": 16.0 } },
                "lines": [
                    { "name": "Headhunter", "baseType": "Heavy Belt", "corrupted": false, "primaryValue": 294.0, "listingCount": 3, "sparkLine": { "totalChange": -1.67 } }
                ]
            }),
        );

        map
    }

    #[test]
    fn missing_league_abstains_with_llm_reminder_and_ssf_suppresses_network() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");
        let catalog = sample_catalog();
        let fetcher = MockFetcher::failing();

        let unconfigured = resolve_economy_config("camp1", &econ_dir, None, None);
        let missing = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &unconfigured,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item: Some("Orbe Divino".into()),
                ..Default::default()
            },
            &fetcher,
            1_000_000,
            Locale::PtBr,
        ));
        assert_eq!(missing.verdict, QuoteVerdict::MissingLeague);
        assert!(missing.llm_prompt_action.is_some());
        assert!(!missing.known_leagues.is_empty());
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), 0);

        let ssf_cfg = save_explicit_config(
            &econ_dir,
            "camp1",
            &SetEconomyConfigRequest {
                league: Some("Conquerors of Wraeclast".into()),
                mode: EconomyMode::Ssf,
                live_prices_enabled: None,
            },
        )
        .unwrap();
        let ssf = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &ssf_cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                items: vec![BasketItemInput {
                    item: "Desert Rune".into(),
                    quantity: 2,
                }],
                ..Default::default()
            },
            &fetcher,
            1_000_000,
            Locale::PtBr,
        ));
        assert_eq!(ssf.verdict, QuoteVerdict::SuppressedSsf);
        assert_eq!(ssf.resource_counts.len(), 1);
        assert_eq!(ssf.resource_counts[0].quantity, 2);
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn quotes_exchange_uniques_baskets_caches_1h_and_rejects_expired_or_tampered_cache() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");
        let catalog = sample_catalog();
        let league = "Conquerors of Wraeclast";
        let fetcher = MockFetcher::new(sample_responses(league));

        let cfg = save_explicit_config(
            &econ_dir,
            "camp1",
            &SetEconomyConfigRequest {
                league: Some(league.into()),
                mode: EconomyMode::Trade,
                live_prices_enabled: Some(true),
            },
        )
        .unwrap();

        // Basket quote: 2x Desert Rune + 1x Artificer's Orb.
        let t0 = 10_000_000;
        let first = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                items: vec![
                    BasketItemInput {
                        item: "Runa do Deserto".into(),
                        quantity: 2,
                    },
                    BasketItemInput {
                        item: "Artificer's Orb".into(),
                        quantity: 1,
                    },
                ],
                ..Default::default()
            },
            &fetcher,
            t0,
            Locale::PtBr,
        ));
        assert_eq!(first.verdict, QuoteVerdict::Quoted);
        assert!(!first.cache_hit);
        assert_eq!(first.basket_total_divine, Some(0.04));
        assert_eq!(first.basket_total_exalted, Some(14.0));
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), 2);
        // Artificer's Orb volume 0.02 < 0.05 triggers LowLiquidity warning.
        assert!(
            first.quotes[1]
                .warnings
                .contains(&EconomyWarning::LowLiquidity)
        );

        // Second call within 1h hits disk cache with zero network calls.
        let cached = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item: Some("Runa do Deserto".into()),
                ..Default::default()
            },
            &fetcher,
            t0 + 1_800_000,
            Locale::En,
        ));
        assert_eq!(cached.verdict, QuoteVerdict::Quoted);
        assert!(cached.cache_hit);
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), 2);

        // Unique asking-price quote carries mandatory asking-price + variant + low-liquidity warnings.
        let unique = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item: Some("Caça-cabeças".into()),
                ..Default::default()
            },
            &fetcher,
            t0 + 1_000,
            Locale::PtBr,
        ));
        assert_eq!(unique.verdict, QuoteVerdict::Quoted);
        assert_eq!(
            unique.quotes[0].price_basis,
            PriceBasis::UniqueAskingListingAggregate
        );
        assert!(
            unique.quotes[0]
                .warnings
                .contains(&EconomyWarning::UniqueAskingPriceNotRealizedSale)
        );
        assert!(
            unique.quotes[0]
                .warnings
                .contains(&EconomyWarning::MultiVariantOrRollSensitive)
        );
        assert!(
            unique.quotes[0]
                .warnings
                .contains(&EconomyWarning::LowLiquidity)
        );

        // Expired cache (> 1h) with offline fetcher abstains cleanly instead of serving stale prices.
        let offline = MockFetcher::failing();
        let stale = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item: Some("Runa do Deserto".into()),
                ..Default::default()
            },
            &offline,
            t0 + FRESH_TTL_MS + 1_000,
            Locale::En,
        ));
        assert_eq!(stale.verdict, QuoteVerdict::StaleOrUnavailable);

        // Tampered cache file is ignored and refetched/rejected cleanly.
        let runes_cache = cache_dir.join(league_slug(league)).join("runes.json");
        fs::write(
            &runes_cache,
            b"{\"schemaVersion\":1,\"digest\":\"sha256:bad\"}",
        )
        .unwrap();
        let tampered = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item: Some("Runa do Deserto".into()),
                ..Default::default()
            },
            &offline,
            t0 + 1_000,
            Locale::En,
        ));
        assert_eq!(tampered.verdict, QuoteVerdict::StaleOrUnavailable);
    }

    #[test]
    fn rare_tooltip_refuses_price_grades_tiers_builds_english_trade_filter_and_leaks_zero_item_text()
     {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");
        let catalog = sample_catalog();
        let fetcher = MockFetcher::failing();

        let cfg = save_explicit_config(
            &econ_dir,
            "camp1",
            &SetEconomyConfigRequest {
                league: Some("Conquerors of Wraeclast".into()),
                mode: EconomyMode::Trade,
                live_prices_enabled: Some(true),
            },
        )
        .unwrap();

        let pt_rare = "\
Classe do Item: Anéis
Raridade: Raro
Anel Solar Secreto
Anel de Ferro
--------
Nível do Item: 65
--------
+72 de Vida máxima
+38% à Resistência a Fogo
+32% à Resistência a Gelo";

        let report = rt.block_on(quote_market_with_fetcher(
            "camp1",
            "1.0.1.2.2",
            &cfg,
            Some(&catalog),
            &cache_dir,
            &EconomyQuoteRequest {
                item_text: Some(pt_rare.into()),
                ..Default::default()
            },
            &fetcher,
            1_000_000,
            Locale::PtBr,
        ));

        assert_eq!(report.verdict, QuoteVerdict::RareNotFungible);
        assert_eq!(fetcher.calls.load(Ordering::SeqCst), 0);
        let eval = report.rare_evaluation.unwrap();
        assert_eq!(eval.resolved_base.as_deref(), Some("Iron Ring"));
        assert_eq!(eval.quality_band, RollQualityBand::HighTier);
        assert_eq!(
            eval.trade_filter.trade_category.as_deref(),
            Some("accessory.ring")
        );
        assert_eq!(
            eval.trade_filter.trade_url,
            "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast"
        );
        assert!(
            eval.trade_filter
                .stat_filters
                .iter()
                .any(|f| f.stat_key == "total_ele_res" && f.pseudo && f.min == 59.0)
        );
        assert!(
            eval.trade_filter
                .stat_filters
                .iter()
                .any(|f| f.stat_key == "max_life" && f.min == 61.0)
        );
    }

    #[test]
    fn chat_memory_proposal_auto_applies_league_ignores_hypothetical_and_powers_next_turn() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");
        let catalog = sample_catalog();
        let league = "Conquerors of Wraeclast";
        let fetcher = MockFetcher::new(sample_responses(league));

        // 1. Confirmed player statement in chat auto-applies poe2_league & poe2_economy_mode.
        let mut evidence = SubmittedEvidenceMap::default();
        evidence.insert(
            EvidenceSource::CurrentMessage,
            "m1".into(),
            VerifiedEvidenceOrigin {
                observed_at_ms: 500,
                configuration_id: "cfg-1".into(),
                chat_id: "chat-1".into(),
                message_id: Some("m1".into()),
                player_text: Some("Estou jogando na Conquerors of Wraeclast, Trade".into()),
            },
        );
        let league_proposal = RawMemoryProposal {
            concept: MemoryConcept::Decision,
            key: POE2_LEAGUE_KEY.into(),
            label: "Liga PoE2".into(),
            kind: ProposalKind::Statement,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some(league.into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: "m1".into(),
            observed_in_game_date: None,
            rationale: "Player confirmed active PoE2 league in chat.".into(),
        };
        let classified = validate_and_classify_proposals(
            &crate::game::poe2::PRESET.memory,
            std::slice::from_ref(&league_proposal),
            &evidence,
            &ExistingCampaignFacts::default(),
        )
        .unwrap();
        assert_eq!(classified.auto_apply.len(), 1);
        assert_eq!(
            classified.auto_apply[0].disposition,
            ProposalDisposition::AutoApply
        );

        // 2. Hypothetical utterance is ignored.
        let mut hypo_evidence = SubmittedEvidenceMap::default();
        hypo_evidence.insert(
            EvidenceSource::CurrentMessage,
            "m2".into(),
            VerifiedEvidenceOrigin {
                observed_at_ms: 600,
                configuration_id: "cfg-1".into(),
                chat_id: "chat-1".into(),
                message_id: Some("m2".into()),
                player_text: Some("E se eu jogasse no Hardcore?".into()),
            },
        );
        let mut hypo_prop = league_proposal;
        hypo_prop.evidence_id = "m2".into();
        hypo_prop.text_value = Some("Hardcore".into());
        let hypo_classified = validate_and_classify_proposals(
            &crate::game::poe2::PRESET.memory,
            &[hypo_prop],
            &hypo_evidence,
            &ExistingCampaignFacts::default(),
        )
        .unwrap();
        assert!(hypo_classified.auto_apply.is_empty());
        assert_eq!(hypo_classified.ignored_hypothetical, 1);

        // 3. Once stored in campaign memory, resolve_for_chat_turn fetches the quote cleanly
        // and outbound URLs contain ONLY league + category (never player text).
        let snap = CampaignKnowledgeSnapshot {
            active_items: vec![MemoryRecordView {
                id: "item-1".into(),
                target_kind: "item".into(),
                concept: "decision".into(),
                key: POE2_LEAGUE_KEY.into(),
                label: "Liga PoE2".into(),
                display_value: league.into(),
                raw_value: json!(league),
                value_type: "text".into(),
                unit: None,
                target_metric: None,
                target_deadline: None,
                related_objective_key: None,
                status: "active".into(),
                provenance: MemoryProvenance {
                    source_kind: "statement".into(),
                    evidence_source: "current_message".into(),
                    evidence_id: Some("m1".into()),
                    observed_at_ms: 500,
                    observed_in_game_date: None,
                    configuration_id: "cfg-1".into(),
                    game_version: "1.0.1.2.2".into(),
                    active_dlcs: vec![],
                    configuration_matches_current: true,
                    is_stale: false,
                    needs_reevaluation: false,
                    corrected_from_value: None,
                    replaces_id: None,
                },
            }],
            ..Default::default()
        };

        let req = AnalysisRequest {
            game: crate::game::GameSelection::Builtin {
                game_id: "poe2".into(),
            }
            .resolve()
            .unwrap(),
            campaign_id: "camp1".into(),
            chat_id: "chat-1".into(),
            message_id: "m3".into(),
            configuration: ConfigurationSnapshot {
                id: "cfg-1".into(),
                game_version: "1.0.1.2.2".into(),
                active_dlcs: vec![],
                source: "player".into(),
                created_at_ms: 1,
            },
            campaign_context: CampaignContextPacket::default(),
            history: vec![],
            history_stats: HistoryWindowStats {
                included_exchanges: 0,
                omitted_exchanges: 0,
                included_historical_images: 0,
                omitted_historical_images: 0,
            },
            current: CurrentTurnInput {
                message_id: "m3".into(),
                created_at_ms: 1_000,
                text: "Quanto vale o Orbe Divino agora? Meu personagem secreto eh Fulano.".into(),
                attachments: vec![],
            },
            poe2_economy_evidence: None,
        };

        let evidence_json = rt
            .block_on(resolve_for_chat_turn_with_fetcher(
                &req,
                &econ_dir,
                &cache_dir,
                Some(&snap),
                Some(&catalog),
                &fetcher,
                10_000_000,
                Locale::PtBr,
            ))
            .unwrap();
        assert_eq!(evidence_json["verdict"], "quoted");
        assert_eq!(evidence_json["quotes"][0]["canonicalName"], "Divine Orb");
        assert_eq!(evidence_json["quotes"][0]["exaltedValue"], 350.0);

        let sent_urls = fetcher.urls.lock().unwrap();
        assert_eq!(sent_urls.len(), 1);
        assert!(!sent_urls[0].contains("Fulano"));
        assert!(!sent_urls[0].contains("Orbe"));
        assert!(
            sent_urls[0]
                .starts_with("https://poe.ninja/poe2/api/economy/exchange/current/overview?")
        );
    }

    #[test]
    fn loads_digest_checked_economy_json_and_rejects_tampered_digest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1.0.1.2.2").join("economy.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let cat = sample_catalog();
        let payload = json!({
            "affix_pools": cat.affix_pools,
            "bases": cat.bases,
            "tradables": cat.tradables,
        });
        let digest = sha256_hex(&serde_json::to_vec(&payload).unwrap());
        let doc = json!({
            "schema_version": 1,
            "game_id": "poe2",
            "version": "1.0.1.2.2",
            "digest": digest,
            "affix_pools": payload["affix_pools"],
            "bases": payload["bases"],
            "tradables": payload["tradables"],
        });
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();

        let loaded = load_local_economy_from(dir.path(), "1.0.1.2.2").unwrap();
        assert_eq!(loaded.tradables.len(), 4);
        assert_eq!(loaded.bases.len(), 1);

        let mut bad = doc;
        bad["digest"] = json!("sha256:0000");
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(load_local_economy_from(dir.path(), "1.0.1.2.2").is_none());
    }

    #[test]
    fn sync_poe2_economy_memory_round_trips_and_supersedes_in_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = crate::storage::Store::open(dir.path()).unwrap();
        let workspace = store
            .create_campaign(crate::campaign::NewCampaign {
                game: crate::game::GameSelection::Builtin {
                    game_id: "poe2".into(),
                },
                name: "Ranger League".into(),
                game_version: "1.0.1.2.2".into(),
                active_dlcs: vec![],
                dlcs_confirmed: false,
                no_dlcs_confirmed: false,
            })
            .unwrap();
        let campaign_id = workspace.campaign_id.unwrap();
        let econ_dir = store.poe2_economy_dir(&campaign_id).unwrap();

        let rev1 = store
            .sync_poe2_economy_memory(
                &campaign_id,
                Some("Conquerors of Wraeclast"),
                EconomyMode::Trade,
            )
            .unwrap();
        assert_eq!(rev1, 1);

        let snap1 = store
            .knowledge_snapshot_for_request(&campaign_id, None)
            .unwrap();
        let cfg1 = resolve_economy_config(&campaign_id, &econ_dir, Some(&snap1), None);
        assert_eq!(cfg1.league.as_deref(), Some("Conquerors of Wraeclast"));
        assert_eq!(cfg1.mode, Some(EconomyMode::Trade));
        assert!(cfg1.live_prices_enabled);
        assert_eq!(cfg1.source, EconomyConfigSource::CampaignMemory);

        let mem1 = store.campaign_memory(&campaign_id).unwrap();
        assert!(
            mem1.summary
                .decisions
                .iter()
                .any(|d| d.key == POE2_LEAGUE_KEY && d.display_value == "Conquerors of Wraeclast")
        );
        assert!(
            mem1.summary
                .decisions
                .iter()
                .any(|d| d.key == POE2_ECONOMY_MODE_KEY && d.display_value == "trade")
        );

        let rev2 = store
            .sync_poe2_economy_memory(
                &campaign_id,
                Some("Conquerors of Wraeclast"),
                EconomyMode::Ssf,
            )
            .unwrap();
        assert_eq!(rev2, 2);

        let snap2 = store
            .knowledge_snapshot_for_request(&campaign_id, None)
            .unwrap();
        let cfg2 = resolve_economy_config(&campaign_id, &econ_dir, Some(&snap2), None);
        assert_eq!(cfg2.league.as_deref(), Some("Conquerors of Wraeclast"));
        assert_eq!(cfg2.mode, Some(EconomyMode::Ssf));
        assert!(!cfg2.live_prices_enabled);

        let mem2 = store.campaign_memory(&campaign_id).unwrap();
        assert!(
            mem2.summary
                .decisions
                .iter()
                .any(|d| d.key == POE2_ECONOMY_MODE_KEY && d.display_value == "ssf")
        );
        assert!(
            mem2.historical_records
                .iter()
                .any(|r| r.key == POE2_ECONOMY_MODE_KEY && r.status == "superseded")
        );
    }

    #[test]
    fn chat_economy_prompt_triggers_locally_for_price_and_tooltip_and_skips_ssf_or_configured() {
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");

        assert!(
            chat_economy_prompt_if_needed(
                "camp1",
                &econ_dir,
                &cache_dir,
                None,
                "Qual suporte combina com Lightning Arrow?",
                Locale::PtBr,
            )
            .is_none()
        );

        let price_prompt = chat_economy_prompt_if_needed(
            "camp1",
            &econ_dir,
            &cache_dir,
            None,
            "Quanto vale o Orbe Divino agora?",
            Locale::PtBr,
        )
        .unwrap();
        assert!(price_prompt.missing_league);
        assert!(price_prompt.missing_mode);
        assert!(!price_prompt.known_leagues.is_empty());

        let tooltip = "Item Class: Rings\nRarity: Rare\nDoom Band\n--------\n+70 to maximum Life";
        let tooltip_prompt = chat_economy_prompt_if_needed(
            "camp1",
            &econ_dir,
            &cache_dir,
            None,
            tooltip,
            Locale::PtBr,
        )
        .unwrap();
        assert!(tooltip_prompt.missing_league);
        assert!(tooltip_prompt.missing_mode);

        let league_only_prompt = chat_economy_prompt_if_needed(
            "camp1",
            &econ_dir,
            &cache_dir,
            None,
            "Quanto vale o Orbe Divino em Standard?",
            Locale::PtBr,
        )
        .unwrap();
        assert!(!league_only_prompt.missing_league);
        assert!(league_only_prompt.missing_mode);
        assert_eq!(
            league_only_prompt.current_league.as_deref(),
            Some("Standard")
        );

        assert!(
            chat_economy_prompt_if_needed(
                "camp1",
                &econ_dir,
                &cache_dir,
                None,
                "Quanto vale o Orbe Divino no SSF?",
                Locale::PtBr,
            )
            .is_none()
        );

        save_explicit_config(
            &econ_dir,
            "camp1",
            &SetEconomyConfigRequest {
                league: Some("Standard".into()),
                mode: EconomyMode::Trade,
                live_prices_enabled: Some(true),
            },
        )
        .unwrap();
        assert!(
            chat_economy_prompt_if_needed(
                "camp1",
                &econ_dir,
                &cache_dir,
                None,
                "Quanto vale o Orbe Divino agora?",
                Locale::PtBr,
            )
            .is_none()
        );
    }

    #[test]
    fn resolve_for_chat_turn_does_not_assume_trade_and_recovers_previous_tooltip() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let econ_dir = dir.path().join("camp1");
        let cache_dir = dir.path().join("cache");
        let catalog = sample_catalog();
        let fetcher = MockFetcher::failing();

        let league_only_req = AnalysisRequest {
            game: crate::game::GameSelection::Builtin {
                game_id: "poe2".into(),
            }
            .resolve()
            .unwrap(),
            campaign_id: "camp1".into(),
            chat_id: "chat-1".into(),
            message_id: "m2".into(),
            configuration: ConfigurationSnapshot {
                id: "cfg-1".into(),
                game_version: "1.0.1.2.2".into(),
                active_dlcs: vec![],
                source: "player".into(),
                created_at_ms: 1,
            },
            campaign_context: CampaignContextPacket::default(),
            history: vec![],
            history_stats: HistoryWindowStats {
                included_exchanges: 0,
                omitted_exchanges: 0,
                included_historical_images: 0,
                omitted_historical_images: 0,
            },
            current: CurrentTurnInput {
                message_id: "m2".into(),
                created_at_ms: 2_000,
                text: "Quanto vale o Orbe Divino em Standard?".into(),
                attachments: vec![],
            },
            poe2_economy_evidence: None,
        };

        let missing_mode = rt
            .block_on(resolve_for_chat_turn_with_fetcher(
                &league_only_req,
                &econ_dir,
                &cache_dir,
                None,
                Some(&catalog),
                &fetcher,
                10_000_000,
                Locale::PtBr,
            ))
            .unwrap();
        assert_eq!(missing_mode["verdict"], "missing_league");
        assert_eq!(missing_mode["league"], "Standard");
        assert!(missing_mode["mode"].is_null());

        let tooltip_followup = AnalysisRequest {
            history: vec![crate::memory::HistoricalExchange {
                message_id: "m1".into(),
                created_at_ms: 1_000,
                configuration: league_only_req.configuration.clone(),
                player_text:
                    "Item Class: Rings\nRarity: Rare\nDoom Band\n--------\n+70 to maximum Life"
                        .into(),
                assistant_reply: "Qual liga e modo?".into(),
                attachments: vec![],
                omitted_images: 0,
            }],
            history_stats: HistoryWindowStats {
                included_exchanges: 1,
                omitted_exchanges: 0,
                included_historical_images: 0,
                omitted_historical_images: 0,
            },
            current: CurrentTurnInput {
                message_id: "m2".into(),
                created_at_ms: 2_000,
                text: "Standard Trade".into(),
                attachments: vec![],
            },
            ..league_only_req
        };

        let graded = rt
            .block_on(resolve_for_chat_turn_with_fetcher(
                &tooltip_followup,
                &econ_dir,
                &cache_dir,
                None,
                Some(&catalog),
                &fetcher,
                10_000_000,
                Locale::PtBr,
            ))
            .unwrap();
        assert_eq!(graded["verdict"], "rare_not_fungible");
    }
}
