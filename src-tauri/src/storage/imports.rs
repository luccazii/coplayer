use super::{Attachment, failure, identifier};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::{PendingAttachment, Source, Store, campaigns::now, digest};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use rusqlite::OptionalExtension;
use rusqlite::{Transaction, params};
use serde::Deserialize;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Import {
    pub campaign_id: String,
    pub chat_id: String,
    pub request_id: String,
    pub source: String,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub data_base64: Option<String>,
    pub original_at_ms: Option<i64>,
    #[serde(skip)]
    pub client: String,
}

impl Import {
    pub(super) fn attach(&self, tx: &Transaction<'_>, image: &Attachment) -> Result<(), String> {
        let message = identifier();
        tx.execute(
            "INSERT INTO messages(id,campaign_id,chat_id,configuration_id,draft_generation,text,status,created_at_ms)
             SELECT ?1,campaign_id,id,configuration_id,
             (SELECT min(0,coalesce(min(draft_generation),0))-1 FROM messages WHERE chat_id=?2),
             'Imagem externa importada','local_only',?3 FROM chats WHERE id=?2 AND campaign_id=?4",
            params![message,self.chat_id,image.created_at_ms,self.campaign_id]
        ).map_err(failure)?;
        tx.execute("INSERT INTO external_messages(message_id,campaign_id,request_id,author,kind) VALUES(?1,?2,?3,?4,'note')",
            params![message,self.campaign_id,self.request_id,self.client]).map_err(failure)?;
        tx.execute(
            "UPDATE attachments SET message_id=?1 WHERE id=?2",
            params![message, image.id],
        )
        .map_err(failure)?;
        tx.execute(
            "INSERT INTO imported_captures(capture_id,source,original_at_ms) VALUES(?1,?2,?3)",
            params![image.id, self.source, self.original_at_ms],
        )
        .map_err(failure)?;

        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Store {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn import_receipt(
        &self,
        input: &Import,
        data: Option<&[u8]>,
    ) -> Result<Option<Value>, String> {
        self.check_scope(&input.campaign_id)?.require_updates()?;
        if self.selected_draft()?.campaign_id != input.campaign_id {
            return Err("A campanha ativa mudou.".into());
        }

        self.analysis_context(&input.campaign_id, &input.chat_id)?;
        if input.request_id.trim().is_empty()
            || input.request_id.len() > 128
            || input
                .original_at_ms
                .is_some_and(|time| time < 0 || time > now())
        {
            return Err("Identificador ou data original inválida.".into());
        }

        let hash = data.map(digest);
        let prior=self.connection.query_row(
            "SELECT a.id,a.created_at_ms,e.message_id,
                a.owner_chat_id=?3 AND i.source=?4 AND i.original_at_ms IS ?5 AND (?6 IS NULL OR a.sha256=?6) AND a.deleted=0
             FROM external_messages e JOIN attachments a ON a.message_id=e.message_id
             JOIN imported_captures i ON i.capture_id=a.id WHERE e.campaign_id=?1 AND e.request_id=?2",
            params![input.campaign_id,input.request_id,input.chat_id,input.source,input.original_at_ms,hash],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,bool>(3)?))
        ).optional().map_err(failure)?;

        match prior {
            Some((id, time, message, true)) => Ok(Some(
                json!({"captureId":id,"messageId":message,"campaignId":input.campaign_id,
                "chatId":input.chat_id,"source":input.source,"originalAtMs":input.original_at_ms,"importedAtMs":time,
                "next":"Call read_capture on this connection before proposing visible facts."}),
            )),
            Some(_) => Err("Pedido de importação já usado com outros dados.".into()),
            None => Ok(None),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn import_image(
        &mut self,
        input: &Import,
        data: Vec<u8>,
    ) -> Result<(Value, bool), String> {
        if let Some(receipt) = self.import_receipt(input, Some(&data))? {
            return Ok((receipt, false));
        }

        let pending = PendingAttachment {
            name: "Imagem externa".into(),
            data,
        };
        self.add_scoped(
            Source::Capture,
            Some(&input.chat_id),
            vec![pending],
            true,
            Some(input),
        )?;

        self.import_receipt(input, None)?
            .map(|receipt| (receipt, true))
            .ok_or_else(|| "Importação indisponível.".into())
    }
}
