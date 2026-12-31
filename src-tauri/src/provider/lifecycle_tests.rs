use super::*;
#[cfg(unix)]
use serde_json::Value;
use serde_json::json;
use std::sync::Mutex as SyncMutex;
#[cfg(unix)]
use std::{fs, path::PathBuf};

#[test]
fn preparation_rejects_busy_and_invalid_model_before_running_callback() {
    tauri::async_runtime::block_on(async {
        let state = ProviderState::default();
        let operation = state.operation.lock().await;
        let result = state
            .prepare_job("model".into(), || panic!("must not prepare"))
            .await;
        assert_eq!(
            result.err().as_deref(),
            Some("Outra operação de análise ou conexão está em andamento.")
        );
        drop(operation);

        let result = state
            .prepare_job("model".into(), || panic!("must not prepare"))
            .await;
        assert_eq!(
            result.err().as_deref(),
            Some("Conecte sua assinatura ChatGPT antes de enviar.")
        );

        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(Analysis {
                status: "cancelling".into(),
                ..Analysis::default()
            });
        }
        let result = state
            .prepare_job("model".into(), || panic!("must not prepare"))
            .await;
        assert_eq!(
            result.err().as_deref(),
            Some("Já existe uma análise em andamento.")
        );

        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = None;
            inner.status.runtime = "ready".into();
            inner.status.authenticated = true;
        }
        let result = state
            .prepare_job("invalid".into(), || panic!("must not prepare"))
            .await;
        assert_eq!(
            result.err().as_deref(),
            Some("Selecione um modelo visual listado pelo runtime.")
        );
    });
}

fn pending_analysis() -> Analysis {
    Analysis {
        request_id: "message-1".into(),
        scoped_to_chat: true,
        status: "running".into(),
        ..Analysis::default()
    }
}

#[test]
fn completion_is_consumed_once_and_persistence_error_stays_visible() {
    let attempts = Arc::new(SyncMutex::new(Vec::new()));
    let recorded = attempts.clone();
    let mut inner = Inner {
        completion: Some(Box::new(move |analysis| {
            recorded.lock().unwrap().push(analysis.status.clone());
            Err("database unavailable".into())
        })),
        ..Inner::default()
    };
    inner.status.analysis = Some(pending_analysis());
    inner.finish_analysis();
    assert!(attempts.lock().unwrap().is_empty());

    let analysis = inner.status.analysis.as_mut().unwrap();
    analysis.status = "completed".into();
    analysis.thread_id = Some("thread-1".into());
    inner.finish_analysis();
    let analysis = inner.status.analysis.as_mut().unwrap();
    analysis.apply(
        "turn/completed",
        &json!({
            "threadId": "thread-1", "turn": {"id": "turn-1", "status": "interrupted"}
        }),
    );
    assert_eq!(analysis.status, "failed");
    assert_eq!(
        analysis.message,
        "Não foi possível salvar o resultado localmente. database unavailable"
    );
    inner.finish_analysis();
    assert_eq!(*attempts.lock().unwrap(), ["completed"]);
}

#[cfg(unix)]
const IDLE_RUNTIME: &str = "while IFS= read -r line; do :; done";

#[cfg(unix)]
async fn ready_state(
    script: &str,
) -> (
    ProviderState,
    tokio::sync::mpsc::Receiver<Value>,
    RuntimeFixture,
) {
    let fixture = RuntimeFixture(rpc::tests::fixture(script));
    let directory = &fixture.0;
    let (rpc, events) = Rpc::spawn(&directory.join("runtime"), directory, directory).unwrap();
    let state = ProviderState::default();
    {
        let mut inner = state.inner.lock().await;
        inner.status.runtime = "ready".into();
        inner.status.authenticated = true;
        inner.status.models.push(ModelOption {
            id: "model".into(),
            name: "Model".into(),
            is_default: true,
        });
        inner.rpc = Some(rpc);
    }
    (state, events, fixture)
}

#[cfg(unix)]
struct RuntimeFixture(PathBuf);

