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

impl LookupStatus {
    pub(crate) fn retrieval_outcome_kind(self) -> &'static str {
        match self {
            Self::Attached => "attached",
            Self::Disabled => "disabled",
            Self::Empty | Self::Unmapped | Self::Ambiguous => "no_results",
            Self::InvalidUrl
            | Self::UnsupportedGame
            | Self::IncompatibleVersion
            | Self::MissingVocabulary
            | Self::Authorization
            | Self::Unavailable
            | Self::Timeout
            | Self::InvalidResponse
            | Self::IncompatibleGame
            | Self::UnmappedDlc
            | Self::Interrupted => "unavailable",
        }
    }
}

#[derive(Default)]
pub(super) struct SearchAttempts {
    pub requests: usize,
    pub status: LookupStatus,
}

pub(crate) struct LookupTrace {
    started: Instant,
    entry: &'static str,
    pub status: LookupStatus,
    pub(super) primary: SearchAttempts,
    pub(super) wiki: SearchAttempts,
    pub cache: &'static str,
    pub planning_us: Option<u128>,
    pub planned: bool,
    pub initial_path: &'static str,
    pub final_path: &'static str,
    pub batches: u8,
    pub incomplete: bool,
    pub timeout_stage: &'static str,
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
            initial_path: "fast",
            final_path: "fast",
            batches: 0,
            incomplete: false,
            timeout_stage: "none",
            terms: 0,
            evidence: 0,
        }
    }

    pub fn finish(&mut self, outcome: &RetrievalOutcome) {
        match outcome {
            RetrievalOutcome::Disabled => self.status = LookupStatus::Disabled,
            RetrievalOutcome::Fallback { .. } => (),
            RetrievalOutcome::Attached {
                evidence,
                evidence_count,
                ..
            } => {
                self.status = LookupStatus::Attached;
                self.evidence = *evidence_count;
                if evidence.versioned.as_ref().is_some_and(|v| v.incomplete) {
                    self.incomplete = true;
                }
            }
        }
    }
}

impl Drop for LookupTrace {
    fn drop(&mut self) {
        if std::env::var("COPLAYER_TRACE_LOOKUPS").as_deref() != Ok("1") {
            return;
        }

        let initial_path = if self.initial_path != "fast" {
            self.initial_path
        } else if self.planning_us.is_some() {
            "contextual"
        } else {
            "fast"
        };
        let final_path = if self.final_path != "fast" {
            self.final_path
        } else if self.planned {
            "contextual"
        } else {
            "fast"
        };

        let cited = if self.status == LookupStatus::Attached {
            "pending"
        } else {
            "none"
        };

        eprintln!(
            "coplayer_lookup entry={} initial_path={} final_path={} batches={} incomplete={} timeout_stage={} planning_us={} evidence_cache={} lookup_us={} status={:?} terms={} requests={} wiki_requests={} attached={} cited={cited}",
            self.entry,
            initial_path,
            final_path,
            self.batches,
            self.incomplete,
            self.timeout_stage,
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

pub(crate) fn trace_citations(
    entry: &'static str,
    retrieval_outcome: &str,
    citation_status: &str,
    attached: usize,
    verified_cited: usize,
    rejected_cited: usize,
) {
    if std::env::var("COPLAYER_TRACE_LOOKUPS").as_deref() != Ok("1") {
        return;
    }

    eprintln!(
        "coplayer_citations entry={entry} retrieval_outcome={retrieval_outcome} citation_status={citation_status} attached={attached} cited={verified_cited} rejected={rejected_cited}"
    );
}
