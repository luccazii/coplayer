//! OAuth 2.0 Authorization Code + PKCE (S256) flow and serialized refresh for Coplayer Content Host.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Url};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, oneshot};

use super::client::{http_client, validate_api_url};
use super::{
    KnowledgeAccount, StoredOAuthSession, TokenSource, clear_oauth_session,
    load_oauth_session_for_url, resolve_search_token, save_oauth_session,
};

pub const OAUTH_CLIENT_ID: &str = "coplayer-desktop";
pub const KNOWLEDGE_AUTH_UPDATED_EVENT: &str = "knowledge-auth-updated";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
const AUTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const REFRESH_MARGIN_SECS: i64 = 60;

static REFRESH_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

#[derive(Clone, Debug, Default)]
pub struct KnowledgeLoginSnapshot {
    pub pending: bool,
    pub login_url: Option<String>,
    pub message: Option<String>,
    pub error: Option<String>,
}

struct PendingLogin {
    cancel_tx: Option<oneshot::Sender<()>>,
    generation: u64,
}

#[derive(Default)]
struct KnowledgeAuthInner {
    generation: u64,
    pending: Option<PendingLogin>,
    snapshot: KnowledgeLoginSnapshot,
}

#[derive(Clone, Default)]
pub struct KnowledgeAuthState {
    inner: Arc<Mutex<KnowledgeAuthInner>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshFailure {
    InvalidGrant(String),
    Transient(String),
}

#[derive(Debug, Deserialize)]
struct WireTokenBundle {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    expires_at: String,
    session_id: i64,
    user: WireUser,
}

#[derive(Debug, Deserialize)]
struct WireMeResponse {
    user: WireUser,
}

#[derive(Debug, Deserialize)]
struct WireUser {
    id: u64,
    name: String,
    email: String,
    role: String,
}

#[derive(Debug, Serialize)]
struct TokenExchangeBody<'a> {
    client_id: &'a str,
    code: &'a str,
    redirect_uri: &'a str,
    code_verifier: &'a str,
}

#[derive(Debug, Serialize)]
struct RefreshTokenBody<'a> {
    client_id: &'a str,
    refresh_token: &'a str,
}

impl KnowledgeAuthState {
    pub async fn snapshot(&self) -> KnowledgeLoginSnapshot {
        self.inner.lock().await.snapshot.clone()
    }

