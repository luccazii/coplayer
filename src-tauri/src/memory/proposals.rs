use crate::campaign::bounded_text;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryConcept {
    Country,
    InGameDate,
    Objective,
    PriorityOrder,
    GoalTarget,
    Decision,
    OpenQuestion,
    Indicator,
}

impl MemoryConcept {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Country => "country",
            Self::InGameDate => "in_game_date",
            Self::Objective => "objective",
            Self::PriorityOrder => "priority_order",
            Self::GoalTarget => "goal_target",
            Self::Decision => "decision",
            Self::OpenQuestion => "open_question",
            Self::Indicator => "indicator",
        }
    }

    pub fn is_observation(self) -> bool {
        matches!(self, Self::Indicator)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalKind {
    Statement,
    Observation,
    Inference,
    Suggestion,
}

impl ProposalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Statement => "statement",
            Self::Observation => "observation",
            Self::Inference => "inference",
            Self::Suggestion => "suggestion",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalCertainty {
    Confirmed,
    Uncertain,
    Hypothetical,
    Conflict,
}

impl ProposalCertainty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Uncertain => "uncertain",
            Self::Hypothetical => "hypothetical",
            Self::Conflict => "conflict",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    CurrentMessage,
    CurrentImage,
    HistoricalMessage,
    HistoricalImage,
}

impl EvidenceSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CurrentMessage => "current_message",
            Self::CurrentImage => "current_image",
            Self::HistoricalMessage => "historical_message",
            Self::HistoricalImage => "historical_image",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProposalValue {
    Text(String),
    Number(f64),
    Boolean(bool),
    List(Vec<String>),
}

impl ProposalValue {
    pub fn value_type(&self) -> &'static str {
        match self {
            Self::Text(_) => "text",
            Self::Number(_) => "number",
            Self::Boolean(_) => "boolean",
            Self::List(_) => "list",
        }
    }

    pub fn to_json_value(&self) -> Value {
        match self {
            Self::Text(v) => json!(v),
            Self::Number(v) => json!(v),
            Self::Boolean(v) => json!(v),
            Self::List(v) => json!(v),
        }
    }

    pub fn display_text(&self, unit: Option<&str>) -> String {
        let base = match self {
            Self::Text(v) => v.clone(),
            Self::Number(v) => {
                if (v.fract()).abs() < 1e-9 {
                    format!("{}", *v as i64)
                } else {
                    format!("{v:.2}")
                }
            }
            Self::Boolean(v) => {
                if *v {
                    "Sim".into()
                } else {
                    "Não".into()
                }
            }
            Self::List(items) => items.join(" → "),
        };

        match unit.map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) if !base.contains(u) => format!("{base} {u}"),
            _ => base,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RawMemoryProposal {
    pub concept: MemoryConcept,
    pub key: String,
    pub label: String,
    pub kind: ProposalKind,
    pub certainty: ProposalCertainty,
    pub value_type: String,
    pub text_value: Option<String>,
    pub number_value: Option<f64>,
    pub boolean_value: Option<bool>,
    pub list_value: Option<Vec<String>>,
    pub unit: Option<String>,
    pub target_metric: Option<String>,
    pub target_deadline: Option<String>,
    pub related_objective_key: Option<String>,
    pub evidence_source: EvidenceSource,
    pub evidence_id: String,
    pub observed_in_game_date: Option<String>,
    pub rationale: String,
}

#[derive(Clone, Debug)]
pub struct VerifiedEvidenceOrigin {
    pub observed_at_ms: i64,
    pub configuration_id: String,
    pub chat_id: String,
    pub message_id: String,
    pub player_text: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SubmittedEvidenceMap {
    entries: HashMap<(EvidenceSource, String), VerifiedEvidenceOrigin>,
}

impl SubmittedEvidenceMap {
    pub fn insert(&mut self, source: EvidenceSource, id: String, origin: VerifiedEvidenceOrigin) {
        self.entries.insert((source, id), origin);
    }

