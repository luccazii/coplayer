use super::{
    catalog::{OpenCodeModelSpec, OpenCodeProtocol, fetch_vision_models_from, is_trusted_origin},
    client::analyze_opencode_inner,
    credentials::{
        key_file_path, read_key_file, remove_key_file, validate_opencode_key, write_key_file,
    },
};
use crate::memory::{
    AnalysisRequest, CampaignContextPacket, ConfigurationSnapshot, CurrentTurnInput,
    HistoricalExchange, HistoryWindowStats, VerifiedImageRef,
};
use crate::provider::{
    ActiveProviderKind, AnalysisInput, AnalysisJob, ProviderState, StructuredParseOutcome,
    protocol::{Analysis, MAX_REASONING_BYTES},
    structured_analysis_schema,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::ImageFormat;
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "coplayer-opencode-{tag}-{}",
            crate::storage::identifier()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tiny_png() -> Vec<u8> {
    let image = image::RgbImage::from_pixel(4, 4, image::Rgb([12, 34, 56]));
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, ImageFormat::Png).unwrap();
    data.into_inner()
}

fn sample_request(dir: &TempDir) -> (AnalysisRequest, Vec<u8>, Vec<u8>) {
    let hist_bytes = tiny_png();
    let cur_bytes = tiny_png();
    let hist_path = dir.0.join("hist.png");
    let cur_path = dir.0.join("cur.png");
    fs::write(&hist_path, &hist_bytes).unwrap();
    fs::write(&cur_path, &cur_bytes).unwrap();

    let cfg = ConfigurationSnapshot {
        id: "cfg-1".into(),
        game_version: "1.15.0".into(),
        active_dlcs: vec!["Sphere of Influence".into()],
        source: "player".into(),
        created_at_ms: 1,
    };

    let req = AnalysisRequest {
        game: crate::game::GameSelection::default().resolve().unwrap(),
        campaign_id: "camp-1".into(),
        chat_id: "chat-42".into(),
        message_id: "msg-2".into(),
        configuration: cfg.clone(),
        campaign_context: CampaignContextPacket::default(),
        history: vec![HistoricalExchange {
            message_id: "msg-1".into(),
            created_at_ms: 100,
            configuration: cfg,
            player_text: "Resumo anterior".into(),
            assistant_reply: "Saldo positivo de +100.".into(),
            attachments: vec![VerifiedImageRef {
                id: "att-hist".into(),
                name: "hist.png".into(),
                mime: "image/png".into(),
                bytes: hist_bytes.len() as u64,
                width: 4,
                height: 4,
                created_at_ms: 100,
                path: hist_path,
            }],
            omitted_images: 0,
        }],
        history_stats: HistoryWindowStats {
            included_exchanges: 1,
            omitted_exchanges: 0,
            included_historical_images: 1,
            omitted_historical_images: 0,
        },
        current: CurrentTurnInput {
            message_id: "msg-2".into(),
            created_at_ms: 200,
            text: "Como está o ferro?".into(),
            attachments: vec![VerifiedImageRef {
                id: "att-cur".into(),
                name: "cur.png".into(),
                mime: "image/png".into(),
                bytes: cur_bytes.len() as u64,
                width: 4,
                height: 4,
                created_at_ms: 200,
                path: cur_path,
            }],
        },
        poe2_economy_evidence: None,
    };

    (req, hist_bytes, cur_bytes)
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> (String, String) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.unwrap();
        assert!(n > 0, "unexpected EOF reading headers");
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let headers = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, val) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                val.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    while buf.len() < header_end + content_length {
        let n = stream.read(&mut chunk).await.unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    let body = String::from_utf8_lossy(&buf[header_end..header_end + content_length]).into_owned();

    (headers, body)
}

