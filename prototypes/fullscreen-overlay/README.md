# Estudo do overlay de tela inteira

Protótipo visual independente do aplicativo, solicitado em 2026-11-07. Combina superfícies translúcidas inspiradas na referência do Perssua com chat central, sessões à esquerda e contexto da campanha à direita.

**Preservado como referência para uso futuro no projeto**, a pedido do jogador em 2026-11-07. Consulte a [referência de interface](../../docs/interface-reference.md) para as decisões de layout, imagem estática e orientações de reaproveitamento na implementação real.

## Abrir

Na raiz do repositório, com as dependências existentes instaladas:

```sh
npm exec vite -- --config prototypes/fullscreen-overlay/vite.config.ts
```

Acesse **http://127.0.0.1:5174/**. Não exige outro `npm install`, nem altera o ponto de entrada do aplicativo. A fonte DM Sans é carregada opcionalmente do Google Fonts; sem acesso à rede, a interface usa as fontes locais do sistema.

## Experimentar

- Selecione uma das três conversas e use a busca na barra esquerda.
- Crie uma conversa e escreva uma mensagem. `Enter` adiciona à prévia; `Shift+Enter` quebra a linha. Cada sessão mantém seu rascunho, anexos e mensagens enquanto a página estiver aberta.
- Anexe até quatro imagens de exemplo; remova ou abra uma miniatura. As imagens são um atlas SVG original, não capturas reais.
- Fixe/desafixe a orientação de uma conversa. A aba **Fixadas** reúne as orientações da campanha.
- Use **Voltar ao cenário** ou `Esc` para fechar a camada e ver as orientações fixadas sobre o atlas. Reabra pelo botão ou `⌘/Ctrl + Shift + Espaço`, com a página em foco.
- Recolha as laterais pelos ícones do cabeçalho. Até 1100 px, abrem como painéis sobre o chat, um de cada vez.
- Em **Aparência**, ajuste a opacidade do chat. **Expandir prévia** usa somente a tela cheia do navegador.

## Limites

Todos os textos, prioridades e conversas são exemplos estáticos. Mensagens novas exibem apenas um recibo da interação, sem resposta de IA. O seletor de perfil explora o controle visual e não modifica os exemplos.

Recarregar a página restaura a demonstração; não há persistência. Não há captura de tela, IPC, autenticação, provedor, monitoramento, integração de jogo ou atalhos globais. O atlas é uma ilustração estilizada, sem pretensão de fidelidade cartográfica. A demonstração no navegador não valida overlay nativo, retorno de foco, Gaming Mode ou critérios funcionais do produto.

## Verificar

```sh
npm exec vue-tsc -- --noEmit -p prototypes/fullscreen-overlay/tsconfig.json
npm exec vite -- build --config prototypes/fullscreen-overlay/vite.config.ts
```

O build fica em `.local/fullscreen-overlay-dist`, fora do Git. Capturas e outros artefatos temporários de revisão devem permanecer em `.local/validation/overlay-design`. A evidência de revisão está no plano de implementação; nenhuma subfase funcional é concluída por este estudo.
