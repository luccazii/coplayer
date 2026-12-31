//! Keep the planning stream separate from the player-facing answer and memory updates.
use super::{
    OpenCodeModelSpec, OpenCodeProtocol, SseEventOutcome, encode_base64_image, inference_request,
    parse_sse_data,
};
use crate::provider::{ActiveProviderKind, analysis::trace_model_dispatch, planning::PlannerInput};
use serde_json::{Value, json};

const MAX_STREAM_BYTES: usize = 256 * 1024;
const MAX_PLAN_BYTES: usize = 16 * 1024;
pub(crate) const RULES_TOOL_NAME: &str = "search_game_rules";

#[derive(Debug, PartialEq, Eq)]
pub(in crate::provider::opencode) enum ToolInferOutcome {
    Arguments(String),
    Unsupported,
    Failed,
}

fn encode_parts(model: &OpenCodeModelSpec, input: &PlannerInput) -> Option<Vec<Value>> {
    use OpenCodeProtocol::*;

    let mut parts = vec![match model.protocol {
        Responses => json!({"type":"input_text","text":input.text}),
        Google => json!({"text":input.text}),
        _ => json!({"type":"text","text":input.text}),
    }];

    for (path, mime) in &input.images {
        let data = encode_base64_image(path).ok()?;
        parts.push(match model.protocol {
            ChatCompletions => {
                json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{data}")}})
            }
            Anthropic => {
                json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
            }
            Responses => {
                json!({"type":"input_image","image_url":format!("data:{mime};base64,{data}")})
            }
            Google => json!({"inlineData":{"mimeType":mime,"data":data}}),
        });
    }

    Some(parts)
}

fn body(model: &OpenCodeModelSpec, input: &PlannerInput) -> Option<Value> {
    use OpenCodeProtocol::*;

    let parts = encode_parts(model, input)?;
    let limit = model.output_limit.unwrap_or(1536).min(1536);

    Some(match model.protocol {
        ChatCompletions => json!({
            "model":model.id, "stream":true, "max_tokens":limit,
            "messages":[{"role":"system","content":input.instructions},{"role":"user","content":parts}]
        }),
        Anthropic => json!({
            "model":model.id, "stream":true, "max_tokens":limit, "system":input.instructions,
            "messages":[{"role":"user","content":parts}]
        }),
        Responses => json!({
            "model":model.id, "stream":true, "max_output_tokens":limit, "instructions":input.instructions,
            "input":[{"role":"user","content":parts}]
        }),
        Google => json!({
            "systemInstruction":{"parts":[{"text":input.instructions}]},
            "contents":[{"role":"user","parts":parts}],
            "generationConfig":{"maxOutputTokens":limit,"responseMimeType":"application/json"}
        }),
    })
}

fn strip_additional_properties(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("additionalProperties");
            for child in map.values_mut() {
                strip_additional_properties(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_additional_properties(item);
            }
        }
        _ => {}
    }
}

fn tool_body(model: &OpenCodeModelSpec, input: &PlannerInput) -> Option<Value> {
    use OpenCodeProtocol::*;

    let parts = encode_parts(model, input)?;
    let limit = model.output_limit.unwrap_or(1536).min(1536);
    let description =
        "Read-only game rules lookup. Select approved PoE2 topic indices and comparison groups.";

    Some(match model.protocol {
        ChatCompletions => json!({
            "model": model.id,
            "stream": true,
            "max_tokens": limit,
            "messages": [
                {"role": "system", "content": input.instructions},
                {"role": "user", "content": parts}
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": RULES_TOOL_NAME,
                    "description": description,
                    "parameters": input.schema
                }
            }],
            "tool_choice": {"type": "function", "function": {"name": RULES_TOOL_NAME}}
        }),
        Anthropic => json!({
            "model": model.id,
            "stream": true,
            "max_tokens": limit,
            "system": input.instructions,
            "messages": [{"role": "user", "content": parts}],
            "tools": [{
                "name": RULES_TOOL_NAME,
                "description": description,
                "input_schema": input.schema
            }],
            "tool_choice": {"type": "tool", "name": RULES_TOOL_NAME}
        }),
        Responses => json!({
            "model": model.id,
            "stream": true,
            "max_output_tokens": limit,
            "instructions": input.instructions,
            "input": [{"role": "user", "content": parts}],
            "tools": [{
                "type": "function",
                "name": RULES_TOOL_NAME,
                "description": description,
                "parameters": input.schema
            }],
            "tool_choice": {"type": "function", "name": RULES_TOOL_NAME}
        }),
        Google => {
            let mut google_schema = input.schema.clone();
            strip_additional_properties(&mut google_schema);
            json!({
                "systemInstruction": {"parts": [{"text": input.instructions}]},
                "contents": [{"role": "user", "parts": parts}],
                "tools": [{"functionDeclarations": [{
                    "name": RULES_TOOL_NAME,
                    "description": description,
                    "parameters": google_schema
                }]}],
                "toolConfig": {"functionCallingConfig": {
                    "mode": "ANY",
                    "allowedFunctionNames": [RULES_TOOL_NAME]
                }},
                "generationConfig": {"maxOutputTokens": limit}
            })
        }
    })
}

