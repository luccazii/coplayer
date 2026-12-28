use super::{Store, campaigns::now, failure, identifier};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct History {
    campaign_id: String,
    chat_id: Option<String>,
    before_message_id: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Append {
    pub campaign_id: String,
    chat_id: String,
    request_id: String,
    #[serde(default)]
    pub author: String,
    kind: String,
    text: String,
}

impl Store {
    pub(crate) fn conversations(&self, campaign: &str) -> Result<Value, String> {
        let policy = self.check_scope(campaign)?;
        let selected = self
            .selected_draft()
            .ok()
            .filter(|d| d.campaign_id == campaign);
        let mut statement = self.connection.prepare(
            "SELECT c.id,c.title,c.created_at_ms,s.chat_id=c.id,
             (SELECT count(*) FROM messages WHERE chat_id=c.id)
             FROM chats c LEFT JOIN game_sessions s ON s.campaign_id=c.campaign_id AND s.ended_at_ms IS NULL
             WHERE c.campaign_id=?1 ORDER BY c.created_at_ms,c.rowid"
        ).map_err(failure)?;

        let chats = statement.query_map([campaign],|row| {
            let id: String = row.get(0)?;

            Ok(json!({"chatId":id,"title":row.get::<_,String>(1)?,"createdAtMs":row.get::<_,i64>(2)?,
                "selected":selected.as_ref().is_some_and(|d|d.chat_id==id),
                "sessionDefault":row.get::<_,Option<bool>>(3)?.unwrap_or(false),"messageCount":row.get::<_,i64>(4)?}))
        }).map_err(failure)?.collect::<Result<Vec<_>,_>>().map_err(failure)?;
        if chats.is_empty() {
            return Err("Campanha sem conversas disponíveis.".into());
        }

        Ok(
            json!({"campaignId":campaign,"canAppend":policy.automatic && selected.is_some(),"conversations":chats}),
        )
    }

    pub(crate) fn conversation_history(&self, input: History) -> Result<Value, String> {
        let campaign = input.campaign_id;
        self.check_scope(&campaign)?;
        let chat = match input.chat_id {
            Some(id) => id,
            None => {
                let selected = self.selected_draft()?;
                if selected.campaign_id != campaign {
                    return Err("Informe a conversa da campanha solicitada.".into());
                }

                selected.chat_id
            }
        };
        self.analysis_context(&campaign, &chat)?;
        let limit = input.limit.unwrap_or(10);
        if !(1..=30).contains(&limit) {
            return Err("Solicite entre 1 e 30 mensagens.".into());
        }

        let cursor=match input.before_message_id {
            Some(id)=>self.connection.query_row(
                "SELECT created_at_ms,rowid FROM messages WHERE campaign_id=?1 AND chat_id=?2 AND id=?3",
                params![campaign,chat,id],|row|Ok((row.get::<_,i64>(0)?,row.get::<_,i64>(1)?))
            ).optional().map_err(failure)?.ok_or("Cursor de conversa inválido.")?,
            None=>(i64::MAX,i64::MAX)
        };
        let mut statement = self
            .connection
            .prepare(
                "SELECT m.id,m.text,m.created_at_ms,e.author,e.kind,a.provider,a.status,a.response,
             (SELECT count(*) FROM attachments WHERE message_id=m.id AND deleted=0),
             (SELECT i.capture_id FROM imported_captures i JOIN attachments a ON i.capture_id=a.id
              WHERE a.message_id=m.id AND a.deleted=0 LIMIT 1)
             FROM messages m LEFT JOIN external_messages e ON e.message_id=m.id
             LEFT JOIN chat_analyses a ON a.message_id=m.id
             WHERE m.campaign_id=?1 AND m.chat_id=?2 AND (m.created_at_ms,m.rowid)<(?3,?4)
             ORDER BY m.created_at_ms DESC,m.rowid DESC LIMIT ?5",
            )
            .map_err(failure)?;

        let mut messages = statement.query_map(params![campaign,chat,cursor.0,cursor.1,limit as i64 + 1],|row| {
            let author: Option<String> = row.get(3)?;
            let answer = row.get::<_,Option<String>>(5)?.map(|provider| -> rusqlite::Result<Value> {
                Ok(json!({"provider":provider,"status":row.get::<_,String>(6)?,"text":row.get::<_,String>(7)?}))
            }).transpose()?;

            Ok(json!({"messageId":row.get::<_,String>(0)?,"text":row.get::<_,String>(1)?,
                "createdAtMs":row.get::<_,i64>(2)?,"external":author.is_some(),"author":author.as_deref().unwrap_or("player"),
                "kind":row.get::<_,Option<String>>(4)?.as_deref().unwrap_or("message"),"internalAnswer":answer,
                "attachmentCount":row.get::<_,i64>(8)?,"importedCaptureId":row.get::<_,Option<String>>(9)?}))
        }).map_err(failure)?.collect::<Result<Vec<_>,_>>().map_err(failure)?;
        let more = messages.len() > limit;
        messages.truncate(limit);
        messages.reverse();
        let next = more.then(|| messages[0]["messageId"].clone());

        Ok(
            json!({"campaignId":campaign,"chatId":chat,"messages":messages,"nextBeforeMessageId":next}),
        )
    }

    pub(crate) fn append_conversation(&mut self, input: &Append) -> Result<(Value, bool), String> {
        let campaign = &input.campaign_id;
        self.check_scope(campaign)?.require_updates()?;
        if self.selected_draft()?.campaign_id != *campaign {
            return Err("Selecione a campanha antes de gravar.".into());
        }

        let config = self.analysis_context(campaign, &input.chat_id)?;
        if input.request_id.trim().is_empty()
            || input.request_id.len() > 128
            || !matches!(
                input.author.as_str(),
                "chatgpt" | "codex" | "claude" | "player" | "other"
            )
            || !matches!(
                input.kind.as_str(),
                "note" | "summary" | "answer" | "question"
            )
            || input.text.trim().is_empty()
            || input.text.chars().count() > 8000
            || input.text.contains('\0')
        {
            return Err("Mensagem externa inválida.".into());
        }

        let tx = self.connection.transaction().map_err(failure)?;
        let prior = tx.query_row(
            "SELECT m.id,m.created_at_ms,m.chat_id=?3 AND m.text=?4 AND e.author=?5 AND e.kind=?6 AND NOT EXISTS(SELECT 1 FROM attachments a JOIN imported_captures i ON i.capture_id=a.id WHERE a.message_id=m.id)
             FROM external_messages e JOIN messages m ON m.id=e.message_id
             WHERE e.campaign_id=?1 AND e.request_id=?2",
            params![campaign,input.request_id,input.chat_id,input.text,input.author,input.kind],
            |row|Ok((row.get::<_,String>(0)?,row.get::<_,i64>(1)?,row.get::<_,bool>(2)?))
        ).optional().map_err(failure)?;
        let (id, time, inserted) = match prior {
            Some((id, time, true)) => (id, time, false),
            Some(_) => return Err("Identificador já usado para outra mensagem.".into()),
            None => {
                let id = identifier();
                let time = now();
                // Native drafts use nonnegative generations. Reserve negatives for external entries.
                tx.execute(
                    "INSERT INTO messages(id,campaign_id,chat_id,configuration_id,draft_generation,text,status,created_at_ms)
                     VALUES(?1,?2,?3,?4,(SELECT min(0,coalesce(min(draft_generation),0))-1 FROM messages WHERE chat_id=?3),?5,'local_only',?6)",
                    params![id,campaign,input.chat_id,config.id,input.text,time]
                ).map_err(failure)?;
                tx.execute(
                    "INSERT INTO external_messages(message_id,campaign_id,request_id,author,kind) VALUES(?1,?2,?3,?4,?5)",
                    params![id,campaign,input.request_id,input.author,input.kind]
                ).map_err(failure)?;

                (id, time, true)
            }
        };
        tx.commit().map_err(failure)?;

        Ok((
            json!({"campaignId":campaign,"chatId":input.chat_id,"messageId":id,"createdAtMs":time,"generated":false}),
            inserted,
        ))
    }
}
