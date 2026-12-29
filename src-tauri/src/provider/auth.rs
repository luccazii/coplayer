use super::{Analysis, ProviderState, ProviderStatus, protocol::is_chatgpt_account, session};
use serde_json::{Value, json};
use tauri::State;

pub(super) fn update_account(status: &mut ProviderStatus, account: &Value) {
    status.authenticated = is_chatgpt_account(account);
    status.plan = account
        .pointer("/account/planType")
        .and_then(Value::as_str)
        .map(str::to_string);
    status.message = if status.authenticated {
        crate::i18n::pick(
            "Subscription connected. Model access is confirmed when an analysis completes.",
            "Assinatura conectada. O acesso ao modelo é confirmado ao concluir uma análise.",
        )
    } else {
        crate::i18n::pick(
            "Connect your ChatGPT subscription. No API key will be used.",
            "Conecte sua assinatura ChatGPT. Nenhuma API Key será usada.",
        )
    }
    .into();
}

#[tauri::command]
pub async fn provider_login(state: State<'_, ProviderState>) -> Result<(), String> {
    let _operation = state.operation.lock().await;
    let (rpc, epoch) = session(&state).await?;
    {
        let inner = state.inner.lock().await;
        if inner.status.login_pending {
            return Err(crate::i18n::pick(
                "A login is already in progress.",
                "Já existe um login em andamento.",
            )
            .into());
        }

        if inner.status.analysis.as_ref().is_some_and(Analysis::active) {
            return Err(crate::i18n::pick(
                "Wait for or cancel the analysis before connecting again.",
                "Aguarde ou cancele a análise antes de conectar novamente.",
            )
            .into());
        }
    }

    let login = rpc
        .request("account/login/start", json!({"type":"chatgpt"}))
        .await?;
    let login_id = login["loginId"]
        .as_str()
        .ok_or_else(|| {
            crate::i18n::pick(
                "The runtime did not return a login ID.",
                "O runtime não retornou o identificador do login.",
            )
        })?
        .to_string();
    let url = login["authUrl"].as_str().ok_or_else(|| {
        crate::i18n::pick(
            "The runtime did not return a login page.",
            "O runtime não retornou a página de login.",
        )
    })?;
    if !valid_login_url(url) {
        let _ = rpc
            .request("account/login/cancel", json!({"loginId":login_id}))
            .await;
        return Err(crate::i18n::pick(
            "The runtime returned an unexpected login page.",
            "O runtime retornou uma página de login inesperada.",
        )
        .into());
    }

    {
        let mut inner = state.inner.lock().await;
        if inner.epoch != epoch {
            return Err(crate::i18n::pick(
                "Runtime restarted during login.",
                "Runtime reiniciado durante o login.",
            )
            .into());
        }
        inner.login_id = Some(login_id);
        inner.status.login_pending = true;
        inner.status.login_url = Some(url.to_owned());
        inner.status.message = crate::i18n::pick(
            "Finish signing in on your browser. Credentials stay separate from your Codex app.",
            "Conclua o login no navegador. As credenciais ficam separadas do seu aplicativo Codex.",
        )
        .into();
    }

    let opened = crate::platform::browser::open_browser(url).await;
    if !opened {
        let mut inner = state.inner.lock().await;
        if inner.epoch == epoch && inner.status.login_pending {
            inner.status.message = crate::i18n::pick(
                "Could not open the browser. Copy the link below and paste it into your browser to finish signing in.",
                "Não foi possível abrir o navegador. Copie o link abaixo e cole no navegador para concluir o login.",
            )
            .into();
        }
    }

    Ok(())
}

fn valid_login_url(value: &str) -> bool {
    tauri::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && matches!(url.host_str(), Some("auth.openai.com" | "chatgpt.com"))
    })
}

#[tauri::command]
pub async fn provider_cancel_login(state: State<'_, ProviderState>) -> Result<(), String> {
    let _operation = state.operation.lock().await;
    let (rpc, epoch) = session(&state).await?;
    let login_id = state.inner.lock().await.login_id.clone();

    if let Some(login_id) = login_id {
        rpc.request("account/login/cancel", json!({"loginId":login_id}))
            .await?;
    }

    let mut inner = state.inner.lock().await;
    if inner.epoch == epoch {
        inner.login_id = None;
        inner.status.login_pending = false;
        inner.status.login_url = None;
        inner.status.message = crate::i18n::pick("Login cancelled.", "Login cancelado.").into();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_url_rejects_untrusted_origins_and_schemes() {
        assert!(valid_login_url(
            "https://auth.openai.com/oauth/authorize?client_id=test"
        ));
        for url in [
            "http://auth.openai.com",
            "https://auth.openai.com.evil.example",
            "file:///tmp/auth",
            "https://evil@auth.openai.com",
            "https://example.com",
        ] {
            assert!(!valid_login_url(url));
        }
    }
}
