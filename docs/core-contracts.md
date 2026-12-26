# Contratos da base local — 0.5

Consolidação inicial para macOS. O jogador adiou a 0.4/Legion; o núcleo não declara suporte Linux ou Gaming Mode. Os contratos de plataforma podem mudar após essa prova. Campanhas, chats e histórico de análises começam nas subfases 1.1–1.4.

## Responsabilidades

- `platform`: seleciona janela por ID/PID, consulta permissões e executa captura/foco pelo bridge macOS. Oculta e restaura as superfícies do Coplayer; fornece a imagem ao armazenamento. Não chama o provedor.
- `storage`: valida imagens, aplica limites, emite IDs, controla arquivos e catálogo SQLite. Não conhece janelas, autenticação ou análise.
- `provider`: gerencia app-server, autenticação e estados da análise. Resolve IDs de anexos importados no armazenamento; não aceita caminhos enviados pela interface. Uma análise ativa impede importação/remoção na sua coleção.
- `src/lib`: DTOs e chamadas Tauri. `Attachment` é compartilhado pelas duas provas; a interface apresenta o estado e não decide a validade do arquivo.

As coleções `capture` e `import` são independentes nesta etapa. A 1.2 fará a associação explícita entre anexos e mensagens de uma campanha/chat. Nenhuma captura do jogo é promovida automaticamente a entrada do modelo.

## IPC

`Attachment`: `id`, `name`, `mime`, `bytes`, `width`, `height`, `createdAtMs`, `available`, `previewDataUrl`. Sem caminhos de disco. Arquivo ausente ou com hash divergente mantém metadados visíveis, com `available=false` e preview vazio; o envio é rejeitado pelo núcleo.

`provider_images` recupera anexos importados; `platform_status` recupera capturas. `provider_import_images` abre o seletor nativo e adiciona um lote completo ou nenhum. Remoção requer ID e verifica a coleção. `provider_analyze` resolve IDs antes de iniciar a análise; duplicatas, IDs de outra coleção e arquivos adulterados são recusados. `platform-capture` só é emitido depois de persistir o anexo; a UI elimina duplicatas por ID.

`get_attachment_policy` provides the current limits to both screens. Mutating commands return success or an error in Portuguese. The UI reloads authoritative state as needed. Provider events remain scoped by process generation, thread and turn, with distinct terminal states. On launch, the app starts the bundled runtime in the background to recover a saved session. Pending analyses are never resent on launch, and opening the login browser requires a player action. The main window refreshes `provider_status` on `provider-updated` during runtime startup and manual shutdown.

Os próximos contratos de domínio deverão incluir `campaignId`, `chatId` e `requestId`, validados pelo Rust; IDs de contexto virão do núcleo. Esses campos não são adicionados ficticiamente às provas sem campanhas.

## Armazenamento e recuperação

Raiz: diretório local do aplicativo, subdiretório `data-v1/`:

- `coplayer.sqlite3`: catálogo, SHA-256 e estado de exclusão. Migração SQL transacional e versão em `PRAGMA user_version`; versão mais nova é recusada sem downgrade.
- `attachments/`: PNG/JPEG com nomes gerados internamente. Arquivos escritos e sincronizados antes do commit dos metadados. Falha no lote reverte o catálogo e remove arquivos criados pelo lote.
- `staging/`: saída temporária da captura nativa; removida após persistência/falha e reconciliada ao iniciar.

Diretórios privados `0700`, banco e anexos `0600` no macOS. SQLite embutido por `rusqlite`, sem instalação de serviço ou SQLite pelo jogador. Conexão com bloqueio exclusivo impede duas instâncias de reconciliar arquivos simultaneamente; tempo de espera de cinco segundos. A base não configura workspaces concorrentes nem sincronização.

Excluir primeiro grava um marcador no banco, depois remove o arquivo. Se houver interrupção, o anexo não reaparece; a próxima abertura tenta concluir a limpeza. Arquivos sem registro vivo são limpos somente quando têm nomes gerados por este catálogo dentro de suas pastas. Não há varredura ou limpeza das pastas antigas `proof-0.2/images` e `platform-proof/captures`.

