<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { quitApp, type AppInfo } from "../lib/desktop";
import { bindDialogLightDismiss } from "../lib/dialog";
import {
  autoDetectCaptureTarget,
  listCaptureWindows,
  requestScreenPermission,
  selectCaptureWindow,
  setCaptureMode,
  setIconVisible,
  togglePanel,
  type CaptureMode,
  type PlatformStatus,
  type WindowTarget,
} from "../lib/platform";
import {
  providerCancelLogin,
  providerLogin,
  providerStart,
  providerStop,
  type ProviderStatus,
} from "../lib/provider";
import OverlayIcons from "./OverlayIcons.vue";
import PlatformProof from "./PlatformProof.vue";
import ProviderProof from "./ProviderProof.vue";

const props = defineProps<{
  info: AppInfo | null;
  desktop: boolean;
  provider: ProviderStatus | null;
  platform: PlatformStatus | null;
  model: string;
}>();

const emit = defineEmits<{
  "update:model": [value: string];
  refreshPlatform: [];
  refreshProvider: [];
  close: [];
}>();

const dialog = ref<HTMLDialogElement | null>(null);
const activeTab = ref<"settings" | "proofs">("settings");
const windows = ref<WindowTarget[]>([]);
const selectedKey = ref("");
const busy = ref(false);
const error = ref("");
const loginLink = ref<HTMLTextAreaElement | null>(null);
const copyNotice = ref("");
let stopDismiss = () => {};

const ready = computed(() => props.provider?.runtime === "ready");
const providerActive = computed(() =>
  ["starting", "running", "cancelling"].includes(props.provider?.analysis?.status ?? ""),
);

function windowKey(target: WindowTarget) {
  return `${target.id}:${target.pid}`;
}

watch(
  () => props.platform?.selected,
  (selected) => {
    selectedKey.value = selected ? windowKey(selected) : "";
  },
  { immediate: true },
);

