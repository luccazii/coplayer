use super::structured::{StructuredParseOutcome, extract_streaming_reply, parse_structured_output};
use crate::knowledge::citations::{self, KnowledgeSourceView};
use crate::knowledge::diagnostics;
use serde::Serialize;
use serde_json::Value;

pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
pub const MAX_REASONING_BYTES: usize = 64 * 1024;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub request_id: String,
    pub thread_id: Option<String>,
    pub turn_id: Option<String>,
    pub status: String,
    pub text: String,
    pub reasoning: String,
    pub message: String,
    pub model: String,
    pub image_count: usize,
    pub cancel_requested: bool,
    pub retrieval_status: String,
    pub retrieval_outcome: String,
    pub citation_status: String,
    pub retrieval_detail: String,
    pub retrieval_snapshot_id: Option<i64>,
    pub retrieval_evidence_count: u32,
    pub retrieval_sources: Vec<KnowledgeSourceView>,
    pub cited_sources: Vec<KnowledgeSourceView>,
    #[serde(skip)]
    pub backend: super::ActiveProviderKind,
    #[serde(skip)]
    pub scoped_to_chat: bool,
    #[serde(skip)]
    pub structured: bool,
    #[serde(skip)]
    pub raw_text: String,
    #[serde(skip)]
    pub requires_shutdown: bool,
    #[serde(skip)]
    pub final_text: Option<String>,
    #[serde(skip)]
    pub structured_outcome: Option<StructuredParseOutcome>,
}

impl Analysis {
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "starting" | "running" | "cancelling")
    }

    pub(super) fn matches_chat_request(&self, message_id: &str) -> bool {
        self.scoped_to_chat && self.request_id == message_id
    }

    pub fn fail(&mut self, message: &str) {
        self.clear_pending_citations();
        self.status = "failed".into();
        self.message = message.into();
    }

    pub fn finalize_citations(&mut self, raw_citations: &[String], citations_malformed: bool) {
        let verified = citations::verify_citations(
            &self.retrieval_sources,
            raw_citations,
            citations_malformed,
        );
        self.citation_status = verified.status.clone();
        self.cited_sources = verified.cited_sources;

        diagnostics::trace_citations(
            self.backend.as_str(),
            &self.retrieval_outcome,
            &self.citation_status,
            self.retrieval_sources.len(),
            self.cited_sources.len(),
            verified.rejected_count,
        );
    }

    pub fn clear_pending_citations(&mut self) {
        self.cited_sources.clear();
        if self.citation_status == "pending" || self.citation_status.is_empty() {
            self.citation_status = "not_applicable".into();
        }
    }

    // Notifications are accepted only for the current thread and turn. A new
    // thread is used for every proof, avoiding hidden conversational context.
    pub fn apply(&mut self, method: &str, params: &Value) {
        if !self.active()
            || params.get("threadId").and_then(Value::as_str) != self.thread_id.as_deref()
        {
            return;
        }

        let event_turn = params
            .get("turnId")
            .or_else(|| params.get("turn").and_then(|turn| turn.get("id")))
            .and_then(Value::as_str);
        let Some(event_turn) = event_turn else { return };
        if let Some(current) = self.turn_id.as_deref() {
            if current != event_turn {
                return;
            }
        } else {
            self.turn_id = Some(event_turn.into());
        }

        match method {
            "turn/started" => {
                if !self.cancel_requested {
                    self.status = "running".into();
                }
                self.message = "Análise em andamento pela assinatura.".into();
            }
            "item/agentMessage/delta" => {
                if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                    if self.structured {
                        if self.raw_text.len().saturating_add(delta.len()) <= MAX_RESPONSE_BYTES {
                            self.raw_text.push_str(delta);
                            self.text = extract_streaming_reply(&self.raw_text);
                        } else {
                            self.requires_shutdown = true;
                            self.fail("Resposta excedeu o limite experimental. Encerre e reinicie o runtime.");
                        }
                    } else if self.text.len().saturating_add(delta.len()) <= MAX_RESPONSE_BYTES {
                        self.text.push_str(delta);
                    } else {
                        self.requires_shutdown = true;
                        self.fail(
                            "Resposta excedeu o limite experimental. Encerre e reinicie o runtime.",
                        );
                    }
                }
            }
            "item/completed" => {
                let item = &params["item"];
                if item["type"].as_str() == Some("agentMessage")
                    && matches!(item["phase"].as_str(), None | Some("final_answer"))
                    && let Some(text) = item["text"].as_str()
                {
                    if text.len() <= MAX_RESPONSE_BYTES {
                        self.final_text = Some(text.into());
                        if self.structured {
                            self.raw_text = text.into();
                            self.text = extract_streaming_reply(&self.raw_text);
                        } else {
                            self.text = text.into();
                        }
                    } else {
                        self.requires_shutdown = true;
                        self.fail("Resposta final excedeu o limite experimental.");
                    }
                }
            }
            "turn/completed" => match params.pointer("/turn/status").and_then(Value::as_str) {
                Some("completed")
                    if self
                        .final_text
                        .as_ref()
                        .is_some_and(|text| !text.trim().is_empty()) =>
                {
                    if self.structured {
                        let raw = self.final_text.as_deref().unwrap_or_default();
                        match parse_structured_output(raw) {
                            StructuredParseOutcome::Valid {
                                reply,
                                citations,
                                citations_malformed,
                                proposals,
                            } => {
                                self.text = reply.clone();
                                self.finalize_citations(&citations, citations_malformed);
                                self.structured_outcome = Some(StructuredParseOutcome::Valid {
                                    reply,
                                    citations,
                                    citations_malformed,
                                    proposals,
                                });
                                self.status = "completed".into();
                                self.message = "Resposta concluída pela assinatura.".into();
                            }
                            StructuredParseOutcome::MalformedProposals {
                                reply,
                                citations,
                                citations_malformed,
                                reason,
                            } => {
                                self.text = reply.clone();
                                self.finalize_citations(&citations, citations_malformed);
                                self.structured_outcome =
                                    Some(StructuredParseOutcome::MalformedProposals {
                                        reply,
                                        citations,
                                        citations_malformed,
                                        reason,
                                    });
                                self.status = "completed".into();
                                self.message = "Resposta concluída pela assinatura. Memória da campanha mantida sem alterações (propostas inválidas descartadas).".into();
                            }
                            StructuredParseOutcome::InvalidOutput(err) => {
                                self.structured_outcome = None;
                                self.fail(&err);
                            }
                        }
                    } else {
                        self.status = "completed".into();
                        self.message = "Resposta concluída pela assinatura.".into();
                    }
                }
                Some("interrupted") => {
                    self.structured_outcome = None;
                    self.clear_pending_citations();
                    self.status = "cancelled".into();
                    self.message =
                        "Análise interrompida; conteúdo parcial não é uma conclusão.".into();
                }
                _ => {
                    self.structured_outcome = None;
                    self.fail("A análise falhou. Verifique a conexão, a autenticação ou os limites da assinatura.");
                }
            },
            "error" => {
                self.message = "O provedor informou um erro; aguardando resultado terminal.".into();
            }
            _ => {}
        }
    }
}

