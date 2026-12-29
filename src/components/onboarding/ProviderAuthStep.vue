<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import { prefersReducedMotion, type OnboardingProviderId } from "../../lib/onboarding";
import {
  opencodeGoClearKey,
  opencodeGoRefreshModels,
  opencodeGoSaveKey,
  providerCancelLogin,
  providerLogin,
  providerStart,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../../lib/provider";
import OverlayIcons from "../overlay/OverlayIcons.vue";

const AUTO_ADVANCE_DELAY_MS = 600;

interface Props {
  selectedProvider: OnboardingProviderId;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  desktop: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  back: [];
  next: [];
  refreshProvider: [];
}>();
const { t } = useI18n();

const busy = ref(false);
const actionError = ref("");
const copyNotice = ref("");
const apiKeyInput = ref("");
const autoAdvancing = ref(false);
const loginLink = ref<HTMLTextAreaElement | null>(null);

const isOpenCode = computed(() => props.selectedProvider === "opencode");
const isStarting = computed(() => props.provider?.runtime === "starting");
const isFailed = computed(() => props.provider?.runtime === "failed");
const isReady = computed(() => props.provider?.runtime === "ready");
const isLoginPending = computed(() => Boolean(props.provider?.loginPending));
const planLabel = computed(() => props.provider?.plan?.trim() ?? "");
const statusMessage = computed(() => props.provider?.message ?? t("onboarding.auth.checkingRuntime"));

const openCodeLoading = computed(() => props.opencodeGo?.state === "loading");
const openCodeFailed = computed(() => props.opencodeGo?.state === "failed");
const openCodeMessage = computed(
  () => props.opencodeGo?.message ?? t("onboarding.auth.opencode.defaultMessage"),
);
const keySourceLabel = computed(() => {
  const source = props.opencodeGo?.keySource ?? "none";
  if (source === "env") return t("settings.subscription.keySource.env");

  if (source === "keychain") return t("settings.subscription.keySource.keychain");

  if (source === "file") return t("settings.subscription.keySource.file");

  return t("settings.subscription.keySource.none");
});
const canClearSavedKey = computed(() => {
  const source = props.opencodeGo?.keySource;

  return source === "keychain" || source === "file";
});

const isAuthenticated = computed(() =>
  isOpenCode.value
    ? Boolean(props.opencodeGo?.authenticated)
    : Boolean(props.provider?.authenticated),
);

let wasAuthenticated = isAuthenticated.value;
let advanceTimer: number | null = null;

const canContinue = computed(() => isAuthenticated.value && !busy.value);
const showReconnect = computed(
  () => !isOpenCode.value && isAuthenticated.value && isReady.value && !autoAdvancing.value,
);

function clearAdvanceTimer() {
  if (advanceTimer === null) return;

  window.clearTimeout(advanceTimer);
  advanceTimer = null;
}

watch(isAuthenticated, (authenticated) => {
  if (!authenticated) {
    clearAdvanceTimer();
    autoAdvancing.value = false;
    wasAuthenticated = false;
    return;
  }

  if (wasAuthenticated) return;

  wasAuthenticated = true;

  if (prefersReducedMotion()) {
    emit("next");
    return;
  }

  autoAdvancing.value = true;
  clearAdvanceTimer();
  advanceTimer = window.setTimeout(() => {
    advanceTimer = null;
    autoAdvancing.value = false;
    emit("next");
  }, AUTO_ADVANCE_DELAY_MS);
});

watch(
  () => props.provider?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

onUnmounted(() => {
  clearAdvanceTimer();
});

async function runProviderAction(action: () => Promise<unknown>) {
  if (busy.value) return;

  busy.value = true;
  actionError.value = "";

  try {
    await action();
    emit("refreshProvider");
  } catch (cause) {
    actionError.value = String(cause);
  } finally {
    busy.value = false;
  }
}

function saveOpenCodeKey() {
  const trimmed = apiKeyInput.value.trim();
  if (!trimmed) return;

  return runProviderAction(async () => {
    await opencodeGoSaveKey(trimmed);
    apiKeyInput.value = "";
  });
}

async function copyLoginLink() {
  const url = props.provider?.loginUrl;
  if (!url) return;

  try {
    await navigator.clipboard.writeText(url);
    copyNotice.value = t("onboarding.auth.linkCopied");
  } catch {
    loginLink.value?.focus();
    loginLink.value?.select();
    copyNotice.value = t("onboarding.auth.linkSelected");
  }
}
</script>

<template>
  <section class="auth-step" aria-labelledby="onboarding-auth-title">
    <header class="step-header">
      <p class="step-kicker">{{ t("onboarding.auth.kicker") }}</p>
      <h1 id="onboarding-auth-title">
        {{ isOpenCode ? t("onboarding.auth.opencode.title") : t("onboarding.auth.chatgpt.title") }}
      </h1>
      <p v-if="isOpenCode" class="step-lead">
        {{ t("onboarding.auth.opencode.lead", { prefix: "oc_sk_..." }) }}
      </p>
      <p v-else class="step-lead">
        {{ t("onboarding.auth.chatgpt.lead") }}
      </p>
    </header>

    <p v-if="actionError" role="alert" class="ob-error">{{ actionError }}</p>

    <template v-if="isOpenCode">
      <div v-if="isAuthenticated" class="auth-card connected" role="status">
        <span class="auth-badge-icon success" aria-hidden="true">
          <OverlayIcons name="check" :size="20" />
        </span>
        <div class="auth-card-body">
          <h2>{{ t("onboarding.auth.opencode.connectedTitle") }}</h2>
          <p class="auth-plan">{{ openCodeMessage }}</p>
          <p v-if="autoAdvancing" class="auth-detail">{{ t("onboarding.auth.advancing") }}</p>
          <p v-else class="auth-detail">{{ t("onboarding.auth.opencode.readyDetail") }}</p>
        </div>
        <button
          v-if="canClearSavedKey && !autoAdvancing"
          type="button"
          class="ob-ghost-btn"
          :disabled="busy"
          @click="runProviderAction(opencodeGoClearKey)"
        >
          {{ t("onboarding.auth.opencode.removeKey") }}
        </button>
      </div>

      <div v-else-if="openCodeLoading" class="auth-card starting" role="status">
        <span class="ob-spinner" aria-hidden="true"></span>
        <div class="auth-card-body">
          <h2>{{ t("onboarding.auth.opencode.loadingTitle") }}</h2>
          <p class="auth-detail">{{ openCodeMessage }}</p>
        </div>
      </div>

      <div v-else class="auth-card opencode-form" :class="{ failed: openCodeFailed }">
        <div class="opencode-head">
          <label for="ob-opencode-key">{{ t("onboarding.auth.opencode.keyLabel") }}</label>
          <span class="key-source">{{ keySourceLabel }}</span>
        </div>

        <input
          id="ob-opencode-key"
          v-model="apiKeyInput"
          type="password"
          autocomplete="off"
          spellcheck="false"
          placeholder="oc_sk_..."
          :disabled="busy || !desktop"
        />

        <p class="auth-detail" role="status">{{ openCodeMessage }}</p>

        <div v-if="desktop" class="opencode-actions">
          <button
            type="button"
            class="ob-primary-btn"
            :disabled="busy || !apiKeyInput.trim()"
            @click="saveOpenCodeKey"
          >
            <span>{{ t("onboarding.auth.opencode.saveAndValidate") }}</span>
            <OverlayIcons name="arrow-right" :size="15" />
          </button>
          <button
            v-if="opencodeGo?.keyConfigured"
            type="button"
            class="ob-secondary-btn compact"
            :disabled="busy"
            @click="runProviderAction(opencodeGoRefreshModels)"
          >
            {{ t("onboarding.auth.opencode.refreshModels") }}
          </button>
        </div>
      </div>

      <p class="auth-footnote">
        {{ t("onboarding.auth.opencode.footnote") }}
      </p>
    </template>

    <template v-else>
      <div v-if="isAuthenticated" class="auth-card connected" role="status">
        <span class="auth-badge-icon success" aria-hidden="true">
          <OverlayIcons name="check" :size="20" />
        </span>
        <div class="auth-card-body">
          <h2>{{ t("onboarding.auth.chatgpt.connectedTitle") }}</h2>
          <p v-if="planLabel" class="auth-plan">
            {{ t("onboarding.auth.chatgpt.planDetected", { plan: planLabel }) }}
          </p>
          <p v-if="autoAdvancing" class="auth-detail">{{ t("onboarding.auth.advancing") }}</p>
          <p v-else class="auth-detail">{{ t("onboarding.auth.chatgpt.readyDetail") }}</p>
        </div>
        <button
          v-if="showReconnect"
          type="button"
          class="ob-ghost-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          {{ t("onboarding.auth.chatgpt.reconnect") }}
        </button>
      </div>

      <div v-else-if="isStarting" class="auth-card starting" role="status">
        <span class="ob-spinner" aria-hidden="true"></span>
        <div class="auth-card-body">
          <h2>{{ t("onboarding.auth.chatgpt.startingTitle") }}</h2>
          <p class="auth-detail">{{ statusMessage }}</p>
        </div>
      </div>

      <div v-else-if="isLoginPending" class="auth-card pending">
        <div class="pending-head">
          <span class="ob-spinner" aria-hidden="true"></span>
          <div class="auth-card-body">
            <h2>{{ t("onboarding.auth.chatgpt.pendingTitle") }}</h2>
            <p class="auth-detail">
              {{ t("onboarding.auth.chatgpt.pendingDetail") }}
            </p>
          </div>
        </div>

        <div v-if="provider?.loginUrl" class="login-link-box">
          <label for="ob-login-url">{{ t("onboarding.auth.chatgpt.manualLinkLabel") }}</label>
          <textarea
            id="ob-login-url"
            ref="loginLink"
            :value="provider.loginUrl"
            readonly
            rows="2"
            spellcheck="false"
            @focus="loginLink?.select()"
          ></textarea>
          <div class="login-link-actions">
            <button type="button" class="ob-secondary-btn compact" @click="copyLoginLink">
              <OverlayIcons name="copy" :size="14" />
              <span>{{ t("onboarding.auth.chatgpt.copyLink") }}</span>
            </button>
            <button
              type="button"
              class="ob-ghost-btn"
              :disabled="busy"
              @click="runProviderAction(providerCancelLogin)"
            >
              {{ t("onboarding.auth.chatgpt.cancelLogin") }}
            </button>
          </div>
          <p class="auth-detail" role="status">
            {{ copyNotice || t("onboarding.auth.chatgpt.manualLinkHint") }}
          </p>
        </div>

        <div v-else class="pending-actions">
          <button
            type="button"
            class="ob-secondary-btn compact"
            :disabled="busy"
            @click="runProviderAction(providerCancelLogin)"
          >
            {{ t("onboarding.auth.chatgpt.cancelLogin") }}
          </button>
        </div>
      </div>

      <div v-else-if="isReady" class="auth-card ready">
        <div class="auth-card-body">
          <h2>{{ t("onboarding.auth.chatgpt.readyTitle") }}</h2>
          <p class="auth-detail">
            {{ t("onboarding.auth.chatgpt.readyLead") }}
          </p>
        </div>
        <button
          v-if="desktop"
          type="button"
          class="ob-primary-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          <span>{{ t("onboarding.auth.chatgpt.connectBtn") }}</span>
          <OverlayIcons name="arrow-right" :size="15" />
        </button>
      </div>

      <div v-else class="auth-card stopped" :class="{ failed: isFailed }">
        <div class="auth-card-body">
          <h2>
            {{ isFailed ? t("onboarding.auth.chatgpt.failedTitle") : t("onboarding.auth.chatgpt.stoppedTitle") }}
          </h2>
          <p class="auth-detail" role="status">{{ statusMessage }}</p>
        </div>
        <button
          v-if="desktop"
          type="button"
          class="ob-primary-btn"
          :disabled="busy"
          @click="runProviderAction(providerStart)"
        >
          <span>{{ t("onboarding.auth.chatgpt.startBtn") }}</span>
        </button>
      </div>

      <p class="auth-footnote">
        {{ t("onboarding.auth.chatgpt.footnote", { version: provider?.runtimeVersion ?? "0.180.0" }) }}
      </p>
    </template>

    <div class="step-actions">
      <button type="button" class="ob-secondary-btn" :disabled="autoAdvancing" @click="emit('back')">
        <OverlayIcons name="arrow-left" :size="14" />
        <span>{{ t("common.back") }}</span>
      </button>
      <button
        type="button"
        class="ob-primary-btn"
        :disabled="!canContinue"
        @click="emit('next')"
      >
        <span>{{ t("common.continue") }}</span>
        <OverlayIcons name="arrow-right" :size="15" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.auth-step {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.step-kicker {
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.8px;
  color: #38bdf8;
}

h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 650;
  color: #f4f8fa;
}

.step-lead {
  margin: 8px 0 0;
  font-size: 13px;
  line-height: 1.55;
  color: #a9bac3;
}

.ob-error {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 12px;
}

.auth-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 18px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
}

.auth-card.opencode-form {
  flex-direction: column;
  align-items: stretch;
  gap: 10px;
}

.opencode-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}