#[test]
fn credential_validation_and_isolated_file_storage() {
    assert!(validate_opencode_key("").is_err());
    assert!(validate_opencode_key("sk-123").is_err());
    assert!(validate_opencode_key("oc_sk_").is_err());
    assert!(validate_opencode_key("oc_sk_line\nbreak").is_err());
    assert!(validate_opencode_key(&format!("oc_sk_{}", "a".repeat(520))).is_err());
    assert_eq!(
        validate_opencode_key("  oc_sk_valid_123  ").unwrap(),
        "oc_sk_valid_123"
    );

    let dir = TempDir::new("creds");
    assert_eq!(read_key_file(&key_file_path(&dir.0)), None);

    write_key_file(&dir.0, "oc_sk_first_key").unwrap();
    let path = key_file_path(&dir.0);
    assert_eq!(read_key_file(&path).as_deref(), Some("oc_sk_first_key"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    write_key_file(&dir.0, "oc_sk_second_key").unwrap();
    assert_eq!(read_key_file(&path).as_deref(), Some("oc_sk_second_key"));

    remove_key_file(&dir.0).unwrap();
    assert_eq!(read_key_file(&path), None);
    remove_key_file(&dir.0).unwrap();
}

#[test]
fn trusted_origin_enforces_opencode_host_in_production() {
    assert!(is_trusted_origin("https://opencode.ai/inference/go", false));
    assert!(!is_trusted_origin("https://evil.example/v1", false));
    assert!(!is_trusted_origin("http://127.0.0.1:8080", false));
    assert!(is_trusted_origin("http://127.0.0.1:8080", true));
}

#[tokio::test]
async fn catalog_filters_text_only_models_and_parses_limits_and_protocols() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let captured_headers = Arc::new(Mutex::new(String::new()));
    let captured_clone = captured_headers.clone();

    let server_base = base_url.clone();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (headers, _) = read_http_request(&mut stream).await;
        *captured_clone.lock().unwrap() = headers;

        let payload = json!({
            "data": [
                {
                    "id": "text-only-model",
                    "name": "Text Only",
                    "modalities": { "input": ["text"], "output": ["text"] },
                    "limit": { "context": 64000, "output": 4096 }
                },
                {
                    "id": "kimi-k2.5",
                    "name": "Kimi K2.5 Vision",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "limit": { "context": 128000, "output": 8192 },
                    "api": { "protocol": "chat-completions", "url": format!("{server_base}/openai/v1") }
                },
                {
                    "id": "minimax-m2.5",
                    "name": "MiniMax Anthropic",
                    "modalities": { "input": ["text", "image/png"], "output": ["text"] },
                    "limit": { "context": 96000, "output": 6000 },
                    "api": { "protocol": "anthropic", "url": format!("{server_base}/anthropic") }
                },
                {
                    "id": "gemini-4-argon",
                    "name": "Gemini 4 Argon",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "limit": { "context": 128000, "output": 8192 },
                    "api": { "npm": "@ai-sdk/google", "url": format!("{server_base}/google/v1beta") }
                },
                {
                    "id": "untrusted-model",
                    "name": "Untrusted Host",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "api": { "protocol": "chat-completions", "url": "https://evil.example/v1" }
                }
            ]
        })
        .to_string();

        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    let models = fetch_vision_models_from(&base_url, "oc_sk_test_key", true)
        .await
        .unwrap();
    server.await.unwrap();

    let headers = captured_headers.lock().unwrap().to_ascii_lowercase();
    assert!(headers.contains("get /v1/models http/1.1"));
    assert!(headers.contains("authorization: bearer oc_sk_test_key"));
    assert!(headers.contains("user-agent: coplayer/"));

    assert_eq!(models.len(), 3);
    assert_eq!(models[0].id, "kimi-k2.5");
    assert_eq!(models[0].protocol, OpenCodeProtocol::ChatCompletions);
    assert_eq!(
        models[0].endpoint_url,
        format!("{base_url}/openai/v1/chat/completions")
    );
    assert_eq!(models[0].context_limit, Some(128_000));
    assert_eq!(models[0].output_limit, Some(8_192));

    assert_eq!(models[1].id, "minimax-m2.5");
    assert_eq!(models[1].protocol, OpenCodeProtocol::Anthropic);
    assert_eq!(
        models[1].endpoint_url,
        format!("{base_url}/anthropic/v1/messages")
    );

    assert_eq!(models[2].id, "gemini-4-argon");
    assert_eq!(models[2].protocol, OpenCodeProtocol::Google);
    assert_eq!(
        models[2].endpoint_url,
        format!("{base_url}/google/v1beta/models/gemini-4-argon:streamGenerateContent?alt=sse")
    );
}

#[tokio::test]
async fn catalog_parses_nested_opencode_api_protocol_maps() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let server_base = base_url.clone();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut stream).await;

        let payload = json!({
            "data": [
                {
                    "id": "gemini-4-argon",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "api": {
                        "generate-content": {
                            "base_url": format!("{server_base}/google/v1beta"),
                            "sdk": { "aisdk": "@ai-sdk/google" }
                        },
                        "interactions": {
                            "base_url": format!("{server_base}/google/v1beta")
                        }
                    }
                },
                {
                    "id": "claude-haiku-5-5",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "api": {
                        "messages": {
                            "base_url": format!("{server_base}/anthropic/v1")
                        }
                    }
                },
                {
                    "id": "gpt-6-luna",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "api": {
                        "responses": {
                            "base_url": format!("{server_base}/openai/v1")
                        }
                    }
                },
                {
                    "id": "kimi-k3",
                    "modalities": { "input": ["text", "image"], "output": ["text"] },
                    "api": {
                        "chat-completions": {
                            "base_url": format!("{server_base}/openai/v1")
                        }
                    }
                }
            ]
        })
        .to_string();

        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    let models = fetch_vision_models_from(&base_url, "oc_sk_nested", true)
        .await
        .unwrap();
    server.await.unwrap();

    assert_eq!(models.len(), 4);
    assert_eq!(models[0].protocol, OpenCodeProtocol::Google);
    assert_eq!(
        models[0].endpoint_url,
        format!("{base_url}/google/v1beta/models/gemini-4-argon:streamGenerateContent?alt=sse")
    );
    assert_eq!(models[1].protocol, OpenCodeProtocol::Anthropic);
    assert_eq!(
        models[1].endpoint_url,
        format!("{base_url}/anthropic/v1/messages")
    );
    assert_eq!(models[2].protocol, OpenCodeProtocol::Responses);
    assert_eq!(
        models[2].endpoint_url,
        format!("{base_url}/openai/v1/responses")
    );
    assert_eq!(models[3].protocol, OpenCodeProtocol::ChatCompletions);
    assert_eq!(
        models[3].endpoint_url,
        format!("{base_url}/openai/v1/chat/completions")
    );
}

