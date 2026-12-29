<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "../../i18n";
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
const { t } = useI18n();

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
  props.info?.platform === "windows"
    ? t("settings.knowledge.storeWindows")
    : t("settings.knowledge.storeKeychain"),
);

const tokenStatusLabel = computed(() => {
  const source = props.knowledge?.tokenSource ?? "none";
  if (source === "env") return t("settings.knowledge.tokenEnv");

  if (source === "keychain") return t("settings.knowledge.tokenSaved", { store: credentialStoreLabel.value });

  return t("settings.knowledge.tokenNone");
});

function saveSettings() {
  localNotice.value = "";
  testResult.value = null;

  return props.run(async () => {
    await knowledgeSaveSettings(enabled.value, apiUrl.value);
    emit("refreshKnowledge");
    localNotice.value = t("settings.knowledge.noticeSaved");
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
    localNotice.value = t("settings.knowledge.noticeTokenSaved", { store: credentialStoreLabel.value });
  });
}

function clearToken() {
  localNotice.value = "";

  return props.run(async () => {
    await knowledgeClearToken();
    emit("refreshKnowledge");
    localNotice.value = t("settings.knowledge.noticeTokenCleared", { store: credentialStoreLabel.value });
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
      <h2 id="settings-knowledge-title">{{ t("settings.knowledge.title") }}</h2>
      <span class="pill" :class="{ online: !!knowledge?.enabled }">
        {{ knowledge?.enabled ? t("settings.knowledge.active") : t("settings.knowledge.disabled") }}
      </span>
    </div>

    <p class="muted">
      {{ t("settings.knowledge.description", { gameId: "game_id" }) }}
    </p>

    <label class="toggle-row">
      <input
        id="ov-knowledge-enabled"
        v-model="enabled"
        type="checkbox"
        :disabled="busy || !desktop"
      />
      <span>{{ t("settings.knowledge.enableToggle") }}</span>
    </label>

    <label for="ov-knowledge-url">{{ t("settings.knowledge.apiUrlLabel") }}</label>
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
        {{ t("settings.knowledge.saveBtn") }}
      </button>
      <button
        type="button"
        class="secondary-btn"
        :disabled="busy || !desktop"
        @click="runConnectionTest"
      >
        {{ t("settings.knowledge.testBtn") }}
      </button>
    </div>

    <div class="token-block">
      <div class="token-head">
        <label for="ov-knowledge-token">{{ t("settings.knowledge.tokenLabel") }}</label>
        <span class="token-status">{{ tokenStatusLabel }}</span>
      </div>
      <div class="token-row">
        <input
          id="ov-knowledge-token"
          v-model="tokenInput"
          type="password"
          autocomplete="off"
          :placeholder="t('settings.knowledge.tokenPlaceholder')"
          :disabled="busy || !desktop"
        />
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy || !desktop || !tokenInput.trim()"
          @click="saveToken"
        >
          {{ t("settings.knowledge.saveTokenBtn", { store: credentialStoreLabel }) }}
        </button>
        <button
          v-if="knowledge?.tokenSource === 'keychain'"
          type="button"
          class="ghost-btn"
          :disabled="busy || !desktop"
          @click="clearToken"
        >
          {{ t("common.remove") }}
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
          <span v-else>{{ t("settings.knowledge.noActiveReleases") }}</span>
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