#[derive(Default)]
struct PlanStream {
    text: String,
    finished: bool,
}

impl PlanStream {
    fn consume(&mut self, protocol: OpenCodeProtocol, line: &[u8]) -> Option<()> {
        let Some(data) = std::str::from_utf8(line).ok()?.strip_prefix("data:") else {
            return Some(());
        };

        match parse_sse_data(protocol, data) {
            SseEventOutcome::Delta { text, finished, .. } => {
                let delta = text.as_deref().unwrap_or_default();
                if self.text.len() + delta.len() > MAX_PLAN_BYTES {
                    return None;
                }

                self.text.push_str(delta);
                self.finished |= finished;
            }
            SseEventOutcome::Done | SseEventOutcome::FinishReason => self.finished = true,
            SseEventOutcome::Error(_) => return None,
            SseEventOutcome::Ignore => {}
        }

        Some(())
    }
}

#[derive(Default)]
struct ToolPlanStream {
    saw_tool: bool,
    arguments: String,
    finished: bool,
}

impl ToolPlanStream {
    fn push_arguments(&mut self, chunk: &str) -> Option<()> {
        if self.arguments.len() + chunk.len() > MAX_PLAN_BYTES {
            return None;
        }
        self.arguments.push_str(chunk);

        Some(())
    }

    fn record_tool_name(&mut self, name: &str) -> Option<()> {
        if name != RULES_TOOL_NAME || self.saw_tool {
            return None;
        }
        self.saw_tool = true;

        Some(())
    }

    fn consume(&mut self, protocol: OpenCodeProtocol, line: &[u8]) -> Option<()> {
        let Some(raw) = std::str::from_utf8(line).ok()?.strip_prefix("data:") else {
            return Some(());
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Some(());
        }
        if trimmed == "[DONE]" {
            self.finished = true;
            return Some(());
        }

        let Ok(payload) = serde_json::from_str::<Value>(trimmed) else {
            return Some(());
        };
        if payload
            .pointer("/error/message")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
        {
            return None;
        }

        match protocol {
            OpenCodeProtocol::ChatCompletions => self.consume_chat_completions(&payload),
            OpenCodeProtocol::Anthropic => self.consume_anthropic(&payload),
            OpenCodeProtocol::Responses => self.consume_responses(&payload),
            OpenCodeProtocol::Google => self.consume_google(&payload),
        }
    }

