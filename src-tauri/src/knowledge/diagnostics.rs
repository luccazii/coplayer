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
    pub planning_us: Option<u128>,
    pub planned: bool,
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
            planning_us: None,
            planned: false,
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
            "coplayer_lookup entry={} initial_path={} final_path={} planning_us={} evidence_cache={} lookup_us={} status={:?} terms={} requests={} wiki_requests={} attached={} cited=unknown",
            self.entry,
            if self.planning_us.is_some() {
                "contextual"
            } else {
                "fast"
            },
            if self.planned { "contextual" } else { "fast" },
            self.planning_us.unwrap_or_default(),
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
