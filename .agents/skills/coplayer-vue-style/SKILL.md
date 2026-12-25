---
name: coplayer-vue-style
description: Aplique o estilo do Lucca ao implementar, refatorar ou revisar componentes Vue 3, composables, TypeScript e testes da interface do Coplayer (.vue e .ts em src/). Inclui pedidos de “meu estilo” no frontend. Em mudanças de IPC, cubra o consumidor TypeScript. Exclua tarefas exclusivamente Rust ou de documentação.
---

# Vue e TypeScript no Coplayer

Siga AGENTS.md e as ferramentas do projeto. Preserve a subfase e o comportamento pedido. Restrinja a revisão ao trecho relevante. Escreva código e identificadores em inglês, textos da interface e documentação em pt-BR.

## Fluxo e responsabilidades

- No TypeScript novo, evite `else`, `else if` e ternários. Trate ausência, falha e trabalho desnecessário primeiro com retorno, exceção adequada ou `continue`. Use `??` apenas para ausência. Para variantes, prefira uma união discriminada e seleção exaustiva.
- Mantenha o template declarativo. Use `v-if` e `v-else` para alternativas visuais exclusivas. Extraia expressões difíceis para propriedades computadas puras. Reserve observadores para efeitos e remova listeners ao desmontar.
- Dê a cada ação um nome com verbo e objeto. Use funções locais para passos puros e composables para comportamento reativo compartilhado. Tipifique props e eventos, sem alterar props diretamente. Mantenha regras de negócio em Rust e chamadas IPC no adaptador existente.
- Reutilize contratos tipados. Nomeie com `type` ou `interface` dados que cruzam IPC, têm mais de três campos ou aparecem em mais de dois lugares. Valide entradas desconhecidas na fronteira. Evite `any` e coerções que escondem erros.
- Ao passar de cerca de 20 linhas ou aninhar decisões, procure um passo que mereça nome. Evite fragmentar código claro. Comente só motivos não evidentes em uma ou duas linhas acima da instrução, fora de expressões.

## Exemplo de revisão

Antes, a seleção e o fallback ficam misturados no template.

```vue
<span>{{ activeChat ? activeChat.title ?? fallback : fallback }}</span>
```

Depois, use `{{ chatTitle }}` com a derivação em `<script setup lang="ts">`. O trecho ilustra props reativas.

```ts
import { computed } from "vue"

type Chat = { title: string | null }
const props = defineProps<{ activeChat: Chat | null; fallback: string }>()

const chatTitle = computed(() => props.activeChat?.title ?? props.fallback)
```

Confira se o título vazio continua vazio e a ausência usa o valor padrão. Ao testar alterações assíncronas, priorize regressões observáveis, como uma resposta tardia aparecer no chat errado. Evite duplicar cobertura ou testar o Vue. Siga as verificações de AGENTS.md e valide IPC no app nativo quando alterado.
