use super::{
    campaigns::{entity_id, now},
    *,
};
use crate::campaign::Workspace;

impl Store {
    pub fn fork_chat(&mut self, campaign_id: &str, source_chat: &str) -> Result<Workspace, String> {
        let fork = entity_id("chat");
        let mut files = Vec::new();
        let result = self.write_chat_fork(campaign_id, source_chat, &fork, &mut files);
        if let Err(error) = result {
            for path in files {
                let _ = fs::remove_file(path);
            }

            return Err(error);
        }

        self.workspace()
    }

    fn write_chat_fork(
        &self,
        campaign_id: &str,
        source_chat: &str,
        fork: &str,
        files: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        // The caller holds exclusive access to the store. Read attachments on the same transaction.
        let tx = self.connection.unchecked_transaction().map_err(failure)?;
        let created = tx
            .execute(
                "INSERT INTO chats (id, campaign_id, configuration_id, title, created_at_ms)
             SELECT ?1, campaign_id, configuration_id, 'Cópia de ' || title, ?2
             FROM chats WHERE campaign_id=?3 AND id=?4",
                params![fork, now(), campaign_id, source_chat],
            )
            .map_err(failure)?;
        if created == 0 {
            return Err("Conversa indisponível nesta campanha.".into());
        }

        let messages = fork_message_ids(&tx, source_chat)?;
        for source in messages {
            let message = entity_id("message");
            tx.execute(
                "INSERT INTO messages (id, campaign_id, chat_id, configuration_id, draft_generation, text, status, created_at_ms)
                 SELECT ?1, campaign_id, ?2, configuration_id, draft_generation, text, status, created_at_ms
                 FROM messages WHERE id=?3",
                params![message, fork, source],
            ).map_err(failure)?;
            tx.execute(
                "INSERT INTO chat_analyses (message_id, provider, model, status, response, detail,
                    retrieval_status, retrieval_outcome, citation_status, retrieval_detail,
                    retrieval_snapshot_id, retrieval_evidence_count, retrieval_sources_json, cited_sources_json)
                 SELECT ?1, provider, model, status, response, detail,
                    retrieval_status, retrieval_outcome, citation_status, retrieval_detail,
                    retrieval_snapshot_id, retrieval_evidence_count, retrieval_sources_json, cited_sources_json
                 FROM chat_analyses WHERE message_id=?2 AND status!='pending'",
                params![message, source],
            ).map_err(failure)?;
            self.copy_message_attachments(source_chat, &source, fork, &message, files)?;
        }

        tx.execute(
            "UPDATE chats SET draft_generation=(
                SELECT COALESCE(MAX(draft_generation) + 1, 0) FROM messages WHERE chat_id=?1
             ) WHERE id=?1",
            [fork],
        )
        .map_err(failure)?;
        tx.execute(
            "INSERT OR REPLACE INTO local_selection VALUES (1,?1,?2)",
            params![campaign_id, fork],
        )
        .map_err(failure)?;

        #[cfg(unix)]
        if !files.is_empty() {
            File::open(&self.directory)
                .and_then(|file| file.sync_all())
                .map_err(failure)?;
        }

        tx.commit().map_err(failure)
    }

    fn copy_message_attachments(
        &self,
        source_chat: &str,
        source: &str,
        fork: &str,
        message: &str,
        files: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        for (attachment, hash) in self.scoped_rows(None, Some(source_chat), Some(source))? {
            let id = identifier();
            if let Ok(bytes) = self.verified_bytes(&attachment, &hash) {
                let path = self.path(&id, &attachment.mime)?;
                let mut file = create_attachment_file(&path)?;
                files.push(path);
                file.write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(failure)?;
            }

            // Preserve unavailable attachments in the transcript with their own unoccupied path.
            self.connection.execute(
                "INSERT INTO attachments (id, source, name, mime, byte_count, width, height, sha256,
                    created_at_ms, owner_chat_id, message_id)
                 SELECT ?1, source, name, mime, byte_count, width, height, sha256, created_at_ms, ?2, ?3
                 FROM attachments WHERE id=?4",
                params![id, fork, message, attachment.id],
            ).map_err(failure)?;
        }

        Ok(())
    }
}

fn fork_message_ids(tx: &Connection, chat: &str) -> Result<Vec<String>, String> {
    let mut statement = tx.prepare(
        "WITH last_completed AS (
             SELECT m.created_at_ms, m.rowid FROM messages m JOIN chat_analyses a ON a.message_id=m.id
             WHERE m.chat_id=?1 AND a.status='completed'
             ORDER BY m.created_at_ms DESC, m.rowid DESC LIMIT 1
         ), has_pending AS (
             SELECT 1 FROM messages m JOIN chat_analyses a ON a.message_id=m.id
             WHERE m.chat_id=?1 AND a.status='pending'
         )
         SELECT m.id FROM messages m LEFT JOIN chat_analyses a ON a.message_id=m.id
         WHERE m.chat_id=?1 AND a.status IS NOT 'pending'
           AND (NOT EXISTS (SELECT 1 FROM has_pending)
                OR (m.created_at_ms, m.rowid) <= (SELECT * FROM last_completed))
         ORDER BY m.created_at_ms, m.rowid",
    ).map_err(failure)?;

    statement
        .query_map([chat], |row| row.get(0))
        .map_err(failure)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failure)
}
