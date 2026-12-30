//! Local diagnostic counters. Never include request content, credentials or identifiers.
use super::RetrievalOutcome;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LookupStatus {
    #[default]
    Interrupted,
    Disabled,
    InvalidUrl,
    UnsupportedGame,
    IncompatibleVersion,
    MissingVocabulary,
    Ambiguous,
    Unmapped,
    Authorization,
    Unavailable,
    Timeout,
    InvalidResponse,
    IncompatibleGame,
    UnmappedDlc,
    Empty,
    Attached,
}

#[derive(Default)]
pub(super) struct SearchAttempts {
    pub requests: usize,
    pub status: LookupStatus,
}

pub(super) struct LookupTrace {
    started: Instant,
    entry: &'static str,
    pub status: LookupStatus,
    pub primary: SearchAttempts,
    pub wiki: SearchAttempts,
    pub cache: &'static str,
    pub terms: usize,
    pub evidence: u32,
}

impl LookupTrace {
    pub fn new(entry: &'static str) -> Self {
        Self {
            started: Instant::now(),
            entry,
            status: LookupStatus::Interrupted,
            primary: SearchAttempts::default(),
            wiki: SearchAttempts::default(),
            cache: "absent",
            terms: 0,
            evidence: 0,
        }
    }

    pub fn finish(&mut self, outcome: &RetrievalOutcome) {
        match outcome {
            RetrievalOutcome::Disabled => self.status = LookupStatus::Disabled,
            RetrievalOutcome::Fallback { .. } => (),
            RetrievalOutcome::Attached { evidence_count, .. } => {
                self.status = LookupStatus::Attached;
                self.evidence = *evidence_count;
            }
        }
    }
}

impl Drop for LookupTrace {
    fn drop(&mut self) {
        if std::env::var("COPLAYER_TRACE_LOOKUPS").as_deref() != Ok("1") {
            return;
        }

        eprintln!(
            "coplayer_lookup entry={} initial_path=legacy final_path=legacy planning_us=0 evidence_cache={} lookup_us={} status={:?} terms={} requests={} wiki_requests={} attached={} cited=unknown",
            self.entry,
            self.cache,
            self.started.elapsed().as_micros(),
            self.status,
            self.terms,
            self.primary.requests + self.wiki.requests,
            self.wiki.requests,
            self.evidence,
        );
    }
}