watch(
  () => props.provider?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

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

async function refreshWindows() {
  emit("refreshPlatform");
  if (props.platform?.permissionGranted) {
    windows.value = await listCaptureWindows();
  } else {
    windows.value = [];
  }
}

async function selectWindow() {
  const target = windows.value.find((item) => windowKey(item) === selectedKey.value);
  if (!target) return;
  await selectCaptureWindow(target);
  emit("refreshPlatform");
}

async function chooseCaptureMode(mode: CaptureMode) {
  if (props.platform?.captureMode === mode) return;
  await setCaptureMode(mode);
  emit("refreshPlatform");
}

async function detectTarget() {
  await autoDetectCaptureTarget();
  await refreshWindows();
}

async function copyLoginLink() {
  const url = props.provider?.loginUrl;
  if (!url) return;
  try {
    await navigator.clipboard.writeText(url);
    copyNotice.value = "Link copiado. Cole no navegador deste dispositivo para concluir o login.";
  } catch {
    loginLink.value?.focus();
    loginLink.value?.select();
    copyNotice.value = "Link selecionado. Use Ctrl+C ou ⌘C e cole no navegador.";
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
      <section class="settings-card" aria-labelledby="settings-auth-title">
        <div class="card-head">
          <h2 id="settings-auth-title">Assinatura ChatGPT</h2>
          <span
            class="pill"
            :class="{
              online: provider?.authenticated,
              connecting: provider?.runtime === 'starting',
              failed: provider?.runtime === 'failed',
            }"
          >
            {{
              provider?.authenticated
                ? "Conectada"
                : provider?.runtime === "starting"
                  ? "Conectando…"
                  : provider?.runtime === "failed"
                    ? "Falha na conexão"
                    : "Desconectada"
            }}
          </span>
        </div>
        <p class="muted" role="status">{{ provider?.message ?? "Consultando conexão…" }}</p>

        <div v-if="desktop" class="action-row">
          <button
            v-if="!ready"
            type="button"
            class="primary-btn"
            :disabled="busy || provider?.runtime === 'starting'"
            @click="run(async () => { await providerStart(); emit('refreshProvider'); })"
          >
            {{ provider?.runtime === "starting" ? "Conectando…" : "Iniciar conexão" }}
          </button>
          <button
            v-if="ready && !provider?.loginPending"
            type="button"
            class="secondary-btn"
            :disabled="busy || provider?.busy"
            @click="run(async () => { await providerLogin(); emit('refreshProvider'); })"
          >
            {{ provider?.authenticated ? "Reconectar assinatura" : "Conectar assinatura ChatGPT" }}
          </button>
          <button
            v-if="provider?.loginPending"
            type="button"
            class="secondary-btn"
            :disabled="busy"
            @click="run(async () => { await providerCancelLogin(); emit('refreshProvider'); })"
          >
            Cancelar login
          </button>
          <button
            v-if="ready || provider?.runtime === 'starting'"
            type="button"
            class="ghost-btn"
            :disabled="provider?.busy && !providerActive"
            @click="run(async () => { await providerStop(); emit('refreshProvider'); })"
          >
            Encerrar runtime
          </button>
        </div>

        <div v-if="provider?.loginPending && provider.loginUrl" class="login-link-box">
          <label for="ov-login-url">Link de login manual</label>
          <textarea
            id="ov-login-url"
            ref="loginLink"
            :value="provider.loginUrl"
            readonly
            rows="3"
            spellcheck="false"
            @focus="loginLink?.select()"
          ></textarea>
          <button type="button" class="secondary-btn" @click="copyLoginLink">Copiar link</button>
          <p class="muted" role="status">
            {{ copyNotice || "Se o navegador não abrir automaticamente, copie o link e cole no navegador." }}
          </p>
        </div>

        <template v-if="ready && provider?.authenticated">
          <label for="ov-chat-model">Modelo visual</label>
          <select
            id="ov-chat-model"
            :value="model"
            :disabled="busy || provider.busy"
            @change="emit('update:model', ($event.target as HTMLSelectElement).value)"
          >
            <option value="" disabled>Nenhum modelo visual disponível</option>
            <option v-for="option in provider.models" :key="option.id" :value="option.id">
              {{ option.name }}
            </option>
          </select>
        </template>

        <p class="muted">
          Runtime {{ provider?.runtimeVersion ?? "0.159.3" }} · credenciais isoladas · sem troca silenciosa para API paga.
        </p>
      </section>

      <section class="settings-card" aria-labelledby="settings-capture-title">
        <div class="card-head">
          <h2 id="settings-capture-title">Captura e overlay</h2>
          <span class="pill" :class="{ online: platform?.permissionGranted }">
            {{
              !desktop
                ? "Prévia web"
                : platform && !platform.supported
                  ? "Somente macOS"
                  : platform?.permissionGranted
                    ? "Permissão ativa"
                    : "Sem permissão"
            }}
          </span>
        </div>

        <p v-if="!desktop" class="muted">
          Abra o aplicativo desktop para selecionar a janela do jogo, capturar telas e alternar o foco.
        </p>
        <p v-else-if="info?.platform === 'linux'" class="muted" role="status">
          Prova inicial Linux · 0.4 em andamento. Captura, ícone flutuante e retorno de foco ainda não estão implementados no Linux.
        </p>
        <template v-else-if="platform?.supported">
          <fieldset class="mode-fieldset">
            <legend>Modo de captura</legend>
            <div class="mode-options">
              <button
                type="button"
                class="mode-btn"
                :aria-pressed="platform.captureMode === 'window'"
                :disabled="busy"
                @click="run(() => chooseCaptureMode('window'))"
              >
                Janela do jogo (padrão)
              </button>
              <button
                type="button"
                class="mode-btn"
                :aria-pressed="platform.captureMode === 'display'"
                :disabled="busy"
                @click="run(() => chooseCaptureMode('display'))"
              >
                Monitor inteiro
              </button>
            </div>
          </fieldset>

          <p v-if="platform.captureMode === 'display'" role="note" class="privacy-warning">
            <strong>Aviso de privacidade:</strong> no modo Monitor inteiro, notificações do sistema e outras janelas visíveis nesse monitor entram na captura enviada ao provedor. O overlay e o ícone do Coplayer continuam excluídos da imagem.
          </p>

          <div class="action-row">
            <button
              v-if="!platform.permissionGranted"
              type="button"
              class="primary-btn"
              :disabled="busy"
              @click="run(async () => { await requestScreenPermission(); await refreshWindows(); })"
            >
              Solicitar permissão de captura
            </button>
            <button
              type="button"
              class="secondary-btn"
              :disabled="busy || !platform.permissionGranted"
              @click="run(detectTarget)"
            >
              Detectar automaticamente
            </button>
            <button
              type="button"
              class="secondary-btn"
              :disabled="busy"
              @click="run(refreshWindows)"
            >
              Atualizar janelas
            </button>
          </div>

          <label for="ov-capture-target">
            {{
              platform.captureMode === "display"
                ? "Janela de referência do monitor (opcional)"
                : "Janela do jogo"
            }}
          </label>
          <select
            id="ov-capture-target"
            v-model="selectedKey"
            :disabled="busy || !windows.length"
            @change="run(selectWindow)"
          >
            <option value="" disabled>
              {{ windows.length ? "Escolha uma janela" : "Clique em Atualizar janelas" }}
            </option>
            <option v-for="win in windows" :key="windowKey(win)" :value="windowKey(win)">
              {{ win.appName }} · {{ win.title }} ({{ Math.round(win.width) }} × {{ Math.round(win.height) }})
            </option>
          </select>

          <p v-if="platform.captureMode === 'display'" class="selected-note">
            Modo ativo: Monitor inteiro (Coplayer excluído)<template v-if="platform.selected">
              · monitor de {{ platform.selected.appName }}{{ platform.autoDetected ? " (automático)" : "" }}
            </template>
          </p>
          <p v-else-if="platform.selected" class="selected-note">
            Alvo ativo: {{ platform.selected.appName }} · {{ platform.selected.title }} ·
            {{ platform.autoDetected ? "detectado automaticamente" : "selecionado manualmente" }}
          </p>
          <p v-else class="muted">
            Abra o overlay com <kbd>⌘⇧Espaço</kbd> sobre o jogo para detectar o alvo automaticamente ou escolha uma janela acima.
          </p>

          <div class="action-row">
            <button
              type="button"
              class="secondary-btn"
              :disabled="busy"
              @click="run(async () => { await setIconVisible(!platform?.iconVisible); emit('refreshPlatform'); })"
            >
              {{ platform.iconVisible ? "Ocultar ícone flutuante" : "Mostrar ícone flutuante" }}
            </button>
            <button
              type="button"
              class="secondary-btn"
              :disabled="busy"
              @click="run(async () => { close(); await togglePanel(); })"
            >
              Voltar ao jogo
            </button>
          </div>

          <p class="muted shortcuts-line">
            Globais: <kbd>⌘⇧Espaço</kbd> alterna overlay · <kbd>⌘⇧9</kbd> captura para o chat.<br />
            No overlay: <kbd>F1</kbd> Conversas · <kbd>F2</kbd> Campanha · <kbd>Esc</kbd> fecha camada aberta ou oculta o overlay.
          </p>
          <p v-if="platform.shortcutError" role="alert" class="dialog-error">
            Atalho indisponível: {{ platform.shortcutError }}
          </p>
        </template>
      </section>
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
h2 {
  margin: 0;
  font-size: 15px;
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
.settings-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.03);
}
.card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.pill {
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 11px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  color: #9fb0b8;
  white-space: nowrap;
}
.pill.online {
  border-color: rgba(56, 189, 248, 0.55);
  background: rgba(45, 168, 255, 0.16);
  color: #7dd3fc;
}
.pill.connecting {
  border-color: rgba(56, 189, 248, 0.42);
  background: rgba(45, 168, 255, 0.1);
  color: #bae6fd;
}
.pill.failed {
  border-color: rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.3);
  color: #fecdd3;
}
.action-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
label {
  display: block;
  font-size: 12px;
  color: #d5e0e5;
  margin-bottom: -6px;
}
select,
textarea {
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
.muted {
  margin: 0;
  font-size: 12px;
  line-height: 1.55;
  color: #9fb0b8;
}
.selected-note {
  margin: 0;
  font-size: 12px;
  color: #7dd3fc;
}
.mode-fieldset {
  margin: 0;
  padding: 0;
  border: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.mode-fieldset legend {
  padding: 0;
  font-size: 12px;
  color: #d5e0e5;
}
.mode-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.mode-btn {
  padding: 8px 10px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.04);
  color: #c7d5dc;
  font-size: 12px;
  font-weight: 500;
  text-align: center;
}
.mode-btn[aria-pressed="true"] {
  border-color: rgba(56, 189, 248, 0.6);
  background: rgba(45, 168, 255, 0.18);
  color: #f1f5f7;
}
.mode-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
}
.privacy-warning {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 191, 36, 0.45);
  background: rgba(120, 53, 15, 0.28);
  color: #fde68a;
  font-size: 12px;
  line-height: 1.5;
}
.shortcuts-line kbd {
  padding: 2px 5px;
  border-radius: 5px;
  border: 1px solid rgba(255, 255, 255, 0.18);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
  font-size: 11px;
}
.dialog-error {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 12px;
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
.primary-btn,
.secondary-btn,
.ghost-btn,
.danger-btn {
  border-radius: 10px;
  padding: 8px 13px;
  font-size: 12px;
  font-weight: 500;
}
.primary-btn {
  border: 1px solid rgba(56, 189, 248, 0.65);
  background: #2da8ff;
  color: #06131c;
}
.secondary-btn {
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
}
.ghost-btn {
  border: 1px solid transparent;
  background: transparent;
  color: #9fb0b8;
}
.danger-btn {
  border: 1px solid rgba(251, 113, 133, 0.38);
  background: rgba(127, 29, 29, 0.25);
  color: #fecdd3;
}
.primary-btn:hover:not(:disabled) { background: #53bcff; }
.secondary-btn:hover:not(:disabled),
.icon-btn:hover:not(:disabled),
.ghost-btn:hover:not(:disabled) { background: rgba(255, 255, 255, 0.12); }
.danger-btn:hover:not(:disabled) { background: rgba(153, 27, 27, 0.45); }
</style>
