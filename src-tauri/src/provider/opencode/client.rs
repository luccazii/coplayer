//! Direct HTTPS / SSE inference client for OpenCode Go.
use super::catalog::{
    OpenCodeModelSpec, OpenCodeProtocol, is_trusted_origin, map_http_error, user_agent,
};
use crate::knowledge::client::ApprovedEvidence;
use crate::memory::AnalysisRequest;
use crate::provider::{
    AnalysisInput, AnalysisJob, ProviderState,
    analysis::wait_for_cancel,
    protocol::{MAX_REASONING_BYTES, MAX_RESPONSE_BYTES},
    structured::{
        StructuredParseOutcome, build_current_request_block, build_historical_player_block,
        extract_streaming_reply, parse_structured_output,
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

fn structured_json_output_appendix(locale: crate::i18n::Locale) -> String {
    let reply_language = locale.ai_reply_language();

    format!(
        "\
Output format requirement (mandatory):
Return ONLY a single raw JSON object without markdown code fences or prose outside the JSON.
The JSON object must have exactly these top-level keys, emitted in this exact order (\"schemaVersion\", then \"reply\", then \"citations\", then \"proposals\") so \"reply\" streams as early as possible:
- \"schemaVersion\": 1
- \"reply\": string (your full {reply_language} advisory response in Markdown; do not print raw bracketed citation IDs like [note:1] in the prose)
- \"citations\": array of exact `citationId` strings from `knowledgeBaseEvidence` that were actually used in your answer (empty [] if none were used or no evidence was attached)
- \"proposals\": array of campaign memory proposal objects (may be empty []).
Each proposal object in \"proposals\" must include:
\"concept\" (\"country\"|\"in_game_date\"|\"objective\"|\"priority_order\"|\"goal_target\"|\"decision\"|\"open_question\"|\"indicator\"), \
\"key\", \"label\", \"kind\" (\"statement\"|\"observation\"|\"inference\"|\"suggestion\"), \
\"certainty\" (\"confirmed\"|\"uncertain\"|\"hypothetical\"|\"conflict\"), \
\"valueType\" (\"text\"|\"number\"|\"boolean\"|\"list\"), \
\"textValue\" (string|null), \"numberValue\" (number|null), \"booleanValue\" (boolean|null), \"listValue\" (string[]|null), \
\"unit\" (string|null), \"targetMetric\" (string|null), \"targetDeadline\" (string|null), \"relatedObjectiveKey\" (string|null), \
\"evidenceSource\" (\"current_message\"|\"current_image\"|\"historical_message\"|\"historical_image\"), \
\"evidenceId\" (string), \"observedInGameDate\" (string|null), \"rationale\" (string)."
    )
}

fn encode_base64_image(path: &std::path::Path) -> Result<String, String> {
    let bytes = crate::storage::read_image(path)?;

    Ok(STANDARD.encode(bytes))
}

fn build_chat_completions_body(
    model: &OpenCodeModelSpec,
    system_instructions: &str,
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Result<Value, String> {
    let mut messages = vec![json!({
        "role": "system",
        "content": system_instructions,
    })];

    for exchange in &request.history {
        let player_block = build_historical_player_block(&request.game, exchange);
        let mut content = vec![json!({
            "type": "text",
            "text": player_block.to_string(),
        })];

        for img in &exchange.attachments {
            let encoded = encode_base64_image(&img.path)?;
            content.push(json!({
                "type": "image_url",
                "image_url": {
                    "url": format!("data:{};base64,{encoded}", img.mime),
                },
            }));
        }

        messages.push(json!({
            "role": "user",
            "content": content,
        }));
        messages.push(json!({
            "role": "assistant",
            "content": exchange.assistant_reply,
        }));
    }

    let current_block = build_current_request_block(request, evidence);
    let mut current_content = vec![json!({
        "type": "text",
        "text": current_block.to_string(),
    })];

    for img in &request.current.attachments {
        let encoded = encode_base64_image(&img.path)?;
        current_content.push(json!({
            "type": "image_url",
            "image_url": {
                "url": format!("data:{};base64,{encoded}", img.mime),
            },
        }));
    }

    messages.push(json!({
        "role": "user",
        "content": current_content,
    }));

    Ok(json!({
        "model": model.id,
        "stream": true,
        "messages": messages,
    }))
}

fn build_anthropic_body(
    model: &OpenCodeModelSpec,
    system_instructions: &str,
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Result<Value, String> {
    let mut messages = Vec::new();

    for exchange in &request.history {
        let mut content = Vec::new();
        for img in &exchange.attachments {
            let encoded = encode_base64_image(&img.path)?;
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.mime,
                    "data": encoded,
                },
            }));
        }

        let player_block = build_historical_player_block(&request.game, exchange);
        content.push(json!({
            "type": "text",
            "text": player_block.to_string(),
        }));

        messages.push(json!({
            "role": "user",
            "content": content,
        }));
        messages.push(json!({
            "role": "assistant",
            "content": exchange.assistant_reply,
        }));
    }

    let mut current_content = Vec::new();
    for img in &request.current.attachments {
        let encoded = encode_base64_image(&img.path)?;
        current_content.push(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": img.mime,
                "data": encoded,
            },
        }));
    }

    let current_block = build_current_request_block(request, evidence);
    current_content.push(json!({
        "type": "text",
        "text": current_block.to_string(),
    }));

    messages.push(json!({
        "role": "user",
        "content": current_content,
    }));

    let max_tokens = model.output_limit.unwrap_or(4_096).clamp(1_024, 8_192);

    Ok(json!({
        "model": model.id,
        "system": system_instructions,
        "max_tokens": max_tokens,
        "stream": true,
        "messages": messages,
    }))
}

