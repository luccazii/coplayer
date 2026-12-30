use crate::i18n::pick;
use crate::provider::ProviderState;
use crate::storage::{StorageState, UpdaterPreferences};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;
use tokio::sync::Mutex;

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/luccazii/coplayer/releases?per_page=20";
const MANIFEST_ASSET_NAME: &str = "latest.json";
const GITHUB_TIMEOUT_SECS: u64 = 15;
const STARTUP_CHECK_DELAY_SECS: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdaterTarget {
    pub key: &'static str,
    pub asset_name: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdaterStateKind {
    Idle,
    Checking,
    Available,
    UpToDate,
    Downloading,
    Installing,
    Unsupported,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    pub version: String,
    pub current_version: String,
    pub notes: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterStatus {
    pub state: UpdaterStateKind,
    pub current_version: String,
    pub configured: bool,
    pub supported: bool,
    pub preferences: UpdaterPreferences,
    pub available: Option<AvailableUpdate>,
    pub message: Option<String>,
    pub checked_at_ms: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    published_at: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CandidateRelease {
    version: Version,
    tag_name: String,
    manifest_url: String,
    notes: Option<String>,
    published_at: Option<String>,
}

struct UpdaterInner {
    state: UpdaterStateKind,
    available: Option<AvailableUpdate>,
    pending_update: Option<tauri_plugin_updater::Update>,
    message: Option<String>,
    checked_at_ms: Option<i64>,
}

impl Default for UpdaterInner {
    fn default() -> Self {
        Self {
            state: UpdaterStateKind::Idle,
            available: None,
            pending_update: None,
            message: None,
            checked_at_ms: None,
        }
    }
}

#[derive(Default)]
pub struct UpdaterState(Mutex<UpdaterInner>);

pub fn current_target() -> Option<UpdaterTarget> {
    target_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn target_for(os: &str, arch: &str) -> Option<UpdaterTarget> {
    match (os, arch) {
        ("windows", "x86_64") => Some(UpdaterTarget {
            key: "windows-x86_64",
            asset_name: "Coplayer-Windows-x86_64-setup.exe",
        }),
        ("linux", "x86_64") => Some(UpdaterTarget {
            key: "linux-x86_64",
            asset_name: "Coplayer-Linux-x86_64.AppImage",
        }),
        ("macos", "aarch64") => Some(UpdaterTarget {
            key: "darwin-aarch64",
            asset_name: "Coplayer-macOS-ARM64.app.tar.gz",
        }),
        _ => None,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(0)
}

fn is_updater_configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|value| value.get("pubkey"))
        .and_then(|value| value.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

fn read_preferences(app: &AppHandle) -> Result<UpdaterPreferences, String> {
    app.state::<StorageState>()
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .updater_preferences()
}

fn build_status(
    app: &AppHandle,
    inner: &UpdaterInner,
    preferences: UpdaterPreferences,
) -> UpdaterStatus {
    let supported = current_target().is_some();
    let configured = is_updater_configured(app);
    let state = if !supported {
        UpdaterStateKind::Unsupported
    } else {
        inner.state
    };

    UpdaterStatus {
        state,
        current_version: app.package_info().version.to_string(),
        configured,
        supported,
        preferences,
        available: inner.available.clone(),
        message: inner.message.clone(),
        checked_at_ms: inner.checked_at_ms,
    }
}

fn emit_status(app: &AppHandle, status: &UpdaterStatus) {
    let _ = app.emit("updater-status", status);
}

fn select_candidate_manifest_url(
    releases: &[GitHubRelease],
    current_version: &Version,
    target: UpdaterTarget,
    include_prereleases: bool,
) -> Option<CandidateRelease> {
    let mut best: Option<CandidateRelease> = None;

    for release in releases {
        if release.draft {
            continue;
        }

        if release.prerelease && !include_prereleases {
            continue;
        }

        let raw_version = release
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&release.tag_name);
        let Ok(version) = Version::parse(raw_version) else {
            continue;
        };

        if version <= *current_version {
            continue;
        }

        let has_platform_asset = release
            .assets
            .iter()
            .any(|asset| asset.name == target.asset_name);
        if !has_platform_asset {
            continue;
        }

        let Some(manifest_asset) = release
            .assets
            .iter()
            .find(|asset| asset.name == MANIFEST_ASSET_NAME)
        else {
            continue;
        };

        let is_newer = best
            .as_ref()
            .is_none_or(|current_best| version > current_best.version);
        if !is_newer {
            continue;
        }

        best = Some(CandidateRelease {
            version,
            tag_name: release.tag_name.clone(),
            manifest_url: manifest_asset.browser_download_url.clone(),
            notes: release
                .body
                .as_deref()
                .map(str::trim)
                .filter(|body| !body.is_empty())
                .map(ToOwned::to_owned),
            published_at: release.published_at.clone(),
        });
    }

    best
}

async fn fetch_github_releases(current_version: &str) -> Result<Vec<GitHubRelease>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(GITHUB_TIMEOUT_SECS))
        .build()
        .map_err(|error| {
            format!(
                "{}: {error}",
                pick(
                    "Could not initialize update client",
                    "Não foi possível iniciar o cliente de atualização",
                )
            )
        })?;

    let response = client
        .get(RELEASES_API_URL)
        .header(
            reqwest::header::USER_AGENT,
            format!("Coplayer/{current_version}"),
        )
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| {
            format!(
                "{}: {error}",
                pick(
                    "Could not check GitHub Releases",
                    "Não foi possível consultar as releases no GitHub",
                )
            )
        })?;

    if !response.status().is_success() {
        let code = response.status();
        return Err(match crate::i18n::current() {
            crate::i18n::Locale::En => format!("GitHub Releases returned HTTP {code}."),
            crate::i18n::Locale::PtBr => format!("O GitHub Releases retornou HTTP {code}."),
        });
    }

    response
        .json::<Vec<GitHubRelease>>()
        .await
        .map_err(|error| {
            format!(
                "{}: {error}",
                pick(
                    "Invalid response from GitHub Releases",
                    "Resposta inválida do GitHub Releases",
                )
            )
        })
}

async fn perform_check(app: &AppHandle, silent: bool) -> Result<UpdaterStatus, String> {
    let preferences = read_preferences(app)?;
    let Some(target) = current_target() else {
        let state = app.state::<UpdaterState>();
        let inner = state.0.lock().await;
        return Ok(build_status(app, &inner, preferences));
    };

    if !is_updater_configured(app) {
        let state = app.state::<UpdaterState>();
        let mut inner = state.0.lock().await;
        inner.state = UpdaterStateKind::Idle;
        inner.available = None;
        inner.pending_update = None;
        inner.message = None;
        let status = build_status(app, &inner, preferences);

        if !silent {
            emit_status(app, &status);
        }

        return Ok(status);
    }

    {
        let state = app.state::<UpdaterState>();
        let mut inner = state.0.lock().await;
        if matches!(
            inner.state,
            UpdaterStateKind::Downloading | UpdaterStateKind::Installing
        ) {
            return Ok(build_status(app, &inner, preferences));
        }

        if !silent {
            inner.state = UpdaterStateKind::Checking;
            inner.message = None;
            let status = build_status(app, &inner, preferences);
            emit_status(app, &status);
        }
    }

    let current_version_str = app.package_info().version.to_string();
    let current_version = Version::parse(&current_version_str).map_err(|error| {
        format!(
            "{}: {error}",
            pick(
                "Invalid application version",
                "Versão do aplicativo inválida"
            )
        )
    })?;

    let releases = match fetch_github_releases(&current_version_str).await {
        Ok(releases) => releases,
        Err(err) => return finish_check_error(app, preferences, err, silent).await,
    };

    let candidate = select_candidate_manifest_url(
        &releases,
        &current_version,
        target,
        preferences.include_prereleases,
    );

    let Some(candidate) = candidate else {
        return finish_up_to_date(app, preferences, silent).await;
    };

    let endpoint = match tauri::Url::parse(&candidate.manifest_url) {
        Ok(url) => url,
        Err(error) => {
            return finish_check_error(
                app,
                preferences,
                format!(
                    "{}: {error}",
                    pick(
                        "Invalid update manifest URL",
                        "URL do manifesto de atualização inválida"
                    )
                ),
                silent,
            )
            .await;
        }
    };

    let updater = match app
        .updater_builder()
        .endpoints(vec![endpoint])
        .and_then(|builder| builder.build())
    {
        Ok(updater) => updater,
        Err(error) => {
            return finish_check_error(
                app,
                preferences,
                format!(
                    "{}: {error}",
                    pick(
                        "Failed to initialize updater",
                        "Falha ao inicializar o atualizador",
                    )
                ),
                silent,
            )
            .await;
        }
    };

    let update = match updater.check().await {
        Ok(update) => update,
        Err(error) => {
            return finish_check_error(
                app,
                preferences,
                format!(
                    "{}: {error}",
                    pick(
                        "Could not verify update manifest",
                        "Não foi possível verificar o manifesto de atualização",
                    )
                ),
                silent,
            )
            .await;
        }
    };

    let Some(update) = update else {
        return finish_up_to_date(app, preferences, silent).await;
    };

    let notes = update
        .body
        .as_deref()
        .map(str::trim)
        .filter(|body| !body.is_empty())
        .map(ToOwned::to_owned)
        .or(candidate.notes);
    let published_at = update
        .date
        .map(|date| date.to_string())
        .or(candidate.published_at);

    let available = AvailableUpdate {
        version: update.version.clone(),
        current_version: current_version_str,
        notes,
        published_at,
    };

    let state = app.state::<UpdaterState>();
    let mut inner = state.0.lock().await;
    inner.state = UpdaterStateKind::Available;
    inner.available = Some(available);
    inner.pending_update = Some(update);
    inner.message = None;
    inner.checked_at_ms = Some(now_ms());
    let status = build_status(app, &inner, preferences);
    drop(inner);

    emit_status(app, &status);

    Ok(status)
}

async fn finish_up_to_date(
    app: &AppHandle,
    preferences: UpdaterPreferences,
    silent: bool,
) -> Result<UpdaterStatus, String> {
    let state = app.state::<UpdaterState>();
    let mut inner = state.0.lock().await;
    inner.state = UpdaterStateKind::UpToDate;
    inner.available = None;
    inner.pending_update = None;
    inner.message = None;
    inner.checked_at_ms = Some(now_ms());
    let status = build_status(app, &inner, preferences);
    drop(inner);

    if !silent {
        emit_status(app, &status);
    }

    Ok(status)
}

async fn finish_check_error(
    app: &AppHandle,
    preferences: UpdaterPreferences,
    message: String,
    silent: bool,
) -> Result<UpdaterStatus, String> {
    let state = app.state::<UpdaterState>();
    let mut inner = state.0.lock().await;

    if silent {
        return Ok(build_status(app, &inner, preferences));
    }

    inner.state = UpdaterStateKind::Error;
    inner.message = Some(message);
    inner.checked_at_ms = Some(now_ms());
    let status = build_status(app, &inner, preferences);
    drop(inner);

    emit_status(app, &status);

    Ok(status)
}

pub fn spawn_auto_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(STARTUP_CHECK_DELAY_SECS)).await;

        let Ok(preferences) = read_preferences(&app) else {
            return;
        };

        if !preferences.auto_check || !is_updater_configured(&app) || current_target().is_none() {
            return;
        }

        let _ = perform_check(&app, true).await;
    });
}