    pub async fn start_login(
        &self,
        api_url: &str,
        app: Option<AppHandle>,
        open_in_browser: bool,
    ) -> Result<KnowledgeLoginSnapshot, String> {
        let normalized_url = validate_api_url(api_url)?;
        if normalized_url.is_empty() {
            return Err(crate::i18n::pick(
                "Enter and save the knowledge base URL before signing in.",
                "Informe e salve o endereço da base de conhecimento antes de entrar.",
            )
            .into());
        }

        {
            let guard = self.inner.lock().await;
            if guard.snapshot.pending {
                return Err(crate::i18n::pick(
                    "A knowledge base sign-in is already in progress.",
                    "Já existe um login da base de conhecimento em andamento.",
                )
                .into());
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| {
            crate::i18n::pick(
                "Could not open the local callback listener for sign-in.",
                "Não foi possível abrir o receptor local de retorno para o login.",
            )
            .to_string()
        })?;

        let port = listener
            .local_addr()
            .map_err(|_| "failed to read loopback port".to_string())?
            .port();
        if port < 1024 {
            return Err("ephemeral loopback port must be >= 1024".into());
        }

        let (code_verifier, code_challenge) = generate_pkce()?;
        let state = generate_state()?;
        let device_name = detect_device_name();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let authorize_url = build_authorize_url(
            &normalized_url,
            &redirect_uri,
            &state,
            &code_challenge,
            &device_name,
        )?;

        let (cancel_tx, cancel_rx) = oneshot::channel();
        let generation = {
            let mut guard = self.inner.lock().await;
            guard.generation += 1;
            let current_generation = guard.generation;
            guard.pending = Some(PendingLogin {
                cancel_tx: Some(cancel_tx),
                generation: current_generation,
            });
            guard.snapshot = KnowledgeLoginSnapshot {
                pending: true,
                login_url: Some(authorize_url.clone()),
                message: Some(
                    crate::i18n::pick(
                        "Finish signing in and approving Coplayer in your browser.",
                        "Conclua o login e autorize o Coplayer no navegador.",
                    )
                    .into(),
                ),
                error: None,
            };

            current_generation
        };

        let task_state = self.clone();
        let task_app = app.clone();
        tokio::spawn(async move {
            run_callback_listener(
                task_state,
                generation,
                listener,
                cancel_rx,
                normalized_url,
                redirect_uri,
                state,
                code_verifier,
                task_app,
            )
            .await;
        });

        if open_in_browser {
            let opened = crate::platform::browser::open_browser(&authorize_url).await;
            if !opened {
                let mut guard = self.inner.lock().await;
                if guard.generation == generation && guard.snapshot.pending {
                    guard.snapshot.message = Some(
                        crate::i18n::pick(
                            "Could not open the browser automatically. Copy the link below and open it in your browser.",
                            "Não foi possível abrir o navegador automaticamente. Copie o link abaixo e abra no navegador.",
                        )
                        .into(),
                    );
                }
            }
        }

        Ok(self.snapshot().await)
    }

    pub async fn cancel_login(&self, app: Option<&AppHandle>) -> KnowledgeLoginSnapshot {
        let mut guard = self.inner.lock().await;
        if let Some(mut pending) = guard.pending.take()
            && let Some(tx) = pending.cancel_tx.take()
        {
            let _ = tx.send(());
        }

        guard.snapshot = KnowledgeLoginSnapshot {
            pending: false,
            login_url: None,
            message: Some(crate::i18n::pick("Sign-in cancelled.", "Login cancelado.").into()),
            error: None,
        };

        let snapshot = guard.snapshot.clone();
        drop(guard);

        emit_updated(app);

        snapshot
    }

    pub async fn clear_messages(&self) {
        let mut guard = self.inner.lock().await;
        if !guard.snapshot.pending {
            guard.snapshot.message = None;
            guard.snapshot.error = None;
        }
    }
}

pub fn generate_pkce() -> Result<(String, String), String> {
    let bytes = random_bytes_32()?;
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

    Ok((verifier, challenge))
}

pub fn generate_state() -> Result<String, String> {
    let bytes = random_bytes_32()?;

    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub fn build_authorize_url(
    api_url: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
    device_name: &str,
) -> Result<String, String> {
    let mut url = Url::parse(&format!("{api_url}/oauth/authorize"))
        .map_err(|_| "invalid knowledge base authorize url".to_string())?;

    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("client_id", OAUTH_CLIENT_ID)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "search")
            .append_pair("state", state)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("device_name", device_name);
    }

    Ok(url.into())
}

pub async fn resolve_bearer_for_api(
    api_url: &str,
) -> Result<Option<(String, TokenSource)>, String> {
    if let Ok(value) = std::env::var("COPLAYER_SEARCH_TOKEN") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(Some((trimmed.to_string(), TokenSource::Env)));
        }
    }

    if let Some(session) = load_oauth_session_for_url(api_url) {
        if session.expires_at_epoch <= now_unix_secs() + REFRESH_MARGIN_SECS {
            match refresh_oauth_session(api_url, &session.access_token).await {
                Ok(fresh_token) => return Ok(Some((fresh_token, TokenSource::Oauth))),
                Err(RefreshFailure::InvalidGrant(message)) => return Err(message),
                Err(RefreshFailure::Transient(message)) => return Err(message),
            }
        }

        return Ok(Some((session.access_token, TokenSource::Oauth)));
    }

    Ok(resolve_search_token())
}