#[tokio::test]
async fn chat_completions_streams_fenced_json_verifies_headers_images_and_proposals() {
    let dir = TempDir::new("openai");
    let (request, hist_bytes, cur_bytes) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new((String::new(), String::new())));
    let captured_clone = captured.clone();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (headers, body) = read_http_request(&mut stream).await;
        *captured_clone.lock().unwrap() = (headers, body);

        let full_json = json!({
            "schemaVersion": 1,
            "reply": "O preço do ferro está elevado.",
            "proposals": [{
                "concept": "country",
                "key": "country",
                "label": "País",
                "kind": "observation",
                "certainty": "confirmed",
                "valueType": "text",
                "textValue": "Brasil",
                "numberValue": null,
                "booleanValue": null,
                "listValue": null,
                "unit": null,
                "targetMetric": null,
                "targetDeadline": null,
                "relatedObjectiveKey": null,
                "evidenceSource": "current_image",
                "evidenceId": "att-cur",
                "observedInGameDate": "1836",
                "rationale": "Visível na barra superior."
            }]
        })
        .to_string();
        let fenced = format!("```json\n{full_json}\n```");
        let midpoint = fenced.floor_char_boundary(fenced.len() / 2);
        let part1 = &fenced[..midpoint];
        let part2 = &fenced[midpoint..];

        let sse = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
             data: {}\n\n\
             data: {}\n\n\
             data: {}\n\n\
             data: [DONE]\n\n",
            json!({"choices":[{"delta":{"content": part1}}]}),
            json!({"choices":[{"delta":{"content": part2}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
        );
        stream.write_all(sse.as_bytes()).await.unwrap();
    });

    let state = ProviderState::default();
    let finished = Arc::new(Mutex::new(None::<(String, String, Option<usize>)>));
    let finished_clone = finished.clone();

    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "Base system instructions.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: Some(Box::new(move |analysis| {
            let proposal_count = match &analysis.structured_outcome {
                Some(StructuredParseOutcome::Valid { proposals, .. }) => Some(proposals.len()),
                _ => None,
            };
            *finished_clone.lock().unwrap() = Some((
                analysis.status.clone(),
                analysis.text.clone(),
                proposal_count,
            ));
            Ok(())
        })),
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "kimi-k2.5".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
        inner.completion = job.completion.take();
    }

    let spec = OpenCodeModelSpec {
        id: "kimi-k2.5".into(),
        name: "Kimi K2.5".into(),
        protocol: OpenCodeProtocol::ChatCompletions,
        endpoint_url: format!("http://{addr}/openai/v1/chat/completions"),
        context_limit: Some(128_000),
        output_limit: Some(8_192),
    };

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_secret_123", true)
        .await
        .unwrap();
    server.await.unwrap();

    let (raw_headers, raw_body) = captured.lock().unwrap().clone();
    let lower_headers = raw_headers.to_ascii_lowercase();
    assert!(lower_headers.contains("authorization: bearer oc_sk_secret_123"));
    assert!(lower_headers.contains("user-agent: coplayer/"));
    assert!(lower_headers.contains("x-opencode-session: ses_chat-42"));

    let body_json: Value = serde_json::from_str(&raw_body).unwrap();
    assert_eq!(body_json["model"], "kimi-k2.5");
    assert_eq!(body_json["stream"], true);
    let messages = body_json["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[2]["role"], "assistant");
    assert_eq!(messages[3]["role"], "user");
    assert!(
        messages[1]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .ends_with(&STANDARD.encode(&hist_bytes))
    );
    assert!(
        messages[3]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .ends_with(&STANDARD.encode(&cur_bytes))
    );

    let outcome = finished.lock().unwrap().clone().unwrap();
    assert_eq!(outcome.0, "completed");
    assert_eq!(outcome.1, "O preço do ferro está elevado.");
    assert_eq!(outcome.2, Some(1));
}

