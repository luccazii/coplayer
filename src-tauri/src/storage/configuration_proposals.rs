use super::campaigns::{entity_id, now};
use super::memory::refresh_summary_in_tx;
use super::*;
use crate::memory::UpdateCampaignConfiguration;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigurationProposal {
    pub campaign_id: String,
    pub configuration_id: String,
    pub memory_revision: i64,
    pub game_version: Option<String>,
    pub active_dlcs: Option<Vec<String>>,
}

impl Store {
    pub fn propose_game_configuration(
        &mut self,
        request: ConfigurationProposal,
    ) -> Result<Value, String> {
        let campaign = &request.campaign_id;
        self.check_scope(campaign)?.require_updates()?;
        let target = self.selected_draft()?;
        if target.campaign_id != *campaign {
            return Err("Selecione a campanha correta.".into());
        }

        let current = self.current_campaign_configuration(campaign)?;
        let revision = self.memory_revision(campaign)?;
        if revision != request.memory_revision || current.id != request.configuration_id {
            return Err("Configuração desatualizada. Consulte campaign_context novamente.".into());
        }

        if request.game_version.is_none() && request.active_dlcs.is_none() {
            return Err("Informe a versão ou a lista completa de DLCs ativas.".into());
        }

        let dlcs = request
            .active_dlcs
            .unwrap_or_else(|| current.active_dlcs.clone());
        let validated = self.validate_configuration_change(UpdateCampaignConfiguration {
            campaign_id: campaign.clone(),
            game_version: request
                .game_version
                .unwrap_or_else(|| current.game_version.clone()),
            dlcs_confirmed: true,
            no_dlcs_confirmed: dlcs.is_empty(),
            active_dlcs: dlcs,
        })?;

        if current.game_version == validated.game_version
            && current.active_dlcs == validated.active_dlcs
        {
            return Ok(json!({"status":"unchanged","revision":revision}));
        }

        let value =
            json!({"gameVersion":validated.game_version,"activeDlcs":validated.active_dlcs});
        let encoded = value.to_string();
        let existing:Option<(String,String)>=self.connection.query_row(
            "SELECT id,value_json FROM campaign_pending_confirmations
             WHERE campaign_id=?1 AND concept='game_configuration' AND status='pending' AND configuration_id=?2",
            params![campaign,current.id],|row|Ok((row.get(0)?,row.get(1)?)),
        ).optional().map_err(failure)?;
        if let Some((id, previous)) = existing {
            if previous != encoded {
                return Err(
                    "Já existe uma configuração pendente. Confirme ou recuse a proposta anterior."
                        .into(),
                );
            }

            return Ok(
                json!({"status":"pending","confirmationId":id,"revision":revision,"value":value,"alreadyPending":true}),
            );
        }

        let id = entity_id("confirm");
        let timestamp = now();
        let tx = self.connection.transaction().map_err(failure)?;
        tx.execute(
            "INSERT INTO campaign_pending_confirmations (
                id,campaign_id,chat_id,configuration_id,target_table,concept,canonical_key,label,
                proposal_kind,certainty,reason,value_type,value_json,evidence_source,evidence_id,
                observed_at_ms,rationale,status,created_at_ms
            ) VALUES (?1,?2,?3,?4,'item','game_configuration','game_configuration','Versão e DLCs',
                'statement','uncertain','configuration_confirmation','configuration',?5,'mcp_player_statement',?1,
                ?6,'Confira a versão e a lista completa de DLCs ativas.','pending',?6)",
            params![id,campaign,target.chat_id,current.id,encoded,timestamp],
        ).map_err(failure)?;
        refresh_summary_in_tx(&tx, campaign, revision + 1, timestamp)?;
        tx.commit().map_err(failure)?;

        Ok(
            json!({"status":"pending","confirmationId":id,"revision":revision+1,"value":value,"alreadyPending":false}),
        )
    }
}