#[cfg(unix)]
impl Drop for RuntimeFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn no_job_does_not_replace_analysis_or_keep_reservation() {
    tauri::async_runtime::block_on(async {
        let (state, _events, _fixture) = ready_state(IDLE_RUNTIME).await;
        let mut previous = pending_analysis();
        previous.status = "completed".into();
        state.inner.lock().await.status.analysis = Some(previous);
        let operation = state.operation.clone();
        let inner = state.inner.clone();
        let result = state
            .prepare_job("model".into(), move || {
                assert!(operation.try_lock().is_err());
                assert!(inner.try_lock().is_err());
                Ok(None)
            })
            .await
            .unwrap();
        assert!(result.is_none());
        assert!(state.operation.try_lock().is_ok());
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "completed"
        );
        state.shutdown().await;
    });
}

#[cfg(unix)]
#[test]
fn cancellation_matches_scope_and_id_and_waits_for_terminal_confirmation() {
    tauri::async_runtime::block_on(async {
        let (state, _events, _fixture) = ready_state(IDLE_RUNTIME).await;
        let outcomes = Arc::new(SyncMutex::new(Vec::new()));
        let recorded = outcomes.clone();
        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(pending_analysis());
            inner.completion = Some(Box::new(move |analysis| {
                recorded.lock().unwrap().push(analysis.status.clone());
                Ok(())
            }));
        }
        for id in [None, Some("other-message")] {
            assert_eq!(
                state.cancel(id).await.unwrap_err(),
                "Não há análise para cancelar."
            );
        }
        assert!(state.chat_progress("other-message").await.is_none());
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "running"
        );
        state.cancel(Some("message-1")).await.unwrap();
        state.cancel(Some("message-1")).await.unwrap();
        let analysis = state.chat_progress("message-1").await.unwrap();
        assert!(analysis.active());
        assert!(analysis.cancel_requested);
        assert_eq!(analysis.status, "cancelling");
        assert!(outcomes.lock().unwrap().is_empty());
        let old_epoch = state.inner.lock().await.epoch;
        state.shutdown().await;
        assert_eq!(*outcomes.lock().unwrap(), ["cancelled"]);
        assert_eq!(state.inner.lock().await.epoch, old_epoch + 1);
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "cancelled"
        );
    });
}

#[cfg(unix)]
#[test]
fn terminal_completion_wins_over_an_in_flight_interrupt_error() {
    tauri::async_runtime::block_on(async {
        const RUNTIME: &str = r#"IFS= read -r request || exit 1
case "$request" in
    *'"method":"turn/interrupt"'*) ;;
    *) exit 1 ;;
esac
printf '%s\n' '{"method":"test/interruptReceived"}'
IFS= read -r release || exit 1
printf '%s\n' '{"id":1,"error":{"code":-1}}'
while IFS= read -r line; do :; done
"#;
        let (state, mut events, _fixture) = ready_state(RUNTIME).await;
        let outcomes = Arc::new(SyncMutex::new(Vec::new()));
        let recorded = outcomes.clone();
        {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(Analysis {
                thread_id: Some("thread-1".into()),
                turn_id: Some("turn-1".into()),
                final_text: Some("Final".into()),
                ..pending_analysis()
            });
            inner.completion = Some(Box::new(move |analysis| {
                recorded.lock().unwrap().push(analysis.status.clone());
                Ok(())
            }));
        }
        let complete_while_interrupt_waits = async {
            let event = events.recv().await.expect("interrupt was not sent");
            assert_eq!(event["method"], "test/interruptReceived");
            state.cancel(Some("message-1")).await.unwrap();
            let completion = json!({
                "threadId": "thread-1",
                "turn": {"id": "turn-1", "status": "completed"}
            });
            let rpc = {
                let mut inner = state.inner.lock().await;
                let analysis = inner.status.analysis.as_mut().unwrap();
                assert_eq!(analysis.status, "cancelling");
                analysis.apply("turn/completed", &completion);
                inner.finish_analysis();
                inner.rpc.clone().unwrap()
            };
            rpc.notify("test/release").await.unwrap();
        };
        let (cancel, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(
                state.cancel(Some("message-1")),
                complete_while_interrupt_waits
            )
        })
        .await
        .expect("interrupt and completion stalled");
        cancel.unwrap();
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "completed"
        );
        assert_eq!(*outcomes.lock().unwrap(), ["completed"]);
        state.shutdown().await;
    });
}

