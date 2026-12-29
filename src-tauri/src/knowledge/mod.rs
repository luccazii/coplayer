//! Private knowledge base configuration, token lookup, and retrieval types.
pub(crate) mod client;
pub(crate) mod games;

#[cfg(target_os = "macos")]
use std::process::Command;

use serde::Serialize;

use client::{ApprovedEvidence, RemoteGameSummary};
use games::KnownGame;

#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "coplayer-content-host";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const KEYCHAIN_ACCOUNT: &str = "search";
#[cfg(target_os = "windows")]
const WINDOWS_CREDENTIAL_TARGET: &str = "coplayer-content-host:search";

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
    #[cfg(any(target_os = "macos", target_os = "windows"))]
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

    #[cfg(target_os = "macos")]
    if let Ok(output) = Command::new("/usr/bin/security")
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

    #[cfg(target_os = "windows")]
    if let Some(token) = read_windows_credential() {
        return Some((token, TokenSource::Keychain));
    }

    None
}

pub fn save_search_token(raw: &str) -> Result<(), String> {
    let token = raw.trim();
    if token.is_empty() || token.len() > 512 || token.chars().any(char::is_control) {
        return Err(crate::i18n::pick(
            "Enter a valid token (up to 512 characters, no line breaks).",
            "Informe um token válido (até 512 caracteres, sem quebras de linha).",
        )
        .into());
    }

    #[cfg(target_os = "macos")]
    {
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
            .map_err(|_| {
                crate::i18n::pick(
                    "Could not access the macOS Keychain.",
                    "Não foi possível acessar o Keychain do macOS.",
                )
                .to_string()
            })?;

        if !output.status.success() {
            return Err(crate::i18n::pick(
                "Failed to save the token in the macOS Keychain.",
                "Falha ao salvar o token no Keychain do macOS.",
            )
            .into());
        }

        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        write_windows_credential(token)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err(crate::i18n::pick(
            "Secure credential storage is available on macOS and Windows. Set COPLAYER_SEARCH_TOKEN on this system.",
            "O armazenamento seguro de credenciais está disponível no macOS e no Windows. Defina COPLAYER_SEARCH_TOKEN neste sistema.",
        )
        .into())
    }
}

pub fn clear_search_token() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let output = Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                KEYCHAIN_ACCOUNT,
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
                "Failed to remove the token from the macOS Keychain.",
                "Falha ao remover o token do Keychain do macOS.",
            )
            .into());
        }

        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        delete_windows_credential()
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn encode_wide(value: &str) -> Vec<u16> {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(once(0))
        .collect()
}

#[cfg(target_os = "windows")]
fn read_windows_credential() -> Option<String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Security::Credentials::{
        CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
    };

    let target = encode_wide(WINDOWS_CREDENTIAL_TARGET);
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

#[cfg(target_os = "windows")]
fn write_windows_credential(token: &str) -> Result<(), String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };

    let mut target = encode_wide(WINDOWS_CREDENTIAL_TARGET);
    let mut user = encode_wide(KEYCHAIN_ACCOUNT);
    let mut blob = token.as_bytes().to_vec();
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
        return Err("Falha ao salvar o token no Gerenciador de Credenciais do Windows.".into());
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn delete_windows_credential() -> Result<(), String> {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};

    let target = encode_wide(WINDOWS_CREDENTIAL_TARGET);
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 && unsafe { GetLastError() } != ERROR_NOT_FOUND {
        return Err("Falha ao remover o token do Gerenciador de Credenciais do Windows.".into());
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
