CREATE TABLE game_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    chat_id TEXT NOT NULL REFERENCES chats(id),
    memory_revision INTEGER NOT NULL,
    started_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    report TEXT,
    CHECK ((ended_at_ms IS NULL) = (report IS NULL))
);
CREATE UNIQUE INDEX open_game_session ON game_sessions(campaign_id) WHERE ended_at_ms IS NULL;
CREATE INDEX recent_game_sessions ON game_sessions(campaign_id, ended_at_ms DESC);

CREATE TRIGGER track_session_revision AFTER INSERT ON campaign_memory_state
BEGIN
    UPDATE game_sessions SET memory_revision = NEW.memory_revision
    WHERE campaign_id = NEW.campaign_id AND ended_at_ms IS NULL;
END;
PRAGMA user_version = 13;
