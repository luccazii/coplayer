ALTER TABLE chat_analyses ADD COLUMN retrieval_status TEXT NOT NULL DEFAULT 'not_used'
    CHECK (retrieval_status IN ('not_used', 'disabled', 'attached', 'fallback'));
ALTER TABLE chat_analyses ADD COLUMN retrieval_detail TEXT NOT NULL DEFAULT '';
ALTER TABLE chat_analyses ADD COLUMN retrieval_snapshot_id INTEGER;
ALTER TABLE chat_analyses ADD COLUMN retrieval_evidence_count INTEGER NOT NULL DEFAULT 0;
CREATE TABLE knowledge_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    api_url TEXT NOT NULL DEFAULT ''
);
PRAGMA user_version = 7;
