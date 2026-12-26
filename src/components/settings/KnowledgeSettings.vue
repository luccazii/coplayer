<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { AppInfo } from "../../lib/desktop";
import {
  knowledgeClearToken,
  knowledgeSaveSettings,
  knowledgeSaveToken,
  knowledgeTestConnection,
  type ConnectionTestResult,
  type KnowledgeStatus,
} from "../../lib/knowledge";

interface Props {
  info?: AppInfo | null;
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  knowledge: KnowledgeStatus | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  refreshKnowledge: [];
}>();

const enabled = ref(false);
const apiUrl = ref("");
const tokenInput = ref("");
const testResult = ref<ConnectionTestResult | null>(null);
const localNotice = ref("");

watch(
  () => props.knowledge,
  (status) => {
    if (!status) return;

    enabled.value = status.enabled;
    apiUrl.value = status.apiUrl;
  },
  { immediate: true },
);

const credentialStoreLabel = computed(() =>
  props.info?.platform === "windows" ? "Credenciais do Windows" : "Keychain",
);

const tokenStatusLabel = computed(() => {
  const source = props.knowledge?.tokenSource ?? "none";
  if (source === "env") return "Token via COPLAYER_SEARCH_TOKEN";

  if (source === "keychain") return `Token salvo em ${credentialStoreLabel.value}`;

  return "Token não configurado";
});

function saveSettings() {
  localNotice.value = "";
  testResult.value = null;

  return props.run(async () => {
    await knowledgeSaveSettings(enabled.value, apiUrl.value);
    emit("refreshKnowledge");
    localNotice.value = "Configuração da base de conhecimento salva.";
  });
}

function saveToken() {
  const trimmed = tokenInput.value.trim();
  if (!trimmed) return;

  localNotice.value = "";

  return props.run(async () => {
    await knowledgeSaveToken(trimmed);
    tokenInput.value = "";
    emit("refreshKnowledge");
    localNotice.value = `Token salvo com segurança em ${credentialStoreLabel.value}.`;
  });
}

function clearToken() {
  localNotice.value = "";

  return props.run(async () => {
    await knowledgeClearToken();
    emit("refreshKnowledge");
    localNotice.value = `Token removido de ${credentialStoreLabel.value}.`;
  });
}

function runConnectionTest() {
  localNotice.value = "";

  return props.run(async () => {
    testResult.value = await knowledgeTestConnection();
  });
}
</script>

<template>
  <section class="settings-card knowledge-card" aria-labelledby="settings-knowledge-title">
    <div class="card-head">
      <h2 id="settings-knowledge-title">Base de conhecimento (opcional)</h2>
      <span class="pill" :class="{ online: !!knowledge?.enabled }">
        {{ knowledge?.enabled ? "Ativa" : "Desativada" }}
      </span>
    </div>

    <p class="muted">
      Recurso opcional (desativado por padrão) — o Coplayer funciona normalmente sem base de conhecimento (RAG), usando apenas sua pergunta, capturas e memória da campanha. Quando ativa, apenas <code>game_id</code>, versão, DLCs confirmadas e termos do jogo são enviados à API local (nunca capturas, histórico ou prompt bruto), e as evidências aprovadas selecionadas são anexadas como dados não confiáveis e enviadas separadamente ao ChatGPT.
    </p>

    <label class="toggle-row">
      <input
        id="ov-knowledge-enabled"
        v-model="enabled"
        type="checkbox"
        :disabled="busy || !desktop"
      />
      <span>Ativar consulta opcional à base de conhecimento (RAG) ao enviar perguntas</span>
    </label>

    <label for="ov-knowledge-url">Endereço da API local</label>
    <input
      id="ov-knowledge-url"
      v-model="apiUrl"
      type="text"
      autocomplete="off"
      spellcheck="false"
      placeholder="http://127.0.0.1:8000"
      :disabled="busy || !desktop"
    />

    <div class="action-row">
      <button
        type="button"
        class="primary-btn"
        :disabled="busy || !desktop"
        @click="saveSettings"
      >
        Salvar configuração
      </button>
      <button
        type="button"
        class="secondary-btn"
        :disabled="busy || !desktop"
        @click="runConnectionTest"
      >
        Testar conexão
      </button>
    </div>

    <div class="token-block">
      <div class="token-head">
        <label for="ov-knowledge-token">Token de busca (somente leitura)</label>
        <span class="token-status">{{ tokenStatusLabel }}</span>
      </div>
      <div class="token-row">
        <input
          id="ov-knowledge-token"
          v-model="tokenInput"
          type="password"
          autocomplete="off"
          placeholder="Cole o token emitido por token:issue --scope=search"
          :disabled="busy || !desktop"
        />
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy || !desktop || !tokenInput.trim()"
          @click="saveToken"
        >
          Salvar em {{ credentialStoreLabel }}
        </button>
        <button
          v-if="knowledge?.tokenSource === 'keychain'"
          type="button"
          class="ghost-btn"
          :disabled="busy || !desktop"
          @click="clearToken"
        >
          Remover
        </button>
      </div>
    </div>

    <p v-if="localNotice" role="status" class="muted">{{ localNotice }}</p>

    <div v-if="testResult" class="test-result" :class="{ ok: testResult.ok }">
      <p role="status" class="test-message">{{ testResult.message }}</p>
      <ul v-if="testResult.games.length" class="remote-games">
        <li v-for="game in testResult.games" :key="game.gameId">
          <strong>{{ game.displayName }}</strong> ({{ game.gameId }}) ·
          <span v-if="game.releases.length">
            {{ game.releases.map((rel) => `v${rel.version} (#${rel.activeSnapshotId})`).join(", ") }}
          </span>
          <span v-else>sem releases ativas</span>
        </li>
      </ul>
    </div>
  </section>
</template>

<style scoped>
.knowledge-card {
  grid-column: 1 / -1;
}
.knowledge-card input[type="text"],
.knowledge-card input[type="password"] {
  width: 100%;
  padding: 9px 11px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.78);
  color: #f1f5f7;
  font-size: 12px;
}
.toggle-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  cursor: pointer;
}
.toggle-row input {
  accent-color: #2da8ff;
}
.token-block {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
}
.token-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.token-status {
  font-size: 11px;
  color: #7dd3fc;
}
.token-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.token-row input {
  flex: 1;
  min-width: 220px;
}
.test-result {
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.35);
  background: rgba(127, 29, 29, 0.22);
}
.test-result.ok {
  border-color: rgba(56, 189, 248, 0.35);
  background: rgba(45, 168, 255, 0.08);
}
.test-message {
  margin: 0;
  font-size: 12px;
  color: #e6eef2;
}
.remote-games {
  margin: 8px 0 0;
  padding-left: 16px;
  font-size: 11px;
  color: #b7c6ce;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
</style>
