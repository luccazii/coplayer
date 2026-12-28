use super::{Store, campaigns::now, digest, failure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Action {
    id: String,
    text: String,
    priority: u8,
    status: String,
    evidence_id: Option<String>,
    player_report: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Update {
    pub campaign_id: String,
    request_id: String,
    expected_version: i64,
    style: Option<String>,
    #[serde(default)]
    actions: Vec<Action>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    campaign_id: String,
    version: i64,
    style: String,
    actions: Vec<Action>,
    updated_at_ms: Option<i64>,
}

impl Store {
    pub(crate) fn active_strategy(&self, id: &str) -> Result<(), String> {
        self.check_scope(id)?;
        if self.selected_draft()?.campaign_id != id {
            return Err("Selecione a campanha solicitada.".into());
        }

        Ok(())
    }

    fn plan(&self, id: &str, version: Option<i64>) -> Result<Plan, String> {
        let raw:Option<String>=self.connection.query_row(
            "SELECT plan FROM strategy_versions WHERE campaign_id=?1 AND (?2 IS NULL OR version=?2) ORDER BY version DESC LIMIT 1",
            params![id,version],|r|r.get(0)).optional().map_err(failure)?;

        match raw {
            Some(s) => serde_json::from_str(&s).map_err(failure),
            None if version.is_none() => Ok(Plan {
                campaign_id: id.into(),
                version: 0,
                style: "advisor".into(),
                actions: vec![],
                updated_at_ms: None,
            }),
            None => Err("Versão do plano indisponível.".into()),
        }
    }

    pub(crate) fn strategy(&self, id: &str, version: Option<i64>) -> Result<Value, String> {
        self.active_strategy(id)?;
        let plan = self.plan(id, version)?;

        Ok(json!(plan))
    }

    pub(crate) fn update_strategy(&self, input: Update) -> Result<Value, String> {
        let id = &input.campaign_id;
        self.active_strategy(id)?;
        self.mcp_policy()?.require_updates()?;
        let hash = digest(&serde_json::to_vec(&input).map_err(failure)?);
        let prior=self.connection.query_row(
            "SELECT payload_hash,plan FROM strategy_versions WHERE campaign_id=?1 AND request_id=?2",
            params![id,input.request_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional().map_err(failure)?;
        if let Some((saved, plan)) = prior {
            if saved != hash {
                return Err("Pedido já usado com outro conteúdo.".into());
            }

            return serde_json::from_str(&plan).map_err(failure);
        }

        let mut plan = self.plan(id, None)?;
        if input.expected_version != plan.version {
            return Err("Plano alterado. Leia a versão atual antes de tentar novamente.".into());
        }

        if input.request_id.trim().is_empty()
            || input.request_id.len() > 128
            || (input.actions.is_empty() && input.style.is_none())
        {
            return Err("Informe o pedido e as mudanças.".into());
        }

        if let Some(style) = input.style {
            if !matches!(style.as_str(), "advisor" | "teacher" | "strategist") {
                return Err("Estilo inválido.".into());
            }

            plan.style = style;
        }

        let mut ids = HashSet::new();
        for action in &input.actions {
            if action.id.trim().is_empty()
                || action.id.len() > 80
                || !ids.insert(action.id.clone())
                || action.text.trim().is_empty()
                || action.text.chars().count() > 400
                || !(1..=3).contains(&action.priority)
                || !matches!(
                    action.status.as_str(),
                    "pending" | "in_progress" | "completed"
                )
                || action
                    .player_report
                    .as_ref()
                    .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 400)
            {
                return Err("Ação inválida ou repetida.".into());
            }

            if action.status != "pending"
                && action.evidence_id.is_none()
                && action.player_report.is_none()
            {
                return Err("Progresso exige relato do jogador ou observação registrada.".into());
            }

            if let Some(evidence) = &action.evidence_id {
                let valid: bool = self.connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM campaign_observations WHERE campaign_id=?1 AND id=?2 AND status='current' AND needs_reevaluation=0 AND configuration_id=?3)",
                    params![id,evidence,self.current_campaign_configuration(id)?.id],|r|r.get(0)).map_err(failure)?;
                if !valid {
                    return Err("Observação indisponível ou desatualizada.".into());
                }
            }
        }

        // A progress-only patch keeps the position of every untouched task.
        let mut updates = input.actions.into_iter();
        let mut actions = Vec::new();
        for saved in plan.actions {
            if ids.contains(&saved.id) {
                if let Some(replacement) = updates.next() {
                    actions.push(replacement);
                }
            } else {
                actions.push(saved);
            }
        }
        actions.extend(updates);

        if actions.len() > 50 {
            return Err("Limite de 50 ações por plano.".into());
        }

        actions.sort_by_key(|a| a.priority);
        plan.actions = actions;
        plan.version += 1;
        plan.updated_at_ms = Some(now());
        self.connection.execute(
            "INSERT INTO strategy_versions(campaign_id,version,request_id,payload_hash,plan,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id,plan.version,input.request_id,hash,serde_json::to_string(&plan).map_err(failure)?,plan.updated_at_ms]).map_err(failure)?;

        Ok(json!(plan))
    }
}
