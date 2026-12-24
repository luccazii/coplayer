CREATE TABLE chat_analyses (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES messages(id),
    model TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'completed', 'cancelled', 'failed')),
    response TEXT NOT NULL DEFAULT '',
    detail TEXT NOT NULL DEFAULT '',
    CHECK (status != 'completed' OR length(trim(response)) > 0)
);
CREATE UNIQUE INDEX one_pending_chat_analysis ON chat_analyses(status) WHERE status = 'pending';
PRAGMA user_version = 4;