fn build_responses_body(
    model: &OpenCodeModelSpec,
    system_instructions: &str,
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Result<Value, String> {
    let mut input = Vec::new();

    for exchange in &request.history {
        let player_block = build_historical_player_block(&request.game, exchange);
        let mut content = vec![json!({
            "type": "input_text",
            "text": player_block.to_string(),
        })];

        for img in &exchange.attachments {
            let encoded = encode_base64_image(&img.path)?;
            content.push(json!({
                "type": "input_image",
                "image_url": format!("data:{};base64,{encoded}", img.mime),
            }));
        }

        input.push(json!({
            "role": "user",
            "content": content,
        }));
        input.push(json!({
            "role": "assistant",
            "content": [{
                "type": "output_text",
                "text": exchange.assistant_reply,
            }],
        }));
    }

    let current_block = build_current_request_block(request, evidence);
    let mut current_content = vec![json!({
        "type": "input_text",
        "text": current_block.to_string(),
    })];

    for img in &request.current.attachments {
        let encoded = encode_base64_image(&img.path)?;
        current_content.push(json!({
            "type": "input_image",
            "image_url": format!("data:{};base64,{encoded}", img.mime),
        }));
    }

    input.push(json!({
        "role": "user",
        "content": current_content,
    }));

    Ok(json!({
        "model": model.id,
        "instructions": system_instructions,
        "stream": true,
        "input": input,
    }))
}

fn build_google_body(
    system_instructions: &str,
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
) -> Result<Value, String> {
    let mut contents = Vec::new();

    for exchange in &request.history {
        let player_block = build_historical_player_block(&request.game, exchange);
        let mut parts = vec![json!({
            "text": player_block.to_string(),
        })];

        for img in &exchange.attachments {
            let encoded = encode_base64_image(&img.path)?;
            parts.push(json!({
                "inlineData": {
                    "mimeType": img.mime,
                    "data": encoded,
                },
            }));
        }

        contents.push(json!({
            "role": "user",
            "parts": parts,
        }));
        contents.push(json!({
            "role": "model",
            "parts": [{
                "text": exchange.assistant_reply,
            }],
        }));
    }

    let current_block = build_current_request_block(request, evidence);
    let mut current_parts = vec![json!({
        "text": current_block.to_string(),
    })];

    for img in &request.current.attachments {
        let encoded = encode_base64_image(&img.path)?;
        current_parts.push(json!({
            "inlineData": {
                "mimeType": img.mime,
                "data": encoded,
            },
        }));
    }

    contents.push(json!({
        "role": "user",
        "parts": current_parts,
    }));

    Ok(json!({
        "systemInstruction": {
            "parts": [{
                "text": system_instructions,
            }],
        },
        "contents": contents,
        "generationConfig": {
            "thinkingConfig": {
                "includeThoughts": true,
            },
        },
    }))
}

enum SseEventOutcome {
    Delta {
        text: Option<String>,
        reasoning: Option<String>,
        finished: bool,
    },
    Done,
    FinishReason,
    Error(String),
    Ignore,
}

fn append_bounded_reasoning(reasoning: &mut String, delta: &str) {
    let remaining = MAX_REASONING_BYTES.saturating_sub(reasoning.len());
    if remaining == 0 {
        return;
    }

    let end = delta.floor_char_boundary(remaining.min(delta.len()));
    reasoning.push_str(&delta[..end]);
}

fn parse_sse_data(protocol: OpenCodeProtocol, data: &str) -> SseEventOutcome {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return SseEventOutcome::Ignore;
    }

    if trimmed == "[DONE]" {
        return SseEventOutcome::Done;
    }

    let Ok(payload) = serde_json::from_str::<Value>(trimmed) else {
        return SseEventOutcome::Ignore;
    };

    if let Some(error_msg) = payload
        .pointer("/error/message")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return SseEventOutcome::Error(format!("OpenCode Go informou um erro: {error_msg}"));
    }

    match protocol {
        OpenCodeProtocol::ChatCompletions => {
            if let Some(delta) = payload
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                return SseEventOutcome::Delta {
                    text: Some(delta.to_string()),
                    reasoning: None,
                    finished: false,
                };
            }

            if let Some(reasoning) = payload
                .pointer("/choices/0/delta/reasoning_content")
                .or_else(|| payload.pointer("/choices/0/delta/reasoning"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                return SseEventOutcome::Delta {
                    text: None,
                    reasoning: Some(reasoning.to_string()),
                    finished: false,
                };
            }

            if payload
                .pointer("/choices/0/finish_reason")
                .is_some_and(|v| !v.is_null())
            {
                return SseEventOutcome::FinishReason;
            }

            SseEventOutcome::Ignore
        }
        OpenCodeProtocol::Anthropic => match payload.get("type").and_then(Value::as_str) {
            Some("content_block_delta") => {
                let delta_type = payload.pointer("/delta/type").and_then(Value::as_str);
                if delta_type == Some("text_delta")
                    && let Some(text) = payload
                        .pointer("/delta/text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    return SseEventOutcome::Delta {
                        text: Some(text.to_string()),
                        reasoning: None,
                        finished: false,
                    };
                }

                if delta_type == Some("thinking_delta")
                    && let Some(thinking) = payload
                        .pointer("/delta/thinking")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    return SseEventOutcome::Delta {
                        text: None,
                        reasoning: Some(thinking.to_string()),
                        finished: false,
                    };
                }

                SseEventOutcome::Ignore
            }
            Some("message_delta") => {
                if payload
                    .pointer("/delta/stop_reason")
                    .is_some_and(|v| !v.is_null())
                {
                    return SseEventOutcome::FinishReason;
                }

                SseEventOutcome::Ignore
            }
            Some("message_stop") => SseEventOutcome::Done,
            Some("error") => SseEventOutcome::Error(
                "OpenCode Go informou um erro durante o streaming da resposta.".into(),
            ),
            _ => SseEventOutcome::Ignore,
        },
        OpenCodeProtocol::Responses => match payload.get("type").and_then(Value::as_str) {
            Some("response.output_text.delta") => {
                if let Some(delta) = payload
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return SseEventOutcome::Delta {
                        text: Some(delta.to_string()),
                        reasoning: None,
                        finished: false,
                    };
                }

                SseEventOutcome::Ignore
            }
            Some("response.reasoning_summary_text.delta" | "response.reasoning_text.delta") => {
                if let Some(delta) = payload
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return SseEventOutcome::Delta {
                        text: None,
                        reasoning: Some(delta.to_string()),
                        finished: false,
                    };
                }

                SseEventOutcome::Ignore
            }
            Some("response.completed") => SseEventOutcome::Done,
            Some("response.failed") => {
                SseEventOutcome::Error("OpenCode Go informou falha ao concluir a resposta.".into())
            }
            _ => SseEventOutcome::Ignore,
        },
        OpenCodeProtocol::Google => {
            let mut text = String::new();
            let mut reasoning = String::new();

            if let Some(parts) = payload
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
            {
                for part in parts {
                    let Some(chunk) = part
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };

                    if part.get("thought").and_then(Value::as_bool) == Some(true) {
                        reasoning.push_str(chunk);
                    } else {
                        text.push_str(chunk);
                    }
                }
            }

            let finished = payload
                .pointer("/candidates/0/finishReason")
                .is_some_and(|v| !v.is_null());

            if !text.is_empty() || !reasoning.is_empty() {
                return SseEventOutcome::Delta {
                    text: (!text.is_empty()).then_some(text),
                    reasoning: (!reasoning.is_empty()).then_some(reasoning),
                    finished,
                };
            }

            if finished {
                return SseEventOutcome::FinishReason;
            }

            SseEventOutcome::Ignore
        }
    }
}