O runtime continua em `proof-0.2/runtime-home` para preservar a autenticação isolada existente. Seus bancos/logs não pertencem ao catálogo Coplayer. Remover o arquivo gerenciado não comprova exclusão de cópias internas do runtime ou retenção remota; H08 completo permanece na 2.7.

## Limites locais

- Quatro anexos por coleção de prova.
- 8 MiB por imagem e 24 MiB por coleção.
- PNG/JPEG decodificáveis, no máximo 4096 pixels por lado; leitura e alocação limitadas.
- Captura nativa reduz a resolução proporcionalmente até 4096 pixels; importação acima do limite é rejeitada, sem alteração silenciosa do original.
- Pergunta: 16.000 bytes; resposta: 256 KiB, com falha explícita ao exceder.

São decisões locais para o protótipo; não representam limites publicados da assinatura. A associação futura de anexos a mensagens preservará a validação no núcleo.

## Empacotamento

`src-tauri/runtime-manifest.json` (macOS ARM64) e `src-tauri/runtime-manifest.linux-x64.json` (Linux x86_64) fixam versão, plataforma, artefato e hashes. O preparador seleciona o manifesto pelo ambiente de build e recusa plataformas não definidas; versão e hash esperado são compilados no adaptador Rust conforme o alvo. `npm run build:desktop` executa também `verify:bundle`, verificando identidade, mínimo macOS 14.0, executáveis e SHA-256 do runtime dentro do pacote. `npm run build:desktop:linux` extrai o AppImage para verificar executáveis ELF x86_64, hash do runtime e execução de `--version`. A prova Linux é inicial e não comprova assinatura, captura ou Gaming Mode.

Node é somente ferramenta de desenvolvimento/build. O aplicativo distribui Rust, WebView, SQLite e runtime fixado. Nenhuma prova desta etapa equivale à instalação limpa, assinatura/notarização Apple ou validação de Gaming Mode.

## Campanhas e chats — 1.1

Migração v2 adiciona `campaigns`, `campaign_configurations`, `chats` e `local_selection`, sem transformar anexos das provas em anexos de campanhas. A migração é transacional; falha preserva schema e dados anteriores, e schema futuro continua sendo recusado.

- `campaign_workspace` retorna campanhas, seleção, chats da campanha selecionada e configuração de origem do chat ativo. Nenhuma seleção é guardada no localStorage.
- `campaign_create` recebe nome, versão, nomes das DLCs ativas e as confirmações `dlcsConfirmed`/`noDlcsConfirmed`. O núcleo normaliza espaços, rejeita nomes vazios, duplicatas e limites excedidos. A lista vazia exige ambas as confirmações; uma lista preenchida rejeita confirmação contraditória de jogo sem DLCs. Nome (120 bytes), versão (80 bytes), até 64 DLCs (120 bytes cada).
- Criação de campanha, configuração inicial, primeira conversa e seleção acontece em uma transação. A configuração registra `source=player` e horário; é imutável por trigger. Não representa identificação visual nem suporte validado à versão informada.
- `campaign_select`, `chat_create` e `chat_select` retornam o estado autoritativo. IDs são gerados no Rust. Chaves estrangeiras compostas impedem associar chat/configuração/seleção a outra campanha.
- `chat_save_draft` exige campanha, chat e revisão esperada; atualizações antigas são rejeitadas. O rascunho admite até 16.000 bytes, preserva quebras de linha e não admite NUL. A interface salva explicitamente ou antes de trocar de chat/campanha; antes de encerrar, o jogador deve salvar alterações pendentes.
- `analysis_context` resolve e valida a configuração pelo par explícito campanha/chat, sem inferir contexto a partir da seleção global. É usado na leitura da sessão; o envio integrado deverá usar esse mesmo vínculo na 1.3.