#[tokio::test]
async fn anthropic_protocol_encodes_images_and_parses_sse_stream() {
    let dir = TempDir::new("anthropic");
    let (request, _, cur_bytes) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new((String::new(), String::new())));
    let captured_clone = captured.clone();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (headers, body) = read_http_request(&mut stream).await;
        *captured_clone.lock().unwrap() = (headers, body);

        let full_json = json!({
            "schemaVersion": 1,
            "reply": "Resposta via protocolo Anthropic.",
            "proposals": []
        })
        .to_string();

        let sse = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
             event: content_block_delta\n\
             data: {}\n\n\
             event: message_stop\n\
             data: {}\n\n",
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text": full_json}}),
            json!({"type":"message_stop"}),
        );
        stream.write_all(sse.as_bytes()).await.unwrap();
    });

    let state = ProviderState::default();
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "System rules.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: None,
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "minimax-m2.5".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
    }

    let spec = OpenCodeModelSpec {
        id: "minimax-m2.5".into(),
        name: "MiniMax".into(),
        protocol: OpenCodeProtocol::Anthropic,
        endpoint_url: format!("http://{addr}/anthropic/v1/messages"),
        context_limit: Some(96_000),
        output_limit: Some(6_000),
    };

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_anth", true)
        .await
        .unwrap();
    server.await.unwrap();

    let (raw_headers, raw_body) = captured.lock().unwrap().clone();
    assert!(
        raw_headers
            .to_ascii_lowercase()
            .contains("anthropic-version: 2023-06-01")
    );
    let body_json: Value = serde_json::from_str(&raw_body).unwrap();
    assert_eq!(body_json["model"], "minimax-m2.5");
    assert_eq!(body_json["messages"][2]["content"][0]["type"], "image");
    assert_eq!(
        body_json["messages"][2]["content"][0]["source"]["data"],
        STANDARD.encode(&cur_bytes)
    );

    let inner = state.inner.lock().await;
    let analysis = inner.status.analysis.as_ref().unwrap();
    assert_eq!(analysis.status, "completed");
    assert_eq!(analysis.text, "Resposta via protocolo Anthropic.");
}

