CREATE TABLE campaign_memory_state (
    campaign_id TEXT PRIMARY KEY NOT NULL REFERENCES campaigns(id),
    memory_revision INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE campaign_memory_commits (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES messages(id),
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    applied_revision INTEGER NOT NULL,
    applied_count INTEGER NOT NULL,
    pending_count INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('applied', 'unchanged', 'discarded', 'failed')),
    detail TEXT NOT NULL DEFAULT '',
    created_at_ms INTEGER NOT NULL
);

CREATE TABLE campaign_items (
    id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    concept TEXT NOT NULL CHECK (concept IN ('country', 'in_game_date', 'objective', 'priority_order', 'goal_target', 'decision', 'open_question')),
    canonical_key TEXT NOT NULL CHECK (length(trim(canonical_key)) > 0),
    label TEXT NOT NULL CHECK (length(trim(label)) > 0),
    value_type TEXT NOT NULL CHECK (value_type IN ('text', 'number', 'boolean', 'list')),
    value_json TEXT NOT NULL,
    unit TEXT,
    target_metric TEXT,
    target_deadline TEXT,
    related_objective_key TEXT,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('player', 'statement', 'observation', 'inference', 'correction')),
    evidence_source TEXT NOT NULL CHECK (evidence_source IN ('current_message', 'current_image', 'historical_message', 'historical_image', 'player_action')),
    evidence_id TEXT,
    origin_chat_id TEXT REFERENCES chats(id),
    origin_message_id TEXT REFERENCES messages(id),
    configuration_id TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    observed_in_game_date TEXT,
    status TEXT NOT NULL CHECK (status IN ('active', 'superseded', 'corrected')),
    replaced_by_id TEXT REFERENCES campaign_items(id),
    replaces_id TEXT REFERENCES campaign_items(id),
    needs_reevaluation INTEGER NOT NULL DEFAULT 0 CHECK (needs_reevaluation IN (0, 1)),
    created_at_ms INTEGER NOT NULL,
    FOREIGN KEY (campaign_id, configuration_id) REFERENCES campaign_configurations(campaign_id, id)
);

CREATE TABLE campaign_observations (
    id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    indicator_key TEXT NOT NULL CHECK (length(trim(indicator_key)) > 0),
    label TEXT NOT NULL CHECK (length(trim(label)) > 0),
    value_type TEXT NOT NULL CHECK (value_type IN ('text', 'number', 'boolean', 'list')),
    value_json TEXT NOT NULL,
    unit TEXT,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('statement', 'observation', 'correction')),
    evidence_source TEXT NOT NULL CHECK (evidence_source IN ('current_message', 'current_image', 'historical_message', 'historical_image', 'player_action')),
    evidence_id TEXT,
    origin_chat_id TEXT REFERENCES chats(id),
    origin_message_id TEXT REFERENCES messages(id),
    configuration_id TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    observed_in_game_date TEXT,
    status TEXT NOT NULL CHECK (status IN ('current', 'historical', 'corrected')),
    replaced_by_id TEXT REFERENCES campaign_observations(id),
    replaces_id TEXT REFERENCES campaign_observations(id),
    needs_reevaluation INTEGER NOT NULL DEFAULT 0 CHECK (needs_reevaluation IN (0, 1)),
    created_at_ms INTEGER NOT NULL,
    FOREIGN KEY (campaign_id, configuration_id) REFERENCES campaign_configurations(campaign_id, id)
);

CREATE TABLE campaign_pending_confirmations (
    id TEXT PRIMARY KEY NOT NULL,
    campaign_id TEXT NOT NULL REFERENCES campaigns(id),
    chat_id TEXT NOT NULL,
    message_id TEXT NOT NULL REFERENCES messages(id),
    configuration_id TEXT NOT NULL,
    target_table TEXT NOT NULL CHECK (target_table IN ('item', 'observation')),
    concept TEXT NOT NULL,
    canonical_key TEXT NOT NULL,
    label TEXT NOT NULL,
    proposal_kind TEXT NOT NULL CHECK (proposal_kind IN ('statement', 'observation', 'inference', 'suggestion')),
    certainty TEXT NOT NULL,
    reason TEXT NOT NULL,
    value_type TEXT NOT NULL,
    value_json TEXT NOT NULL,
    unit TEXT,
    target_metric TEXT,
    target_deadline TEXT,
    related_objective_key TEXT,
    evidence_source TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    observed_in_game_date TEXT,
    rationale TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'confirmed', 'dismissed')),
    created_at_ms INTEGER NOT NULL,
    resolved_at_ms INTEGER,
    FOREIGN KEY (campaign_id, chat_id) REFERENCES chats(campaign_id, id),
    FOREIGN KEY (campaign_id, configuration_id) REFERENCES campaign_configurations(campaign_id, id)
);

CREATE TABLE campaign_summaries (
    campaign_id TEXT PRIMARY KEY NOT NULL REFERENCES campaigns(id),
    memory_revision INTEGER NOT NULL,
    summary_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX campaign_items_lookup ON campaign_items(campaign_id, status, concept, canonical_key);
CREATE INDEX campaign_observations_lookup ON campaign_observations(campaign_id, status, indicator_key, observed_at_ms);
CREATE INDEX campaign_pending_lookup ON campaign_pending_confirmations(campaign_id, status, chat_id, created_at_ms);

PRAGMA user_version = 5;
