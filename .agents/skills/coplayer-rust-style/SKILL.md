---
name: coplayer-rust-style
description: Oriente implementação, refatoração e revisão de Rust no Coplayer (src-tauri), incluindo métodos e funções, comandos Tauri, SQLite, provedor, concorrência e testes. Use também para pedidos de “meu estilo” em Rust. Em IPC cubra o lado Rust. Exclua alterações exclusivas de Vue ou TypeScript.
---

# Rust no Coplayer

Priorize Rust idiomático, os contratos locais e a toolchain fixada. Leia AGENTS.md, README.md e a subfase ativa antes de editar. Siga os consumidores e os testes do trecho afetado. Preserve o escopo, as mudanças alheias e a separação entre domínio, plataforma e provedor. Use inglês no código e pt-BR na documentação e nas mensagens da interface.

## Onde colocar o comportamento

Uma **ação** expressa a intenção do chamador e tem um resultado observável. Ao solicitar o cancelamento de uma análise em execução, o chamador pode observar o estado `cancelling`. A conclusão ainda depende da confirmação do runtime. Verificar se o pedido corresponde à mensagem é um **passo interno** dessa ação.

A ação não exige formato nem camada específica. Escolha pelo dado que governa a decisão e pelo que precisa permanecer consistente.

- **Método** quando a operação pertence ao tipo ou protege suas invariantes. Em `campaign.rs`, `NewCampaign::validate(mut self)` normaliza a entrada e devolve o valor validado. Em `storage/messages.rs`, métodos de `Store` operam sobre a conexão e suas transações.
- **Função livre** quando a operação faz sentido com os argumentos e não tem receptor natural, como `campaign::bounded_text`. Mantenha funções relacionadas no mesmo módulo. Passe as dependências necessárias diretamente. Comece com visibilidade privada e amplie só até o consumidor.
- **Comando Tauri direto** para operações simples. Em `commands.rs`, `get_app_info` monta o contrato e `campaign_workspace` acessa o estado e delega a leitura. Preserve essa simplicidade.
- **Coordenação complexa** merece uma separação testável quando mistura decisões independentes, efeitos ou ciclos de vida. Extraia a menor parte que possa ser verificada isoladamente. Use uma estrutura quando houver estado, recursos ou invariantes compartilhados e uma trait quando existir um contrato de comportamento útil. Evite reproduzir classes de serviço, interfaces ou DTOs por convenção.

## Leitura e extração

Deixe uma expressão clara no lugar, como `analysis.active()`. Nomeie uma condição, cálculo ou valor intermediário quando o nome explicar seu significado local. Evite nomes vagos como `flag` e `temp`. Extraia um passo para função privada ou método coeso se o nome explicar uma decisão, mesmo com uma única chamada. Reconsidere se a extração só repete a expressão, exige clones ou esconde o tempo de vida de um lock.

Exemplo reduzido de `provider/mod.rs` e `provider/protocol.rs`. O método `active` já existe. Criar `is_active(analysis)` só para devolver `analysis.active()` seria uma extração desnecessária, pois não adapta o contrato nem acrescenta uma regra. Já o método proposto `matches_chat_request` dá nome à combinação de escopo e ID que seleciona o alvo. Atividade e cancelamento prévio continuam sendo verificações separadas.

```rust
struct Analysis {
    request_id: String,
    scoped_to_chat: bool,
    status: String,
}

impl Analysis {
    fn active(&self) -> bool {
        matches!(self.status.as_str(), "starting" | "running" | "cancelling")
    }

    fn matches_chat_request(&self, message_id: &str) -> bool {
        self.scoped_to_chat && self.request_id == message_id
    }
}

fn main() {
    let analysis = Analysis {
        request_id: "m1".into(),
        scoped_to_chat: true,
        status: "cancelling".into(),
    };
    assert!(analysis.matches_chat_request("m1"));
    assert!(analysis.active());
    assert!(!analysis.matches_chat_request("m2"));
}
```

Use guardas para falhas e saídas antecipadas. Preserve `if … else` como expressão ou para ramos equivalentes, `let … else` para padrões com saída e `match` para variantes. Comente motivos, invariantes e restrições de ordem que o código não revela. Deixe rustfmt e Clippy orientar a forma.

## Revisão de chat_send na subfase 1.3

**Fluxo existente.** Siga `commands.rs` → `provider/mod.rs` → `storage/messages.rs` e volte à conclusão. Confira também o caminho de cancelamento.

1. `ProviderState::prepare_job` reserva a operação exclusiva e verifica sessão e modelo antes de chamar a preparação bloqueante. O comando distingue `Draft` e `Saved`. Preserve a transação da mensagem e do pedido, a idempotência, os anexos e o chat de origem. `Ok(None)` não inicia uma tarefa.
2. `run_job` executa em segundo plano. `Inner::finish_analysis` retira o callback com `take()` para uma análise terminal. `Store::finish_chat_analysis` atualiza só a mensagem ainda pendente. Preserve o tratamento de falhas de início e de gravação. Não descarte um erro da tarefa sem identificar quem o registra.
3. `chat_cancel_analysis` confere campanha, chat, mensagem e estado persistido. `ProviderState::cancel` distingue prova e chat, verifica a sessão e evita repetir o pedido. `cancelling` ainda é ativo. Não grave sucesso ou cancelamento definitivo ao solicitar interrupção.

**Se a coordenação precisar mudar**, considere isolar a escolha entre rascunho e mensagem salva em um auxiliar que receba `&mut Store`, a origem e o modelo. Teste com armazenamento temporário sem iniciar o Tauri. Mantenha a chamada dentro da preparação reservada. Não antecipe gravações, mova SQL para o provedor ou faça o domínio depender de `AppHandle`.

## Contratos, erros e concorrência

- Escolha tipos pelo significado. Use enum para alternativas e struct para dados com identidade ou contrato próprio. Preserve nomes de comandos, Serde, formatos de erro, estados e identificadores persistidos. Mantenha conversões de protocolo na fronteira.
- Propague erros recuperáveis com `?`. Use `Option` para ausência esperada. Distinga causas com tipos internos quando o chamador precisar reagir de formas diferentes. Preserve o atual `Result<_, String>` onde exigido pelo IPC e evite expor segredos ou dados locais.
- Prefira empréstimos para leitura, `&mut` para mutação exclusiva e consumo para transferir posse. Em tarefas e callbacks, mova valores próprios ou clone handles quando precisarem sobreviver à chamada.
- Delimite o lock síncrono do banco antes de `.await`. Isole trabalho bloqueante demorado. Para locks assíncronos mantidos durante uma espera, verifique a exclusão necessária, a ordem de aquisição e se a conclusão depende do mesmo lock. Preserve a reserva da operação e a proteção contra eventos de sessões antigas.

## Verificação

Teste o resultado observável que pode regredir. Consulte `storage/tests.rs` para isolamento, rollback e recuperação e `provider/protocol.rs` para eventos tardios. Ao mudar cancelamento, verifique que outro ID não interrompe a análise e que uma conclusão tardia não sobrescreve um estado terminal. Diferencie testes propostos dos executados. Siga AGENTS.md para builds, testes e inspeção nativa. Não infira aceite da subfase a partir de testes sintéticos.

Para dúvidas, consulte [métodos em Rust](https://doc.rust-lang.org/book/ch05-03-method-syntax.html), [erros recuperáveis](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [comandos Tauri](https://v2.tauri.app/develop/calling-rust/) e [estado compartilhado](https://v2.tauri.app/develop/state-management/).