Nesta etapa, chats preservam título, rascunho e configuração de origem; não há envio de mensagens nesses chats. A prova técnica 0.2 continua independente, efêmera e sem acessar contexto de campanhas. As subfases 1.2/1.3 integrarão anexos, pedidos e respostas persistentes; 2.4 adicionará mudanças de configuração e reavaliação. Não alterar registros históricos para implementar essas etapas.

## Composição e captura — 1.2

A migração v3 acrescenta `draft_generation` ao chat, `owner_chat_id`/`message_id` aos anexos e a tabela `messages`. Anexos anteriores continuam sem proprietário de chat e restritos às respectivas provas. Limites de quatro imagens, 8 MiB por imagem e 24 MiB totais passam a valer por rascunho, sem contar imagens de mensagens já registradas.

- `DraftTarget` contém `campaignId`, `chatId`, `generation`. `chat_capture` recebe esse destino; o atalho resolve o chat selecionado no núcleo antes da captura. A janela e o destino são mantidos durante a operação. A conclusão revalida a geração: se houve registro de mensagem durante a captura, a imagem atrasada é rejeitada e o staging removido. Se apenas mudou a seleção, a imagem permanece no chat original.
- O evento `chat-capture` identifica destino e anexo. A UI só adiciona a prévia ao rascunho correspondente; o evento não sobrescreve texto nem troca a seleção de campanha. O registro no catálogo é autoritativo, mesmo se a notificação não alcançar a janela.
- `chat_remove_attachment` valida campanha/chat/geração e só remove anexo do rascunho. Comandos de remoção/envio das provas não acessam imagens dos chats. Imagens históricas não são removíveis por esse comando; exclusão histórica permanece na 2.7.
- `chat_submit_message` recebe destino, revisão do texto, texto e IDs dos anexos revisados. Rejeita mensagem vazia, IDs duplicados/externos, lista desatualizada e arquivos ausentes/adulterados. Uma transação registra mensagem/configuração, associa anexos e limpa o rascunho, incrementando revisão e geração. Repetir a mesma geração/conteúdo retorna a mensagem existente; outro conteúdo é recusado.
- O estado persistido é `local_only`: mensagem registrada localmente, **ainda não enviada à IA**. Não é sucesso de análise, fila ou promessa de processamento posterior. Nenhum comando de captura/composição inicia runtime, provedor ou reenvio no reinício. A 1.3 deverá oferecer envio explícito e estados reais de análise, inclusive para qualquer mensagem local anterior que o jogador decidir enviar.
- Histórico retorna texto e contagem de anexos sem carregar todas as imagens em base64. `chat_message_attachments` carrega as prévias de uma mensagem explicitamente escolhida e verifica pertencimento, bytes e hash. Rascunhos preservam suas prévias limitadas e a UI permite ampliá-las.

Atalho ⌘⇧9 agora sempre captura para o chat selecionado, inclusive com outra aba aberta. Sem campanha/chat ele falha sem guardar uma imagem sem destino. A prova 0.3 continua capturando somente para sua coleção pelo botão próprio. Seleção da janela nativa continua efêmera por identidade ID/PID; após reiniciar é necessário selecionar a janela novamente.

- **Custom capture shortcut (SQLite v8):** `app_settings` stores one optional normalized `capture_shortcut` accelerator; `NULL` means the platform default. `platform_status` returns `captureShortcut` and `captureShortcutCustom`. `platform_set_capture_shortcut` accepts a canonical accelerator or `null` to restore the default, requires Ctrl/⌘/Alt with a single key and a combination different from the panel shortcut, dynamically swaps the registered global shortcut with rollback on OS refusal, and persists only after registration succeeds. Startup restores the saved accelerator or falls back to the default with `shortcutError` populated.