    pub fn get(&self, source: EvidenceSource, id: &str) -> Option<&VerifiedEvidenceOrigin> {
        self.entries.get(&(source, id.to_owned()))
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExistingCampaignFacts {
    pub country: Option<String>,
    pub has_priority_order: bool,
    pub priority_order_json: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalDisposition {
    AutoApply,
    PendingConfirmation { reason: &'static str },
    IgnoreHypothetical,
}

#[derive(Clone, Debug)]
pub struct ValidatedProposal {
    pub concept: MemoryConcept,
    pub canonical_key: String,
    pub label: String,
    pub kind: ProposalKind,
    pub certainty: ProposalCertainty,
    pub value: ProposalValue,
    pub unit: Option<String>,
    pub target_metric: Option<String>,
    pub target_deadline: Option<String>,
    pub related_objective_key: Option<String>,
    pub evidence_source: EvidenceSource,
    pub evidence_id: String,
    pub observed_at_ms: i64,
    pub observed_in_game_date: Option<String>,
    pub configuration_id: String,
    pub origin_chat_id: String,
    pub origin_message_id: String,
    pub rationale: String,
    pub disposition: ProposalDisposition,
}

#[derive(Clone, Debug, Default)]
pub struct ValidatedChangeSet {
    pub auto_apply: Vec<ValidatedProposal>,
    pub pending: Vec<ValidatedProposal>,
    pub ignored_hypothetical: usize,
}

fn strip_diacritics(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

pub fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = true;
    for ch in raw.chars().flat_map(char::to_lowercase) {
        let clean = strip_diacritics(ch);
        if clean.is_ascii_alphanumeric() {
            out.push(clean);
            prev_sep = false;
        } else if !prev_sep {
            out.push('_');
            prev_sep = true;
        }
    }

    out.trim_matches('_').to_string()
}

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

/// Normalize keys across varying PT-BR/EN labels while keeping common campaign concepts stable.
pub fn canonical_key(concept: MemoryConcept, raw_key: &str, label: &str) -> Result<String, String> {
    let base = match concept {
        MemoryConcept::Country => return Ok("country".into()),
        MemoryConcept::InGameDate => return Ok("in_game_date".into()),
        MemoryConcept::PriorityOrder => return Ok("priority_order".into()),
        _ => {
            let key_slug = slugify(raw_key);
            if key_slug.is_empty() {
                slugify(label)
            } else {
                key_slug
            }
        }
    };

    if base.is_empty() || base.len() > 80 {
        return Err("Chave de proposta de memória inválida.".into());
    }

    if matches!(
        base.as_str(),
        "game_version" | "version" | "versao" | "active_dlcs" | "dlcs"
    ) {
        return Err("Versão do jogo e DLCs são controladas exclusivamente pelo jogador.".into());
    }

    if concept == MemoryConcept::Indicator {
        return Ok(canonical_indicator_slug(&base));
    }

    Ok(base)
}

/// Defense-in-depth guard: hypothetical questions never establish campaign facts.
pub fn is_hypothetical_utterance(text: &str) -> bool {
    let normalized = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(strip_diacritics)
        .collect::<String>();
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return false;
    }

    const PATTERNS: &[&str] = &[
        "e se eu ",
        "e se nos ",
        "e se a gente ",
        "se eu jogasse",
        "se eu escolhesse",
        "se eu mudasse",
        "se jogassemos",
        "hipoteticamente",
        "suponha que",
        "imaginando que",
        "what if i ",
        "if i played ",
        "hypothetically",
    ];

    PATTERNS.iter().any(|pattern| trimmed.contains(pattern))
}

fn parse_typed_value(raw: &RawMemoryProposal) -> Result<ProposalValue, String> {
    match raw.value_type.as_str() {
        "text" => {
            let text = raw
                .text_value
                .as_deref()
                .ok_or("Proposta textual sem valor.")?;
            Ok(ProposalValue::Text(bounded_text(
                text,
                400,
                "Valor textual da proposta inválido.",
            )?))
        }
        "number" => {
            let num = raw.number_value.ok_or("Proposta numérica sem valor.")?;
            if !num.is_finite() {
                return Err("Valor numérico inválido na proposta.".into());
            }

            Ok(ProposalValue::Number(num))
        }
        "boolean" => {
            let flag = raw.boolean_value.ok_or("Proposta booleana sem valor.")?;
            Ok(ProposalValue::Boolean(flag))
        }
        "list" => {
            let list = raw
                .list_value
                .as_ref()
                .ok_or("Proposta de lista sem itens.")?;
            if list.is_empty() || list.len() > 24 {
                return Err("Lista de proposta deve ter entre 1 e 24 itens.".into());
            }

            let mut cleaned = Vec::with_capacity(list.len());
            for item in list {
                cleaned.push(bounded_text(item, 160, "Item de lista inválido.")?);
            }

            Ok(ProposalValue::List(cleaned))
        }
        _ => Err("Tipo de valor desconhecido na proposta de memória.".into()),
    }
}

fn optional_bounded(value: &Option<String>, max: usize) -> Result<Option<String>, String> {
    let Some(text) = value.as_deref() else {
        return Ok(None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    Ok(Some(bounded_text(
        trimmed,
        max,
        "Metadado opcional da proposta inválido.",
    )?))
}

fn classify_disposition(
    raw: &RawMemoryProposal,
    value: &ProposalValue,
    origin: &VerifiedEvidenceOrigin,
    existing: &ExistingCampaignFacts,
) -> ProposalDisposition {
    if raw.certainty == ProposalCertainty::Hypothetical {
        return ProposalDisposition::IgnoreHypothetical;
    }

    if matches!(
        raw.evidence_source,
        EvidenceSource::CurrentMessage | EvidenceSource::HistoricalMessage
    ) && origin
        .player_text
        .as_deref()
        .is_some_and(is_hypothetical_utterance)
    {
        return ProposalDisposition::IgnoreHypothetical;
    }

    if raw.concept == MemoryConcept::GoalTarget {
        return ProposalDisposition::PendingConfirmation {
            reason: "goal_target_requires_confirmation",
        };
    }

    if raw.certainty == ProposalCertainty::Conflict {
        return ProposalDisposition::PendingConfirmation {
            reason: "goal_conflict",
        };
    }

    if raw.certainty == ProposalCertainty::Uncertain {
        return ProposalDisposition::PendingConfirmation {
            reason: "uncertain_reading",
        };
    }

    if matches!(raw.kind, ProposalKind::Suggestion | ProposalKind::Inference) {
        if raw.concept == MemoryConcept::OpenQuestion
            && raw.certainty == ProposalCertainty::Confirmed
        {
            return ProposalDisposition::AutoApply;
        }

        return ProposalDisposition::PendingConfirmation {
            reason: "suggestion_requires_confirmation",
        };
    }

    if raw.concept == MemoryConcept::Country
        && let Some(current_country) = existing.country.as_deref()
    {
        let proposed = value.display_text(None);
        if !current_country.eq_ignore_ascii_case(proposed.trim()) {
            return ProposalDisposition::PendingConfirmation {
                reason: "country_change_requires_confirmation",
            };
        }
    }

    if raw.concept == MemoryConcept::PriorityOrder {
        let proposed_json = value.to_json_value().to_string();
        if existing.has_priority_order
            && existing.priority_order_json.as_deref() != Some(proposed_json.as_str())
        {
            return ProposalDisposition::PendingConfirmation {
                reason: "priority_change_requires_confirmation",
            };
        }

        if raw.kind != ProposalKind::Statement
            || raw.evidence_source != EvidenceSource::CurrentMessage
        {
            return ProposalDisposition::PendingConfirmation {
                reason: "priority_change_requires_confirmation",
            };
        }
    }

    if raw.concept == MemoryConcept::Decision && raw.kind != ProposalKind::Statement {
        return ProposalDisposition::PendingConfirmation {
            reason: "suggestion_requires_confirmation",
        };
    }

    ProposalDisposition::AutoApply
}

/// Validate every proposal against the submitted request evidence map and classify
/// each into auto-apply, pending confirmation, or ignored hypothetical.
/// Any malformed proposal or unknown evidence ID fails the entire change set atomically.
pub fn validate_and_classify_proposals(
    raw_proposals: &[RawMemoryProposal],
    evidence: &SubmittedEvidenceMap,
    existing: &ExistingCampaignFacts,
) -> Result<ValidatedChangeSet, String> {
    if raw_proposals.len() > 32 {
        return Err("Número excessivo de propostas de memória na resposta.".into());
    }

    let mut result = ValidatedChangeSet::default();

    for raw in raw_proposals {
        let origin = evidence
            .get(raw.evidence_source, &raw.evidence_id)
            .ok_or_else(|| {
                format!(
                    "Referência de evidência desconhecida na proposta: {}",
                    raw.evidence_id
                )
            })?;

        let label = bounded_text(&raw.label, 120, "Rótulo de proposta inválido.")?;
        let canonical = canonical_key(raw.concept, &raw.key, &label)?;
        let value = parse_typed_value(raw)?;
        let unit = optional_bounded(&raw.unit, 40)?;
        let target_metric = optional_bounded(&raw.target_metric, 120)?;
        let target_deadline = optional_bounded(&raw.target_deadline, 80)?;
        let related_objective_key = optional_bounded(&raw.related_objective_key, 80)?
            .map(|k| slugify(&k))
            .filter(|k| !k.is_empty());
        let observed_in_game_date = optional_bounded(&raw.observed_in_game_date, 60)?;
        let rationale = bounded_text(&raw.rationale, 300, "Justificativa de proposta inválida.")?;

        if raw.concept == MemoryConcept::GoalTarget
            && (target_metric.is_none() || target_deadline.is_none())
        {
            return Err("Meta proposta precisa informar indicador e prazo.".into());
        }

        let disposition = classify_disposition(raw, &value, origin, existing);
        if disposition == ProposalDisposition::IgnoreHypothetical {
            result.ignored_hypothetical += 1;
            continue;
        }

        let validated = ValidatedProposal {
            concept: raw.concept,
            canonical_key: canonical,
            label,
            kind: raw.kind,
            certainty: raw.certainty,
            value,
            unit,
            target_metric,
            target_deadline,
            related_objective_key,
            evidence_source: raw.evidence_source,
            evidence_id: raw.evidence_id.clone(),
            observed_at_ms: origin.observed_at_ms,
            observed_in_game_date,
            configuration_id: origin.configuration_id.clone(),
            origin_chat_id: origin.chat_id.clone(),
            origin_message_id: origin.message_id.clone(),
            rationale,
            disposition,
        };

        match disposition {
            ProposalDisposition::AutoApply => result.auto_apply.push(validated),
            ProposalDisposition::PendingConfirmation { .. } => result.pending.push(validated),
            ProposalDisposition::IgnoreHypothetical => {}
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence_map(msg_id: &str, text: &str) -> SubmittedEvidenceMap {
        let mut map = SubmittedEvidenceMap::default();
        map.insert(
            EvidenceSource::CurrentMessage,
            msg_id.into(),
            VerifiedEvidenceOrigin {
                observed_at_ms: 1000,
                configuration_id: "cfg-1".into(),
                chat_id: "chat-1".into(),
                message_id: msg_id.into(),
                player_text: Some(text.into()),
            },
        );
        map.insert(
            EvidenceSource::CurrentImage,
            "attachment-1".into(),
            VerifiedEvidenceOrigin {
                observed_at_ms: 950,
                configuration_id: "cfg-1".into(),
                chat_id: "chat-1".into(),
                message_id: msg_id.into(),
                player_text: None,
            },
        );
        map
    }

    fn country_proposal(
        name: &str,
        certainty: ProposalCertainty,
        evidence_id: &str,
    ) -> RawMemoryProposal {
        RawMemoryProposal {
            concept: MemoryConcept::Country,
            key: "country".into(),
            label: "País".into(),
            kind: ProposalKind::Statement,
            certainty,
            value_type: "text".into(),
            text_value: Some(name.into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: evidence_id.into(),
            observed_in_game_date: None,
            rationale: "Declarado pelo jogador.".into(),
        }
    }

    #[test]
    fn canonical_indicator_keys_deduplicate_varying_labels() {
        assert_eq!(
            canonical_key(MemoryConcept::Indicator, "Preço do ferro", "Preço do ferro").unwrap(),
            "iron_price"
        );
        assert_eq!(
            canonical_key(MemoryConcept::Indicator, "iron_price", "Iron price").unwrap(),
            "iron_price"
        );
        assert_eq!(
            canonical_key(MemoryConcept::Indicator, "Saldo Semanal", "Saldo semanal").unwrap(),
            "weekly_balance"
        );
        assert!(canonical_key(MemoryConcept::Indicator, "game_version", "Versão").is_err());
    }

    #[test]
    fn statement_vs_hypothetical_country_enforces_trust_rule() {
        let real_map = evidence_map("m1", "Estou jogando com o Brasil");
        let applied = validate_and_classify_proposals(
            &[country_proposal(
                "Brasil",
                ProposalCertainty::Confirmed,
                "m1",
            )],
            &real_map,
            &ExistingCampaignFacts::default(),
        )
        .unwrap();
        assert_eq!(applied.auto_apply.len(), 1);
        assert_eq!(applied.pending.len(), 0);

        let hypo_map = evidence_map("m2", "E se eu jogasse com a Argentina?");
        // Even if the model incorrectly labels certainty as Confirmed, Rust rejects hypothetical utterance.
        let ignored = validate_and_classify_proposals(
            &[country_proposal(
                "Argentina",
                ProposalCertainty::Confirmed,
                "m2",
            )],
            &hypo_map,
            &ExistingCampaignFacts {
                country: Some("Brasil".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(ignored.auto_apply.is_empty());
        assert!(ignored.pending.is_empty());
        assert_eq!(ignored.ignored_hypothetical, 1);
    }

    #[test]
    fn unknown_evidence_id_rejects_entire_change_set() {
        let map = evidence_map("m1", "Estou jogando com o Brasil");
        let err = validate_and_classify_proposals(
            &[country_proposal(
                "Brasil",
                ProposalCertainty::Confirmed,
                "unknown-id",
            )],
            &map,
            &ExistingCampaignFacts::default(),
        );
        assert!(err.is_err());
    }

    #[test]
    fn goal_targets_uncertain_readings_and_country_changes_stay_pending() {
        let map = evidence_map("m1", "Quero crescer o PIB");
        let target = RawMemoryProposal {
            concept: MemoryConcept::GoalTarget,
            key: "gdp_target".into(),
            label: "Meta de PIB".into(),
            kind: ProposalKind::Suggestion,
            certainty: ProposalCertainty::Confirmed,
            value_type: "text".into(),
            text_value: Some("Dobrar PIB até 1860".into()),
            number_value: None,
            boolean_value: None,
            list_value: None,
            unit: None,
            target_metric: Some("PIB".into()),
            target_deadline: Some("1860".into()),
            related_objective_key: Some("industrialize".into()),
            evidence_source: EvidenceSource::CurrentMessage,
            evidence_id: "m1".into(),
            observed_in_game_date: None,
            rationale: "Sugestão de meta verificável.".into(),
        };
        let uncertain_obs = RawMemoryProposal {
            concept: MemoryConcept::Indicator,
            key: "iron_price".into(),
            label: "Preço do ferro".into(),
            kind: ProposalKind::Observation,
            certainty: ProposalCertainty::Uncertain,
            value_type: "number".into(),
            text_value: None,
            number_value: Some(45.0),
            boolean_value: None,
            list_value: None,
            unit: Some("£".into()),
            target_metric: None,
            target_deadline: None,
            related_objective_key: None,
            evidence_source: EvidenceSource::CurrentImage,
            evidence_id: "attachment-1".into(),
            observed_in_game_date: None,
            rationale: "Valor parcialmente coberto.".into(),
        };
        let country_change = country_proposal("Chile", ProposalCertainty::Confirmed, "m1");

        let classified = validate_and_classify_proposals(
            &[target, uncertain_obs, country_change],
            &map,
            &ExistingCampaignFacts {
                country: Some("Brasil".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(classified.auto_apply.is_empty());
        assert_eq!(classified.pending.len(), 3);
    }
}
