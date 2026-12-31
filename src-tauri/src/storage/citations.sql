ALTER TABLE chat_analyses ADD COLUMN retrieval_outcome TEXT NOT NULL DEFAULT 'not_used'
    CHECK (retrieval_outcome IN ('not_used', 'disabled', 'attached', 'no_results', 'unavailable'));
ALTER TABLE chat_analyses ADD COLUMN citation_status TEXT NOT NULL DEFAULT 'not_applicable'
    CHECK (citation_status IN ('not_applicable', 'pending', 'verified', 'none_cited', 'unverified'));
ALTER TABLE chat_analyses ADD COLUMN retrieval_sources_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE chat_analyses ADD COLUMN cited_sources_json TEXT NOT NULL DEFAULT '[]';
UPDATE chat_analyses
SET retrieval_outcome = CASE
    WHEN retrieval_status = 'attached' THEN 'attached'
    WHEN retrieval_status = 'disabled' THEN 'disabled'
    WHEN retrieval_status = 'fallback' THEN 'unavailable'
    ELSE 'not_used'
END;
PRAGMA user_version = 19;