    fn consume_chat_completions(&mut self, payload: &Value) -> Option<()> {
        if let Some(calls) = payload
            .pointer("/choices/0/delta/tool_calls")
            .and_then(Value::as_array)
        {
            for call in calls {
                if call.get("index").and_then(Value::as_u64).unwrap_or(0) != 0 {
                    return None;
                }
                if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                    self.record_tool_name(name)?;
                }
                if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                    self.push_arguments(args)?;
                }
            }
        }

        if payload
            .pointer("/choices/0/finish_reason")
            .is_some_and(|v| !v.is_null())
        {
            self.finished = true;
        }

        Some(())
    }

    fn consume_anthropic(&mut self, payload: &Value) -> Option<()> {
        match payload.get("type").and_then(Value::as_str) {
            Some("content_block_start")
                if payload
                    .pointer("/content_block/type")
                    .and_then(Value::as_str)
                    == Some("tool_use") =>
            {
                let name = payload
                    .pointer("/content_block/name")
                    .and_then(Value::as_str)?;
                self.record_tool_name(name)?;
            }
            Some("content_block_delta")
                if payload.pointer("/delta/type").and_then(Value::as_str)
                    == Some("input_json_delta") =>
            {
                if let Some(delta) = payload
                    .pointer("/delta/partial_json")
                    .and_then(Value::as_str)
                {
                    self.push_arguments(delta)?;
                }
            }
            Some("message_delta")
                if payload
                    .pointer("/delta/stop_reason")
                    .is_some_and(|v| !v.is_null()) =>
            {
                self.finished = true;
            }
            Some("message_stop") => self.finished = true,
            Some("error") => return None,
            _ => {}
        }

        Some(())
    }

    fn consume_responses(&mut self, payload: &Value) -> Option<()> {
        match payload.get("type").and_then(Value::as_str) {
            Some("response.output_item.added")
                if payload.pointer("/item/type").and_then(Value::as_str)
                    == Some("function_call") =>
            {
                let name = payload.pointer("/item/name").and_then(Value::as_str)?;
                self.record_tool_name(name)?;
            }
            Some("response.function_call_arguments.delta") => {
                if let Some(delta) = payload.get("delta").and_then(Value::as_str) {
                    self.push_arguments(delta)?;
                }
            }
            Some("response.function_call_arguments.done") => {
                if self.arguments.is_empty()
                    && let Some(args) = payload.get("arguments").and_then(Value::as_str)
                {
                    self.push_arguments(args)?;
                }
            }
            Some("response.completed") => self.finished = true,
            Some("response.failed") => return None,
            _ => {}
        }

        Some(())
    }

    fn consume_google(&mut self, payload: &Value) -> Option<()> {
        if let Some(parts) = payload
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
        {
            for part in parts {
                let Some(call) = part.get("functionCall") else {
                    continue;
                };
                let name = call.get("name").and_then(Value::as_str)?;
                self.record_tool_name(name)?;
                let encoded = serde_json::to_string(call.get("args").unwrap_or(&json!({}))).ok()?;
                self.push_arguments(&encoded)?;
            }
        }

        if payload
            .pointer("/candidates/0/finishReason")
            .is_some_and(|v| !v.is_null())
        {
            self.finished = true;
        }

        Some(())
    }
}

pub(in crate::provider::opencode) async fn infer_constrained_tool(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    input: &PlannerInput,
) -> ToolInferOutcome {
    let Some(payload) = tool_body(model, input) else {
        return ToolInferOutcome::Failed;
    };
    let request = inference_request(client, model, api_key, chat_id, &payload);
    trace_model_dispatch(ActiveProviderKind::OpencodeGo);

    let Ok(response) = request.send().await else {
        return ToolInferOutcome::Failed;
    };
    let status = response.status();
    if status == reqwest::StatusCode::BAD_REQUEST
        || status == reqwest::StatusCode::UNPROCESSABLE_ENTITY
    {
        return ToolInferOutcome::Unsupported;
    }
    if !status.is_success() {
        return ToolInferOutcome::Failed;
    }

    let mut response = response;
    let mut stream = ToolPlanStream::default();
    let mut line = Vec::new();
    let mut bytes = 0;
    while let Ok(Some(chunk)) = response.chunk().await {
        bytes += chunk.len();
        if bytes > MAX_STREAM_BYTES {
            return ToolInferOutcome::Failed;
        }

        for segment in chunk.split_inclusive(|b| *b == b'\n') {
            line.extend_from_slice(segment);
            if line.last() == Some(&b'\n') {
                if stream.consume(model.protocol, &line).is_none() {
                    return ToolInferOutcome::Failed;
                }
                line.clear();
            }
        }

        if stream.finished {
            break;
        }
    }

    if !line.is_empty() && stream.consume(model.protocol, &line).is_none() {
        return ToolInferOutcome::Failed;
    }

    if stream.finished && stream.saw_tool && !stream.arguments.trim().is_empty() {
        ToolInferOutcome::Arguments(stream.arguments)
    } else {
        ToolInferOutcome::Failed
    }
}

pub(in crate::provider::opencode) async fn infer(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    input: PlannerInput,
) -> Option<String> {
    infer_ref(client, model, api_key, chat_id, &input).await
}

async fn infer_ref(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    input: &PlannerInput,
) -> Option<String> {
    let payload = body(model, input)?;
    let request = inference_request(client, model, api_key, chat_id, &payload);
    trace_model_dispatch(ActiveProviderKind::OpencodeGo);

    let mut response = request.send().await.ok()?.error_for_status().ok()?;
    let mut stream = PlanStream::default();
    let mut line = Vec::new();
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await.ok()? {
        bytes += chunk.len();
        if bytes > MAX_STREAM_BYTES {
            return None;
        }

        for segment in chunk.split_inclusive(|b| *b == b'\n') {
            line.extend_from_slice(segment);
            if line.last() == Some(&b'\n') {
                stream.consume(model.protocol, &line)?;
                line.clear();
            }
        }

        if stream.finished {
            break;
        }
    }

    if !line.is_empty() {
        stream.consume(model.protocol, &line)?;
    }

    (stream.finished && !stream.text.trim().is_empty()).then_some(stream.text)
}

