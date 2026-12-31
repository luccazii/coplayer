//! Local campaign rules. No platform or provider dependencies.
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewCampaign {
    #[serde(default)]
    pub game: crate::game::GameSelection,
    pub name: String,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub dlcs_confirmed: bool,
    pub no_dlcs_confirmed: bool,
}

impl NewCampaign {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = bounded_text(
            &self.name,
            120,
            crate::i18n::pick(
                "Enter the campaign name (up to 120 bytes).",
                "Informe o nome da campanha (até 120 bytes).",
            ),
        )?;

        self.game.normalize()?;
        self.game
            .resolve()?
            .preset
            .validate_configuration(&mut self)?;

        Ok(self)
    }
}

pub fn bounded_text(value: &str, max: usize, message: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(message.into());
    }

    Ok(value.into())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Configuration {
    pub id: String,
    pub campaign_id: String,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub dlcs_confirmed: bool,
    pub no_dlcs_confirmed: bool,
    pub source: String,
    pub created_at_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    pub game: crate::game::CampaignGameView,
    pub id: String,
    pub name: String,
    pub created_at_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    pub campaign_id: String,
    pub configuration_id: String,
    pub title: String,
    pub draft: String,
    pub revision: i64,
    pub draft_generation: i64,
    pub created_at_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub campaigns: Vec<Campaign>,
    pub campaign_id: Option<String>,
    pub chat_id: Option<String>,
    pub chats: Vec<Chat>,
    pub configuration: Option<Configuration>,
    pub memory: Option<crate::memory::CampaignMemoryView>,
    pub attachments: Vec<crate::storage::Attachment>,
    pub messages: Vec<LocalMessage>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftTarget {
    pub campaign_id: String,
    pub chat_id: String,
    pub generation: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitMessage {
    pub target: DraftTarget,
    pub revision: i64,
    pub text: String,
    pub attachment_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind",
    content = "message",
    deny_unknown_fields
)]
pub enum ChatSubmission {
    Draft(SubmitMessage),
    Saved {
        campaign_id: String,
        chat_id: String,
        message_id: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMessage {
    pub external_author: Option<String>,
    pub external_kind: Option<String>,
    pub id: String,
    pub campaign_id: String,
    pub chat_id: String,
    pub configuration_id: String,
    pub text: String,
    pub status: String,
    pub created_at_ms: i64,
    pub attachment_count: u32,
    pub analysis: Option<ChatAnalysis>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAnalysis {
    pub status: String,
    pub provider: String,
    pub model: String,
    pub text: String,
    pub reasoning: String,
    pub detail: String,
    pub retrieval_status: String,
    pub retrieval_outcome: String,
    pub citation_status: String,
    pub retrieval_detail: String,
    pub retrieval_snapshot_id: Option<i64>,
    pub retrieval_evidence_count: u32,
    pub retrieval_sources: Vec<crate::knowledge::citations::KnowledgeSourceView>,
    pub cited_sources: Vec<crate::knowledge::citations::KnowledgeSourceView>,
}