pub async fn refresh_oauth_session(
    api_url: &str,
    stale_access_token: &str,
) -> Result<String, RefreshFailure> {
    let _guard = REFRESH_LOCK.lock().await;

    let Some(current) = load_oauth_session_for_url(api_url) else {
        return Err(RefreshFailure::InvalidGrant(
            crate::i18n::pick(
                "Knowledge base session expired. Sign in again.",
                "Sessão da base de conhecimento expirada. Faça login novamente.",
            )
            .into(),
        ));
    };

    // Double-checked locking: another concurrent request already rotated the tokens.
    if current.access_token != stale_access_token
        && current.expires_at_epoch > now_unix_secs() + REFRESH_MARGIN_SECS
    {
        return Ok(current.access_token);
    }

    let client = http_client(api_url, AUTH_REQUEST_TIMEOUT).map_err(RefreshFailure::Transient)?;
    let response = client
        .post(format!("{api_url}/v1/auth/refresh"))
        .header("Accept", "application/json")
        .json(&RefreshTokenBody {
            client_id: &current.client_id,
            refresh_token: &current.refresh_token,
        })
        .send()
        .await
        .map_err(|_| {
            RefreshFailure::Transient(
                crate::i18n::pick(
                    "Could not reach the knowledge base to refresh your session.",
                    "Não foi possível conectar à base de conhecimento para renovar sua sessão.",
                )
                .into(),
            )
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::BAD_REQUEST {
        let _ = clear_oauth_session();

        return Err(RefreshFailure::InvalidGrant(
            crate::i18n::pick(
                "Your knowledge base session expired or was revoked. Sign in again.",
                "Sua sessão na base de conhecimento expirou ou foi revogada. Faça login novamente.",
            )
            .into(),
        ));
    }

    if !status.is_success() {
        return Err(RefreshFailure::Transient(
            crate::i18n::pick(
                "Knowledge base temporarily unavailable while refreshing the session.",
                "Base de conhecimento temporariamente indisponível ao renovar a sessão.",
            )
            .into(),
        ));
    }

    let bundle: WireTokenBundle = response.json().await.map_err(|_| {
        RefreshFailure::Transient(
            crate::i18n::pick(
                "Invalid refresh response from the knowledge base.",
                "Resposta de renovação inválida da base de conhecimento.",
            )
            .into(),
        )
    })?;

    let updated = StoredOAuthSession {
        api_url: api_url.to_string(),
        client_id: current.client_id,
        access_token: bundle.access_token.clone(),
        refresh_token: bundle.refresh_token,
        expires_at: bundle.expires_at,
        expires_at_epoch: now_unix_secs() + bundle.expires_in,
        session_id: bundle.session_id,
        user: KnowledgeAccount {
            id: bundle.user.id,
            name: bundle.user.name,
            email: bundle.user.email,
            role: bundle.user.role,
        },
    };

    save_oauth_session(&updated).map_err(RefreshFailure::Transient)?;

    Ok(updated.access_token)
}

pub async fn disconnect(api_url: &str, state: &KnowledgeAuthState) -> Result<(), String> {
    if let Ok(normalized) = validate_api_url(api_url)
        && !normalized.is_empty()
        && let Some(session) = load_oauth_session_for_url(&normalized)
        && let Ok(client) = http_client(&normalized, AUTH_REQUEST_TIMEOUT)
    {
        let _ = client
            .post(format!("{normalized}/v1/auth/logout"))
            .bearer_auth(&session.access_token)
            .header("Accept", "application/json")
            .send()
            .await;
    }

    clear_oauth_session()?;
    state.clear_messages().await;

    Ok(())
}

pub async fn fetch_me(api_url: &str) -> Result<Option<KnowledgeAccount>, String> {
    let normalized = validate_api_url(api_url)?;
    if normalized.is_empty() {
        return Ok(None);
    }

    let Some(mut session) = load_oauth_session_for_url(&normalized) else {
        return Ok(None);
    };

    let Some((token, source)) = resolve_bearer_for_api(&normalized).await? else {
        return Ok(None);
    };

    if source != TokenSource::Oauth {
        return Ok(Some(session.user));
    }

    let client = http_client(&normalized, AUTH_REQUEST_TIMEOUT)?;
    let mut response = client
        .get(format!("{normalized}/v1/auth/me"))
        .bearer_auth(&token)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| {
            crate::i18n::pick(
                "Could not verify the connected knowledge base account.",
                "Não foi possível verificar a conta conectada na base de conhecimento.",
            )
            .to_string()
        })?;

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let fresh = refresh_oauth_session(&normalized, &token)
            .await
            .map_err(|err| match err {
                RefreshFailure::InvalidGrant(msg) | RefreshFailure::Transient(msg) => msg,
            })?;

        response = client
            .get(format!("{normalized}/v1/auth/me"))
            .bearer_auth(&fresh)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| {
                crate::i18n::pick(
                    "Could not verify the connected knowledge base account.",
                    "Não foi possível verificar a conta conectada na base de conhecimento.",
                )
                .to_string()
            })?;
    }

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let _ = clear_oauth_session();

        return Ok(None);
    }

    if !response.status().is_success() {
        return Err(crate::i18n::pick(
            "Knowledge base returned an error while checking the account.",
            "A base de conhecimento retornou um erro ao verificar a conta.",
        )
        .into());
    }

    let payload: WireMeResponse = response.json().await.map_err(|_| {
        crate::i18n::pick(
            "Invalid account response from the knowledge base.",
            "Resposta de conta inválida da base de conhecimento.",
        )
        .to_string()
    })?;

    let account = KnowledgeAccount {
        id: payload.user.id,
        name: payload.user.name,
        email: payload.user.email,
        role: payload.user.role,
    };

    if let Some(latest) = load_oauth_session_for_url(&normalized) {
        session = latest;
    }
    session.user = account.clone();
    let _ = save_oauth_session(&session);

    Ok(Some(account))
}