#[cfg(unix)]
#[test]
fn job_start_failure_finishes_current_analysis_and_ignores_stale_epoch() {
    tauri::async_runtime::block_on(async {
        let (state, _events, _fixture) = ready_state(IDLE_RUNTIME).await;
        let outcomes = Arc::new(SyncMutex::new(Vec::new()));
        let recorded = outcomes.clone();
        let rpc = {
            let mut inner = state.inner.lock().await;
            inner.epoch = 3;
            inner.status.analysis = Some(Analysis {
                status: "starting".into(),
                ..pending_analysis()
            });
            inner.completion = Some(Box::new(move |analysis| {
                recorded
                    .lock()
                    .unwrap()
                    .push((analysis.status.clone(), analysis.message.clone()));
                Ok(())
            }));

            assert!(inner.fail_job_start(2, "stale startup failure").is_none());
            assert!(inner.rpc.is_some());
            assert!(inner.status.authenticated);
            assert_eq!(inner.status.analysis.as_ref().unwrap().status, "starting");
            assert!(outcomes.lock().unwrap().is_empty());

            let rpc = inner.fail_job_start(3, "startup rejected").unwrap();
            assert_eq!(inner.epoch, 4);
            assert_eq!(inner.status.runtime, "failed");
            assert_eq!(inner.status.message, "startup rejected");
            assert!(!inner.status.authenticated);
            assert!(inner.rpc.is_none());
            assert!(inner.fail_job_start(3, "stale duplicate failure").is_none());
            rpc
        };
        rpc.stop().await;
        assert_eq!(
            *outcomes.lock().unwrap(),
            [("failed".into(), "startup rejected".into())]
        );
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "failed"
        );
    });
}

#[cfg(unix)]
#[test]
fn cancellation_during_in_flight_retrieval_aborts_before_provider_turn() {
    tauri::async_runtime::block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(tokio::sync::Notify::new());
        let accepted_signal = accepted.clone();

        tokio::spawn(async move {
            if let Ok((_stream, _)) = listener.accept().await {
                accepted_signal.notify_one();
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        });

        let (state, _events, _fixture) = ready_state(IDLE_RUNTIME).await;
        let outcomes = Arc::new(SyncMutex::new(Vec::new()));
        let recorded = outcomes.clone();
        let epoch = {
            let mut inner = state.inner.lock().await;
            inner.status.analysis = Some(Analysis {
                status: "starting".into(),
                ..pending_analysis()
            });
            inner.completion = Some(Box::new(move |analysis| {
                recorded.lock().unwrap().push(analysis.status.clone());
                Ok(())
            }));
            inner.epoch
        };

        let mut job = AnalysisJob {
            request_id: "message-1".into(),
            input: AnalysisInput::Plain {
                prompt: "Quanto custa a ferrovia?".into(),
                images: Vec::new(),
            },
            instructions: "instructions".into(),
            retrieval: Some(crate::knowledge::RetrievalPlan {
                campaign_id: "test".into(),
                expected_snapshot_id: None,
                planning_us: None,
                planned: None,
                poe2_mode: None,
                game_id: Some("victoria_3".into()),
                game_version: "1.0".into(),
                active_dlcs: Vec::new(),
                no_dlcs_confirmed: true,
                player_text: "Quanto custa a ferrovia?".into(),
                settings: crate::knowledge::KnowledgeSettings {
                    enabled: true,
                    api_url: format!("http://127.0.0.1:{port}"),
                },
            }),
            on_retrieval: None,
            completion: None,
        };

        let (resolved, cancel) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            let cancel_task = async {
                accepted.notified().await;
                state.cancel(Some("message-1")).await
            };
            tokio::join!(
                analysis::resolve_retrieval_with_token(&state, epoch, &mut job, Some("test-token")),
                cancel_task
            )
        })
        .await
        .expect("retrieval cancellation timed out");

        cancel.unwrap();
        assert_eq!(resolved.unwrap(), None);
        assert_eq!(*outcomes.lock().unwrap(), ["cancelled"]);
        assert_eq!(
            state.chat_progress("message-1").await.unwrap().status,
            "cancelled"
        );
        state.shutdown().await;
    });
}
