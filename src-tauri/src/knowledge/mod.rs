//! Private knowledge base configuration, token lookup, OAuth session storage, and retrieval types.
pub(crate) mod auth;
pub(crate) mod citations;
pub(crate) mod client;
pub(crate) mod diagnostics;
pub(crate) mod games;
pub(crate) mod planner;
pub(crate) mod rules_service;

#[cfg(all(not(test), target_os = "macos"))]
use std::process::Command;

use serde::{Deserialize, Serialize};

use auth::KnowledgeLoginSnapshot;
use client::{ApprovedEvidence, RemoteGameSummary};
use games::KnownGame;

#[cfg(all(not(test), target_os = "macos"))]
const KEYCHAIN_SERVICE: &str = "coplayer-content-host";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const SEARCH_KEYCHAIN_ACCOUNT: &str = "search";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const SEARCH_WINDOWS_TARGET: &str = "coplayer-content-host:search";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const OAUTH_KEYCHAIN_ACCOUNT: &str = "auth-session";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const OAUTH_WINDOWS_TARGET: &str = "coplayer-content-host:auth-session";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeSettings {
    pub enabled: bool,
    pub api_url: String,
}

impl Default for KnowledgeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            api_url: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenSource {
    Env,
    Oauth,
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    Keychain,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeAccount {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredOAuthSession {
    pub api_url: String,
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: String,
    pub expires_at_epoch: i64,
    pub session_id: i64,
    pub user: KnowledgeAccount,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeStatus {
    pub enabled: bool,
    pub api_url: String,
    pub token_configured: bool,
    pub token_source: TokenSource,
    pub account: Option<KnowledgeAccount>,
    pub session_id: Option<i64>,
    pub login_pending: bool,
    pub login_url: Option<String>,
    pub login_message: Option<String>,
    pub login_error: Option<String>,
    pub known_games: Vec<KnownGame>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub message: String,
    pub games: Vec<RemoteGameSummary>,
}

/// Explicit rollout and rollback control for PoE2 knowledge retrieval.
/// Defaults to `Discovery` (planner OFF) so contextual planning is never active by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PoE2RetrievalMode {
    /// Strict local-vocabulary `/v1/search` only (rollback kill-switch).
    Legacy,
    /// Default safe state: C1 direct discovery with legacy 404/405 fallback, planner OFF.
    Discovery,
    /// Opt-in C2–C4 contextual planner, grouped discovery, and bounded Deep escalation.
    ContextualPilot,
}

impl PoE2RetrievalMode {
    pub(crate) fn from_env() -> Self {
        let mode = std::env::var("COPLAYER_POE2_RETRIEVAL_MODE").ok();
        let planner = std::env::var("COPLAYER_POE2_PLANNER").ok();

        Self::resolve(mode.as_deref(), planner.as_deref())
    }

    pub(crate) fn resolve(mode_env: Option<&str>, planner_env: Option<&str>) -> Self {
        match mode_env
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("legacy") => Self::Legacy,
            Some("contextual") => Self::ContextualPilot,
            Some("discovery") => Self::Discovery,
            _ if planner_env.map(str::trim) == Some("1") => Self::ContextualPilot,
            _ => Self::Discovery,
        }
    }

    pub(crate) fn planner_enabled(self) -> bool {
        self == Self::ContextualPilot
    }

    pub(crate) fn discovery_enabled(self) -> bool {
        self != Self::Legacy
    }
}

#[derive(Clone, Debug)]
pub struct RetrievalPlan {
    pub campaign_id: String,
    pub expected_snapshot_id: Option<i64>,
    pub(crate) planning_us: Option<u128>,
    pub(crate) planned: Option<planner::ValidatedPlan>,
    pub(crate) poe2_mode: Option<PoE2RetrievalMode>,
    pub game_id: Option<String>,
    pub game_version: String,
    pub active_dlcs: Vec<String>,
    pub no_dlcs_confirmed: bool,
    pub player_text: String,
    pub settings: KnowledgeSettings,
}

impl RetrievalPlan {
    pub(crate) fn effective_poe2_mode(&self) -> PoE2RetrievalMode {
        self.poe2_mode.unwrap_or_else(PoE2RetrievalMode::from_env)
    }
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
    pub outcome: String,
    pub detail: String,
    pub snapshot_id: Option<i64>,
    pub evidence_count: u32,
    pub sources: Vec<citations::KnowledgeSourceView>,
}

impl Default for RetrievalRecord {
    fn default() -> Self {
        Self {
            status: "not_used".into(),
            outcome: "not_used".into(),
            detail: String::new(),
            snapshot_id: None,
            evidence_count: 0,
            sources: Vec::new(),
        }
    }
}

#[cfg(test)]
mod test_store {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    static SECRETS: LazyLock<Mutex<HashMap<String, String>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    pub(super) fn read(account: &str) -> Option<String> {
        SECRETS.lock().ok()?.get(account).cloned()
    }