O bundle macOS agora usa assinatura ad hoc explícita (`bundle.macOS.signingIdentity="-"`), conforme a [configuração oficial do Tauri](https://v2.tauri.app/distribute/sign/macos/#ad-hoc-signing). `verify:bundle` também verifica assinatura estrita, identificador `dev.coplayer.desktop`, vínculo do Info.plist e selo dos recursos, preservando o hash oficial do runtime. É um pacote local sem certificado Apple/notarização; autorizações do macOS podem precisar ser renovadas após rebuild. Uma assinatura válida não comprova autorização de captura.

## Envio e análise no chat — 1.3

- A migração v4 cria `chat_analyses`, vinculada à mensagem, e limita o banco a um pedido pendente. As mensagens anteriores continuam disponíveis como registros locais. Ao abrir o banco, um pedido ainda pendente é marcado como interrompido.
- `chat_send` aceita um rascunho revisado ou uma mensagem local escolhida explicitamente. O núcleo resolve a configuração de origem, verifica os arquivos, valida o modelo e registra o pedido antes de chamar o provedor. Um envio repetido com a mesma origem não cria nova análise. Atalhos e outras ações de captura continuam apenas locais.
- Para cada pedido, o adaptador confirma a conta ChatGPT e abre um thread efêmero. O pedido inclui a configuração informada, o texto, as imagens selecionadas e a última troca bem-sucedida do mesmo chat, quando houver. O contexto histórico usa somente texto e limita a resposta anterior a 4.000 caracteres. O pedido não inclui o nome local da campanha.
- `chat_analysis_status` e `chat_cancel_analysis` verificam o vínculo entre campanha, chat e mensagem. O resultado terminal é persistido apenas uma vez. Texto de pedidos com falha ou interrupção é exibido como parcial. A prova técnica usa a mesma exclusão de execução do runtime e conserva a própria coleção de anexos.

## Campaign memory and visual follow-ups — M1–M6

- **Recent conversation history within a dynamic token budget (M1):** replaces the single-exchange lookup and fixed 4,000-character / 16,000-byte cuts with a bounded SQLite read (`LIMIT 64` plus exact omission counts) of completed exchanges (`status='completed'`) keyed by `(campaign_id, chat_id)`, using `rowid` to resolve equal timestamps. For saved local messages sent later, the window stops strictly before `(created_at_ms, rowid)`. Rust reserves capacity for instructions, output, campaign context, and the current turn (rejecting oversized current requests before inserting `chat_analyses` or calling the provider), then packs complete exchanges newest-first, stopping before the first exchange that does not fit, and emits them oldest-first.
- **Automatic historical screenshot reuse (M2):** preserves strict file, size, and SHA-256 verification for up to 4 current images / 24 MiB (blocking submission on failure). On every explicit send, including text-only follow-ups, Rust selects up to 4 additional historical images (up to 24 MiB) from completed exchanges in the selected chat window newest-turn-first, preserving original image order within each turn and respecting the combined model token budget. Deleted, missing, corrupt, or over-budget historical images are counted as omitted without blocking the question. The provider adapter interleaves each historical turn (`historical_exchange_player`, its `localImage` items, `historical_exchange_assistant`) chronologically before the current request and its images.
- **Structured output and readable reply streaming (M3):** campaign chat sends pass a strict `outputSchema` (`schemaVersion: 1`, `reply`, `proposals`) on `turn/start` in a single subscription request, leaving proof 0.2 (`provider_analyze`) unchanged. During `item/agentMessage/delta`, the incremental Rust extractor (`extract_streaming_reply`) surfaces only the decoded top-level `"reply"` string without leaking raw JSON or applying partial proposals. On terminal completion, if `"reply"` is readable but `"proposals"` is malformed or references an unknown `evidenceId`, the readable reply is retained and the entire proposal set is discarded with an unchanged-memory detail.
- **Trustworthy local memory and migration v5 (M4):** `memory.sql` (`PRAGMA user_version = 5`) adds `campaign_memory_state`, `campaign_memory_commits`, `campaign_items`, `campaign_observations`, `campaign_pending_confirmations`, and `campaign_summaries` while preserving all v1–v4 records. Rust canonicalizes indicator keys across varying labels, discards hypothetical utterances (`"E se eu jogasse com..."`), routes goal targets, uncertain readings, conflicts, priority/country changes, and assistant suggestions to pending confirmations (`campaign_resolve_confirmation`), and commits validated change sets atomically keyed by `message_id` and guarded by `memory_revision` and `observed_at_ms` stale-conflict checks.
- **Local summary and selective cross-chat context (M5):** `campaign_summaries` updates only when facts or pending confirmations change. On explicit send, Rust selects structured campaign facts filtered strictly by `campaign_id` (excluding post-target facts for older saved messages), prioritizing country, in-game date, ordered priorities, active objectives, confirmed targets, player corrections, and question-relevant indicators (including fiscal constraints for costly diplomatic/military/construction questions), never transferring raw transcripts, cross-chat attachments, or the local campaign name.
- **Compact panel, full memory view, corrections, and configuration updates (M6):** `Workspace` includes `memory?: CampaignMemoryView`. `CampaignPanel` renders the main objective, priorities, known situation, and shortcuts to `CampaignMemoryDialog` (`Ver memória completa` and `Versão / DLCs`). `campaign_correct_memory` records player corrections without a new screenshot, marking the prior record `corrected` with historical links. `campaign_update_configuration` inserts a new immutable `campaign_configurations` row and flags prior decisions/observations with `needs_reevaluation = 1`. `campaign_branch_from_save` creates a separate campaign with empty history and optional copy of active objectives, priorities, and confirmed targets while preserving the original campaign. The `campaign-memory-updated` event refreshes only the originating campaign without overwriting unsent drafts or unrelated campaigns.

## Game identity and configuration (G1–G5)

- The compact overlay loads `game_catalog` once per mount. Each entry supplies the game kind, optional preset ID, display name, version requirement, DLC policy, known DLCs, labels and placeholders. Workspace campaigns carry the same presentation metadata without the known DLC list. The custom entry describes the form. A saved custom campaign displays the player's title.
- `campaign_create` accepts `game: {kind: "builtin", gameId: "victoria3"}` or `game: {kind: "custom", customName, processHint?}`. Omitted game selection defaults to Victoria 3 for older clients. Custom titles and nonempty hints are bounded to 120 UTF-8 bytes each. Hints identify application names and cannot contain path separators. Blank hints are absent.
- Victoria 3 requires a version and a reviewed checklist. Empty lists require an extra explicit confirmation. Custom games accept an empty version and optional expansion names. They persist both confirmation flags as false. The shared limits are 80 bytes for versions and 64 case-insensitively distinct DLC names of up to 120 bytes each.
- SQLite v6 rebuilds campaigns and configurations in a transaction with foreign key enforcement temporarily disabled on the exclusive connection. A foreign key check must pass before commit. Earlier campaigns inherit the Victoria 3 preset. Triggers protect game identity and configuration history. Configuration edits append snapshots. Branches always inherit the source game, including its hint, regardless of the submitted selection.
- Requests bind to the originating campaign through completion. Both historical and current configuration blocks carry `game`, `gameKind`, nullable `version`, `activeDlcs` and `dlcsStatus` (`confirmed`, `confirmed_none`, `optional_specified` or `unspecified`). The player-supplied game title is quoted as untrusted data. Local campaign names and application hints stay local. Stable memory keys `country` and `in_game_date` also represent the controlled entity and turn or era. Commodity aliases and fiscal relevance boosts belong to Victoria 3.
- The macOS bridge enumerates candidate windows and reports the foreground PID. Rust compares application names only. It prefers the largest matching foreground window, then the largest match elsewhere, then the largest foreground window. Before campaign creation all registered presets participate. Custom games without a hint skip both matching steps. Switching campaigns clears automatic affinity and invalidates in-flight detection while preserving manual selection.
- To extend the catalog, define a preset module in `src-tauri/src/game/`, register its static preset in `BUILTIN_GAMES` and test its policies, matching, memory and guidance. Keep preset IDs stable across releases.
