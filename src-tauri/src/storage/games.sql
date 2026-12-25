CREATE TABLE campaigns_v6 (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    created_at_ms INTEGER NOT NULL,
    game_kind TEXT NOT NULL CHECK (game_kind IN ('builtin', 'custom')),
    game_id TEXT,
    custom_game_name TEXT,
    process_hint TEXT,
    CHECK (
        (game_kind = 'builtin' AND length(trim(coalesce(game_id, ''))) > 0
         AND custom_game_name IS NULL AND process_hint IS NULL)
        OR (game_kind = 'custom' AND game_id IS NULL AND length(trim(coalesce(custom_game_name, ''))) > 0)
    )
);
INSERT INTO campaigns_v6
SELECT id, name, created_at_ms, 'builtin', 'victoria3', NULL, NULL FROM campaigns;

DROP TABLE campaigns;
ALTER TABLE campaigns_v6 RENAME TO campaigns;

CREATE TRIGGER immutable_campaign_game BEFORE UPDATE OF game_kind, game_id, custom_game_name, process_hint ON campaigns
BEGIN SELECT RAISE(ABORT, 'Campaign game is immutable'); END;

CREATE TABLE configurations_v6 (
    id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    game_version TEXT NOT NULL DEFAULT '',
    active_dlcs TEXT NOT NULL,
    dlcs_confirmed INTEGER NOT NULL CHECK (dlcs_confirmed IN (0, 1)),
    no_dlcs_confirmed INTEGER NOT NULL CHECK (no_dlcs_confirmed IN (0, 1)),
    source TEXT NOT NULL CHECK (source = 'player'),
    created_at_ms INTEGER NOT NULL,
    UNIQUE (campaign_id, id)
);
INSERT INTO configurations_v6 SELECT * FROM campaign_configurations;
DROP TABLE campaign_configurations;
ALTER TABLE configurations_v6 RENAME TO campaign_configurations;

CREATE TRIGGER immutable_configuration BEFORE UPDATE ON campaign_configurations
BEGIN SELECT RAISE(ABORT, 'Historical configurations are immutable'); END;
PRAGMA user_version = 6;
