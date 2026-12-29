use super::*;

pub static PRESET: GamePreset = GamePreset {
    id: "victoria3",
    display_name: "Victoria 3",
    process_matchers: &["victoria 3", "victoria3"],
    policy: ConfigurationPolicy {
        version: VersionRequirement::Required,
        dlcs: DlcPolicy::ConfirmableChecklist,
    },
    known_dlcs: &[
        "Voice of the People",
        "Colossus of the South",
        "Sphere of Influence",
        "Pivot of Empire",
        "Charters of Commerce",
        "National Awakening",
        "Iberian Twilight",
    ],
    ui: LocalizedGameUiTerms {
        en: GameUiTerms {
            campaign_placeholder: "e.g., Brazil 1836",
            version_placeholder: "Enter the version shown in-game",
            entity_label: "Country",
            date_label: "In-game date",
        },
        pt_br: GameUiTerms {
            campaign_placeholder: "Ex.: Brasil 1836",
            version_placeholder: "Digite a versão exibida no jogo",
            entity_label: "País",
            date_label: "Data na partida",
        },
    },
    prompt: GamePromptProfile {
        role_subject: "Victoria 3",
        domain_guidance: "Consider macroeconomics, goods and input bottlenecks, construction versus credit and interest, laws, interest groups, radicals, diplomacy, infamy and fronts. Respect the confirmed patch and active DLCs. Assume no mods.",
    },
    memory: GameMemoryProfile {
        canonicalize_indicator: canonical_indicator_slug,
        constraint_triggers: FISCAL_TRIGGERS,
        constraint_keys: &[
            "debt",
            "treasury",
            "weekly_balance",
            "weekly_income",
            "weekly_expenses",
            "gdp",
        ],
        constraint_terms: &["divida", "deficit"],
    },
};

const FISCAL_TRIGGERS: &[&str] = &[
    "tratado",
    "treaty",
    "caro",
    "custo",
    "costly",
    "cost",
    "custa",
    "dinheiro",
    "tesouro",
    "treasury",
    "divida",
    "debt",
    "credito",
    "credit",
    "saldo",
    "balance",
    "deficit",
    "imposto",
    "tax",
    "subsid",
    "constru",
    "guerra",
    "war",
    "exercito",
    "army",
    "frota",
    "navy",
    "diploma",
    "alianca",
    "pacto",
    "pagar",
    "financa",
    "econom",
    "orcamento",
    "budget",
];

fn canonical_commodity(slug: &str) -> &str {
    match slug {
        "ferro" | "iron" => "iron",
        "carvao" | "coal" => "coal",
        "aco" | "steel" => "steel",
        "madeira" | "wood" => "wood",
        "ferramentas" | "tools" => "tools",
        "graos" | "grao" | "grain" => "grain",
        "roupas" | "clothes" => "clothes",
        "papel" | "paper" => "paper",
        "vidro" | "glass" => "glass",
        "explosivos" | "explosives" => "explosives",
        "armas" | "armas_leves" | "small_arms" => "small_arms",
        "artilharia" | "artillery" => "artillery",
        "navios" | "ships" => "ships",
        "motor" | "motores" | "engines" => "engines",
        "enxofre" | "sulfur" => "sulfur",
        "petroleo" | "oil" => "oil",
        other => other,
    }
}

fn canonical_indicator_slug(slug: &str) -> String {
    match slug {
        "tesouro" | "reservas_de_ouro" | "gold_reserves" | "treasury" => return "treasury".into(),
        "saldo" | "saldo_semanal" | "balanco_semanal" | "weekly_balance" | "balance" => {
            return "weekly_balance".into();
        }
        "receita" | "receita_semanal" | "income" | "weekly_income" => {
            return "weekly_income".into();
        }
        "despesa" | "despesas" | "despesa_semanal" | "expenses" | "weekly_expenses" => {
            return "weekly_expenses".into();
        }
        "divida" | "divida_nacional" | "credito" | "limite_de_credito" | "debt" | "credit" => {
            return "debt".into();
        }
        "pib" | "produto_interno_bruto" | "gdp" => return "gdp".into(),
        "radicais" | "radicals" => return "radicals".into(),
        "legalistas" | "lealistas" | "loyalists" => return "loyalists".into(),
        "infamia" | "infamy" => return "infamy".into(),
        "burocracia" | "bureaucracy" => return "bureaucracy".into(),
        "autoridade" | "authority" => return "authority".into(),
        "influencia" | "influence" => return "influence".into(),
        "construcao" | "capacidade_de_construcao" | "construction" => {
            return "construction".into();
        }
        "padrao_de_vida" | "sol" | "standard_of_living" => return "standard_of_living".into(),
        "alfabetizacao" | "literacy" => return "literacy".into(),
        "populacao" | "population" => return "population".into(),
        _ => {}
    }

    for prefix in ["preco_do_", "preco_da_", "preco_de_", "preco_", "price_of_"] {
        if let Some(rest) = slug.strip_prefix(prefix) {
            let commodity = canonical_commodity(rest);
            return format!("{commodity}_price");
        }
    }

    if let Some(rest) = slug.strip_suffix("_price") {
        let commodity = canonical_commodity(rest);
        return format!("{commodity}_price");
    }

    if let Some(rest) = slug.strip_suffix("_preco") {
        let commodity = canonical_commodity(rest);
        return format!("{commodity}_price");
    }

    slug.into()
}
