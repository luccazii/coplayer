<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { SUPPORTED_LOCALES, useI18n, type Locale } from "../../i18n";
import { quitApp, type AppInfo } from "../../lib/desktop";
import { bindDialogLightDismiss } from "../../lib/dialog";
import type { KnowledgeStatus } from "../../lib/knowledge";
import { listCaptureWindows, type PlatformStatus, type WindowTarget } from "../../lib/platform";
import type {
  ActiveProviderKind,
  OpenCodeGoStatus,
  ProviderStatus,
} from "../../lib/provider";
import type {
  UpdaterPreferences,
  UpdaterProgress,
  UpdaterStatus,
} from "../../lib/updater";
import OverlayIcons from "../overlay/OverlayIcons.vue";
import McpSettings from "./McpSettings.vue";
import CaptureSettings from "./CaptureSettings.vue";
import KnowledgeSettings from "./KnowledgeSettings.vue";
import SubscriptionSettings from "./SubscriptionSettings.vue";
import UpdateSettings from "./UpdateSettings.vue";
import "./settings.css";

interface Props {
  info: AppInfo | null;
  desktop: boolean;
  activeProvider: ActiveProviderKind;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  providerBusy: boolean;
  platform: PlatformStatus | null;
  knowledge: KnowledgeStatus | null;
  updaterStatus: UpdaterStatus | null;
  updaterProgress: UpdaterProgress | null;
  model: string;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  "update:model": [value: string];
  refreshPlatform: [];
  refreshProvider: [];
  refreshKnowledge: [];
  checkUpdates: [];
  installUpdate: [];
  saveUpdaterPreferences: [preferences: UpdaterPreferences];
  localeChanged: [];
  close: [];
}>();
const { locale, t, setLocale } = useI18n();

const tab = ref<"general" | "mcp">("general");
const dialog = ref<HTMLDialogElement | null>(null);
const updateSettings = ref<InstanceType<typeof UpdateSettings> | null>(null);
const windows = ref<WindowTarget[]>([]);
const busy = ref(false);
const error = ref("");
let stopDismiss = () => {};