    pub(super) fn write(account: &str, value: &str) -> Result<(), String> {
        SECRETS
            .lock()
            .map_err(|_| "test secret store poisoned".to_string())?
            .insert(account.to_string(), value.to_string());

        Ok(())
    }

    pub(super) fn delete(account: &str) -> Result<(), String> {
        SECRETS
            .lock()
            .map_err(|_| "test secret store poisoned".to_string())?
            .remove(account);

        Ok(())
    }

    pub(crate) fn clear_all() {
        if let Ok(mut guard) = SECRETS.lock() {
            guard.clear();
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

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    if let Some(token) = read_secret(SEARCH_KEYCHAIN_ACCOUNT, SEARCH_WINDOWS_TARGET) {
        return Some((token, TokenSource::Keychain));
    }

    None
}

pub fn load_oauth_session() -> Option<StoredOAuthSession> {
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    {
        let raw = read_secret(OAUTH_KEYCHAIN_ACCOUNT, OAUTH_WINDOWS_TARGET)?;

        serde_json::from_str::<StoredOAuthSession>(&raw).ok()
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
    {
        None
    }
}

pub fn load_oauth_session_for_url(api_url: &str) -> Option<StoredOAuthSession> {
    let normalized = client::validate_api_url(api_url).ok()?;
    if normalized.is_empty() {
        return None;
    }

    let session = load_oauth_session()?;
    if session.api_url != normalized {
        return None;
    }

    Some(session)
}

pub fn save_oauth_session(session: &StoredOAuthSession) -> Result<(), String> {
    client::clear_rule_cache();

    let serialized = serde_json::to_string(session).map_err(|_| {
        crate::i18n::pick(
            "Failed to serialize the OAuth session.",
            "Falha ao serializar a sessão OAuth.",
        )
        .to_string()
    })?;

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    {
        write_secret(OAUTH_KEYCHAIN_ACCOUNT, OAUTH_WINDOWS_TARGET, &serialized)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
    {
        let _ = serialized;

        Err(crate::i18n::pick(
            "Secure credential storage is available on macOS and Windows. Set COPLAYER_SEARCH_TOKEN on this system.",
            "O armazenamento seguro de credenciais está disponível no macOS e no Windows. Defina COPLAYER_SEARCH_TOKEN neste sistema.",
        )
        .into())
    }
}

pub fn clear_oauth_session() -> Result<(), String> {
    client::clear_rule_cache();

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    {
        delete_secret(OAUTH_KEYCHAIN_ACCOUNT, OAUTH_WINDOWS_TARGET)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
    {
        Ok(())
    }
}

pub fn save_search_token(raw: &str) -> Result<(), String> {
    client::clear_rule_cache();

    let token = raw.trim();
    if token.is_empty() || token.len() > 512 || token.chars().any(char::is_control) {
        return Err(crate::i18n::pick(
            "Enter a valid token (up to 512 characters, no line breaks).",
            "Informe um token válido (até 512 caracteres, sem quebras de linha).",
        )
        .into());
    }

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    {
        write_secret(SEARCH_KEYCHAIN_ACCOUNT, SEARCH_WINDOWS_TARGET, token)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
    {
        Err(crate::i18n::pick(
            "Secure credential storage is available on macOS and Windows. Set COPLAYER_SEARCH_TOKEN on this system.",
            "O armazenamento seguro de credenciais está disponível no macOS e no Windows. Defina COPLAYER_SEARCH_TOKEN neste sistema.",
        )
        .into())
    }
}

pub fn clear_search_token() -> Result<(), String> {
    client::clear_rule_cache();

    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    {
        delete_secret(SEARCH_KEYCHAIN_ACCOUNT, SEARCH_WINDOWS_TARGET)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
    {
        Ok(())
    }
}

#[cfg(test)]
fn read_secret(account: &str, _windows_target: &str) -> Option<String> {
    test_store::read(account)
}

#[cfg(test)]
fn write_secret(account: &str, _windows_target: &str, value: &str) -> Result<(), String> {
    test_store::write(account, value)
}

#[cfg(test)]
fn delete_secret(account: &str, _windows_target: &str) -> Result<(), String> {
    test_store::delete(account)
}

#[cfg(all(not(test), target_os = "macos"))]
fn read_secret(account: &str, _windows_target: &str) -> Option<String> {
    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    Some(trimmed.to_string())
}

#[cfg(all(not(test), target_os = "macos"))]
fn write_secret(account: &str, _windows_target: &str, value: &str) -> Result<(), String> {
    let output = Command::new("/usr/bin/security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
            value,
        ])
        .output()
        .map_err(|_| {
            crate::i18n::pick(
                "Could not access the macOS Keychain.",
                "Não foi possível acessar o Keychain do macOS.",
            )
            .to_string()
        })?;

    if !output.status.success() {
        return Err(crate::i18n::pick(
            "Failed to save the credential in the macOS Keychain.",
            "Falha ao salvar a credencial no Keychain do macOS.",
        )
        .into());
    }

    Ok(())
}

#[cfg(all(not(test), target_os = "macos"))]
fn delete_secret(account: &str, _windows_target: &str) -> Result<(), String> {
    let output = Command::new("/usr/bin/security")
        .args([
            "delete-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
        ])
        .output()
        .map_err(|_| {
            crate::i18n::pick(
                "Could not access the macOS Keychain.",
                "Não foi possível acessar o Keychain do macOS.",
            )
            .to_string()
        })?;

    // Exit status 44 is errSecItemNotFound on macOS security CLI.
    if !output.status.success() && output.status.code() != Some(44) {
        return Err(crate::i18n::pick(
            "Failed to remove the credential from the macOS Keychain.",
            "Falha ao remover a credencial do Keychain do macOS.",
        )
        .into());
    }

    Ok(())
}

#[cfg(all(not(test), target_os = "windows"))]
fn encode_wide(value: &str) -> Vec<u16> {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(once(0))
        .collect()
}

#[cfg(all(not(test), target_os = "windows"))]
fn read_secret(_account: &str, windows_target: &str) -> Option<String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Security::Credentials::{
        CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
    };

    let target = encode_wide(windows_target);
    let mut credential: *mut CREDENTIALW = null_mut();
    let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
    if ok == 0 || credential.is_null() {
        return None;
    }

    let token = unsafe {
        let record = &*credential;
        if record.CredentialBlob.is_null() || record.CredentialBlobSize == 0 {
            None
        } else {
            let bytes = std::slice::from_raw_parts(
                record.CredentialBlob,
                record.CredentialBlobSize as usize,
            );
            String::from_utf8(bytes.to_vec())
                .ok()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        }
    };
    unsafe { CredFree(credential.cast()) };

    token
}

#[cfg(all(not(test), target_os = "windows"))]
fn write_secret(account: &str, windows_target: &str, value: &str) -> Result<(), String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };

    let mut target = encode_wide(windows_target);
    let mut user = encode_wide(account);
    let mut blob = value.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        Comment: null_mut(),
        LastWritten: FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: null_mut(),
        TargetAlias: null_mut(),
        UserName: user.as_mut_ptr(),
    };

    let ok = unsafe { CredWriteW(&credential, 0) };
    if ok == 0 {
        return Err(crate::i18n::pick(
            "Failed to save the credential in Windows Credential Manager.",
            "Falha ao salvar a credencial no Gerenciador de Credenciais do Windows.",
        )
        .into());
    }

    Ok(())
}

#[cfg(all(not(test), target_os = "windows"))]
fn delete_secret(_account: &str, windows_target: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};

    let target = encode_wide(windows_target);
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 && unsafe { GetLastError() } != ERROR_NOT_FOUND {
        return Err(crate::i18n::pick(
            "Failed to remove the credential from Windows Credential Manager.",
            "Falha ao remover a credencial do Gerenciador de Credenciais do Windows.",
        )
        .into());
    }

    Ok(())
}

pub fn build_status(settings: KnowledgeSettings, login: KnowledgeLoginSnapshot) -> KnowledgeStatus {
    let env_token = std::env::var("COPLAYER_SEARCH_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let oauth_session = load_oauth_session_for_url(&settings.api_url);

    let token_source = if env_token.is_some() {
        TokenSource::Env
    } else if oauth_session.is_some() {
        TokenSource::Oauth
    } else {
        resolve_search_token()
            .map(|(_, source)| source)
            .unwrap_or(TokenSource::None)
    };

    let (account, session_id) = match oauth_session {
        Some(session) => (Some(session.user), Some(session.session_id)),
        None => (None, None),
    };

    KnowledgeStatus {
        enabled: settings.enabled,
        api_url: settings.api_url,
        token_configured: token_source != TokenSource::None,
        token_source,
        account,
        session_id,
        login_pending: login.pending,
        login_url: login.login_url,
        login_message: login.message,
        login_error: login.error,
        known_games: games::known_games(),
    }
}

#[cfg(test)]
mod eval;
#[cfg(test)]
mod tests;
