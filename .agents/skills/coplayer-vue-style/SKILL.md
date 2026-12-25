---
name: coplayer-vue-style
description: Apply Lucca’s style when implementing, refactoring, or reviewing Coplayer’s Vue 3 components, composables, TypeScript, and UI tests (.vue and .ts in src/). Include requests to apply “my style” to the frontend. For IPC changes, cover the TypeScript consumer. Skip Rust-only or documentation-only tasks.
---

# Vue and TypeScript in Coplayer

Follow AGENTS.md and the project tooling. Stay within the active subphase and preserve the requested behavior. Limit reviews to the relevant code. Write code and identifiers in English and UI text and product documentation in Brazilian Portuguese (pt-BR).

## Control flow and responsibilities

- In new TypeScript, avoid `else`, `else if`, and ternaries. Handle missing values, failures, and unnecessary work first with an early return, an appropriate exception, or `continue`. Use `??` only for nullish values. For variants, prefer a discriminated union and exhaustive handling.
- Keep templates declarative. Use `v-if` and `v-else` for mutually exclusive views. Move complex expressions into pure computed properties. Reserve watchers for side effects and remove listeners on unmount.
- Name each action with a verb and an object. Use local functions for pure steps and composables for shared reactive behavior. Type props and events without mutating props directly. Keep business rules in Rust and IPC calls in the existing adapter.
- Reuse typed contracts. Use a named `type` or `interface` for data that crosses IPC, has more than three fields, or appears in more than two places. Validate unknown input at the boundary. Avoid `any` and casts that hide errors.
- When a function exceeds roughly 20 lines or nests decisions, look for a step worth naming. Avoid fragmenting clear code. Comment only on non-obvious reasons in one or two lines above the statement, outside expressions.

## Review example

Before the change, the template mixes selection and fallback logic.

```vue
<span>{{ activeChat ? activeChat.title ?? fallback : fallback }}</span>
```

After the change, use `{{ chatTitle }}` in the template and derive the value in `<script setup lang="ts">`. This example uses reactive props.

```ts
import { computed } from "vue"

type Chat = { title: string | null }
const props = defineProps<{ activeChat: Chat | null; fallback: string }>()

const chatTitle = computed(() => props.activeChat?.title ?? props.fallback)
```

Verify that an empty title stays empty and a missing title uses the fallback. When testing asynchronous changes, prioritize observable regressions such as a late response appearing in the wrong chat. Avoid duplicating coverage or testing Vue itself. Run the checks in AGENTS.md and verify IPC changes in the native app.
