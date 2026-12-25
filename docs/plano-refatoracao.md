# Plano de refatoração do Coplayer

The original proposal below reflects a static review of `34298c2`. The checklists record Rust and Vue implementation and evidence. [Product acceptance](implementation-plan.md) remains separate.

Aplicar as orientações de [Vue/TypeScript](../.agents/skills/coplayer-vue-style/SKILL.md) e [Rust](../.agents/skills/coplayer-rust-style/SKILL.md). Começar pelos riscos de perda de dados e concorrência. Para cada risco, caracterizar o comportamento atual, confrontá-lo com os [contratos locais](core-contracts.md) e, se houver divergência, entregar a correção com teste de regressão em mudança própria. Fazer as extrações depois, em diffs pequenos que preservem o comportamento.

Resume the combined #33 reorganization with the [Vue checklist](vue-module-checklist.md) and [Rust checklist](rust-module-checklist.md). Native results below apply to earlier builds. Both module checklists keep native acceptance open.

## Rust progress · PR #32

Base `f570719`. Check off a step after verifying it. Resume at the first unchecked item in the relevant section. See the Vue checklist below for steps 1 and 2.

- [x] 3A · Exercise draft and saved submissions against temporary SQLite, then separate source selection from job creation.
- [x] 3A · Check reservation, session, model and idempotent no-op before dispatch.
- [x] 3A · Verify scope, cancellation, startup failure, callback persistence, restart and late events.
- [x] 3B · Characterize replay, stale input, ownership, rollback and recovery before extracting writes.
- [x] 3B · Review the configuration query separately and verify campaign/chat isolation.
- [x] Repeat 3A and run all automated checks after integration.
- [x] 4 · Consolidate restoration of successfully hidden windows. Keep panel focus, error precedence and staging cleanup in the capture flow.
- [x] 4 · Inspect the isolated native overlay and create a synthetic campaign and chat.
- [ ] 4 · Window capture by button and ⌘⇧9. Check success and a disappearing target.
- [ ] 4 · Display capture by button and ⌘⇧9 on a synthetic desktop. Check success and a failed capture.

**Resume here.** The isolated macOS build reported “Sem permissão”. With Screen Recording access granted by the operator, reopen `src-tauri/target/debug/bundle/macos/CoplayerCheck.app` and select the synthetic campaign. To rebuild it, run `npm run tauri -- build --debug --bundles app --config '{"identifier":"dev.coplayer.refactor32","productName":"CoplayerCheck"}'`. Follow the [native checklist](platform-proof.md). For each case check panel focus, prior icon visibility, no overlay pixels on success, no new attachment on failure and an empty `data-v1/staging` directory. The attempted shortcut produced no confirmed capture result.

**Automated checks.** `npm run build`, `npm run check:rust`, `npm run test:rust` (48 passed), `node --test scripts/test-markdown.mjs` (7 passed) and `npm run build:desktop` passed. Bundle verification checked the ad hoc signature, ARM64, macOS 14 minimum and runtime 0.159.3.

**Provider evidence.** Five lifecycle tests passed before extraction. The integrated suite includes six lifecycle tests. A local RPC fixture on Unix holds an interrupt open while completion arrives, then returns an error. The confirmed result survives the error and duplicate cancellation. Separate tests inject a startup error at the terminal handler, reject an older epoch and surface a failed persistence callback after one invocation. No real subscription request was made.

**Storage evidence.** The 21 storage tests passed before extraction. All 22 passed after integrating the draft/saved test and again after the separate query change (`09af165`). A temporary SQLite trigger aborts the analysis insert after attachment linking. Reopening preserves the draft and allows a clean retry. Reopening a pending request marks it interrupted and an identical submission creates no new request.

**Lock review.** `prepare_job` reserves the operation, locks provider state and awaits blocking preparation under both guards. The worker locks SQLite only for preparation. The operation guard moves into the prepared job. Terminal handling holds provider state while taking the callback and synchronously locking SQLite. Status and cancellation release SQLite before awaiting the provider. Keep this ordering and never await the provider from inside a storage guard.

## Vue progress · PR #33

- [x] Reproduce the overlay risks with mounted components, controlled IPC promises and a manual clock.
- [x] 1A / 2.1 · Save before every selection change and verify draft and saved IPC payloads.
- [x] 1B / 2.2 · Serialize refreshes, discard stale results and respect manual scrolling.
- [x] 1C · Release partial and late subscriptions, then verify remount.
- [x] 2.3 · Name settings actions, share cancellation and verify capture readiness.
- [x] Run integrated checks and inspect the isolated native app.