async fn fail_and_finish(state: &ProviderState, epoch: u64, message: &str) {
    let mut inner = state.inner.lock().await;
    if inner.epoch != epoch {
        return;
    }

    if let Some(analysis) = inner
        .status
        .analysis
        .as_mut()
        .filter(|analysis| analysis.active())
    {
        analysis.structured_outcome = None;
        analysis.fail(message);
    }
    inner.finish_analysis();
}

async fn cancel_and_finish(state: &ProviderState, epoch: u64, message: &str) {
    let mut inner = state.inner.lock().await;
    if inner.epoch != epoch {
        return;
    }

    if let Some(analysis) = inner
        .status
        .analysis
        .as_mut()
        .filter(|analysis| analysis.active())
    {
        analysis.structured_outcome = None;
        analysis.clear_pending_citations();
        analysis.status = "cancelled".into();
        analysis.message = message.into();
    }
    inner.finish_analysis();
}

pub(super) mod planner;

fn inference_request(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    body: &Value,
) -> reqwest::RequestBuilder {
    let mut req = client
        .post(&model.endpoint_url)
        .bearer_auth(api_key)
        .header("Accept", "text/event-stream")
        .header("x-opencode-session", format!("ses_{chat_id}"))
        .json(body);

    if model.protocol == OpenCodeProtocol::Anthropic {
        req = req.header("anthropic-version", "2023-06-01");
    } else if model.protocol == OpenCodeProtocol::Google {
        req = req.header("x-goog-api-key", api_key);
    }

    req
}