#[allow(clippy::too_many_arguments)]
async fn run_callback_listener(
    state: KnowledgeAuthState,
    generation: u64,
    listener: TcpListener,
    mut cancel_rx: oneshot::Receiver<()>,
    api_url: String,
    redirect_uri: String,
    expected_state: String,
    code_verifier: String,
    app: Option<AppHandle>,
) {
    let deadline = tokio::time::Instant::now() + LOGIN_TIMEOUT;

    loop {
        let accepted = tokio::select! {
            _ = &mut cancel_rx => {
                return;
            }
            _ = tokio::time::sleep_until(deadline) => {
                finish_login(
                    &state,
                    generation,
                    None,
                    Some(
                        crate::i18n::pick(
                            "Sign-in timed out. Start again to connect.",
                            "Tempo esgotado para o login. Inicie novamente para conectar.",
                        )
                        .into(),
                    ),
                    app.as_ref(),
                )
                .await;

                return;
            }
            result = listener.accept() => result,
        };

        let Ok((mut stream, _)) = accepted else {
            continue;
        };

        let mut buffer = vec![0u8; 8192];
        let read =
            match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await {
                Ok(Ok(count)) if count > 0 => count,
                _ => continue,
            };

        let request_text = String::from_utf8_lossy(&buffer[..read]);
        let Some(first_line) = request_text.lines().next() else {
            continue;
        };

        let mut parts = first_line.split_whitespace();
        let method = parts.next().unwrap_or_default();
        let target = parts.next().unwrap_or_default();

        if method != "GET" || !target.starts_with("/callback") {
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                "Not found",
            )
            .await;

            continue;
        }

        let params = parse_callback_query(target);
        let returned_state = params.get("state").map(String::as_str).unwrap_or_default();

        if returned_state != expected_state {
            let _ = write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/html; charset=utf-8",
                &callback_html(
                    crate::i18n::pick("Invalid authorization response", "Resposta de autorização inválida"),
                    crate::i18n::pick(
                        "The state token did not match. Return to Coplayer and try again.",
                        "O identificador de estado não confere. Volte ao Coplayer e tente novamente.",
                    ),
                ),
            )
            .await;

            finish_login(
                &state,
                generation,
                None,
                Some(
                    crate::i18n::pick(
                        "Authorization response failed state validation.",
                        "A resposta de autorização falhou na validação de estado.",
                    )
                    .into(),
                ),
                app.as_ref(),
            )
            .await;

            return;
        }

        if let Some(error_code) = params.get("error") {
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                &callback_html(
                    crate::i18n::pick("Authorization cancelled", "Autorização cancelada"),
                    crate::i18n::pick(
                        "You can close this tab and return to Coplayer.",
                        "Você pode fechar esta aba e voltar ao Coplayer.",
                    ),
                ),
            )
            .await;

            let message = if error_code == "access_denied" {
                crate::i18n::pick(
                    "Authorization was cancelled in the browser.",
                    "A autorização foi cancelada no navegador.",
                )
                .into()
            } else {
                crate::i18n::pick(
                    "Authorization was declined by the server.",
                    "A autorização foi recusada pelo servidor.",
                )
                .into()
            };

            finish_login(&state, generation, Some(message), None, app.as_ref()).await;

            return;
        }

        let Some(code) = params.get("code").filter(|value| !value.is_empty()) else {
            let _ = write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/html; charset=utf-8",
                &callback_html(
                    crate::i18n::pick(
                        "Missing authorization code",
                        "Código de autorização ausente",
                    ),
                    crate::i18n::pick(
                        "Return to Coplayer and try signing in again.",
                        "Volte ao Coplayer e tente entrar novamente.",
                    ),
                ),
            )
            .await;

            finish_login(
                &state,
                generation,
                None,
                Some(
                    crate::i18n::pick(
                        "Authorization callback did not include a code.",
                        "O retorno da autorização não incluiu o código.",
                    )
                    .into(),
                ),
                app.as_ref(),
            )
            .await;

            return;
        };

        match exchange_code(&api_url, code, &redirect_uri, &code_verifier).await {
            Ok(session) => {
                let _ = write_http_response(
                    &mut stream,
                    "200 OK",
                    "text/html; charset=utf-8",
                    &callback_html(
                        crate::i18n::pick("Coplayer connected", "Coplayer conectado"),
                        crate::i18n::pick(
                            "Sign-in complete. You can close this tab and return to Coplayer.",
                            "Login concluído. Você pode fechar esta aba e voltar ao Coplayer.",
                        ),
                    ),
                )
                .await;

                let notice = match crate::i18n::current() {
                    crate::i18n::Locale::En => format!("Connected as {}.", session.user.email),
                    crate::i18n::Locale::PtBr => format!("Conectado como {}.", session.user.email),
                };

                finish_login(&state, generation, Some(notice), None, app.as_ref()).await;
            }
            Err(error) => {
                eprintln!("[coplayer::knowledge] OAuth callback exchange failed: {error}");
                let body = format!(
                    "{} ({})",
                    crate::i18n::pick(
                        "Return to Coplayer to view the error and try again.",
                        "Volte ao Coplayer para ver o erro e tentar novamente.",
                    ),
                    escape_html(&error),
                );
                let _ = write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "text/html; charset=utf-8",
                    &callback_html(
                        crate::i18n::pick(
                            "Could not complete sign-in",
                            "Não foi possível concluir o login",
                        ),
                        &body,
                    ),
                )
                .await;

                finish_login(&state, generation, None, Some(error), app.as_ref()).await;
            }
        }

        return;
    }
}