#[tokio::test]
async fn mid_stream_cancellation_marks_cancelled_and_commits_no_proposals() {
    let dir = TempDir::new("cancel");
    let (request, _, _) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let chunk_sent = Arc::new(Notify::new());
    let chunk_sent_clone = chunk_sent.clone();

    let _server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut stream).await;

        let partial = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
             data: {}\n\n",
            json!({"choices":[{"delta":{"content": r#"{"schemaVersion":1,"reply":"Parcial"#}}]}),
        );
        stream.write_all(partial.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        chunk_sent_clone.notify_one();

        // Hold open until client drops connection.
        tokio::time::sleep(Duration::from_secs(10)).await;
    });

    let state = Arc::new(ProviderState::default());
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "System rules.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: None,
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "kimi-k2.5".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
    }

    let spec = OpenCodeModelSpec {
        id: "kimi-k2.5".into(),
        name: "Kimi".into(),
        protocol: OpenCodeProtocol::ChatCompletions,
        endpoint_url: format!("http://{addr}/v1/chat/completions"),
        context_limit: None,
        output_limit: None,
    };

    let cancel_state = state.clone();
    let cancel_task = tokio::spawn(async move {
        chunk_sent.notified().await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        cancel_state.cancel(Some("msg-2")).await.unwrap();
    });

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_cancel", true)
        .await
        .unwrap();
    cancel_task.await.unwrap();

    let inner = state.inner.lock().await;
    let analysis = inner.status.analysis.as_ref().unwrap();
    assert_eq!(analysis.status, "cancelled");
    assert!(analysis.structured_outcome.is_none());
}

#[tokio::test]
async fn http_401_and_429_produce_distinct_failed_diagnostics_without_fallback() {
    for (code, expected_fragment) in [
        (401, "Chave do OpenCode Go recusada"),
        (429, "Limite de uso da assinatura OpenCode Go atingido"),
    ] {
        let dir = TempDir::new(&format!("http-{code}"));
        let (request, _, _) = sample_request(&dir);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut stream).await;
            let response = format!(
                "HTTP/1.1 {code} Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });

        let state = ProviderState::default();
        let mut job = AnalysisJob {
            request_id: "msg-2".into(),
            input: AnalysisInput::Structured {
                request: Box::new(request),
                output_schema: structured_analysis_schema(),
                image_count: 2,
            },
            instructions: "System rules.".into(),
            retrieval: None,
            on_retrieval: None,
            completion: None,
        };

        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(Analysis {
                request_id: "msg-2".into(),
                status: "starting".into(),
                model: "kimi-k2.5".into(),
                backend: ActiveProviderKind::OpencodeGo,
                scoped_to_chat: true,
                structured: true,
                ..Analysis::default()
            });
        }

        let spec = OpenCodeModelSpec {
            id: "kimi-k2.5".into(),
            name: "Kimi".into(),
            protocol: OpenCodeProtocol::ChatCompletions,
            endpoint_url: format!("http://{addr}/v1/chat/completions"),
            context_limit: None,
            output_limit: None,
        };

        analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_err", true)
            .await
            .unwrap();
        server.await.unwrap();

        let inner = state.inner.lock().await;
        let analysis = inner.status.analysis.as_ref().unwrap();
        assert_eq!(analysis.status, "failed");
        assert!(
            analysis.message.contains(expected_fragment),
            "unexpected message for {code}: {}",
            analysis.message
        );
    }
}

#[tokio::test]
async fn chat_completions_extracts_reasoning_content_and_reasoning_deltas() {
    let dir = TempDir::new("openai-reasoning");
    let (request, _, _) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut stream).await;

        let full_json = json!({
            "schemaVersion": 1,
            "reply": "Conselho final sobre ferro.",
            "proposals": []
        })
        .to_string();

        let sse = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
             data: {}\n\n\
             data: {}\n\n\
             data: {}\n\n\
             data: {}\n\n\
             data: [DONE]\n\n",
            json!({"choices":[{"delta":{"reasoning_content":"Analisando saldo. "}}]}),
            json!({"choices":[{"delta":{"reasoning":"Verificando ferro."}}]}),
            json!({"choices":[{"delta":{"content": full_json}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
        );
        stream.write_all(sse.as_bytes()).await.unwrap();
    });

    let state = ProviderState::default();
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "System rules.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: None,
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "kimi-k2.5".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
    }

    let spec = OpenCodeModelSpec {
        id: "kimi-k2.5".into(),
        name: "Kimi".into(),
        protocol: OpenCodeProtocol::ChatCompletions,
        endpoint_url: format!("http://{addr}/openai/v1/chat/completions"),
        context_limit: None,
        output_limit: None,
    };

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_reason", true)
        .await
        .unwrap();
    server.await.unwrap();

    let inner = state.inner.lock().await;
    let analysis = inner.status.analysis.as_ref().unwrap();
    assert_eq!(analysis.status, "completed");
    assert_eq!(analysis.reasoning, "Analisando saldo. Verificando ferro.");
    assert_eq!(analysis.text, "Conselho final sobre ferro.");
}

