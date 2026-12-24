# Referências de interface — overlay compacto e tela inteira

## Overlay compacto (referência ativa para a implementação)

**Referência adotada em 2026-12-24 (PR #5 + releitura do PR #23 / issue #20).** Por escolha confirmada pelo jogador, a interface do aplicativo desktop segue a releitura visual do overlay compacto em [`docs/referencias/overlay-compacto/overlay-releitura.jpg`](referencias/overlay-compacto/overlay-releitura.jpg) (PR #23), derivada da referência base em [`docs/referencias/overlay-compacto/overlay.png`](referencias/overlay-compacto/overlay.png) (PR #5):

![Releitura visual do overlay compacto](referencias/overlay-compacto/overlay-releitura.jpg)

- **Camada transparente sob demanda (macOS):** ocupa a área visível do monitor do jogo mantendo o mapa livre no centro e no topo, com abertura/fechamento por `⌘⇧Espaço` ou ícone flutuante e fechamento com retorno de foco ao jogo por `Esc` ou clique no fundo transparente.
- **Painéis compactos com micro-LED azul discreto:** lateral esquerda `Conversas` (`F1`, atalho local do overlay) com ícone do Coplayer, indicador limpo de ponto único na conversa ativa, criação de chat e botão `Histórico`; lateral direita `Campanha` (`F2`, atalho local do overlay) com seletor de campanha, subtítulo `Victoria 3 · versão`, DLCs confirmadas e acesso a configurações (`⚙`, incluindo assinatura, captura e provas técnicas 0.2/0.3).
- **Card compacto de resposta e barra de entrada no rodapé:** substitui texto solto e ícone de onda de voz por um card escuro translúcido legível sobre qualquer terreno (com título `Coplayer · chat`, estado/modelo real, cancelamento e ação de expandir `⤢`) acima da barra `Pergunte ao Coplayer ou compare caminhos...` com captura (`📷`), chips inline removíveis (`Captura 1 ×`) e botão circular de envio explícito (`↑`).
- **Escopo real:** seções conceituais de subfases futuras presentes na imagem (`Objetivo`/`Prioridades` da 2.2, `Orientações fixadas` / botão fixar da 2.5 e modo `Comparativo` da 2.6) não são simuladas nem exibidas até a implementação de seus contratos no núcleo Rust.
- **Limites:** esta referência orienta o visual e a interação, mas não substitui o aceite nativo de overlay, captura limpa, foco, assinatura ou Gaming Mode.

---

## Exploração anterior — overlay de tela inteira

**Referência preservada em 2026-11-07.** Mantida no repositório com seu protótipo fonte em `prototypes/fullscreen-overlay/` para consulta e eventual reaproveitamento de componentes visuais. Ajustes de detalhe continuam possíveis; a referência não representa entrega ou validação das integrações nativas.

![Layout do Coplayer com sessões à esquerda, chat central e informações da campanha à direita](design/fullscreen-overlay.jpg)

A imagem contém somente conteúdo fictício e o atlas ilustrativo original do protótipo. Não é captura de uma campanha real.

## Composição a preservar

- **Camada de tela inteira:** ocupa o monitor do jogo, mantendo o jogo perceptível ao fundo. O cabeçalho reúne a identidade do Coplayer, aparência e fechamento.
- **Lateral esquerda:** campanha selecionada, nova sessão de chat, busca e lista de sessões daquela campanha. Campanha e sessão são conceitos distintos.
- **Centro:** conversa ativa, comparações, referências a capturas e campo de mensagem na base. Largura de leitura limitada mesmo em monitores largos; abrir a conversa posiciona a leitura na mensagem mais recente.
- **Lateral direita:** informações compartilhadas da campanha, com abas Resumo e Fixadas. O resumo apresenta objetivos por prioridade, situação conhecida e lacunas. Mostrar origem e atualização, sem sugerir monitoramento em tempo real.
- **Laterais recolhíveis:** podem permanecer abertas em monitores largos. Em espaços menores, abrir uma lateral de cada vez sobre o chat.
- **Orientações fixadas sobre o jogo:** são diferentes de informações apenas exibidas na lateral. Permanecem compactas quando o painel completo fecha; sua interação pertence ao painel aberto.

## Direção visual

Superfícies translúcidas inspiradas na referência do Perssua, com fundo escurecido, bordas discretas, cantos arredondados e verde suave como destaque. O centro deve ser mais opaco que as laterais para preservar o contraste de textos longos sobre a imagem do jogo.

Valores de referência presentes no CSS, sujeitos à adaptação para escala e acessibilidade:

| Elemento | Referência do protótipo |
| --- | --- |
| Fonte | DM Sans; fontes do sistema como alternativa |
| Texto principal | `#e8eae5` |
| Destaque | `#c3d8ae` |
| Superfície do chat | RGB `24, 30, 27`; opacidade inicial de 84% |
| Superfície das laterais | RGB `30, 37, 32` / `32, 40, 34`; opacidade de 77% |
| Raio dos painéis | 15 px |
| Desfoque de fundo | 24 px |
| Colunas na faixa desktop padrão | 228 px / centro flexível / 290 px |
| Largura de leitura central | Até 800 px, incluindo espaçamento interno |
| Intervalo entre colunas | 14 px |
| Laterais sobre o chat | Até 1100 px de largura de viewport |

O [CSS do protótipo](../prototypes/fullscreen-overlay/style.css) é a fonte dos valores exatos e das variações responsivas. O atlas, a campanha fictícia, os textos de exemplo e os avisos de demonstração são material do estudo, não conteúdo do aplicativo final.

## Fonte reutilizável

- [Protótipo e instruções de execução](../prototypes/fullscreen-overlay/README.md).
- [Composição Vue e interações visuais](../prototypes/fullscreen-overlay/OverlayPrototype.vue).
- [Estilos](../prototypes/fullscreen-overlay/style.css), [ícones](../prototypes/fullscreen-overlay/Icon.vue) e [marca](../prototypes/fullscreen-overlay/assets/mark.svg).

O código permanece em `prototypes/fullscreen-overlay`, separado do aplicativo. Não depende de o servidor de prévia continuar rodando; os arquivos permitem reabri-lo pelos comandos documentados. Nenhuma dependência adicional foi introduzida.

## Como utilizar na implementação posterior

1. Ler esta referência e abrir o protótipo antes de implementar ou redesenhar a interface do usuário.
2. Preservar a hierarquia campanha → sessões e a composição de três áreas; transportar os componentes visuais gradualmente, dentro da subfase solicitada.
3. Substituir dados e estados demonstrativos pelos contratos reais do núcleo Rust. Não transportar a lógica de exemplos em memória como implementação de campanhas, persistência, fila ou análise.
4. Usar a captura real no lugar do botão de anexar exemplo; aplicar as regras existentes de captura limpa, envio explícito e foco. O seletor de perfil demonstrativo e o recibo de mensagem não implementam assistência.
5. Substituir a tela cheia do navegador pela integração de plataforma apropriada. Validar overlay, foco, atalhos, captura e entrada no aplicativo nativo, incluindo as limitações específicas de macOS e SteamOS.

As regras de [produto](product-decisions.md), os [aceites](acceptance-criteria.md) e o [plano de implementação](implementation-plan.md) continuam sendo as fontes dos comportamentos funcionais. Esta referência orienta a apresentação e não antecipa a conclusão de nenhuma subfase.