#[tauri::command]
pub async fn updater_status(
    app: AppHandle,
    state: State<'_, UpdaterState>,
) -> Result<UpdaterStatus, String> {
    let preferences = read_preferences(&app)?;
    let inner = state.0.lock().await;

    Ok(build_status(&app, &inner, preferences))
}

#[tauri::command]
pub async fn updater_set_preferences(
    preferences: UpdaterPreferences,
    app: AppHandle,
    storage: State<'_, StorageState>,
    state: State<'_, UpdaterState>,
) -> Result<UpdaterStatus, String> {
    let saved = storage
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .set_updater_preferences(preferences)?;

    let inner = state.0.lock().await;
    let status = build_status(&app, &inner, saved);
    drop(inner);

    emit_status(&app, &status);

    Ok(status)
}

#[tauri::command]
pub async fn updater_check(app: AppHandle) -> Result<UpdaterStatus, String> {
    perform_check(&app, false).await
}

#[tauri::command]
pub async fn updater_install(app: AppHandle, state: State<'_, UpdaterState>) -> Result<(), String> {
    let preferences = read_preferences(&app)?;

    let update = {
        let mut inner = state.0.lock().await;
        if matches!(
            inner.state,
            UpdaterStateKind::Downloading | UpdaterStateKind::Installing
        ) {
            return Err(pick(
                "An update is already being installed.",
                "Uma atualização já está sendo instalada.",
            )
            .into());
        }

        let Some(update) = inner.pending_update.take() else {
            return Err(pick(
                "No downloaded update is pending. Check for updates first.",
                "Nenhuma atualização disponível para instalar. Verifique por atualizações primeiro.",
            )
            .into());
        };

        inner.state = UpdaterStateKind::Downloading;
        inner.message = None;
        let status = build_status(&app, &inner, preferences);
        emit_status(&app, &status);

        update
    };

    let downloaded = Arc::new(AtomicU64::new(0));
    let downloaded_for_chunk = Arc::clone(&downloaded);
    let app_for_chunk = app.clone();
    let app_for_finish = app.clone();
    let downloaded_for_finish = Arc::clone(&downloaded);

    let _ = app.emit(
        "updater-progress",
        UpdaterProgress {
            downloaded_bytes: 0,
            total_bytes: None,
            percent: Some(0),
        },
    );

    let bytes = match update
        .download(
            move |chunk_len, content_length| {
                let total_downloaded = downloaded_for_chunk
                    .fetch_add(chunk_len as u64, Ordering::Relaxed)
                    .saturating_add(chunk_len as u64);
                let percent = content_length
                    .filter(|&total| total > 0)
                    .map(|total| ((total_downloaded.saturating_mul(100)) / total).min(100) as u8);
                let _ = app_for_chunk.emit(
                    "updater-progress",
                    UpdaterProgress {
                        downloaded_bytes: total_downloaded,
                        total_bytes: content_length,
                        percent,
                    },
                );
            },
            move || {
                let final_bytes = downloaded_for_finish.load(Ordering::Relaxed);
                let _ = app_for_finish.emit(
                    "updater-progress",
                    UpdaterProgress {
                        downloaded_bytes: final_bytes,
                        total_bytes: Some(final_bytes),
                        percent: Some(100),
                    },
                );
            },
        )
        .await
    {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = format!(
                "{}: {error}",
                pick("Failed to download update", "Falha ao baixar a atualização",)
            );
            let mut inner = state.0.lock().await;
            inner.state = UpdaterStateKind::Error;
            inner.pending_update = Some(update);
            inner.message = Some(message.clone());
            let status = build_status(&app, &inner, preferences);
            drop(inner);

            emit_status(&app, &status);

            return Err(message);
        }
    };

    {
        let mut inner = state.0.lock().await;
        inner.state = UpdaterStateKind::Installing;
        inner.message = None;
        let status = build_status(&app, &inner, preferences);
        emit_status(&app, &status);
    }

    // Release codex / codex.exe file locks before NSIS or bundle replacement runs.
    app.state::<ProviderState>().shutdown().await;

    if let Err(error) = update.install(bytes) {
        let message = format!(
            "{}: {error}",
            pick(
                "Failed to install update",
                "Falha ao instalar a atualização",
            )
        );
        let mut inner = state.0.lock().await;
        inner.state = UpdaterStateKind::Error;
        inner.pending_update = Some(update);
        inner.message = Some(message.clone());
        let status = build_status(&app, &inner, preferences);
        drop(inner);

        emit_status(&app, &status);

        return Err(message);
    }

    #[cfg(not(target_os = "windows"))]
    app.restart();

    #[cfg(target_os = "windows")]
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, url: &str) -> GitHubAsset {
        GitHubAsset {
            name: name.into(),
            browser_download_url: url.into(),
        }
    }

    fn release(
        tag_name: &str,
        draft: bool,
        prerelease: bool,
        assets: Vec<GitHubAsset>,
    ) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag_name.into(),
            draft,
            prerelease,
            body: Some(format!("Notes for {tag_name}")),
            published_at: Some("2026-12-30T12:00:00Z".into()),
            assets,
        }
    }

    #[test]
    fn semver_ordering_prefers_highest_prerelease_and_stable_over_prerelease() {
        let windows = target_for("windows", "x86_64").unwrap();
        let current = Version::parse("0.1.0").unwrap();
        let releases = vec![
            release(
                "v0.1.1-windows.1",
                false,
                true,
                vec![
                    asset(
                        "Coplayer-Windows-x86_64-setup.exe",
                        "https://example.com/1.exe",
                    ),
                    asset("latest.json", "https://example.com/1/latest.json"),
                ],
            ),
            release(
                "v0.1.1-windows.2",
                false,
                true,
                vec![
                    asset(
                        "Coplayer-Windows-x86_64-setup.exe",
                        "https://example.com/2.exe",
                    ),
                    asset("latest.json", "https://example.com/2/latest.json"),
                ],
            ),
        ];

        let picked = select_candidate_manifest_url(&releases, &current, windows, true).unwrap();
        assert_eq!(picked.tag_name, "v0.1.1-windows.2");
        assert_eq!(picked.manifest_url, "https://example.com/2/latest.json");

        let mut with_stable = releases;
        with_stable.push(release(
            "v0.1.1",
            false,
            false,
            vec![
                asset(
                    "Coplayer-Windows-x86_64-setup.exe",
                    "https://example.com/stable.exe",
                ),
                asset("latest.json", "https://example.com/stable/latest.json"),
            ],
        ));

        let picked_stable =
            select_candidate_manifest_url(&with_stable, &current, windows, true).unwrap();
        assert_eq!(picked_stable.tag_name, "v0.1.1");
        assert_eq!(
            picked_stable.manifest_url,
            "https://example.com/stable/latest.json"
        );
    }

    #[test]
    fn filters_drafts_and_respects_include_prereleases_toggle() {
        let macos = target_for("macos", "aarch64").unwrap();
        let current = Version::parse("0.1.0").unwrap();
        let releases = vec![
            release(
                "v0.2.0",
                true,
                false,
                vec![
                    asset(
                        "Coplayer-macOS-ARM64.app.tar.gz",
                        "https://example.com/draft.tar.gz",
                    ),
                    asset("latest.json", "https://example.com/draft/latest.json"),
                ],
            ),
            release(
                "v0.1.5-macos.1",
                false,
                true,
                vec![
                    asset(
                        "Coplayer-macOS-ARM64.app.tar.gz",
                        "https://example.com/pre.tar.gz",
                    ),
                    asset("latest.json", "https://example.com/pre/latest.json"),
                ],
            ),
            release(
                "v0.1.2",
                false,
                false,
                vec![
                    asset(
                        "Coplayer-macOS-ARM64.app.tar.gz",
                        "https://example.com/stable.tar.gz",
                    ),
                    asset("latest.json", "https://example.com/stable/latest.json"),
                ],
            ),
        ];

        let with_pre = select_candidate_manifest_url(&releases, &current, macos, true).unwrap();
        assert_eq!(with_pre.tag_name, "v0.1.5-macos.1");

        let stable_only = select_candidate_manifest_url(&releases, &current, macos, false).unwrap();
        assert_eq!(stable_only.tag_name, "v0.1.2");
    }

    #[test]
    fn matches_platform_assets_and_handles_unified_releases() {
        let windows = target_for("windows", "x86_64").unwrap();
        let linux = target_for("linux", "x86_64").unwrap();
        let macos = target_for("macos", "aarch64").unwrap();
        let current = Version::parse("0.1.0").unwrap();

        let windows_only = vec![release(
            "v0.1.4-windows.1",
            false,
            true,
            vec![
                asset(
                    "Coplayer-Windows-x86_64-setup.exe",
                    "https://example.com/win.exe",
                ),
                asset("latest.json", "https://example.com/win/latest.json"),
            ],
        )];

        assert!(select_candidate_manifest_url(&windows_only, &current, windows, true).is_some());
        assert!(select_candidate_manifest_url(&windows_only, &current, linux, true).is_none());
        assert!(select_candidate_manifest_url(&windows_only, &current, macos, true).is_none());

        let unified = vec![release(
            "v0.2.0",
            false,
            false,
            vec![
                asset(
                    "Coplayer-Windows-x86_64-setup.exe",
                    "https://example.com/win.exe",
                ),
                asset(
                    "Coplayer-Linux-x86_64.AppImage",
                    "https://example.com/lin.AppImage",
                ),
                asset(
                    "Coplayer-macOS-ARM64.app.tar.gz",
                    "https://example.com/mac.tar.gz",
                ),
                asset("latest.json", "https://example.com/all/latest.json"),
            ],
        )];

        assert_eq!(
            select_candidate_manifest_url(&unified, &current, windows, false)
                .unwrap()
                .tag_name,
            "v0.2.0"
        );
        assert_eq!(
            select_candidate_manifest_url(&unified, &current, linux, false)
                .unwrap()
                .tag_name,
            "v0.2.0"
        );
        assert_eq!(
            select_candidate_manifest_url(&unified, &current, macos, false)
                .unwrap()
                .tag_name,
            "v0.2.0"
        );
    }

    #[test]
    fn ignores_malformed_tags_older_versions_and_missing_manifests() {
        let linux = target_for("linux", "x86_64").unwrap();
        let current = Version::parse("0.1.3-linux.1").unwrap();
        let releases = vec![
            release(
                "not-a-semver",
                false,
                false,
                vec![
                    asset(
                        "Coplayer-Linux-x86_64.AppImage",
                        "https://example.com/bad.AppImage",
                    ),
                    asset("latest.json", "https://example.com/bad/latest.json"),
                ],
            ),
            release(
                "v0.1.3-linux.1",
                false,
                true,
                vec![
                    asset(
                        "Coplayer-Linux-x86_64.AppImage",
                        "https://example.com/same.AppImage",
                    ),
                    asset("latest.json", "https://example.com/same/latest.json"),
                ],
            ),
            release(
                "v0.1.4-linux.1",
                false,
                true,
                vec![asset(
                    "Coplayer-Linux-x86_64.AppImage",
                    "https://example.com/no-manifest.AppImage",
                )],
            ),
        ];

        assert!(select_candidate_manifest_url(&releases, &current, linux, true).is_none());
    }
}
