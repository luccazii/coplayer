//! Private knowledge base configuration, token lookup, and retrieval types.
pub(crate) mod client;
pub(crate) mod games;

use std::process::Command;

use serde::Serialize;

use client::{ApprovedEvidence, RemoteGameSummary};
use games::KnownGame;

const KEYCHAIN_SERVICE: &str = "coplayer-content-host";
const KEYCHAIN_ACCOUNT: &str = "search";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeSettings {
    pub enabled: bool,
    pub api_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenSource {
    Env,
    Keychain,
    None,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeStatus {
    pub enabled: bool,
    pub api_url: String,
    pub token_configured: bool,
    pub token_source: TokenSource,
    pub known_games: Vec<KnownGame>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub message: String,
    pub games: Vec<RemoteGameSummary>,
}

#[derive(Clone, Debug)]
pub struct RetrievalPlan {
    pub game_id: Option<String>,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub no_dlcs_confirmed: bool,
    pub player_text: String,
    pub settings: KnowledgeSettings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RetrievalOutcome {
    Attached {
        evidence: Box<ApprovedEvidence>,
        snapshot_id: i64,
        evidence_count: u32,
        detail: String,
    },
    Fallback {
        reason: String,
    },
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetrievalRecord {
    pub status: String,
    pub detail: String,
    pub snapshot_id: Option<i64>,
    pub evidence_count: u32,
}

impl Default for RetrievalRecord {
    fn default() -> Self {
        Self {
            status: "not_used".into(),
            detail: String::new(),
            snapshot_id: None,
            evidence_count: 0,
        }
    }
}

pub fn resolve_search_token() -> Option<(String, TokenSource)> {
    if let Ok(value) = std::env::var("COPLAYER_SEARCH_TOKEN") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), TokenSource::Env));
        }
    }

    if cfg!(target_os = "macos")
        && let Ok(output) = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                KEYCHAIN_ACCOUNT,
                "-w",
            ])
            .output()
        && output.status.success()
        && let Ok(text) = String::from_utf8(output.stdout)
    {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), TokenSource::Keychain));
        }
    }

    None
}

pub fn save_search_token(raw: &str) -> Result<(), String> {
    let token = raw.trim();
    if token.is_empty() || token.len() > 512 || token.chars().any(char::is_control) {
        return Err("Informe um token válido (até 512 caracteres, sem quebras de linha).".into());
    }

    if !cfg!(target_os = "macos") {
        return Err(
            "O armazenamento no Keychain está disponível no macOS. Defina COPLAYER_SEARCH_TOKEN neste sistema."
                .into(),
        );
    }

    let output = Command::new("/usr/bin/security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            KEYCHAIN_ACCOUNT,
            "-w",
            token,
        ])
        .output()
        .map_err(|_| "Não foi possível acessar o Keychain do macOS.".to_string())?;

    if !output.status.success() {
        return Err("Falha ao salvar o token no Keychain do macOS.".into());
    }

    Ok(())
}

pub fn clear_search_token() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }

    let output = Command::new("/usr/bin/security")
        .args([
            "delete-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            KEYCHAIN_ACCOUNT,
        ])
        .output()
        .map_err(|_| "Não foi possível acessar o Keychain do macOS.".to_string())?;

    // Exit status 44 is errSecItemNotFound on macOS security CLI.
    if !output.status.success() && output.status.code() != Some(44) {
        return Err("Falha ao remover o token do Keychain do macOS.".into());
    }

    Ok(())
}

pub fn build_status(settings: KnowledgeSettings) -> KnowledgeStatus {
    let token_source = resolve_search_token()
        .map(|(_, source)| source)
        .unwrap_or(TokenSource::None);

    KnowledgeStatus {
        enabled: settings.enabled,
        api_url: settings.api_url,
        token_configured: token_source != TokenSource::None,
        token_source,
        known_games: games::known_games(),
    }
}

#[cfg(test)]
mod tests;