.opencode-head label {
  font-size: 12px;
  font-weight: 500;
  color: #dce7ec;
}

.key-source {
  font-size: 11px;
  color: #7dd3fc;
}

.opencode-form input[type="password"] {
  width: 100%;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(6, 10, 13, 0.85);
  color: #f1f5f7;
  font-size: 13px;
}

.opencode-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.auth-card.pending {
  flex-direction: column;
  align-items: stretch;
  border-color: rgba(56, 189, 248, 0.36);
  background: rgba(45, 168, 255, 0.08);
}

.auth-card.connected {
  border-color: rgba(52, 211, 153, 0.48);
  background: rgba(16, 185, 129, 0.1);
}

.auth-card.failed {
  border-color: rgba(251, 113, 133, 0.42);
  background: rgba(127, 29, 29, 0.24);
}

.auth-card-body {
  flex: 1;
  min-width: 0;
}

.auth-card-body h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: #f4f8fa;
}

.auth-plan {
  margin: 4px 0 0;
  font-size: 12px;
  font-weight: 600;
  color: #6ee7b7;
}

.auth-detail {
  margin: 4px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: #a3b4bd;
}

.auth-badge-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: 999px;
  flex-shrink: 0;
}

.auth-badge-icon.success {
  border: 1px solid rgba(52, 211, 153, 0.55);
  background: rgba(16, 185, 129, 0.22);
  color: #6ee7b7;
}

