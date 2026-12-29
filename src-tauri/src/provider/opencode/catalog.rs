//! OpenCode Go vision model catalog loader and protocol resolver.
use crate::provider::ModelOption;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

pub const DEFAULT_BASE_URL: &str = "https://opencode.ai/inference/go";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CATALOG_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenCodeProtocol {
    ChatCompletions,
    Anthropic,
    Responses,
    Google,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCodeModelSpec {
    pub id: String,
    pub name: String,
    pub protocol: OpenCodeProtocol,
    pub endpoint_url: String,
    pub context_limit: Option<usize>,
    pub output_limit: Option<usize>,
}

impl OpenCodeModelSpec {
    pub fn to_model_option(&self, is_default: bool) -> ModelOption {
        ModelOption {
            id: self.id.clone(),
            name: self.name.clone(),
            is_default,
        }
    }
}

#[derive(Debug, Deserialize)]
struct WireModelsResponse {
    #[serde(default)]
    data: Vec<WireModelEntry>,
}

#[derive(Debug, Deserialize)]
struct WireModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    limit: Option<WireModelLimit>,
    #[serde(default)]
    modalities: Option<WireModalities>,
    #[serde(default)]
    api: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct WireModelLimit {
    #[serde(default)]
    context: Option<usize>,
    #[serde(default)]
    output: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct WireModalities {
    #[serde(default)]
    input: Vec<String>,
    #[serde(default)]
    output: Vec<String>,
}

pub fn user_agent() -> String {
    format!("Coplayer/{}", env!("CARGO_PKG_VERSION"))
}

pub fn is_trusted_origin(url: &str, allow_loopback: bool) -> bool {
    let trimmed = url.trim();
    if trimmed == "https://opencode.ai" || trimmed.starts_with("https://opencode.ai/") {
        return true;
    }

    if allow_loopback
        && (trimmed.starts_with("http://127.0.0.1:") || trimmed.starts_with("http://localhost:"))
    {
        return true;
    }

    false
}

pub fn map_http_error(status: reqwest::StatusCode, context: &str) -> String {
    match status.as_u16() {
        401 | 403 => crate::i18n::pick(
            "OpenCode Go key rejected or subscription inactive. Check your key in settings.",
            "Chave do OpenCode Go recusada ou assinatura inativa. Verifique sua chave nas configurações.",
        )
        .into(),
        402 | 429 => crate::i18n::pick(
            "OpenCode Go subscription usage limit reached. Wait for the renewal window; no extra paid usage was triggered.",
            "Limite de uso da assinatura OpenCode Go atingido. Aguarde a janela de renovação; nenhum consumo pago extra foi acionado.",
        )
        .into(),
        400 | 404 | 422 => crate::i18n::pick(
            "The selected model could not process the request on OpenCode Go (check region/privacy restrictions in the Console).",
            "O modelo selecionado não pôde processar o pedido no OpenCode Go (verifique restrições de região/privacidade no Console).",
        )
        .into(),
        code => match crate::i18n::current() {
            crate::i18n::Locale::En => format!("OpenCode Go returned HTTP {code} ({context})."),
            crate::i18n::Locale::PtBr => format!("OpenCode Go retornou HTTP {code} ({context})."),
        },
    }
}

fn supports_image_input(modalities: &WireModalities) -> bool {
    modalities.input.iter().any(|entry| {
        let lower = entry.trim().to_ascii_lowercase();
        lower == "image" || lower.starts_with("image/")
    })
}

fn supports_text_output(modalities: &WireModalities) -> bool {
    modalities
        .output
        .iter()
        .any(|entry| entry.trim().eq_ignore_ascii_case("text"))
}

fn parse_protocol_name(raw: &str) -> OpenCodeProtocol {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.contains("anthropic") {
        return OpenCodeProtocol::Anthropic;
    }

    if lower.contains("responses") {
        return OpenCodeProtocol::Responses;
    }

    if lower.contains("google") || lower.contains("gemini") {
        return OpenCodeProtocol::Google;
    }

    OpenCodeProtocol::ChatCompletions
}

fn resolve_protocol_and_endpoint(
    catalog_base: &str,
    model_id: &str,
    api: Option<&Value>,
    allow_loopback: bool,
) -> Option<(OpenCodeProtocol, String)> {
    let mut protocol = OpenCodeProtocol::ChatCompletions;
    let mut raw_base = catalog_base.trim_end_matches('/').to_string();

    if let Some(value) = api {
        if let Some(kind) = value.as_str() {
            protocol = parse_protocol_name(kind);
        } else if let Some(obj) = value.as_object() {
            let nested = [
                ("generate-content", OpenCodeProtocol::Google),
                ("messages", OpenCodeProtocol::Anthropic),
                ("responses", OpenCodeProtocol::Responses),
                ("chat-completions", OpenCodeProtocol::ChatCompletions),
            ]
            .into_iter()
            .find_map(|(key, mapped)| obj.get(key)?.as_object().map(|entry| (mapped, entry)));

            if let Some((mapped_protocol, entry)) = nested {
                protocol = mapped_protocol;
                let url = entry
                    .get("base_url")
                    .or_else(|| entry.get("baseUrl"))
                    .or_else(|| entry.get("url"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(url) = url {
                    if !is_trusted_origin(url, allow_loopback) {
                        return None;
                    }

                    raw_base = url.trim_end_matches('/').to_string();
                }
            } else {
                let kind = obj
                    .get("protocol")
                    .or_else(|| obj.get("type"))
                    .or_else(|| obj.get("format"))
                    .or_else(|| obj.get("npm"))
                    .and_then(Value::as_str);
                if let Some(kind) = kind {
                    protocol = parse_protocol_name(kind);
                }

                let url = obj
                    .get("url")
                    .or_else(|| obj.get("base_url"))
                    .or_else(|| obj.get("baseUrl"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(url) = url {
                    if !is_trusted_origin(url, allow_loopback) {
                        return None;
                    }

                    raw_base = url.trim_end_matches('/').to_string();
                }
            }
        }
    }

    if !is_trusted_origin(&raw_base, allow_loopback) {
        return None;
    }

    let endpoint = match protocol {
        OpenCodeProtocol::ChatCompletions => {
            if raw_base.ends_with("/chat/completions") {
                raw_base
            } else if raw_base.ends_with("/v1") {
                format!("{raw_base}/chat/completions")
            } else {
                format!("{raw_base}/v1/chat/completions")
            }
        }
        OpenCodeProtocol::Anthropic => {
            if raw_base.ends_with("/messages") {
                raw_base
            } else if raw_base.ends_with("/v1") {
                format!("{raw_base}/messages")
            } else {
                format!("{raw_base}/v1/messages")
            }
        }
        OpenCodeProtocol::Responses => {
            if raw_base.ends_with("/responses") {
                raw_base
            } else if raw_base.ends_with("/v1") {
                format!("{raw_base}/responses")
            } else {
                format!("{raw_base}/v1/responses")
            }
        }
        OpenCodeProtocol::Google => {
            if raw_base.contains(":streamGenerateContent") {
                if raw_base.contains("alt=sse") {
                    raw_base
                } else if raw_base.contains('?') {
                    format!("{raw_base}&alt=sse")
                } else {
                    format!("{raw_base}?alt=sse")
                }
            } else if raw_base.ends_with("/models") {
                format!("{raw_base}/{model_id}:streamGenerateContent?alt=sse")
            } else if raw_base.ends_with("/v1beta") || raw_base.ends_with("/v1") {
                format!("{raw_base}/models/{model_id}:streamGenerateContent?alt=sse")
            } else {
                format!("{raw_base}/v1beta/models/{model_id}:streamGenerateContent?alt=sse")
            }
        }
    };

    Some((protocol, endpoint))
}

pub async fn fetch_vision_models(api_key: &str) -> Result<Vec<OpenCodeModelSpec>, String> {
    fetch_vision_models_from(DEFAULT_BASE_URL, api_key, false).await
}

pub(crate) async fn fetch_vision_models_from(
    base_url: &str,
    api_key: &str,
    allow_loopback: bool,
) -> Result<Vec<OpenCodeModelSpec>, String> {
    let base = base_url.trim().trim_end_matches('/');
    if !is_trusted_origin(base, allow_loopback) {
        return Err(crate::i18n::pick(
            "Untrusted OpenCode Go URL.",
            "Endereço do OpenCode Go não confiável.",
        )
        .into());
    }

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(CATALOG_TIMEOUT)
        .user_agent(user_agent())
        .build()
        .map_err(|_| {
            crate::i18n::pick(
                "Failed to initialize HTTPS client for OpenCode Go.",
                "Falha ao inicializar cliente HTTPS para o OpenCode Go.",
            )
            .to_string()
        })?;

    let response = client
        .get(format!("{base}/v1/models"))
        .bearer_auth(api_key)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|err| {
            if err.is_timeout() {
                crate::i18n::pick(
                    "Timed out querying OpenCode Go models.",
                    "Tempo esgotado ao consultar modelos do OpenCode Go.",
                )
                .to_string()
            } else {
                crate::i18n::pick(
                    "Could not connect to OpenCode Go. Check your internet connection.",
                    "Não foi possível conectar ao OpenCode Go. Verifique sua conexão com a internet.",
                )
                .to_string()
            }
        })?;

    let status = response.status();
    if !status.is_success() {
        return Err(map_http_error(
            status,
            crate::i18n::pick("model lookup", "consulta de modelos"),
        ));
    }

    let wire: WireModelsResponse = response.json().await.map_err(|_| {
        crate::i18n::pick(
            "Invalid response loading the OpenCode Go catalog.",
            "Resposta inválida ao carregar catálogo do OpenCode Go.",
        )
        .to_string()
    })?;

    let models: Vec<OpenCodeModelSpec> = wire
        .data
        .into_iter()
        .filter(|entry| !entry.id.trim().is_empty())
        .filter(|entry| {
            entry
                .modalities
                .as_ref()
                .is_some_and(|m| supports_image_input(m) && supports_text_output(m))
        })
        .filter_map(|entry| {
            let (protocol, endpoint_url) =
                resolve_protocol_and_endpoint(base, &entry.id, entry.api.as_ref(), allow_loopback)?;
            let name = entry
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&entry.id)
                .to_string();

            Some(OpenCodeModelSpec {
                id: entry.id,
                name,
                protocol,
                endpoint_url,
                context_limit: entry.limit.as_ref().and_then(|l| l.context),
                output_limit: entry.limit.as_ref().and_then(|l| l.output),
            })
        })
        .collect();

    if models.is_empty() {
        return Err(crate::i18n::pick(
            "No vision-capable models available on the OpenCode Go subscription.",
            "Nenhum modelo com visão disponível na assinatura OpenCode Go.",
        )
        .into());
    }

    Ok(models)
}