async fn exchange_code(
    api_url: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<StoredOAuthSession, String> {
    let client = http_client(api_url, AUTH_REQUEST_TIMEOUT)?;
    let response = client
        .post(format!("{api_url}/v1/auth/token"))
        .header("Accept", "application/json")
        .json(&TokenExchangeBody {
            client_id: OAUTH_CLIENT_ID,
            code,
            redirect_uri,
            code_verifier,
        })
        .send()
        .await
        .map_err(|err| {
            eprintln!("[coplayer::knowledge] token exchange send failed for {api_url}: {err:?}");

            crate::i18n::pick(
                "Could not contact the knowledge base to complete sign-in.",
                "Não foi possível contatar a base de conhecimento para concluir o login.",
            )
            .to_string()
        })?;

    if !response.status().is_success() {
        let status = response.status();
        eprintln!("[coplayer::knowledge] token exchange rejected by {api_url}: HTTP {status}");

        return Err(crate::i18n::pick(
            "The knowledge base rejected the authorization code. Please try signing in again.",
            "A base de conhecimento recusou o código de autorização. Tente entrar novamente.",
        )
        .into());
    }

    let bundle: WireTokenBundle = response.json().await.map_err(|err| {
        eprintln!("[coplayer::knowledge] token exchange decode failed: {err:?}");

        crate::i18n::pick(
            "Invalid token response from the knowledge base.",
            "Resposta de token inválida da base de conhecimento.",
        )
        .to_string()
    })?;

    let session = StoredOAuthSession {
        api_url: api_url.to_string(),
        client_id: OAUTH_CLIENT_ID.to_string(),
        access_token: bundle.access_token,
        refresh_token: bundle.refresh_token,
        expires_at: bundle.expires_at,
        expires_at_epoch: now_unix_secs() + bundle.expires_in,
        session_id: bundle.session_id,
        user: KnowledgeAccount {
            id: bundle.user.id,
            name: bundle.user.name,
            email: bundle.user.email,
            role: bundle.user.role,
        },
    };

    save_oauth_session(&session).map_err(|err| {
        eprintln!("[coplayer::knowledge] save_oauth_session failed: {err}");

        err
    })?;

    Ok(session)
}

async fn finish_login(
    state: &KnowledgeAuthState,
    generation: u64,
    message: Option<String>,
    error: Option<String>,
    app: Option<&AppHandle>,
) {
    let mut guard = state.inner.lock().await;
    if guard.generation != generation {
        return;
    }

    if guard
        .pending
        .as_ref()
        .is_some_and(|pending| pending.generation == generation)
    {
        guard.pending = None;
    }

    guard.snapshot = KnowledgeLoginSnapshot {
        pending: false,
        login_url: None,
        message,
        error,
    };
    drop(guard);

    emit_updated(app);
}

fn emit_updated(app: Option<&AppHandle>) {
    if let Some(handle) = app {
        let _ = handle.emit(KNOWLEDGE_AUTH_UPDATED_EVENT, ());
    }
}

fn parse_callback_query(target: &str) -> HashMap<String, String> {
    let Ok(parsed) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return HashMap::new();
    };

    parsed.query_pairs().into_owned().collect()
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> std::io::Result<()> {
    let payload = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );

    stream.write_all(payload.as_bytes()).await?;
    stream.shutdown().await
}

