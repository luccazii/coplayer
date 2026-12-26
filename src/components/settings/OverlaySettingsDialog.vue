<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { quitApp, type AppInfo } from "../../lib/desktop";
import { bindDialogLightDismiss } from "../../lib/dialog";
import type { KnowledgeStatus } from "../../lib/knowledge";
import { listCaptureWindows, type PlatformStatus, type WindowTarget } from "../../lib/platform";
import type { ProviderStatus } from "../../lib/provider";
import OverlayIcons from "../overlay/OverlayIcons.vue";
import PlatformProof from "../proofs/PlatformProof.vue";
import ProviderProof from "../proofs/ProviderProof.vue";
import CaptureSettings from "./CaptureSettings.vue";
import KnowledgeSettings from "./KnowledgeSettings.vue";
import SubscriptionSettings from "./SubscriptionSettings.vue";
import "./settings.css";

interface Props {
  info: AppInfo | null;
  desktop: boolean;
  provider: ProviderStatus | null;
  platform: PlatformStatus | null;
  knowledge: KnowledgeStatus | null;
  model: string;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  "update:model": [value: string];
  refreshPlatform: [];
  refreshProvider: [];
  refreshKnowledge: [];
  close: [];
}>();

const dialog = ref<HTMLDialogElement | null>(null);
const activeTab = ref<"settings" | "proofs">("settings");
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

async function open(tab: "settings" | "proofs" = "settings") {
  activeTab.value = tab;
  error.value = "";
  dialog.value?.showModal();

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
          COPLAYER · {{ info ? `${info.platform} / ${info.architecture}` : "PRÉVIA WEB" }}
        </p>
        <h1 id="settings-dialog-title">Configurações do overlay</h1>
      </div>
      <button type="button" class="icon-btn" autofocus aria-label="Fechar configurações" @click="close">
        <OverlayIcons name="close" :size="16" />
      </button>
    </div>

    <nav class="tab-bar" aria-label="Seções de configuração">
      <button
        type="button"
        class="tab-btn"
        :aria-pressed="activeTab === 'settings'"
        @click="activeTab = 'settings'"
      >
        Assinatura e captura
      </button>
      <button
        type="button"
        class="tab-btn"
        :aria-pressed="activeTab === 'proofs'"
        @click="activeTab = 'proofs'"
      >
        Provas técnicas (0.2 / 0.3)
      </button>
    </nav>

    <p v-if="error" role="alert" class="dialog-error">{{ error }}</p>

    <div v-if="activeTab === 'settings'" class="settings-grid">
      <SubscriptionSettings
        :desktop="desktop"
        :busy="busy"
        :run="run"
        :provider="provider"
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
    </div>

    <div v-else class="proofs-stack">
      <ProviderProof />
      <PlatformProof />
    </div>

    <div class="dialog-footer">
      <button v-if="desktop" type="button" class="danger-btn" @click="quitApp()">
        Encerrar Coplayer
      </button>
      <button type="button" class="secondary-btn" @click="close">Fechar</button>
    </div>
  </dialog>
</template>

<style scoped>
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
.tab-bar {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.tab-btn {
  padding: 8px 14px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.04);
  color: #c7d5dc;
  font-size: 12px;
}
.tab-btn[aria-pressed="true"] {
  border-color: rgba(56, 189, 248, 0.55);
  background: rgba(45, 168, 255, 0.18);
  color: #f1f5f7;
}
.settings-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 14px;
}
.proofs-stack {
  display: flex;
  flex-direction: column;
  gap: 14px;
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
