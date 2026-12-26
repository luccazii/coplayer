<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { AppInfo } from "../../lib/desktop";
import {
  autoDetectCaptureTarget,
  listCaptureWindows,
  requestScreenPermission,
  selectCaptureWindow,
  setCaptureMode,
  setCaptureShortcut,
  setIconVisible,
  togglePanel,
  type CaptureMode,
  type PlatformStatus,
  type WindowTarget,
} from "../../lib/platform";
import { isModifierShortcutEvent, shortcutAccelerator } from "../../lib/shortcuts";

interface Props {
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  info: AppInfo | null;
  platform: PlatformStatus | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  refreshPlatform: [];
  close: [];
}>();
const windows = defineModel<WindowTarget[]>("windows", { required: true });
const selectedKey = ref("");
const root = ref<HTMLElement | null>(null);
const recordingShortcut = ref(false);
const savingShortcut = ref(false);
const shortcutMessage = ref("");
let settingsDialog: HTMLDialogElement | null = null;

const permissionLabel = computed(() => {
  if (!props.desktop) return "Prévia web";

  if (props.platform && !props.platform.supported) return "Indisponível neste sistema";

  if (props.platform?.permissionGranted) return "Permissão ativa";

  return "Sem permissão";
});

const panelShortcutLabel = computed(
  () => props.platform?.panelShortcut ?? (props.info?.platform === "windows" ? "Ctrl+Shift+Espaço" : "⌘⇧Espaço"),
);

const captureShortcutLabel = computed(
  () => props.platform?.captureShortcut ?? (props.info?.platform === "windows" ? "Ctrl+Shift+9" : "⌘⇧9"),
);

function windowKey(target: WindowTarget) {
  return `${target.id}:${target.pid}`;
}

watch(
  () => props.platform?.selected,
  (selected) => {
    selectedKey.value = "";
    if (selected) selectedKey.value = windowKey(selected);
  },
  { immediate: true },
);

async function requestCapturePermission() {
  await requestScreenPermission();
  await refreshWindows();
}

async function toggleIcon() {
  await setIconVisible(!props.platform?.iconVisible);
  emit("refreshPlatform");
}

async function returnToGame() {
  emit("close");
  await togglePanel();
}

async function refreshWindows() {
  emit("refreshPlatform");

  if (!props.platform?.permissionGranted) {
    windows.value = [];
    return;
  }

  windows.value = await listCaptureWindows();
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

function stopRecording() {
  if (!recordingShortcut.value) return;

  recordingShortcut.value = false;
  window.removeEventListener("keydown", onShortcutKeydown, true);
}

function startRecording() {
  shortcutMessage.value = "";
  if (!recordingShortcut.value) window.addEventListener("keydown", onShortcutKeydown, true);
  recordingShortcut.value = true;
}

function cancelRecording() {
  stopRecording();
  shortcutMessage.value = "";
}

async function saveShortcut(accelerator: string | null) {
  if (savingShortcut.value || props.busy) return;

  savingShortcut.value = true;
  shortcutMessage.value = "";

  try {
    await setCaptureShortcut(accelerator);
    emit("refreshPlatform");
  } catch (cause) {
    shortcutMessage.value = String(cause);
  } finally {
    savingShortcut.value = false;
  }
}

function onShortcutKeydown(event: KeyboardEvent) {
  if (!recordingShortcut.value) return;

  event.preventDefault();
  event.stopImmediatePropagation();

  if (event.key === "Escape") {
    cancelRecording();
    return;
  }

  if (isModifierShortcutEvent(event)) return;

  const { accelerator, error } = shortcutAccelerator(event);
  if (error || !accelerator) {
    shortcutMessage.value = error ?? "Tecla não reconhecida. Tente outra combinação.";
    return;
  }

  stopRecording();
  void saveShortcut(accelerator);
}

function restoreDefaultShortcut() {
  void saveShortcut(null);
}

onMounted(() => {
  settingsDialog = root.value?.closest("dialog") ?? null;
  settingsDialog?.addEventListener("close", stopRecording);
});

onBeforeUnmount(() => {
  stopRecording();
  settingsDialog?.removeEventListener("close", stopRecording);
});
</script>

<template>
  <section ref="root" class="settings-card" aria-labelledby="settings-capture-title">
    <div class="card-head">
      <h2 id="settings-capture-title">Captura e overlay</h2>
      <span class="pill" :class="{ online: platform?.permissionGranted }">
        {{ permissionLabel }}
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
          @click="run(requestCapturePermission)"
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
        Abra o overlay com <kbd>{{ panelShortcutLabel }}</kbd> sobre o jogo para detectar o alvo automaticamente ou escolha uma janela acima.
      </p>

      <div class="action-row">
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="run(toggleIcon)"
        >
          {{ platform.iconVisible ? "Ocultar ícone flutuante" : "Mostrar ícone flutuante" }}
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="run(returnToGame)"
        >
          Voltar ao jogo
        </button>
      </div>

      <div class="shortcut-editor" :class="{ recording: recordingShortcut }">
        <div class="shortcut-head">
          <span class="shortcut-title">Atalho de captura</span>
          <kbd id="ov-capture-shortcut">{{ recordingShortcut ? "Pressione…" : captureShortcutLabel }}</kbd>
        </div>
        <p class="muted">
          {{
            recordingShortcut
              ? "Pressione a combinação desejada agora. Esc cancela."
              : "Combinação global para tirar print e anexar ao chat selecionado. Use Ctrl, ⌘/Win ou Alt com uma tecla."
          }}
        </p>
        <div class="action-row">
          <button
            v-if="recordingShortcut"
            id="ov-capture-shortcut-cancel"
            type="button"
            class="secondary-btn"
            @click="cancelRecording"
          >
            Cancelar
          </button>
          <button
            v-else
            id="ov-capture-shortcut-edit"
            type="button"
            class="secondary-btn"
            :disabled="busy || savingShortcut"
            @click="startRecording"
          >
            {{ savingShortcut ? "Salvando…" : "Alterar atalho" }}
          </button>
          <button
            v-if="!recordingShortcut && platform.captureShortcutCustom"
            id="ov-capture-shortcut-reset"
            type="button"
            class="ghost-btn"
            :disabled="busy || savingShortcut"
            @click="restoreDefaultShortcut"
          >
            Restaurar padrão
          </button>
        </div>
        <p v-if="shortcutMessage" role="alert" class="dialog-error">{{ shortcutMessage }}</p>
      </div>

      <p class="muted shortcuts-line">
        Globais: <kbd>{{ panelShortcutLabel }}</kbd> alterna overlay · <kbd>{{ captureShortcutLabel }}</kbd> captura para o chat.<br />
        No overlay: <kbd>F1</kbd> Conversas · <kbd>F2</kbd> Campanha · <kbd>Esc</kbd> fecha camada aberta ou oculta o overlay.
      </p>
      <p v-if="platform.shortcutError" role="alert" class="dialog-error">
        Atalho indisponível: {{ platform.shortcutError }}
      </p>
    </template>
  </section>
</template>

<style scoped>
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
.shortcut-editor {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.03);
}
.shortcut-editor.recording {
  border-color: rgba(56, 189, 248, 0.55);
  background: rgba(45, 168, 255, 0.09);
}
.shortcut-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.shortcut-title {
  font-size: 12px;
  color: #d5e0e5;
}
.shortcuts-line kbd,
.shortcut-head kbd {
  padding: 2px 5px;
  border-radius: 5px;
  border: 1px solid rgba(255, 255, 255, 0.18);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
  font-size: 11px;
}
</style>