fn callback_html(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>body{{font-family:system-ui,sans-serif;background:#0e1217;color:#eef3f7;display:grid;place-items:center;min-height:100vh;margin:0;padding:24px}}main{{max-width:420px;background:#161c24;border:1px solid rgba(255,255,255,.12);border-radius:12px;padding:24px}}h1{{font-size:18px;margin:0 0 8px}}p{{font-size:14px;color:#b7c6ce;margin:0}}</style></head><body><main><h1>{title}</h1><p>{body}</p></main></body></html>"
    )
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn detect_device_name() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            #[cfg(unix)]
            {
                std::process::Command::new("/bin/hostname")
                    .output()
                    .ok()
                    .filter(|out| out.status.success())
                    .and_then(|out| String::from_utf8(out.stdout).ok())
            }
            #[cfg(not(unix))]
            {
                None
            }
        })
        .unwrap_or_else(|| "Coplayer Desktop".to_string());

    let cleaned: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "Coplayer Desktop".to_string();
    }

    trimmed.chars().take(120).collect()
}

#[cfg(unix)]
fn random_bytes_32() -> Result<[u8; 32], String> {
    use std::io::Read;

    let mut buf = [0u8; 32];
    let mut file = std::fs::File::open("/dev/urandom")
        .map_err(|_| "failed to open /dev/urandom".to_string())?;
    file.read_exact(&mut buf)
        .map_err(|_| "failed to read random bytes".to_string())?;

    Ok(buf)
}

#[cfg(target_os = "windows")]
fn random_bytes_32() -> Result<[u8; 32], String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };

    let mut buf = [0u8; 32];
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err("failed to generate random bytes".to_string());
    }

    Ok(buf)
}