#[tokio::test]
async fn anthropic_and_responses_protocols_extract_reasoning_deltas() {
    let full_json = json!({
        "schemaVersion": 1,
        "reply": "Resposta com raciocínio.",
        "proposals": []
    })
    .to_string();

    let cases = [
        (
            "anthropic-reasoning",
            OpenCodeProtocol::Anthropic,
            "/anthropic/v1/messages",
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
                 event: content_block_delta\n\
                 data: {}\n\n\
                 event: content_block_delta\n\
                 data: {}\n\n\
                 event: message_stop\n\
                 data: {}\n\n",
                json!({"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Pensando no mercado."}}),
                json!({"type":"content_block_delta","delta":{"type":"text_delta","text": full_json}}),
                json!({"type":"message_stop"}),
            ),
            "Pensando no mercado.",
        ),
        (
            "responses-reasoning",
            OpenCodeProtocol::Responses,
            "/v1/responses",
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
                 data: {}\n\n\
                 data: {}\n\n\
                 data: {}\n\n\
                 data: {}\n\n",
                json!({"type":"response.reasoning_summary_text.delta","delta":"Resumo do plano. "}),
                json!({"type":"response.reasoning_text.delta","delta":"Detalhe extra."}),
                json!({"type":"response.output_text.delta","delta": full_json}),
                json!({"type":"response.completed"}),
            ),
            "Resumo do plano. Detalhe extra.",
        ),
    ];

    for (tag, protocol, path, sse, expected_reasoning) in cases {
        let dir = TempDir::new(tag);
        let (request, _, _) = sample_request(&dir);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut stream).await;
            stream.write_all(sse.as_bytes()).await.unwrap();
        });

        let state = ProviderState::default();
        let mut job = AnalysisJob {
            request_id: "msg-2".into(),
            input: AnalysisInput::Structured {
                request: Box::new(request),
                output_schema: structured_analysis_schema(),
                image_count: 2,
            },
            instructions: "System rules.".into(),
            retrieval: None,
            on_retrieval: None,
            completion: None,
        };

        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(Analysis {
                request_id: "msg-2".into(),
                status: "starting".into(),
                model: "test-model".into(),
                backend: ActiveProviderKind::OpencodeGo,
                scoped_to_chat: true,
                structured: true,
                ..Analysis::default()
            });
        }

        let spec = OpenCodeModelSpec {
            id: "test-model".into(),
            name: "Test Model".into(),
            protocol,
            endpoint_url: format!("http://{addr}{path}"),
            context_limit: None,
            output_limit: None,
        };

        analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_reason", true)
            .await
            .unwrap();
        server.await.unwrap();

        let inner = state.inner.lock().await;
        let analysis = inner.status.analysis.as_ref().unwrap();
        assert_eq!(analysis.status, "completed");
        assert_eq!(analysis.reasoning, expected_reasoning);
        assert_eq!(analysis.text, "Resposta com raciocínio.");
    }
}

#[tokio::test]
async fn reasoning_stream_caps_at_max_reasoning_bytes_without_failing_response() {
    let dir = TempDir::new("reasoning-cap");
    let (request, _, _) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut stream).await;

        let oversized_reasoning = "é".repeat(MAX_REASONING_BYTES);
        let full_json = json!({
            "schemaVersion": 1,
            "reply": "Resposta concluída normalmente.",
            "proposals": []
        })
        .to_string();

        let sse = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
             data: {}\n\n\
             data: {}\n\n\
             data: {}\n\n\
             data: [DONE]\n\n",
            json!({"choices":[{"delta":{"reasoning_content": oversized_reasoning}}]}),
            json!({"choices":[{"delta":{"content": full_json}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
        );
        stream.write_all(sse.as_bytes()).await.unwrap();
    });

    let state = ProviderState::default();
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "System rules.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: None,
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "kimi-k2.5".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
    }

    let spec = OpenCodeModelSpec {
        id: "kimi-k2.5".into(),
        name: "Kimi".into(),
        protocol: OpenCodeProtocol::ChatCompletions,
        endpoint_url: format!("http://{addr}/openai/v1/chat/completions"),
        context_limit: None,
        output_limit: None,
    };

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_cap", true)
        .await
        .unwrap();
    server.await.unwrap();

    let inner = state.inner.lock().await;
    let analysis = inner.status.analysis.as_ref().unwrap();
    assert_eq!(analysis.status, "completed");
    assert_eq!(analysis.text, "Resposta concluída normalmente.");
    assert!(analysis.reasoning.len() <= MAX_REASONING_BYTES);
    assert!(analysis.reasoning.len() >= MAX_REASONING_BYTES - 2);
}

