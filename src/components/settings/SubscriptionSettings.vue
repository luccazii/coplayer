<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import {
  opencodeGoClearKey,
  opencodeGoRefreshModels,
  opencodeGoSaveKey,
  providerCancelLogin,
  providerLogin,
  providerSetActive,
  providerStart,
  providerStop,
  type ActiveProviderKind,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../../lib/provider";

interface Props {
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  activeProvider: ActiveProviderKind;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  providerBusy: boolean;
  model: string;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  "update:model": [value: string];
  refreshProvider: [];
}>();
const { t } = useI18n();

const loginLink = ref<HTMLTextAreaElement | null>(null);
const copyNotice = ref("");
const apiKeyInput = ref("");
const opencodeNotice = ref("");

const isOpenCode = computed(() => props.activeProvider === "opencode_go");
const ready = computed(() => props.provider?.runtime === "ready");
const starting = computed(() => props.provider?.runtime === "starting");
const failed = computed(() => props.provider?.runtime === "failed");

const openCodeLoading = computed(() => props.opencodeGo?.state === "loading");
const openCodeFailed = computed(() => props.opencodeGo?.state === "failed");
const openCodeOnline = computed(() => !!props.opencodeGo?.authenticated);

const pillOnline = computed(() => (isOpenCode.value ? openCodeOnline.value : !!props.provider?.authenticated));
const pillConnecting = computed(() => (isOpenCode.value ? openCodeLoading.value : starting.value));
const pillFailed = computed(() => (isOpenCode.value ? openCodeFailed.value : failed.value));

const connectionLabel = computed(() => {
  if (isOpenCode.value) {
    if (openCodeLoading.value) return t("common.loading");

    if (openCodeFailed.value) return t("provider.state.failed");

    if (openCodeOnline.value) return t("provider.state.connectedMasc");

    return t("provider.state.unconfigured");
  }

  if (starting.value) return t("common.connecting");

  if (failed.value) return t("provider.state.failed");

  if (props.provider?.authenticated) return t("provider.state.connectedFem");

  return t("provider.state.disconnected");
});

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

const providerActive = computed(() =>
  ["starting", "running", "cancelling"].includes(props.provider?.analysis?.status ?? ""),
);

watch(
  () => props.provider?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

function runProviderAction(action: () => Promise<unknown>) {
  return props.run(async () => {
    await action();
    emit("refreshProvider");
  });
}

function switchProvider(next: ActiveProviderKind) {
  if (props.activeProvider === next) return;

  opencodeNotice.value = "";

  return runProviderAction(() => providerSetActive(next));
}

function saveOpenCodeKey() {
  const trimmed = apiKeyInput.value.trim();
  if (!trimmed) return;

  opencodeNotice.value = "";

  return props.run(async () => {
    await opencodeGoSaveKey(trimmed);
    apiKeyInput.value = "";
    emit("refreshProvider");
    opencodeNotice.value = t("settings.subscription.opencodeSaved");
  });
}

function refreshOpenCodeModels() {
  opencodeNotice.value = "";

  return runProviderAction(opencodeGoRefreshModels);
}

function clearOpenCodeKey() {
  opencodeNotice.value = "";

  return props.run(async () => {
    await opencodeGoClearKey();
    emit("refreshProvider");
    opencodeNotice.value = t("settings.subscription.opencodeRemoved");
  });
}

function selectModel(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;

  emit("update:model", event.target.value);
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
  <section class="settings-card" aria-labelledby="settings-auth-title">
    <div class="card-head">
      <h2 id="settings-auth-title">{{ t("settings.subscription.title") }}</h2>
      <span class="pill" :class="{ online: pillOnline, connecting: pillConnecting, failed: pillFailed }">
        {{ connectionLabel }}
      </span>
    </div>

    <div class="provider-switcher" role="group" :aria-label="t('settings.subscription.switcherAria')">
      <button
        type="button"
        class="switcher-btn"
        :class="{ active: !isOpenCode }"
        :aria-pressed="!isOpenCode"
        :disabled="busy || providerBusy || !desktop"
        @click="switchProvider('chatgpt')"
      >
        {{ t("settings.subscription.chatgpt") }}
      </button>
      <button
        type="button"
        class="switcher-btn"
        :class="{ active: isOpenCode }"
        :aria-pressed="isOpenCode"
        :disabled="busy || providerBusy || !desktop"
        @click="switchProvider('opencode_go')"
      >
        {{ t("settings.subscription.opencode") }}
      </button>
    </div>

    <template v-if="!isOpenCode">
      <p class="muted" role="status">{{ provider?.message ?? t("settings.subscription.checking") }}</p>

      <div v-if="desktop" class="action-row">
        <button
          v-if="!ready"
          type="button"
          class="primary-btn"
          :disabled="busy || starting"
          @click="runProviderAction(providerStart)"
        >
          {{ starting ? t("common.connecting") : t("settings.subscription.startConnection") }}
        </button>
        <button
          v-if="ready && !provider?.loginPending"
          type="button"
          class="secondary-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          {{ provider?.authenticated ? t("settings.subscription.reconnect") : t("settings.subscription.connect") }}
        </button>
        <button
          v-if="provider?.loginPending"
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="runProviderAction(providerCancelLogin)"
        >
          {{ t("onboarding.auth.chatgpt.cancelLogin") }}
        </button>
        <button
          v-if="ready || starting"
          type="button"
          class="ghost-btn"
          :disabled="provider?.busy && !providerActive"
          @click="runProviderAction(providerStop)"
        >
          {{ t("settings.subscription.stopRuntime") }}
        </button>
      </div>

      <div v-if="provider?.loginPending && provider.loginUrl" class="login-link-box">
        <label for="ov-login-url">{{ t("onboarding.auth.chatgpt.manualLinkLabel") }}</label>
        <textarea
          id="ov-login-url"
          ref="loginLink"
          :value="provider.loginUrl"
          readonly
          rows="3"
          spellcheck="false"
          @focus="loginLink?.select()"
        ></textarea>
        <button type="button" class="secondary-btn" @click="copyLoginLink">
          {{ t("settings.subscription.copyLink") }}
        </button>
        <p class="muted" role="status">
          {{ copyNotice || t("onboarding.auth.chatgpt.manualLinkHint") }}
        </p>
      </div>

      <template v-if="ready && provider?.authenticated">
        <label for="ov-chat-model">{{ t("settings.subscription.visualModel") }}</label>
        <select
          id="ov-chat-model"
          :value="model"
          :disabled="busy || provider.busy"
          @change="selectModel"
        >
          <option value="" disabled>{{ t("settings.subscription.noVisualModel") }}</option>
          <option v-for="option in provider.models" :key="option.id" :value="option.id">
            {{ option.name }}
          </option>
        </select>
      </template>

      <p class="muted">
        {{ t("settings.subscription.chatgptFootnote", { version: provider?.runtimeVersion ?? "0.180.0" }) }}
      </p>
    </template>

    <template v-else>
      <p class="muted" role="status">
        {{ opencodeGo?.message ?? t("settings.subscription.checkingOpencode") }}
      </p>

      <div class="key-head">
        <label for="ov-opencode-key">{{ t("onboarding.auth.opencode.keyLabel") }}</label>
        <span class="key-source">{{ keySourceLabel }}</span>
      </div>
      <input
        id="ov-opencode-key"
        v-model="apiKeyInput"
        type="password"
        autocomplete="off"
        spellcheck="false"
        placeholder="oc_sk_..."
        :disabled="busy || !desktop"
      />

      <div v-if="desktop" class="action-row">
        <button
          type="button"
          class="primary-btn"
          :disabled="busy || providerBusy || !apiKeyInput.trim()"
          @click="saveOpenCodeKey"
        >
          {{ t("onboarding.auth.opencode.saveAndValidate") }}
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy || providerBusy || !opencodeGo?.keyConfigured"
          @click="refreshOpenCodeModels"
        >
          {{ t("onboarding.auth.opencode.refreshModels") }}
        </button>
        <button
          v-if="canClearSavedKey"
          type="button"
          class="ghost-btn"
          :disabled="busy || providerBusy"
          @click="clearOpenCodeKey"
        >
          {{ t("onboarding.auth.opencode.removeKey") }}
        </button>
      </div>

      <p v-if="opencodeNotice" role="status" class="muted">{{ opencodeNotice }}</p>

      <template v-if="openCodeOnline && opencodeGo?.models.length">
        <label for="ov-opencode-model">{{ t("settings.subscription.visualModel") }}</label>
        <select
          id="ov-opencode-model"
          :value="model"
          :disabled="busy || providerBusy"
          @change="selectModel"
        >
          <option value="" disabled>{{ t("settings.subscription.noVisualModel") }}</option>
          <option v-for="option in opencodeGo.models" :key="option.id" :value="option.id">
            {{ option.name }}
          </option>
        </select>
      </template>

      <p class="muted">
        {{ t("settings.subscription.opencodeFootnote") }}
      </p>
    </template>
  </section>
</template>

<style scoped>
.provider-switcher {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  padding: 4px;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(8, 12, 14, 0.65);
}
.switcher-btn {
  padding: 7px 10px;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: #9fb0b8;
  font-size: 12px;
  font-weight: 500;
}
.switcher-btn.active {
  border-color: rgba(56, 189, 248, 0.5);
  background: rgba(45, 168, 255, 0.16);
  color: #f1f5f7;
}
.key-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.key-head label {
  margin-bottom: 0;
}
.key-source {
  font-size: 11px;
  color: #7dd3fc;
}
.settings-card input[type="password"] {
  width: 100%;
  padding: 9px 11px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.78);
  color: #f1f5f7;
  font-size: 12px;
}
.login-link-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(56, 189, 248, 0.3);
  background: rgba(45, 168, 255, 0.08);
}
</style>
