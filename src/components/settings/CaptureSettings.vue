<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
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
const { locale, t } = useI18n();
const windows = defineModel<WindowTarget[]>("windows", { required: true });
const selectedKey = ref("");
const root = ref<HTMLElement | null>(null);
const recordingShortcut = ref(false);
const savingShortcut = ref(false);
const shortcutMessage = ref("");
let settingsDialog: HTMLDialogElement | null = null;

const permissionLabel = computed(() => {
  if (!props.desktop) return t("common.webPreview");

  if (props.platform && !props.platform.supported) return t("settings.capture.permission.unavailable");

  if (props.info?.platform === "linux") {
    if (props.platform?.permissionGranted) return t("settings.capture.linuxReady");

    return t("settings.capture.permission.unavailable");
  }

  if (props.platform?.permissionGranted) return t("settings.capture.permission.granted");

  return t("settings.capture.permission.denied");
});

const panelShortcutLabel = computed(() => {
  if (props.platform?.panelShortcut) return props.platform.panelShortcut;

  const space = locale.value === "en" ? "Space" : "Espaço";

  if (props.info?.platform === "linux" || props.info?.platform === "windows") return `Ctrl+Shift+${space}`;

  return `⌘⇧${space}`;
});

const captureShortcutLabel = computed(() => {
  if (props.platform?.captureShortcut) return props.platform.captureShortcut;

  if (props.info?.platform === "linux" || props.info?.platform === "windows") return "Ctrl+Shift+9";

  return "⌘⇧9";
});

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
    shortcutMessage.value = error ?? t("settings.capture.shortcutErrorKey");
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
      <h2 id="settings-capture-title">{{ t("settings.capture.title") }}</h2>
      <span class="pill" :class="{ online: platform?.permissionGranted }">
        {{ permissionLabel }}
      </span>
    </div>

    <p v-if="!desktop" class="muted">
      {{ t("settings.capture.webNote") }}
    </p>
    <p v-else-if="info?.platform === 'linux' && !platform?.supported" class="muted" role="status">
      {{ t("settings.capture.linuxNote") }}
    </p>
    <template v-else-if="platform?.supported">
      <fieldset v-if="info?.platform !== 'linux'" class="mode-fieldset">
        <legend>{{ t("settings.capture.modeLegend") }}</legend>
        <div class="mode-options">
          <button
            type="button"
            class="mode-btn"
            :aria-pressed="platform.captureMode === 'window'"
            :disabled="busy"
            @click="run(() => chooseCaptureMode('window'))"
          >
            {{ t("settings.capture.modeWindow") }}
          </button>
          <button
            type="button"
            class="mode-btn"
            :aria-pressed="platform.captureMode === 'display'"
            :disabled="busy"
            @click="run(() => chooseCaptureMode('display'))"
          >
            {{ t("settings.capture.modeDisplay") }}
          </button>
        </div>
      </fieldset>

      <p v-if="platform.captureMode === 'display'" role="note" class="privacy-warning">
        <strong>{{ t("settings.capture.privacyTitle") }}</strong> {{ t("settings.capture.privacyBody") }}
      </p>

      <div class="action-row">
        <button
          v-if="!platform.permissionGranted && info?.platform !== 'linux'"
          type="button"
          class="primary-btn"
          :disabled="busy"
          @click="run(requestCapturePermission)"
        >
          {{ t("settings.capture.requestPermission") }}
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy || !platform.permissionGranted"
          @click="run(detectTarget)"
        >
          {{ t("settings.capture.autoDetect") }}
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="run(refreshWindows)"
        >
          {{ t("settings.capture.refreshWindows") }}
        </button>
      </div>

      <label for="ov-capture-target">
        {{
          platform.captureMode === "display"
            ? t("settings.capture.displayRefLabel")
            : t("settings.capture.windowLabel")
        }}
      </label>
      <select
        id="ov-capture-target"
        v-model="selectedKey"
        :disabled="busy || !windows.length"
        @change="run(selectWindow)"
      >
        <option value="" disabled>
          {{ windows.length ? t("settings.capture.chooseWindow") : t("settings.capture.clickRefresh") }}
        </option>
        <option v-for="win in windows" :key="windowKey(win)" :value="windowKey(win)">
          {{ win.appName }} · {{ win.title }} ({{ Math.round(win.width) }} × {{ Math.round(win.height) }})
        </option>
      </select>

      <p v-if="platform.captureMode === 'display'" class="selected-note">
        {{ t("settings.capture.activeDisplay") }}<template v-if="platform.selected">
          {{ " " + t("settings.capture.activeDisplayMonitor", { app: platform.selected.appName }) }}{{ platform.autoDetected ? t("settings.capture.autoTag") : "" }}
        </template>
      </p>
      <p v-else-if="platform.selected" class="selected-note">
        {{
          t("settings.capture.activeTarget", {
            app: platform.selected.appName,
            title: platform.selected.title,
            source: platform.autoDetected
              ? t("settings.capture.detectedAuto")
              : t("settings.capture.selectedManual"),
          })
        }}
      </p>
      <p v-else class="muted">
        {{ t("settings.capture.autoHint", { shortcut: panelShortcutLabel }) }}
      </p>

      <div class="action-row">
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="run(toggleIcon)"
        >
          {{ platform.iconVisible ? t("settings.capture.hideIcon") : t("settings.capture.showIcon") }}
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="run(returnToGame)"
        >
          {{ t("settings.capture.returnToGame") }}
        </button>
      </div>

      <div class="shortcut-editor" :class="{ recording: recordingShortcut }">
        <div class="shortcut-head">
          <span class="shortcut-title">{{ t("settings.capture.shortcutTitle") }}</span>
          <kbd id="ov-capture-shortcut">{{ recordingShortcut ? t("settings.capture.shortcutPress") : captureShortcutLabel }}</kbd>
        </div>
        <p class="muted">
          {{
            recordingShortcut
              ? t("settings.capture.shortcutRecording")
              : t("settings.capture.shortcutHelp")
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
            {{ t("common.cancel") }}
          </button>
          <button
            v-else
            id="ov-capture-shortcut-edit"
            type="button"
            class="secondary-btn"
            :disabled="busy || savingShortcut"
            @click="startRecording"
          >
            {{ savingShortcut ? t("common.saving") : t("settings.capture.shortcutChange") }}
          </button>
          <button
            v-if="!recordingShortcut && platform.captureShortcutCustom"
            id="ov-capture-shortcut-reset"
            type="button"
            class="ghost-btn"
            :disabled="busy || savingShortcut"
            @click="restoreDefaultShortcut"
          >
            {{ t("settings.capture.shortcutReset") }}
          </button>
        </div>
        <p v-if="shortcutMessage" role="alert" class="dialog-error">{{ shortcutMessage }}</p>
      </div>

      <p class="muted shortcuts-line">
        {{ t("settings.capture.shortcutsGlobal", { panel: panelShortcutLabel, capture: captureShortcutLabel }) }}<br />
        {{ t("settings.capture.shortcutsOverlay") }}
      </p>
      <p v-if="platform.shortcutError" role="alert" class="dialog-error">
        {{ t("settings.capture.shortcutUnavailable", { error: platform.shortcutError }) }}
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
