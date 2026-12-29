//! Credential storage for OpenCode Go subscription API keys (`oc_sk_...`).
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(any(not(target_os = "macos"), test))]
use std::{
    fs::OpenOptions,
    io::{Read, Write},
};

#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "dev.coplayer.opencode-go";
#[cfg(target_os = "macos")]
const KEYCHAIN_ACCOUNT: &str = "subscription";

const KEY_FILE_NAME: &str = "opencode-go.key";
#[cfg(any(not(target_os = "macos"), test))]
const KEY_TMP_FILE_NAME: &str = "opencode-go.key.tmp";
const MAX_KEY_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenCodeKeySource {
    Env,
    #[cfg(target_os = "macos")]
    Keychain,
    #[cfg(not(target_os = "macos"))]
    File,
    #[default]
    None,
}

pub fn validate_opencode_key(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_KEY_BYTES
        || trimmed.chars().any(char::is_control)
        || !trimmed.starts_with("oc_sk_")
        || trimmed.len() <= "oc_sk_".len()
    {
        return Err(crate::i18n::pick(
            "Enter a valid OpenCode Go key starting with oc_sk_.",
            "Informe uma chave válida do OpenCode Go iniciada por oc_sk_.",
        )
        .into());
    }

    Ok(trimmed)
}

pub fn key_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(KEY_FILE_NAME)
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn read_key_file(path: &Path) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() || metadata.len() == 0 || metadata.len() > 1024 {
        return None;
    }

    let mut content = String::new();
    fs::File::open(path)
        .ok()?
        .take(1025)
        .read_to_string(&mut content)
        .ok()?;

    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }

    Some(trimmed.to_string())
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn write_key_file(data_dir: &Path, key: &str) -> Result<(), String> {
    crate::storage::private_directory(data_dir)?;
    let tmp_path = data_dir.join(KEY_TMP_FILE_NAME);
    let final_path = key_file_path(data_dir);

    let _ = fs::remove_file(&tmp_path);

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options.open(&tmp_path).map_err(|_| {
        crate::i18n::pick(
            "Could not save the OpenCode Go key on this device.",
            "Não foi possível salvar a chave do OpenCode Go neste dispositivo.",
        )
        .to_string()
    })?;
    file.write_all(key.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| {
            let _ = fs::remove_file(&tmp_path);
            crate::i18n::pick(
                "Could not write the OpenCode Go key on this device.",
                "Não foi possível gravar a chave do OpenCode Go neste dispositivo.",
            )
            .to_string()
        })?;

    fs::rename(&tmp_path, &final_path).map_err(|_| {
        let _ = fs::remove_file(&tmp_path);
        crate::i18n::pick(
            "Could not finish saving the OpenCode Go key.",
            "Não foi possível finalizar o salvamento da chave do OpenCode Go.",
        )
        .to_string()
    })?;

    Ok(())
}

pub(crate) fn remove_key_file(data_dir: &Path) -> Result<(), String> {
    let final_path = key_file_path(data_dir);
    match fs::remove_file(final_path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(crate::i18n::pick(
            "Could not remove the OpenCode Go key file.",
            "Não foi possível remover o arquivo da chave do OpenCode Go.",
        )
        .into()),
    }
}

pub fn resolve_api_key(data_dir: &Path) -> Option<(String, OpenCodeKeySource)> {
    if let Ok(value) = std::env::var("OPENCODE_API_KEY") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), OpenCodeKeySource::Env));
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = data_dir;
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
                return Some((trimmed.to_string(), OpenCodeKeySource::Keychain));
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        if let Some(key) = read_key_file(&key_file_path(data_dir)) {
            return Some((key, OpenCodeKeySource::File));
        }
    }

    None
}

pub fn save_api_key(data_dir: &Path, raw: &str) -> Result<String, String> {
    let key = validate_opencode_key(raw)?;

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
                key,
            ])
            .output()
            .map_err(|_| "Não foi possível acessar o Keychain do macOS.".to_string())?;

        if !output.status.success() {
            return Err("Falha ao salvar a chave do OpenCode Go no Keychain do macOS.".into());
        }

        let _ = remove_key_file(data_dir);
    }

    #[cfg(not(target_os = "macos"))]
    {
        write_key_file(data_dir, key)?;
    }

    Ok(key.to_string())
}

pub fn clear_api_key(data_dir: &Path) -> Result<(), String> {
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
            .map_err(|_| "Não foi possível acessar o Keychain do macOS.".to_string())?;

        // Exit status 44 is errSecItemNotFound on macOS security CLI.
        if !output.status.success() && output.status.code() != Some(44) {
            return Err("Falha ao remover a chave do OpenCode Go do Keychain do macOS.".into());
        }

        let _ = remove_key_file(data_dir);
    }

    #[cfg(not(target_os = "macos"))]
    {
        remove_key_file(data_dir)?;
    }

    Ok(())
}
