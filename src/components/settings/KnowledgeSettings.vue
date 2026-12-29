<script setup lang="ts">
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import type { AppInfo } from "../../lib/desktop";
import {
  knowledgeCancelLogin,
  knowledgeClearToken,
  knowledgeDisconnect,
  knowledgeSaveSettings,
  knowledgeSaveToken,
  knowledgeStartLogin,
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

const enabled = ref(true);
const apiUrl = ref("");
const tokenInput = ref("");
const testResult = ref<ConnectionTestResult | null>(null);
const localNotice = ref("");
const copyNotice = ref("");
const loginLinkRef = ref<HTMLTextAreaElement | null>(null);
let stopAuthListener: (() => void) | null = null;

watch(
  () => props.knowledge,
  (status, previous) => {
    if (!status) return;

    if (!previous || status.enabled !== previous.enabled) {
      enabled.value = status.enabled;
    }

    if (!previous || status.apiUrl !== previous.apiUrl) {
      apiUrl.value = status.apiUrl;
    }
  },
  { immediate: true },
);

watch(
  () => props.knowledge?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

let focusListenerAttached = false;

function handleWindowFocus() {
  emit("refreshKnowledge");
}

function detachAuthListener() {
  stopAuthListener?.();
  stopAuthListener = null;

  if (focusListenerAttached) {
    window.removeEventListener("focus", handleWindowFocus);
    focusListenerAttached = false;
  }
}

watch(
  () => Boolean(props.desktop && props.knowledge?.loginPending),
  async (listening) => {
    if (!listening) {
      detachAuthListener();

      return;
    }

    if (!focusListenerAttached) {
      window.addEventListener("focus", handleWindowFocus);
      focusListenerAttached = true;
    }

    if (stopAuthListener) return;

    try {
      const unlisten = await getCurrentWebviewWindow().listen("knowledge-auth-updated", () => {
        emit("refreshKnowledge");
      });
      if (!props.desktop || !props.knowledge?.loginPending) {
        unlisten();

        return;
      }

      stopAuthListener = unlisten;
    } catch {
      stopAuthListener = null;
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  detachAuthListener();
});

watch(apiUrl, (next, previous) => {
  if (next === previous) return;

  testResult.value = null;
  localNotice.value = "";
});

const credentialStoreLabel = computed(() =>
  props.info?.platform === "windows"
    ? t("settings.knowledge.storeWindows")
    : t("settings.knowledge.storeKeychain"),
);

const isActive = computed(
  () => Boolean(props.knowledge?.enabled && props.knowledge?.apiUrl?.trim()),
);

const urlChanged = computed(
  () => apiUrl.value.trim() !== (props.knowledge?.apiUrl ?? ""),
);

const isDirty = computed(
  () => urlChanged.value || enabled.value !== (props.knowledge?.enabled ?? false),
);

const oauthConnected = computed(
  () =>
    !urlChanged.value
    && props.knowledge?.tokenSource === "oauth"
    && Boolean(props.knowledge?.account),
);

const tokenStatusLabel = computed(() => {
  if (urlChanged.value) return t("settings.knowledge.tokenNone");

  const source = props.knowledge?.tokenSource ?? "none";
  if (source === "env") return t("settings.knowledge.tokenEnv");

  if (source === "oauth") return t("settings.knowledge.tokenOauth");

  if (source === "keychain") return t("settings.knowledge.tokenSaved", { store: credentialStoreLabel.value });

  return t("settings.knowledge.tokenNone");
});

const canStartLogin = computed(
  () => props.desktop && !props.busy && Boolean(apiUrl.value.trim()) && !props.knowledge?.loginPending,
);

function hasUnsavedSettings() {
  return isDirty.value;
}

function saveSettings() {
  localNotice.value = "";
  testResult.value = null;

  return props.run(async () => {
    await knowledgeSaveSettings(enabled.value, apiUrl.value);
    emit("refreshKnowledge");
    localNotice.value = t("settings.knowledge.noticeSaved");
  });
}

function startBrowserLogin() {
  localNotice.value = "";
  copyNotice.value = "";

  return props.run(async () => {
    if (hasUnsavedSettings()) {
      await knowledgeSaveSettings(enabled.value, apiUrl.value);
    }

    await knowledgeStartLogin(apiUrl.value.trim());
    emit("refreshKnowledge");
  });
}

function cancelBrowserLogin() {
  localNotice.value = "";
  copyNotice.value = "";

  return props.run(async () => {
    await knowledgeCancelLogin();
    emit("refreshKnowledge");
  });
}

function disconnectAccount() {
  localNotice.value = "";
  testResult.value = null;

  return props.run(async () => {
    await knowledgeDisconnect();
    emit("refreshKnowledge");
    localNotice.value = t("settings.knowledge.noticeDisconnected");
  });
}

async function copyLoginUrl() {
  const url = props.knowledge?.loginUrl;
  if (!url) return;

  try {
    await navigator.clipboard.writeText(url);
    copyNotice.value = t("settings.knowledge.loginLinkCopied");
  } catch {
    loginLinkRef.value?.select();
    copyNotice.value = t("settings.knowledge.loginLinkSelectFallback");
  }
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
    if (hasUnsavedSettings()) {
      await knowledgeSaveSettings(enabled.value, apiUrl.value);
    }

    testResult.value = await knowledgeTestConnection();
    emit("refreshKnowledge");
  });
}
</script>

<template>
  <section class="settings-card knowledge-card" aria-labelledby="settings-knowledge-title">
    <div class="card-head">
      <h2 id="settings-knowledge-title">{{ t("settings.knowledge.title") }}</h2>
      <span class="pill" :class="{ online: isActive }">
        {{ isActive ? t("settings.knowledge.active") : t("settings.knowledge.disabled") }}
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

    <div class="url-head">
      <label for="ov-knowledge-url">{{ t("settings.knowledge.apiUrlLabel") }}</label>
      <span v-if="isDirty" class="unsaved-hint">{{ t("settings.knowledge.unsavedChangesHint") }}</span>
    </div>
    <input
      id="ov-knowledge-url"
      v-model="apiUrl"
      type="text"
      autocomplete="off"
      spellcheck="false"
      placeholder="https://content.example.com ou http://127.0.0.1:8000"
      :disabled="busy || !desktop"
      @keydown.enter.prevent="saveSettings"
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

    <div class="account-block">
      <div class="token-head">
        <span class="account-label">{{ t("settings.knowledge.accountHeading") }}</span>
        <span class="token-status">{{ tokenStatusLabel }}</span>
      </div>

      <div v-if="oauthConnected && knowledge?.account" class="account-summary">
        <div>
          <p class="account-name">{{ knowledge.account.name }}</p>
          <p class="account-meta">
            {{ knowledge.account.email }} · {{ knowledge.account.role }}
          </p>
        </div>
        <button
          type="button"
          class="ghost-btn"
          :disabled="busy || !desktop"
          @click="disconnectAccount"
        >
          {{ t("settings.knowledge.disconnectBtn") }}
        </button>
      </div>

      <div v-else-if="knowledge?.loginPending" class="login-pending">
        <p role="status" class="muted">
          {{ knowledge.loginMessage || t("settings.knowledge.loginPendingNotice") }}
        </p>
        <div v-if="knowledge.loginUrl" class="login-link-box">
          <textarea
            ref="loginLinkRef"
            class="login-link-input"
            :value="knowledge.loginUrl"
            rows="2"
            readonly
          />
          <div class="action-row">
            <button type="button" class="secondary-btn" @click="copyLoginUrl">
              {{ t("settings.knowledge.copyLoginLinkBtn") }}
            </button>
            <button
              type="button"
              class="ghost-btn"
              :disabled="busy || !desktop"
              @click="cancelBrowserLogin"
            >
              {{ t("settings.knowledge.cancelLoginBtn") }}
            </button>
          </div>
          <p v-if="copyNotice" role="status" class="muted">{{ copyNotice }}</p>
        </div>
      </div>

      <div v-else class="action-row">
        <button
          type="button"
          class="connect-btn"
          :disabled="!canStartLogin"
          @click="startBrowserLogin"
        >
          {{ t("settings.knowledge.signInBtn") }}
        </button>
        <span v-if="!apiUrl.trim()" class="muted">
          {{ t("settings.knowledge.saveUrlFirstHint") }}
        </span>
      </div>

      <p v-if="knowledge?.loginError" role="alert" class="login-error">
        {{ knowledge.loginError }}
      </p>
      <p v-else-if="!knowledge?.loginPending && knowledge?.loginMessage" role="status" class="muted">
        {{ knowledge.loginMessage }}
      </p>
    </div>

    <details class="token-block">
      <summary class="token-summary">{{ t("settings.knowledge.manualTokenSummary") }}</summary>
      <div class="token-inner">
        <label for="ov-knowledge-token">{{ t("settings.knowledge.tokenLabel") }}</label>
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
    </details>

    <p v-if="localNotice" role="status" class="muted">{{ localNotice }}</p>

    <div v-if="testResult" class="test-result" :class="{ ok: testResult.ok }">
      <p role="status" class="test-message">{{ testResult.message }}</p>
      <div
        v-if="!testResult.ok && !oauthConnected && !knowledge?.loginPending && apiUrl.trim()"
        class="test-cta"
      >
        <button
          type="button"
          class="connect-btn"
          :disabled="!canStartLogin"
          @click="startBrowserLogin"
        >
          {{ t("settings.knowledge.signInBtn") }}
        </button>
      </div>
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
.url-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.unsaved-hint {
  font-size: 11px;
  color: #fbbf24;
}
.connect-btn {
  padding: 8px 12px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.45);
  background: rgba(45, 168, 255, 0.16);
  color: #e0f2fe;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.connect-btn:hover:not(:disabled) {
  background: rgba(45, 168, 255, 0.26);
}
.connect-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.test-cta {
  margin-top: 8px;
}
.account-block,
.token-block {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
}
.account-label {
  font-size: 12px;
  font-weight: 600;
  color: #e6eef2;
}
.account-summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding: 8px 10px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.25);
  background: rgba(45, 168, 255, 0.06);
}
.account-name {
  margin: 0;
  font-size: 12px;
  font-weight: 600;
  color: #f1f5f7;
}
.account-meta {
  margin: 2px 0 0;
  font-size: 11px;
  color: #b7c6ce;
}
.login-pending,
.login-link-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.login-link-input {
  width: 100%;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.78);
  color: #cbd5e1;
  font-size: 11px;
  resize: none;
}
.login-error {
  margin: 0;
  font-size: 12px;
  color: #fda4af;
}
.token-summary {
  cursor: pointer;
  font-size: 12px;
  color: #b7c6ce;
}
.token-inner {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 8px;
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
