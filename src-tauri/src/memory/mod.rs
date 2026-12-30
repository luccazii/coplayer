//! Provider-independent and storage-independent campaign memory rules (M1–M6).
pub mod budget;
pub mod proposals;
pub mod retrieval;

use crate::campaign::{Configuration, NewCampaign};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use budget::{
    CurrentTurnCandidate, HistoricalAttachmentCandidate, HistoricalExchangeCandidate,
    MAX_TEXT_SAFETY_BYTES, TokenBudget, assemble_history_window,
};
pub use proposals::{
    EvidenceSource, ExistingCampaignFacts, ProposalDisposition, ProposalKind, ProposalValue,
    RawMemoryProposal, SCHEMA_VERSION, SubmittedEvidenceMap, ValidatedChangeSet, ValidatedProposal,
    VerifiedEvidenceOrigin, validate_and_classify_proposals,
};
pub use retrieval::{
    CampaignContextPacket, CampaignKnowledgeSnapshot, CampaignMemoryView, CampaignSummaryView,
    MemoryProvenance, MemoryRecordView, PendingConfirmationView, build_summary,
    select_campaign_context,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationSnapshot {
    pub id: String,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub source: String,
    pub created_at_ms: i64,
}

impl From<&Configuration> for ConfigurationSnapshot {
    fn from(config: &Configuration) -> Self {
        Self {
            id: config.id.clone(),
            game_version: config.game_version.clone(),
            active_dlcs: config.active_dlcs.clone(),
            source: config.source.clone(),
            created_at_ms: config.created_at_ms,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedImageRef {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub created_at_ms: i64,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct HistoricalExchange {
    pub message_id: String,
    pub created_at_ms: i64,
    pub configuration: ConfigurationSnapshot,
    pub player_text: String,
    pub assistant_reply: String,
    pub attachments: Vec<VerifiedImageRef>,
    pub omitted_images: usize,
}

#[derive(Clone, Debug)]
pub struct CurrentTurnInput {
    pub message_id: String,
    pub created_at_ms: i64,
    pub text: String,
    pub attachments: Vec<VerifiedImageRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryWindowStats {
    pub included_exchanges: usize,
    pub omitted_exchanges: usize,
    pub included_historical_images: usize,
    pub omitted_historical_images: usize,
}

#[derive(Clone, Debug)]
pub struct AnalysisRequest {
    pub game: crate::game::ResolvedGame,
    pub campaign_id: String,
    pub chat_id: String,
    pub message_id: String,
    pub configuration: ConfigurationSnapshot,
    pub campaign_context: CampaignContextPacket,
    pub history: Vec<HistoricalExchange>,
    pub history_stats: HistoryWindowStats,
    pub current: CurrentTurnInput,
    pub poe2_economy_evidence: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectMemoryInput {
    pub campaign_id: String,
    pub target_kind: String,
    pub record_id: String,
    pub new_value: String,
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateCampaignConfiguration {
    pub campaign_id: String,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub dlcs_confirmed: bool,
    pub no_dlcs_confirmed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchCampaignInput {
    pub source_campaign_id: String,
    pub copy_objectives: bool,
    pub campaign: NewCampaign,
}
