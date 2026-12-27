ALTER TABLE app_settings ADD COLUMN mcp_policy TEXT;

CREATE TABLE mcp_requests (
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    request_id TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    receipt TEXT NOT NULL,
    PRIMARY KEY (campaign_id, request_id)
);

CREATE TABLE mcp_changes (
    evidence_id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    request_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    category TEXT NOT NULL,
    source TEXT NOT NULL,
    statement TEXT NOT NULL,
    previous_id TEXT,
    created_at_ms INTEGER NOT NULL,
    undone_at_ms INTEGER
);
CREATE INDEX mcp_changes_history ON mcp_changes(campaign_id,created_at_ms);
PRAGMA user_version = 11;
