//! Keep the planning stream separate from the player-facing answer and memory updates.
use super::{
    OpenCodeModelSpec, OpenCodeProtocol, SseEventOutcome, encode_base64_image, inference_request,
    parse_sse_data,
};
use crate::provider::{ActiveProviderKind, analysis::trace_model_dispatch, planning::PlannerInput};
use serde_json::{Value, json};

const MAX_STREAM_BYTES: usize = 256 * 1024;
const MAX_PLAN_BYTES: usize = 16 * 1024;

fn body(model: &OpenCodeModelSpec, input: PlannerInput) -> Option<Value> {
    use OpenCodeProtocol::*;

    let mut parts = vec![match model.protocol {
        Responses => json!({"type":"input_text","text":input.text}),
        Google => json!({"text":input.text}),
        _ => json!({"type":"text","text":input.text}),
    }];

    for (path, mime) in input.images {
        let data = encode_base64_image(&path).ok()?;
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

pub(in crate::provider::opencode) async fn infer(
    client: &reqwest::Client,
    model: &OpenCodeModelSpec,
    api_key: &str,
    chat_id: &str,
    input: PlannerInput,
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
}