#[tokio::test]
async fn google_protocol_sends_include_thoughts_and_parses_thought_and_finish_chunks() {
    let dir = TempDir::new("google-thoughts");
    let (request, _, cur_bytes) = sample_request(&dir);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new((String::new(), String::new())));
    let captured_clone = captured.clone();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let (headers, body) = read_http_request(&mut stream).await;
        *captured_clone.lock().unwrap() = (headers, body);

        let full_json = json!({
            "schemaVersion": 1,
            "reply": "Resposta via protocolo Google.",
            "proposals": []
        })
        .to_string();
        let split = full_json.floor_char_boundary(full_json.len() / 2);
        let part1 = &full_json[..split];
        let part2 = &full_json[split..];

        let sse = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
             data: {}\n\n\
             data: {}\n\n\
             data: {}\n\n",
            json!({
                "candidates": [{
                    "content": {
                        "role": "model",
                        "parts": [{ "text": "Resumo do pensamento.", "thought": true }]
                    }
                }]
            }),
            json!({
                "candidates": [{
                    "content": {
                        "role": "model",
                        "parts": [{ "text": part1 }]
                    }
                }]
            }),
            json!({
                "candidates": [{
                    "content": {
                        "role": "model",
                        "parts": [{ "text": part2 }]
                    },
                    "finishReason": "STOP"
                }]
            }),
        );
        stream.write_all(sse.as_bytes()).await.unwrap();
    });

    let state = ProviderState::default();
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: "System rules.".into(),
        retrieval: None,
        on_retrieval: None,
        completion: None,
    };

    {
        let mut inner = state.inner.lock().await;
        inner.status.analysis = Some(Analysis {
            request_id: "msg-2".into(),
            status: "starting".into(),
            model: "gemini-4-argon".into(),
            backend: ActiveProviderKind::OpencodeGo,
            scoped_to_chat: true,
            structured: true,
            ..Analysis::default()
        });
    }

    let spec = OpenCodeModelSpec {
        id: "gemini-4-argon".into(),
        name: "Gemini 4 Argon".into(),
        protocol: OpenCodeProtocol::Google,
        endpoint_url: format!(
            "http://{addr}/google/v1beta/models/gemini-4-argon:streamGenerateContent?alt=sse"
        ),
        context_limit: Some(128_000),
        output_limit: Some(8_192),
    };

    analyze_opencode_inner(&state, 0, &mut job, &spec, "oc_sk_google", true)
        .await
        .unwrap();
    server.await.unwrap();

    let (raw_headers, raw_body) = captured.lock().unwrap().clone();
    let lower_headers = raw_headers.to_ascii_lowercase();
    assert!(lower_headers.contains("authorization: bearer oc_sk_google"));
    assert!(lower_headers.contains("x-goog-api-key: oc_sk_google"));

    let body_json: Value = serde_json::from_str(&raw_body).unwrap();
    assert_eq!(
        body_json["generationConfig"]["thinkingConfig"]["includeThoughts"],
        true
    );
    assert!(
        body_json["systemInstruction"]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("System rules.")
    );
    assert_eq!(
        body_json["contents"][2]["parts"][1]["inlineData"]["data"],
        STANDARD.encode(&cur_bytes)
    );

    let inner = state.inner.lock().await;
    let analysis = inner.status.analysis.as_ref().unwrap();
    assert_eq!(analysis.status, "completed");
    assert_eq!(analysis.reasoning, "Resumo do pensamento.");
    assert_eq!(analysis.text, "Resposta via protocolo Google.");
}

#[tokio::test]
async fn hidden_planning_stream_uses_only_selected_images_across_protocols() {
    use crate::provider::planning::PlannerInput;
    use OpenCodeProtocol::*;

    let dir = TempDir::new("planner");
    let (request, _, bytes) = sample_request(&dir);
    let image = &request.current.attachments[0];
    let plan = r#"{"labels":["Essência"]}"#;
    for (protocol, image_pointer, delta, finish) in [
        (
            ChatCompletions,
            "/messages/1/content/1/image_url/url",
            json!({"choices":[{"delta":{"content":plan}}]}),
            "[DONE]",
        ),
        (
            Anthropic,
            "/messages/0/content/1/source/data",
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text":plan}}),
            r#"{"type":"message_stop"}"#,
        ),
        (
            Responses,
            "/input/0/content/1/image_url",
            json!({"type":"response.output_text.delta","delta":plan}),
            r#"{"type":"response.completed"}"#,
        ),
        (
            Google,
            "/contents/0/parts/1/inlineData/data",
            json!({"candidates":[{"content":{"parts":[{"thought":true,"text":"ignore"},{"text":plan}]}}]}),
            r#"{"candidates":[{"finishReason":"STOP"}]}"#,
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model = OpenCodeModelSpec {
            id: "vision".into(),
            name: "Vision".into(),
            protocol,
            endpoint_url: format!("http://{}", listener.local_addr().unwrap()),
            context_limit: None,
            output_limit: None,
        };
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut socket).await;
            let stream = format!("data: {delta}\r\n\r\ndata: {finish}\n\n");
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{stream}",
                stream.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();

            (headers, serde_json::from_str::<Value>(&body).unwrap())
        });
        let input = PlannerInput {
            instructions: "planner only".into(),
            text: "escolha".into(),
            images: vec![(image.path.clone(), image.mime.clone())],
            schema: json!({}),
        };
        let output = super::client::planner::infer(
            &reqwest::Client::new(),
            &model,
            "test-only",
            "chat",
            input,
        )
        .await;
        let (headers, body) = server.await.unwrap();

        assert_eq!(output.as_deref(), Some(plan));
        assert!(
            headers
                .to_lowercase()
                .contains("x-opencode-session: ses_chat")
        );
        assert!(
            body.pointer(image_pointer)
                .unwrap()
                .as_str()
                .unwrap()
                .ends_with(&STANDARD.encode(&bytes))
        );
        assert!(!body.to_string().contains(image.path.to_str().unwrap()));
        assert!(body.get("tools").is_none());
    }
}

