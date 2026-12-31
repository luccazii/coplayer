use super::*;

fn canonicalize_poe2_indicator(key: &str) -> String {
    match key {
        "liga" | "league" | "poe2_league" | "liga_poe2" => "poe2_league".into(),
        "modo_economia" | "economy_mode" | "trade_mode" | "modo_trade" | "poe2_economy_mode" => {
            "poe2_economy_mode".into()
        }
        other => other.to_owned(),
    }
}

pub static PRESET: GamePreset = GamePreset {
    id: "poe2",
    display_name: "Path of Exile 2",
    process_matchers: &["path of exile 2", "pathofexile2", "pathofexile2steam"],
    policy: ConfigurationPolicy {
        version: VersionRequirement::AlwaysLatest,
        dlcs: DlcPolicy::Unsupported,
    },
    known_dlcs: &[],
    ui: LocalizedGameUiTerms {
        en: GameUiTerms {
            campaign_placeholder: "e.g., Ranger, current league",
            version_placeholder: "Full patch or confirmed RePoE revision",
            entity_label: "Character",
            date_label: "Act / Progress",
        },
        pt_br: GameUiTerms {
            campaign_placeholder: "Ex.: Patrulheira, liga atual",
            version_placeholder: "Patch completo ou revisão confirmada do RePoE",
            entity_label: "Personagem",
            date_label: "Ato / Progresso",
        },
    },
    prompt: GamePromptProfile {
        role_subject: "Path of Exile 2",
        domain_guidance: "Keep English skill, support, passive, ascendancy and unique names on first mention. Distinguish tree connections from allocated nodes and class access. Do not infer unique modifiers, rolls or granted skills from the base type. Never import Path of Exile 1 mechanics. Never treat a highlighted or selected option in an Atlas or crafting menu as proof of the player's build, item value, or farming objective. Avoid market or value rankings without dated poe2EconomyEvidence. When goals are missing for farming or crafting choices (such as Atlas Essence Dowsing options), give a conditional comparison of supported alternatives and ask one direct question about whether the player wants crafting materials or sale value when that distinction changes the answer. Verify skill, support tier, targeting exclusions and costs from available evidence before recommending a combination; never ask the player to transcribe tooltip text or exact patch numbers—answer with known PoE2 mechanics and briefly note if a patch detail is unverified. Explain trade-offs for clearing versus bosses without assuming extra projectiles multiply single-target damage. Distinguish a visited area from a completed encounter and a claimed reward. For unknown progress give checks, avoid spoilers for later acts and never infer completion. For economy, prices, crafting costs or trade: when poe2EconomyEvidence is present use only its verified league, snapshot age, liquidity warnings and price basis (currency_exchange_aggregate vs unique_asking_listing_aggregate); never invent or extrapolate prices for Rare items (give their roll-tier assessment and English pathofexile.com/trade2 filter criteria instead). If poe2_league or poe2_economy_mode (trade or ssf) is missing in campaignContext or poe2EconomyEvidence.verdict is missing_league, withhold prices, remind the player that the league is not set yet, and ask directly in chat which PoE2 league and mode (Trade or SSF) they are playing. Whenever the player states or confirms their PoE2 league or mode (Trade or SSF) in currentMessage, emit confirmed decision proposals (kind='statement', certainty='confirmed', valueType='text', evidenceSource='current_message', evidenceId=currentMessage.messageId) with key='poe2_league' and key='poe2_economy_mode' ('trade' or 'ssf') to update the campaign value. Without applicable evidence, withhold unverified patch-specific numbers, live prices and build calculations; suggest one quick manual screenshot only when missing visual state genuinely blocks a high-impact recommendation.",
    },
    memory: GameMemoryProfile {
        canonicalize_indicator: canonicalize_poe2_indicator,
        constraint_triggers: &[
            "preco", "precos", "vale", "valor", "custo", "custa", "cotacao", "divine", "exalted",
            "chaos", "runa", "rune", "omen", "agouro", "trade", "mercado", "liga", "league", "ssf",
            "price", "worth", "cost", "exchange", "market", "faustus",
        ],
        constraint_keys: &["poe2_league", "poe2_economy_mode"],
        constraint_terms: &[],
    },
};