async function run(action: () => Promise<unknown>) {
  if (busy.value) return;

  busy.value = true;
  error.value = "";

  try {
    await action();
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}

async function open(section?: "updates") {
  error.value = "";
  if (section === "updates") {
    tab.value = "general";
  }

  dialog.value?.showModal();

  if (section === "updates") {
    await nextTick();
    updateSettings.value?.scrollIntoView();
  }

  if (props.desktop) {
    emit("refreshPlatform");
  }

  if (props.desktop && props.platform?.permissionGranted) {
    try {
      windows.value = await listCaptureWindows();
    } catch (cause) {
      error.value = String(cause);
    }
  }
}

function close() {
  dialog.value?.close();
}

async function onLocaleChange(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;

  const next = event.target.value as Locale;
  await setLocale(next, { desktop: props.desktop, persist: true });
  emit("localeChanged");
}

onMounted(() => {
  if (dialog.value) stopDismiss = bindDialogLightDismiss(dialog.value);
});
onBeforeUnmount(() => stopDismiss());

defineExpose({ open, close });
</script>

<template>
  <dialog
    ref="dialog"
    class="settings-dialog"
    closedby="any"
    aria-labelledby="settings-dialog-title"
    @close="emit('close')"
  >
    <div class="dialog-head">
      <div>
        <p class="dialog-kicker">
          {{
            info
              ? `COPLAYER v${info.version} · ${info.platform} / ${info.architecture}`
              : `COPLAYER · ${t("common.webPreviewUpper")}`
          }}
        </p>
        <h1 id="settings-dialog-title">{{ t("settings.title") }}</h1>
      </div>
      <button type="button" class="icon-btn" autofocus :aria-label="t('settings.closeAria')" @click="close">
        <OverlayIcons name="close" :size="16" />
      </button>
    </div>

    <p v-if="error" role="alert" class="dialog-error">{{ error }}</p>

    <nav v-if="info?.platform === 'macos' || info?.platform === 'windows'" class="settings-tabs" :aria-label="t('settings.tabsAria')">
      <button type="button" class="secondary-btn" :aria-pressed="tab === 'general'" @click="tab = 'general'">
        {{ t("settings.tab.general") }}
      </button>
      <button type="button" class="secondary-btn" :aria-pressed="tab === 'mcp'" @click="tab = 'mcp'">
        {{ t("settings.tab.mcp") }}
      </button>
    </nav>
    <div v-if="tab === 'mcp'" class="settings-grid">
      <McpSettings :platform="info?.platform" :capture="platform" />
    </div>
    <div v-else class="settings-grid">
      <section class="settings-card language-card" aria-labelledby="settings-language-title">
        <div class="card-head">
          <h2 id="settings-language-title">{{ t("settings.language.title") }}</h2>
        </div>
        <p class="muted">{{ t("settings.language.description") }}</p>
        <label for="ov-locale-select">{{ t("settings.language.label") }}</label>
        <select
          id="ov-locale-select"
          :value="locale"
          :disabled="busy"
          @change="onLocaleChange"
        >
          <option v-for="item in SUPPORTED_LOCALES" :key="item.code" :value="item.code">
            {{ item.label }}
          </option>
        </select>
      </section>
      <SubscriptionSettings
        :desktop="desktop"
        :busy="busy"
        :run="run"
        :active-provider="activeProvider"
        :provider="provider"
        :opencode-go="opencodeGo"
        :provider-busy="providerBusy"
        :model="model"
        @update:model="emit('update:model', $event)"
        @refresh-provider="emit('refreshProvider')"
      />
      <CaptureSettings
        v-model:windows="windows"
        :info="info"
        :desktop="desktop"
        :busy="busy"
        :run="run"
        :platform="platform"
        @refresh-platform="emit('refreshPlatform')"
        @close="close"
      />
      <KnowledgeSettings
        :info="info"
        :desktop="desktop"
        :busy="busy"
        :run="run"
        :knowledge="knowledge"
        @refresh-knowledge="emit('refreshKnowledge')"
      />
      <UpdateSettings
        ref="updateSettings"
        :info="info"
        :desktop="desktop"
        :busy="busy"
        :run="run"
        :status="updaterStatus"
        :progress="updaterProgress"
        @check="emit('checkUpdates')"
        @install="emit('installUpdate')"
        @save-preferences="emit('saveUpdaterPreferences', $event)"
      />
    </div>

    <div class="dialog-footer">
      <button v-if="desktop" type="button" class="danger-btn" @click="quitApp()">
        {{ t("settings.quitBtn") }}
      </button>
      <button type="button" class="secondary-btn" @click="close">{{ t("common.close") }}</button>
    </div>
  </dialog>
</template>

<style scoped>
.settings-tabs { display: flex; gap: 8px; }
.settings-tabs [aria-pressed="true"] { color: #bae6fd; border-color: #38bdf8; }
.settings-dialog[open] {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.settings-dialog {
  width: min(820px, calc(100vw - 32px));
  max-height: calc(100vh - 48px);
  overflow-y: auto;
  padding: 22px 24px;
  border-radius: 22px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(14, 19, 22, 0.95);
  color: #f1f5f7;
  box-shadow: 0 24px 64px rgba(0, 0, 0, 0.68);
  overscroll-behavior: contain;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .settings-dialog { scrollbar-width: auto; }
  .settings-dialog::-webkit-scrollbar { width: 6px; }
  .settings-dialog::-webkit-scrollbar-thumb { background: rgba(159, 176, 184, 0.45); border-radius: 6px; }
}
.settings-dialog::backdrop {
  background: rgba(6, 10, 12, 0.56);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
  overflow: hidden;
  overscroll-behavior: contain;
}
.dialog-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}
.dialog-kicker {
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.6px;
  color: #38bdf8;
}
h1 {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
}
.settings-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 14px;
}
.language-card {
  grid-column: 1 / -1;
}
.dialog-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding-top: 8px;
  border-top: 1px solid rgba(255, 255, 255, 0.1);
}
.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #d5e0e5;
}
</style>