**Verification.** All 23 mounted overlay tests passed via `npm run test:overlay`. The 48 Rust and 7 Markdown tests, frontend build, Rust checks and desktop bundle verification passed again. In the isolated native app, the new campaign opened with an empty composer. Returning to the original campaign restored the exact text entered before creation without a manual save. The capture checklist above remains open.

**Baseline.** Six of seven initial tests failed on `2c79273`. Creation skipped the dirty draft, two refreshes during a slow poll triggered three simultaneous reads, and partial registration leaked listeners. First campaign creation passed. Draft, saved and local payload assertions passed before and after the adapter change. The separate branch at `03a8f42` clears timers but leaves in-flight requests valid.

## 1. Caracterizar os riscos do overlay

A cobertura automatizada visível do frontend concentra-se nos [testes de Markdown](../scripts/test-markdown.mjs). Começar com testes focados usando `node --test`, promessas controláveis, relógio simulado e substitutos locais do IPC. Se a decisão depender da montagem do Vue, testar o componente com o mínimo de suporte necessário. Exercitar o fluxo real do componente sem copiar a lógica para o teste.

### 1A. Preservar o rascunho ao criar campanha — risco alto

No [CompactOverlay](../src/components/overlay/CompactOverlay.vue), `switchCampaign` e `switchChat` aguardam `saveDraft`. Já “Nova campanha” abre o diálogo diretamente. Em [CreateCampaignDialog](../src/components/campaigns/CreateCampaignDialog.vue), `submit` chama `campaignCreate`. No [armazenamento](../src-tauri/src/storage/campaigns.rs), `create_campaign` altera `local_selection` na transação. Depois, `onCampaignCreated` aplica o novo workspace. O texto ainda local pode se perder antes dessa substituição.

**Aceite proposto.** Editar o chat A, criar uma campanha e voltar a A. O texto deve reaparecer. Com rascunho alterado, comprovar que a gravação com a revisão correta termina antes da criação. Simular falha e revisão obsoleta. A criação deve ser interrompida, com seleção e texto preservados e erro visível. Cobrir também a primeira campanha, sem chat anterior.

### 1B. Controlar atualizações concorrentes — risco alto

`refreshProviderAndAnalysis` agenda outro ciclo no `finally`. O [diálogo de configurações](../src/components/settings/OverlaySettingsDialog.vue) também dispara `refresh-provider`. Uma atualização manual durante uma consulta pode multiplicar ciclos ou aplicar respostas fora de ordem. Antes de implementar, comparar a branch local `feat/auto-connect-runtime` em `03a8f42`, fora desta base. Ela já limpa temporizadores. Isso não invalida consultas em andamento.

**Aceite proposto.** Disparar atualizações manuais durante uma consulta lenta e verificar um único ciclo periódico. Serializar ou agrupar pedidos, ou descartar resultados obsoletos se houver sobreposição. Inverter a ordem das respostas quando aplicável. Trocar de chat durante a consulta e desmontar o componente antes da resposta. Nenhum retorno tardio deve substituir estado mais recente, atualizar outro chat ou reativar o ciclo após a desmontagem.

### 1C. Encerrar inscrições parciais — risco médio

Em `onMounted`, o array de chamadas `await webview.listen(...)` precisa ficar completo antes de o laço guardar os canceladores. Se uma inscrição falhar, as anteriores podem ficar sem limpeza.

**Aceite proposto.** Fazer a segunda inscrição falhar e desmontar durante uma inscrição pendente. Registrar cada cancelador assim que chegar e liberar cada inscrição criada uma única vez, inclusive as concluídas após a desmontagem. Ao remontar, cada evento deve produzir um único efeito.

## 2. Simplificar a interface por responsabilidade

Depende dos cenários correspondentes da etapa 1. Revisar cada item separadamente, preservando layout, foco, atalhos e mensagens em pt-BR.

1. **Rascunho e seleção.** Reunir as transições de workspace e a gravação por campanha, chat e revisão. Manter os campos e as variantes tipadas `draft` e `saved` no [adaptador de campanhas](../src/lib/campaigns.ts). Comparar os payloads IPC antes e depois, incluindo geração, anexos e IDs de origem.
2. **Atualização e apresentação.** Separar o agendamento e a validade das respostas da rolagem do cartão e do histórico. Durante o streaming, acompanhar o fim apenas se o jogador já estava próximo dele. Testar rolagem manual nas duas visualizações.
3. **Template.** Nomear os handlers que combinam ações de configuração e atualização do provedor. Compartilhar o pedido de cancelamento do cartão e do histórico usando os IDs da mensagem exibida. Reutilizar `captureStatusReady` em `canCaptureNow`, mantendo as condições adicionais de desktop, destino e limite de anexos. Verificar janela e monitor, com e sem permissão.