pub(crate) async fn analyze_opencode_inner(
    state: &ProviderState,
    epoch: u64,
    job: &mut AnalysisJob,
    model: &OpenCodeModelSpec,
    api_key: &str,
    allow_loopback: bool,
) -> Result<(), String> {
    if !is_trusted_origin(&model.endpoint_url, allow_loopback) {
        fail_and_finish(state, epoch, "Endpoint do OpenCode Go não confiável.").await;
        return Ok(());
    }

    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(user_agent())
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            fail_and_finish(
                state,
                epoch,
                "Falha ao inicializar cliente HTTPS para o OpenCode Go.",
            )
            .await;
            return Ok(());
        }
    };

    let chat = match &job.input {
        AnalysisInput::Structured { request, .. } => request.chat_id.clone(),
        _ => String::new(),
    };
    let adapter_mode = crate::provider::planning::retrieval_adapter_mode(
        crate::provider::ActiveProviderKind::OpencodeGo,
    );
    let Some(retrieved_evidence) =
        crate::provider::planning::orchestrate_retrieval(state, epoch, job, None, |input| {
            let client = client.clone();
            let model = model.clone();
            let api_key = api_key.to_string();
            let chat = chat.clone();
            async move {
                match adapter_mode {
                    crate::provider::planning::RetrievalAdapterMode::ConstrainedToolCall => {
                        planner::infer_with_fallback(&client, &model, &api_key, &chat, input).await
                    }
                    crate::provider::planning::RetrievalAdapterMode::StructuredPlan => {
                        planner::infer(&client, &model, &api_key, &chat, input).await
                    }
                }
            }
        })
        .await?
    else {
        return Ok(());
    };

    let AnalysisInput::Structured { request, .. } = &job.input else {
        fail_and_finish(
            state,
            epoch,
            "OpenCode Go aceita apenas análises estruturadas de campanha.",
        )
        .await;
        return Ok(());
    };

    let appendix = structured_json_output_appendix(crate::i18n::current());
    let system_instructions = format!("{}\n\n{appendix}", job.instructions);

    let body = match model.protocol {
        OpenCodeProtocol::ChatCompletions => build_chat_completions_body(
            model,
            &system_instructions,
            request,
            retrieved_evidence.as_ref(),
        ),
        OpenCodeProtocol::Anthropic => build_anthropic_body(
            model,
            &system_instructions,
            request,
            retrieved_evidence.as_ref(),
        ),
        OpenCodeProtocol::Responses => build_responses_body(
            model,
            &system_instructions,
            request,
            retrieved_evidence.as_ref(),
        ),
        OpenCodeProtocol::Google => {
            build_google_body(&system_instructions, request, retrieved_evidence.as_ref())
        }
    };
    let body = match body {
        Ok(value) => value,
        Err(error) => {
            fail_and_finish(state, epoch, &error).await;
            return Ok(());
        }
    };

    {
        let mut inner = state.inner.lock().await;
        if inner.epoch != epoch {
            return Ok(());
        }

        let Some(analysis) = inner.status.analysis.as_mut() else {
            return Ok(());
        };
        if analysis.cancel_requested {
            analysis.status = "cancelled".into();
            analysis.message = "Cancelado antes do envio ao modelo.".into();
            inner.finish_analysis();
            return Ok(());
        }

        analysis.status = "running".into();
        analysis.message = "Análise em andamento pela assinatura OpenCode Go.".into();
    }

    let req = inference_request(&client, model, api_key, &chat, &body);

    let mut response = tokio::select! {
        biased;
        () = wait_for_cancel(state, epoch) => {
            cancel_and_finish(state, epoch, "Cancelado antes do envio ao modelo.").await;
            return Ok(());
        }
        result = async {
            crate::provider::analysis::trace_model_dispatch(crate::provider::ActiveProviderKind::OpencodeGo);

            req.send().await
        } => match result {
            Ok(resp) => resp,
            Err(err) => {
                let message = if err.is_timeout() {
                    "Tempo esgotado ao conectar ao OpenCode Go."
                } else {
                    "Não foi possível conectar ao OpenCode Go. Verifique sua conexão."
                };
                fail_and_finish(state, epoch, message).await;
                return Ok(());
            }
        }
    };

    let status = response.status();
    if !status.is_success() {
        let message = map_http_error(status, "análise");
        fail_and_finish(state, epoch, &message).await;
        return Ok(());
    }

    let mut pending_bytes: Vec<u8> = Vec::new();
    let mut stream_done = false;
    let mut saw_finish = false;

    loop {
        let next_chunk = tokio::select! {
            biased;
            () = wait_for_cancel(state, epoch) => {
                drop(response);
                cancel_and_finish(
                    state,
                    epoch,
                    "Análise interrompida; conteúdo parcial não é uma conclusão.",
                )
                .await;
                return Ok(());
            }
            chunk = response.chunk() => chunk,
        };

        let chunk = match next_chunk {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break,
            Err(_) => {
                fail_and_finish(
                    state,
                    epoch,
                    "Falha de rede durante o streaming do OpenCode Go.",
                )
                .await;
                return Ok(());
            }
        };

        pending_bytes.extend_from_slice(&chunk);

        while let Some(newline_pos) = pending_bytes.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = pending_bytes.drain(..=newline_pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim_end_matches(&['\r', '\n'][..]);

            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };

            match parse_sse_data(model.protocol, data) {
                SseEventOutcome::Delta {
                    text,
                    reasoning,
                    finished,
                } => {
                    let mut inner = state.inner.lock().await;
                    if inner.epoch != epoch {
                        return Ok(());
                    }

                    let Some(analysis) = inner
                        .status
                        .analysis
                        .as_mut()
                        .filter(|analysis| analysis.active())
                    else {
                        return Ok(());
                    };

                    if let Some(reasoning_delta) = reasoning {
                        append_bounded_reasoning(&mut analysis.reasoning, &reasoning_delta);
                    }

                    if let Some(delta) = text {
                        if analysis.raw_text.len().saturating_add(delta.len()) > MAX_RESPONSE_BYTES
                        {
                            analysis.structured_outcome = None;
                            analysis
                                .fail("Resposta do OpenCode Go excedeu o limite máximo suportado.");
                            inner.finish_analysis();
                            return Ok(());
                        }

                        analysis.raw_text.push_str(&delta);
                        analysis.text = extract_streaming_reply(&analysis.raw_text);
                    }

                    if finished {
                        saw_finish = true;
                    }
                }
                SseEventOutcome::FinishReason => {
                    saw_finish = true;
                }
                SseEventOutcome::Done => {
                    stream_done = true;
                }
                SseEventOutcome::Error(error_message) => {
                    fail_and_finish(state, epoch, &error_message).await;
                    return Ok(());
                }
                SseEventOutcome::Ignore => {}
            }
        }

        if stream_done {
            break;
        }
    }

    if !pending_bytes.is_empty() && !stream_done {
        let trailing = String::from_utf8_lossy(&pending_bytes);
        if let Some(data) = trailing.trim().strip_prefix("data:")
            && matches!(
                parse_sse_data(model.protocol, data),
                SseEventOutcome::Done | SseEventOutcome::FinishReason
            )
        {
            stream_done = true;
        }
    }

    let mut inner = state.inner.lock().await;
    if inner.epoch != epoch {
        return Ok(());
    }

    let Some(analysis) = inner
        .status
        .analysis
        .as_mut()
        .filter(|analysis| analysis.active())
    else {
        return Ok(());
    };

    if analysis.cancel_requested {
        analysis.structured_outcome = None;
        analysis.clear_pending_citations();
        analysis.status = "cancelled".into();
        analysis.message = "Análise interrompida; conteúdo parcial não é uma conclusão.".into();
        inner.finish_analysis();
        return Ok(());
    }

    if (!stream_done && !saw_finish) || analysis.raw_text.trim().is_empty() {
        analysis.structured_outcome = None;
        analysis.fail("A conexão com o OpenCode Go foi encerrada antes da conclusão da resposta.");
        inner.finish_analysis();
        return Ok(());
    }

    match parse_structured_output(&analysis.raw_text) {
        StructuredParseOutcome::Valid {
            reply,
            citations,
            citations_malformed,
            proposals,
        } => {
            analysis.text = reply.clone();
            analysis.finalize_citations(&citations, citations_malformed);
            analysis.structured_outcome = Some(StructuredParseOutcome::Valid {
                reply,
                citations,
                citations_malformed,
                proposals,
            });
            analysis.status = "completed".into();
            analysis.message = "Resposta concluída pela assinatura OpenCode Go.".into();
        }
        StructuredParseOutcome::MalformedProposals {
            reply,
            citations,
            citations_malformed,
            reason,
        } => {
            analysis.text = reply.clone();
            analysis.finalize_citations(&citations, citations_malformed);
            analysis.structured_outcome = Some(StructuredParseOutcome::MalformedProposals {
                reply,
                citations,
                citations_malformed,
                reason,
            });
            analysis.status = "completed".into();
            analysis.message = "Resposta concluída pela assinatura OpenCode Go. Memória da campanha mantida sem alterações (propostas inválidas descartadas).".into();
        }
        StructuredParseOutcome::InvalidOutput(err) => {
            analysis.structured_outcome = None;
            analysis.fail(&err);
        }
    }

    inner.finish_analysis();

    Ok(())
}
