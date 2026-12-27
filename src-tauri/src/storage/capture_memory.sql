-- A saved capture may still belong to a draft when its evidence is reviewed.
ALTER TABLE campaign_pending_confirmations RENAME COLUMN message_id TO prior_message_id;
ALTER TABLE campaign_pending_confirmations ADD COLUMN message_id TEXT REFERENCES messages(id);
UPDATE campaign_pending_confirmations SET message_id = prior_message_id;
ALTER TABLE campaign_pending_confirmations DROP COLUMN prior_message_id;

CREATE TABLE capture_memory_commits (
    capture_id TEXT NOT NULL REFERENCES attachments(id),
    batch_hash TEXT NOT NULL,
    applied_revision INTEGER NOT NULL,
    applied_count INTEGER NOT NULL,
    pending_count INTEGER NOT NULL,
    PRIMARY KEY (capture_id, batch_hash)
);
PRAGMA user_version = 10;
