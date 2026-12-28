CREATE TABLE external_messages (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    request_id TEXT NOT NULL,
    author TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('note','summary','answer','question')),
    UNIQUE(campaign_id, request_id)
);
PRAGMA user_version = 14;
