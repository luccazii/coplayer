<script setup lang="ts">
import { onMounted, ref } from "vue";
import { getMcpPreferences, saveMcpPolicy, undoMcpChange, type MemoryChange, type MemoryPolicy } from "../../lib/sharing";

const categories: Record<string, string> = {
  objective: "Objetivos", constraint: "Restrições", priority: "Prioridades",
  decision: "Decisões", event: "Eventos", indicator: "Indicadores",
  goal_target: "Metas", country: "País", preference: "Preferências", plan: "Planos",
};
const sources: Record<string, string> = {
  player_statement: "Declaração do jogador", player_clarification: "Esclarecimento",
  external_context: "Contexto externo", recommendation: "Recomendação", inference: "Hipótese",
};
const policy = ref<MemoryPolicy>();
const history = ref<MemoryChange[]>([]);
const busy = ref(false);
const message = ref("");

function status(change: MemoryChange) {
  if (change.undone) return "Desfeita";

  if (change.current) return "Atual";

  if (change.review === "pending") return "Aguardando confirmação";

  return change.review === "dismissed" ? "Recusada" : "Anterior";
}

async function refresh(change?: MemoryChange) {
  busy.value = true;
  message.value = "";

  try {
    if (change) await undoMcpChange(change);

    const data = await getMcpPreferences();
    if (!policy.value) policy.value = data.policy;

    history.value = data.history;
    if (change) message.value = "Alteração desfeita.";
  } catch (cause) {
    message.value = String(cause);
  } finally {
    busy.value = false;
  }
}

async function toggle(key: keyof MemoryPolicy, event: Event) {
  if (!policy.value || busy.value) return;

  const input = event.currentTarget as HTMLInputElement;
  const next = { ...policy.value, [key]: input.checked };
  busy.value = true;
  message.value = "";

  try {
    await saveMcpPolicy(next);
    policy.value = next;
  } catch (cause) {
    input.checked = policy.value[key];
    message.value = `Não foi possível salvar. ${String(cause)}`;
  } finally {
    busy.value = false;
  }
}

onMounted(() => refresh());
</script>

<template>
  <div class="memory-policy">
    <template v-if="policy">
      <label class="auto-update">
        Atualizar campanha automaticamente
        <input id="mcp-automatic" type="checkbox" role="switch" :checked="policy.automatic" :disabled="busy" @change="toggle('automatic', $event)" />
      </label>
      <p>Permite que o assistente registre informações de conversas e capturas. O assistente pode registrar sua confirmação ou recusa por voz. Você pode confirmar país, data do jogo, versão e DLCs por voz. Exclusões de dados, privacidade e segurança continuam no Coplayer.</p>
      <details>
        <summary>Privacidade avançada</summary>
        <label>
          <input id="mcp-active-only" type="checkbox" :checked="policy.activeOnly" :disabled="busy" @change="toggle('activeOnly', $event)" />
          Compartilhar somente a campanha ativa
        </label>
      </details>
    </template>
    <span role="status">{{ message }}</span>
    <details>
      <summary>Alterações por conversa na campanha ativa</summary>
      <button type="button" class="secondary-btn" :disabled="busy" @click="refresh()">Atualizar histórico</button>
      <p v-if="!history.length">Nenhuma alteração registrada.</p>
      <article v-for="change in history" :key="change.id">
        <strong>{{ change.label }} · {{ status(change) }}</strong>
        <p>{{ categories[change.category] }} · {{ sources[change.source] }} · {{ new Date(change.at).toLocaleString("pt-BR") }}</p>
        <p>{{ change.value }} — {{ change.statement }}</p>
        <button v-if="change.current && !change.undone" type="button" class="secondary-btn" :disabled="busy" @click="refresh(change)">Desfazer</button>
      </article>
    </details>
  </div>
</template>

<style scoped>
.memory-policy { margin-block: 12px; overflow-wrap: anywhere; }
summary { cursor: pointer; padding-block: 8px; }
label input[type="checkbox"] { width: auto; min-height: 0; accent-color: #38bdf8; }
.auto-update { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-weight: 600; }
#mcp-automatic { appearance: none; flex: none; width: 40px; height: 24px; border: 1px solid #8195a8; border-radius: 20px; background: #253447; padding: 3px; cursor: pointer; }
#mcp-automatic::before { content: ""; display: block; width: 16px; height: 16px; border-radius: 50%; background: white; }
#mcp-automatic:checked { background: #0369a1; border-color: #38bdf8; }
#mcp-automatic:checked::before { transform: translateX(16px); }
#mcp-automatic:disabled { opacity: 0.6; }
article { border-top: 1px solid currentColor; padding-block: 10px; margin-top: 10px; }
</style>
