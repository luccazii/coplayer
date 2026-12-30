use super::*;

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
        domain_guidance: "Keep English skill, support, passive, ascendancy and unique names on first mention. Distinguish tree connections from allocated nodes and class access. Do not infer unique modifiers, rolls or granted skills from the base type. Never import Path of Exile 1 mechanics. Check the exact patch, skill, support tier, targeting exclusions and costs before recommending a combination. Ask for missing names or tiers rather than guessing. Explain trade-offs for clearing versus bosses without assuming extra projectiles multiply single-target damage. Distinguish a visited area from a completed encounter and a claimed reward. For unknown progress give checks, avoid spoilers for later acts and never infer completion. Without applicable evidence, withhold patch-specific values, live prices and build calculations. Request a player description or one manual screenshot if needed.",
    },
    memory: GameMemoryProfile {
        canonicalize_indicator: str::to_owned,
        constraint_triggers: &[],
        constraint_keys: &[],
        constraint_terms: &[],
    },
};