Extrair quando o nome esclarecer uma decisão ou o ciclo de vida ficar mais fácil de testar. Manter expressões diretas e evitar dividir componentes apenas pelo tamanho.

## 3. Isolar decisões em Rust sem mudar contratos

Pode avançar independentemente da etapa 2 após caracterizar os caminhos afetados. Manter `NewCampaign::validate` junto ao [tipo](../src-tauri/src/campaign.rs) e os [comandos](../src-tauri/src/commands.rs) simples como `get_app_info` diretos. Evitar camadas de serviço automáticas.

### 3A. Envio, conclusão e cancelamento — risco alto

- Em `chat_send`, isolar a escolha entre `Draft` e `Saved` da montagem de `AnalysisJob`. Manter ambas dentro da reserva de [ProviderState::prepare_job](../src-tauri/src/provider/analysis.rs), depois das verificações de sessão e modelo. Testar operação ocupada, modelo inválido e repetição idempotente. `Ok(None)` não deve iniciar tarefa.
- Em [Analysis](../src-tauri/src/provider/protocol.rs), considerar um método que reúna escopo de chat e ID, hoje repetidos em `chat_progress` e `cancel`. Preservar a distinção entre prova e chat, a sessão e o `epoch`. Testar ID divergente, pedido duplicado, reinício e evento tardio. `cancelling` permanece ativo até a confirmação terminal.
- Antes de alterar locks, mapear a ordem de aquisição, as esperas e o acesso ao banco em `prepare_job` e `Inner::finish_analysis`. A leitura não comprova deadlock. Evitar liberar locks mecanicamente. Simular falha de início, erro de gravação e corrida entre conclusão e cancelamento. O callback deve ser consumido uma só vez, a falha deve ficar observável e um resultado tardio deve respeitar o estado terminal.

### 3B. Persistência — risco alto

Em [record_message](../src-tauri/src/storage/messages.rs), separar validação, reconhecimento de reenvio e gravação, preservando a ordem. A repetição idêntica deve ser reconhecida antes de rejeitar uma geração já consumida. Manter na mesma transação a atualização do rascunho, a mensagem, os vínculos de anexos e o pedido de análise quando aplicável. Revisar em diff separado a legibilidade do SQL e do mapeamento de colunas de `analysis_context`, preservando o vínculo explícito campanha/chat.

**Aceite proposto.** Usar os [testes de armazenamento](../src-tauri/src/storage/tests.rs) como base. Cobrir repetição com conteúdo divergente, geração ou revisão antiga, anexo de outro chat e falha após escrita parcial. Confirmar rollback, histórico restrito à origem e recuperação de pedido interrompido ao reabrir o banco, sem reenvio. Repetir os cenários de 3A após integrar as mudanças.

## 4. Trabalhos posteriores e independentes

- **Captura nativa.** Em [platform::capture](../src-tauri/src/platform/capture.rs), avaliar a consolidação da restauração de janelas repetida nos caminhos de erro. Preservar visibilidade anterior, limpeza e retorno de foco. Exigir inspeção nativa com botão e atalho, janela e monitor, sucesso e falha, verificando captura limpa e ausência de arquivos órfãos.
- **Markdown.** Alterar [renderização](../src/components/markdown/MarkdownContent.vue) ou [parser](../src/lib/markdown.ts) somente diante de necessidade concreta. Preservar streaming, rolagem e tratamento seguro de links. Verificar conteúdo parcial e URLs inseguras.

## Verificações propostas para cada entrega

Executar `npm run build`, `npm run check:rust`, `npm run test:rust`, `node --test scripts/test-markdown.mjs` e os testes específicos da mudança. Para alterações desktop ou de inicialização, acrescentar `npm run build:desktop`. Validar mudanças de IPC e integração no aplicativo nativo conforme os [critérios de aceite](acceptance-criteria.md).

Registrar evidências e pendências por cenário na implementação futura. Builds, prévia web e simulações não demonstram acesso real à assinatura, captura, overlay ou Gaming Mode. O aceite da subfase continua separado.