pub fn is_chatgpt_account(value: &Value) -> bool {
    value.pointer("/account/type").and_then(Value::as_str) == Some("chatgpt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn running() -> Analysis {
        Analysis {
            request_id: "proof-1".into(),
            thread_id: Some("thread-1".into()),
            turn_id: Some("turn-1".into()),
            status: "running".into(),
            ..Analysis::default()
        }
    }

    #[test]
    fn cancelled_and_failed_turns_are_not_success() {
        for (wire, expected) in [
            ("completed", "completed"),
            ("interrupted", "cancelled"),
            ("failed", "failed"),
            ("inProgress", "failed"),
        ] {
            let mut analysis = running();
            analysis.final_text = Some("Resposta completa".into());
            analysis.apply(
                "turn/completed",
                &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":wire}}),
            );

            assert_eq!(analysis.status, expected);
        }
    }

    #[test]
    fn terminal_success_requires_a_complete_assistant_message() {
        let mut analysis = running();
        analysis.apply(
            "item/agentMessage/delta",
            &json!({"threadId":"thread-1","turnId":"turn-1","delta":"partial"}),
        );
        analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}),
        );

        assert_eq!(analysis.status, "failed");

        let mut analysis = running();
        analysis.apply("item/completed", &json!({"threadId":"thread-1","turnId":"turn-1","item":{"type":"agentMessage","phase":"final_answer","text":"Final"}}));
        analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}),
        );

        assert_eq!(analysis.status, "completed");
        assert_eq!(analysis.text, "Final");
    }

    #[test]
    fn stale_thread_and_turn_notifications_cannot_modify_analysis() {
        let mut analysis = running();
        for (thread, turn) in [("other", "turn-1"), ("thread-1", "other")] {
            analysis.apply(
                "item/agentMessage/delta",
                &json!({"threadId":thread,"turnId":turn,"delta":"stale"}),
            );
        }

        assert!(analysis.text.is_empty());
        assert_eq!(analysis.status, "running");
    }

    #[test]
    fn terminal_state_does_not_accept_late_output() {
        let mut analysis = running();
        analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"interrupted"}}),
        );
        analysis.apply(
            "item/agentMessage/delta",
            &json!({"threadId":"thread-1","turnId":"turn-1","delta":"late"}),
        );

        assert!(analysis.text.is_empty());
    }

    #[test]
    fn only_chatgpt_account_is_eligible() {
        assert!(is_chatgpt_account(&json!({"account":{"type":"chatgpt"}})));
        for value in [
            json!({"account":null}),
            json!({"account":{"type":"apiKey"}}),
            json!({"account":{"type":"amazonBedrock"}}),
        ] {
            assert!(!is_chatgpt_account(&value));
        }
    }

    #[test]
    fn response_memory_is_bounded() {
        let mut analysis = running();
        analysis.text = "a".repeat(MAX_RESPONSE_BYTES);
        analysis.apply(
            "item/agentMessage/delta",
            &json!({"threadId":"thread-1","turnId":"turn-1","delta":"x"}),
        );

        assert_eq!(analysis.status, "failed");
        assert_eq!(analysis.text.len(), MAX_RESPONSE_BYTES);
    }

    #[test]
    fn structured_mid_stream_interruption_keeps_clean_reply_prefix_and_no_proposals() {
        let mut analysis = running();
        analysis.structured = true;

        for chunk in [
            r#"{"schemaVersion":1,"#,
            r#""reply":"Resumo parcial"#,
            r#" do ferro","proposals":[{"concept":"country""#,
        ] {
            analysis.apply(
                "item/agentMessage/delta",
                &json!({"threadId":"thread-1","turnId":"turn-1","delta":chunk}),
            );
        }

        assert_eq!(analysis.text, "Resumo parcial do ferro");
        assert!(!analysis.text.contains("schemaVersion"));
        assert!(!analysis.text.contains("proposals"));

        analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"interrupted"}}),
        );

        assert_eq!(analysis.status, "cancelled");
        assert_eq!(analysis.text, "Resumo parcial do ferro");
        assert!(analysis.structured_outcome.is_none());
    }

    #[test]
    fn structured_completion_verifies_citations_and_rejects_fabricated_ids() {
        let attached = vec![KnowledgeSourceView {
            citation_id: "note:7".into(),
            kind: "note".into(),
            label: "atlas".into(),
            source_label: "RePoE export".into(),
            provenance_id: "prov:atlas:7".into(),
            patch: Some("1.0.1.2.2".into()),
            limitations: vec!["partial_export_only".into()],
            stale_dependencies: false,
        }];

        let mut cited_analysis = running();
        cited_analysis.structured = true;
        cited_analysis.retrieval_outcome = "attached".into();
        cited_analysis.citation_status = "pending".into();
        cited_analysis.retrieval_sources = attached.clone();
        cited_analysis.final_text = Some(
            r#"{"schemaVersion":1,"reply":"Use a opção com cautela.","citations":["note:7","fact:999"],"proposals":[]}"#.into(),
        );
        cited_analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}),
        );
        assert_eq!(cited_analysis.status, "completed");
        assert_eq!(cited_analysis.citation_status, "verified");
        assert_eq!(cited_analysis.cited_sources.len(), 1);
        assert_eq!(cited_analysis.cited_sources[0].citation_id, "note:7");

        let mut uncited_analysis = running();
        uncited_analysis.structured = true;
        uncited_analysis.retrieval_outcome = "attached".into();
        uncited_analysis.citation_status = "pending".into();
        uncited_analysis.retrieval_sources = attached;
        uncited_analysis.final_text = Some(
            r#"{"schemaVersion":1,"reply":"Sem citar a base.","citations":[],"proposals":[]}"#
                .into(),
        );
        uncited_analysis.apply(
            "turn/completed",
            &json!({"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}),
        );
        assert_eq!(uncited_analysis.status, "completed");
        assert_eq!(uncited_analysis.citation_status, "none_cited");
        assert!(uncited_analysis.cited_sources.is_empty());
    }
}