.pending-head {
  display: flex;
  align-items: center;
  gap: 14px;
}

.pending-actions {
  display: flex;
  justify-content: flex-start;
}

.login-link-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(56, 189, 248, 0.26);
  background: rgba(8, 13, 16, 0.65);
}

.login-link-box label {
  font-size: 11.5px;
  font-weight: 500;
  color: #cde3ee;
}

.login-link-box textarea {
  width: 100%;
  resize: none;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(6, 10, 13, 0.85);
  color: #e6eef2;
  font-size: 11.5px;
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}

.login-link-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.ob-spinner {
  width: 24px;
  height: 24px;
  border-radius: 999px;
  border: 2.5px solid rgba(56, 189, 248, 0.25);
  border-top-color: #38bdf8;
  flex-shrink: 0;
}

.auth-footnote {
  margin: 0;
  font-size: 11.5px;
  color: #8498a3;
}

@media (prefers-reduced-motion: no-preference) {
  .ob-spinner {
    animation: ob-spin 800ms linear infinite;
  }

  .auth-badge-icon.success {
    animation: ob-pop-in 280ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
}

@keyframes ob-spin {
  to {
    transform: rotate(360deg);
  }
}

@keyframes ob-pop-in {
  from {
    opacity: 0;
    transform: scale(0.75);
  }
  to {
    opacity: 1;
    transform: scale(1);
  }
}
</style>