#[tokio::test]
async fn contextual_routing_prefers_current_images_and_keeps_the_plan_private() {
    use crate::knowledge::{KnowledgeSettings, RetrievalPlan};
    use crate::provider::planning::prepare_enabled as prepare;
    let dir = TempDir::new("planner-routing");
    let (mut request, _, _) = sample_request(&dir);
    request.current.text = "Em qual dessas opções devo focar?".into();
    request.configuration.game_version = "1.0.1.2.2".into();
    request.configuration.active_dlcs.clear();
    request.history[0].configuration = request.configuration.clone();
    let state = ProviderState::default();
    state.inner.lock().await.status.analysis = Some(Analysis {
        status: "starting".into(),
        request_id: "msg-2".into(),
        structured: true,
        ..Analysis::default()
    });
    let plan = RetrievalPlan {
        campaign_id: request.campaign_id.clone(),
        game_id: Some("poe2".into()),
        game_version: request.configuration.game_version.clone(),
        player_text: request.current.text.clone(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: "http://127.0.0.1:8000".into(),
        },
        active_dlcs: vec![],
        no_dlcs_confirmed: true,
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
    };
    let mut job = AnalysisJob {
        request_id: "msg-2".into(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count: 2,
        },
        instructions: String::new(),
        retrieval: Some(plan),
        on_retrieval: None,
        completion: None,
    };
    prepare(&state, 0, &mut job, async |input| {
        assert_eq!(input.images.len(), 1);
        assert!(input.images[0].0.ends_with("cur.png"));
        assert!(!input.text.contains("Resumo anterior"));
        Some(
            json!({"intent":"recommend","screen":"atlas","source":"current_image","missing":"goal",
            "topics":[3,4,5,6,7,8,9,10],"comparison_groups":[[0],[1],[2],[3],[4],[5],[6],[7]]})
            .to_string(),
        )
    })
    .await;
    assert!(job.retrieval.as_ref().unwrap().planned.is_some());
    assert!(
        state
            .inner
            .lock()
            .await
            .status
            .analysis
            .as_ref()
            .unwrap()
            .text
            .is_empty()
    );

    let retrieval = job.retrieval.as_mut().unwrap();
    retrieval.planned = None;
    retrieval.settings.enabled = false;
    prepare(&state, 0, &mut job, async |_| panic!("disabled KB")).await;

    let retrieval = job.retrieval.as_mut().unwrap();
    retrieval.settings.enabled = true;
    retrieval.player_text = "Como funciona Greater Essence of Electricity?".into();
    prepare(&state, 0, &mut job, async |_| panic!("direct query")).await;

    let AnalysisInput::Structured { request, .. } = &mut job.input else {
        unreachable!()
    };
    request.current.attachments.clear();
    request.current.text = "E se eu quiser vender?".into();
    job.retrieval.as_mut().unwrap().player_text = request.current.text.clone();
    prepare(&state, 0, &mut job, async |input| {
        assert!(input.text.contains("Resumo anterior"));
        assert!(input.images[0].0.ends_with("hist.png"));
        Some("invalid".into())
    })
    .await;
    assert!(job.retrieval.unwrap().planned.is_none());
    assert!(job.instructions.contains("visible facts"));
}