pub(in crate::provider::opencode) async fn infer_with_fallback(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    input: PlannerInput,
) -> Option<String> {
    match infer_constrained_tool(client, model, api_key, chat_id, &input).await {
        ToolInferOutcome::Arguments(args) => Some(args),
        ToolInferOutcome::Unsupported => infer_ref(client, model, api_key, chat_id, &input).await,
        ToolInferOutcome::Failed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_provider_errors_and_oversized_plans() {
        let mut stream = PlanStream::default();
        let protocol = OpenCodeProtocol::ChatCompletions;
        let large = json!({"choices":[{"delta":{"content":"a".repeat(MAX_PLAN_BYTES+1)}}]});

        assert!(
            stream
                .consume(protocol, format!("data: {large}").as_bytes())
                .is_none()
        );
        assert!(
            stream
                .consume(protocol, br#"data: {"error":{"message":"failure"}}"#)
                .is_none()
        );
        assert!(!stream.finished);
    }

    #[test]
    fn constrained_tool_stream_parses_all_four_protocols_and_rejects_disallowed_tools() {
        let mut chat = ToolPlanStream::default();
        assert!(
            chat.consume(
                OpenCodeProtocol::ChatCompletions,
                br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"search_game_rules","arguments":"{\"topics\":[3]}"}}]}}]}"#
            )
            .is_some()
        );
        assert!(
            chat.consume(
                OpenCodeProtocol::ChatCompletions,
                br#"data: {"choices":[{"finish_reason":"tool_calls"}]}"#
            )
            .is_some()
        );
        assert!(chat.finished && chat.saw_tool && chat.arguments == r#"{"topics":[3]}"#);

        let mut bad_name = ToolPlanStream::default();
        assert!(
            bad_name
                .consume(
                    OpenCodeProtocol::ChatCompletions,
                    br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"shell","arguments":"{}"}}]}}]}"#
                )
                .is_none()
        );

        let mut second_call = ToolPlanStream::default();
        assert!(
            second_call
                .consume(
                    OpenCodeProtocol::ChatCompletions,
                    br#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"name":"search_game_rules","arguments":"{}"}}]}}]}"#
                )
                .is_none()
        );

        let mut anthropic = ToolPlanStream::default();
        assert!(
            anthropic
                .consume(
                    OpenCodeProtocol::Anthropic,
                    br#"data: {"type":"content_block_start","content_block":{"type":"tool_use","name":"search_game_rules"}}"#
                )
                .is_some()
        );
        assert!(
            anthropic
                .consume(
                    OpenCodeProtocol::Anthropic,
                    br#"data: {"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{\"topics\":[4]}"}}"#
                )
                .is_some()
        );
        assert!(
            anthropic
                .consume(
                    OpenCodeProtocol::Anthropic,
                    br#"data: {"type":"message_stop"}"#
                )
                .is_some()
        );
        assert!(anthropic.finished && anthropic.arguments == r#"{"topics":[4]}"#);

        let mut responses = ToolPlanStream::default();
        assert!(
            responses
                .consume(
                    OpenCodeProtocol::Responses,
                    br#"data: {"type":"response.output_item.added","item":{"type":"function_call","name":"search_game_rules"}}"#
                )
                .is_some()
        );
        assert!(
            responses
                .consume(
                    OpenCodeProtocol::Responses,
                    br#"data: {"type":"response.function_call_arguments.delta","delta":"{\"topics\":[5]}"}"#
                )
                .is_some()
        );
        assert!(
            responses
                .consume(
                    OpenCodeProtocol::Responses,
                    br#"data: {"type":"response.completed"}"#
                )
                .is_some()
        );
        assert!(responses.finished && responses.arguments == r#"{"topics":[5]}"#);

        let mut google = ToolPlanStream::default();
        assert!(
            google
                .consume(
                    OpenCodeProtocol::Google,
                    br#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"search_game_rules","args":{"topics":[6]}}}]},"finishReason":"STOP"}]}"#
                )
                .is_some()
        );
        assert!(google.finished && google.arguments == r#"{"topics":[6]}"#);
    }
}
