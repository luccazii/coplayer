CREATE TABLE strategy_versions (
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    version INTEGER NOT NULL,
    request_id TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    plan TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY(campaign_id,version),
    UNIQUE(campaign_id,request_id)
);
PRAGMA user_version = 16;
