use super::*;
use crate::knowledge::RetrievalPlan;
use serde_json::{Value, json};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptureChoice {
    pub id: String,
    pub name: String,
    pub created_at_ms: i64,
}

impl Store {
    pub fn shared_campaigns(&self) -> Result<Value, String> {
        let mut query = self.connection.prepare("SELECT c.id,c.name,coalesce(c.game_id,c.custom_game_name),s.campaign_id IS c.id FROM campaigns c LEFT JOIN local_selection s ON s.singleton=1 ORDER BY c.created_at_ms,c.id").map_err(failure)?;
        let campaigns = query
            .query_map([], |row| {
                Ok(json!({
                    "id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?,
                    "game":row.get::<_,String>(2)?, "active":row.get::<_,bool>(3)?
                }))
            })
            .map_err(failure)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failure)?;

        Ok(json!(campaigns))
    }

    fn capture_choices(&self, campaign: &str) -> Result<Vec<CaptureChoice>, String> {
        let mut query = self
            .connection
            .prepare(
                "SELECT a.id, a.name, a.created_at_ms FROM attachments a
             JOIN chats c ON c.id=a.owner_chat_id WHERE c.campaign_id=?1
             AND a.source='capture' AND a.deleted=0 ORDER BY a.created_at_ms DESC, a.id",
            )
            .map_err(failure)?;

        query
            .query_map([campaign], |row| {
                Ok(CaptureChoice {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    created_at_ms: row.get(2)?,
                })
            })
            .map_err(failure)?
            .collect::<Result<_, _>>()
            .map_err(failure)
    }

    pub fn shared_capture(&self, campaign: &str, id: &str) -> Result<Value, String> {
        let (mime, hash, created): (String, String, i64) = self.connection.query_row(
            "SELECT a.mime, a.sha256, a.created_at_ms FROM attachments a JOIN chats c
             ON c.id=a.owner_chat_id WHERE c.campaign_id=?1 AND a.id=?2 AND a.deleted=0 AND a.source='capture'",
            [campaign,id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))
        ).map_err(|_| "Captura indisponível.")?;
        let bytes = read_image(&self.path(id, &mime)?)?;
        if digest(&bytes) != hash {
            return Err("O arquivo da captura foi alterado.".into());
        }

        Ok(
            json!([{"type":"text","text":format!("Saved campaign capture {id}, recorded at Unix time {created} ms.")},
            {"type":"image","mimeType":mime,"data":STANDARD.encode(bytes)}]),
        )
    }

    pub fn shared_context(&self, campaign: &str) -> Result<Value, String> {
        let (name, game): (String, String) = self
            .connection
            .query_row(
                "SELECT name, coalesce(game_id,custom_game_name) FROM campaigns WHERE id=?1",
                [campaign],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(failure)?;
        let config = self.current_campaign_configuration(campaign)?;
        let memory = self.knowledge_snapshot_for_request(campaign, None)?;
        let captures = self.capture_choices(campaign)?;

        Ok(
            json!({"name":name,"game":game,"configuration":config,"activeItems":memory.active_items,
            "currentObservations":memory.current_observations,"historicalObservations":memory.historical_observations,
            "captures":captures}),
        )
    }

    pub fn shared_rules_plan(
        &self,
        campaign: &str,
        question: String,
    ) -> Result<RetrievalPlan, String> {
        let config = self.current_campaign_configuration(campaign)?;
        let game_id = self
            .connection
            .query_row(
                "SELECT game_id FROM campaigns WHERE id=?1",
                [campaign],
                |row| row.get(0),
            )
            .map_err(failure)?;

        Ok(RetrievalPlan {
            game_id,
            game_version: config.game_version,
            active_dlcs: config.active_dlcs,
            no_dlcs_confirmed: config.no_dlcs_confirmed,
            player_text: question,
            settings: self.knowledge_settings()?,
        })
    }
}
