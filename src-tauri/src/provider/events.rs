use super::Inner;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};

pub(super) async fn consume(
    shared: Arc<Mutex<Inner>>,
    epoch: u64,
    mut events: mpsc::Receiver<Value>,
) {
    while let Some(event) = events.recv().await {
        let mut inner = shared.lock().await;
        if inner.epoch != epoch {
            return;
        }

        let shutdown = inner.apply_event(&event);
        inner.finish_analysis();

        if shutdown {
            let child = inner.rpc.take();
            drop(inner);
            if let Some(child) = child {
                child.stop().await;
            }
            return;
        }
    }
}

impl Inner {
    // The caller completes the analysis under the same lock before stopping the child.
    fn apply_event(&mut self, event: &Value) -> bool {
        let method = event.get("method").and_then(Value::as_str).unwrap_or("");
        let params = &event["params"];
        let mut shutdown = false;

        match method {
            "coplayer/disconnected" => {
                self.status.runtime = "failed".into();
                self.status.authenticated = false;
                self.status.login_pending = false;
                self.status.login_url = None;
                self.login_id = None;
                self.status.message = crate::i18n::pick(
                    "Runtime disconnected. Start it again; requests are not resent.",
                    "Runtime desconectado. Inicie novamente; pedidos não são reenviados.",
                )
                .into();
                if let Some(analysis) = self
                    .status
                    .analysis
                    .as_mut()
                    .filter(|analysis| analysis.active())
                {
                    analysis.fail(crate::i18n::pick(
                        "Runtime disconnected; the analysis did not finish.",
                        "Runtime desconectado; a análise não foi concluída.",
                    ));
                }
            }
            "account/updated" => {
                self.status.authenticated = params["authMode"].as_str() == Some("chatgpt");
                if self.status.authenticated {
                    self.status.login_pending = false;
                    self.status.login_url = None;
                    self.login_id = None;
                }
                self.status.plan = params["planType"].as_str().map(str::to_string);
                self.status.message = if self.status.authenticated {
                    crate::i18n::pick(
                        "Subscription connected; model access still requires a completed analysis.",
                        "Assinatura conectada; acesso ao modelo ainda precisa da análise real.",
                    )
                } else {
                    crate::i18n::pick(
                        "Subscription disconnected. Connect again.",
                        "Assinatura desconectada. Conecte novamente.",
                    )
                }
                .into();
            }
            "account/login/completed" => {
                if self.login_id.as_deref() == params["loginId"].as_str() {
                    self.status.login_pending = false;
                    self.status.login_url = None;
                    self.login_id = None;
                    if params["success"].as_bool() != Some(true) {
                        self.status.message = crate::i18n::pick(
                            "Login was not completed. You can try again.",
                            "Login não concluído. Você pode tentar novamente.",
                        )
                        .into();
                    }
                }
            }
            "coplayer/toolRejected" => {
                shutdown = true;
                self.status.message = crate::i18n::pick(
                    "The runtime requested a tool; the request was rejected.",
                    "O runtime solicitou uma ferramenta; a solicitação foi recusada.",
                )
                .into();
            }
            _ => {
                if let Some(analysis) = self.status.analysis.as_mut() {
                    analysis.apply(method, params);
                    shutdown = analysis.requires_shutdown;
                }
            }
        }

        if shutdown {
            self.status.runtime = "failed".into();
            self.status.authenticated = false;
            self.status.login_pending = false;
            self.status.login_url = None;
            self.login_id = None;
            self.status.message = crate::i18n::pick(
                "Runtime stopped after exceeding proof limits or requesting a disallowed tool.",
                "Runtime encerrado após exceder limites da prova ou solicitar ferramenta não permitida.",
            )
            .into();
            if let Some(analysis) = self
                .status
                .analysis
                .as_mut()
                .filter(|analysis| analysis.active())
            {
                analysis.fail(crate::i18n::pick(
                    "The proof was interrupted by a local limit and did not complete.",
                    "A prova foi interrompida por um limite local; não houve conclusão.",
                ));
            }
        }

        shutdown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Analysis;
    use serde_json::json;

    #[tokio::test]
    async fn disconnect_only_finishes_the_current_session() {
        let mut inner = Inner {
            epoch: 2,
            ..Inner::default()
        };
        inner.status.runtime = "ready".into();
        inner.status.authenticated = true;
        inner.status.analysis = Some(Analysis {
            status: "running".into(),
            ..Analysis::default()
        });

        let (result, mut finished) = tokio::sync::oneshot::channel();
        inner.completion = Some(Box::new(move |analysis| {
            result.send(analysis.status.clone()).unwrap();
            Ok(())
        }));
        let shared = Arc::new(Mutex::new(inner));

        for epoch in [1, 2] {
            let (tx, events) = mpsc::channel(1);
            tx.send(json!({"method": "coplayer/disconnected"}))
                .await
                .unwrap();
            drop(tx);
            consume(shared.clone(), epoch, events).await;
            if epoch == 1 {
                assert!(shared.lock().await.status.authenticated);
                assert!(finished.try_recv().is_err());
            }
        }

        let inner = shared.lock().await;
        assert!(!inner.status.authenticated);
        assert_eq!(inner.status.runtime, "failed");
        assert!(inner.completion.is_none());
        assert_eq!(finished.try_recv().unwrap(), "failed");
    }

    #[tokio::test]
    async fn tool_rejection_stops_processing_before_later_account_events() {
        let shared = Arc::new(Mutex::new(Inner::default()));
        let (tx, events) = mpsc::channel(2);
        tx.send(json!({"method": "coplayer/toolRejected"}))
            .await
            .unwrap();
        tx.send(json!({"method": "account/updated", "params": {"authMode": "chatgpt"}}))
            .await
            .unwrap();
        drop(tx);

        consume(shared.clone(), 0, events).await;

        let inner = shared.lock().await;
        assert_eq!(inner.status.runtime, "failed");
        assert!(!inner.status.authenticated);
    }
}
