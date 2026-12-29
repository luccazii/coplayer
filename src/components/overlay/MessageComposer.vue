<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, useId, watch } from "vue";
import { useI18n } from "../../i18n";
import type { Attachment } from "../../lib/attachments";
import { chatCommands, type ChatCommand } from "../../lib/chatCommands";
import type {
  ActiveProviderKind,
  OpenCodeGoStatus,
  ProviderStatus,
} from "../../lib/provider";
import { readClipboardText } from "../../lib/clipboard";
import { insertComposerText, MAX_COMPOSER_LENGTH } from "../../lib/composerText";
import ModelProviderSelector from "./ModelProviderSelector.vue";
import OverlayIcons from "./OverlayIcons.vue";

const CONTEXT_MENU_WIDTH = 128;
const CONTEXT_MENU_HEIGHT = 38;
const CONTEXT_MENU_MARGIN = 8;

interface Props {
  attachments: Attachment[];
  maxAttachments?: number;
  cameraTooltip: string;
  desktop: boolean;
  activeChat: boolean;
  busy: boolean;
  dirty: boolean;
  canSubmit: boolean;
  canSend: boolean;
  activeProvider?: ActiveProviderKind;
  providerStarting?: boolean;
  provider?: ProviderStatus | null;
  opencodeGo?: OpenCodeGoStatus | null;
  model?: string;
  providerBusy?: boolean;
  poe2CompareEnabled?: boolean;
  poe2CompareOpen?: boolean;
}

const props = defineProps<Props>();
const draft = defineModel<string>("draft", { required: true });
const emit = defineEmits<{
  capture: [];
  toggleCompare: [];
  pasteImage: [];
  preview: [image: Attachment];
  remove: [id: string];
  save: [];
  submitLocal: [];
  send: [];
  executeCommand: [command: ChatCommand];
  selectProvider: [provider: ActiveProviderKind];
  selectProviderModel: [provider: ActiveProviderKind, model: string];
  refreshModels: [];
  configureProvider: [provider: ActiveProviderKind];
}>();
const { t } = useI18n();

const input = ref<HTMLTextAreaElement | null>(null);
const contextMenu = ref<{ x: number; y: number } | null>(null);
const contextMenuEl = ref<HTMLElement | null>(null);
const commandMenuId = useId();
const composerFocused = ref(false);
const commandMenuDismissed = ref(false);
const selectedCommandIndex = ref(0);
let pastePending = false;

defineExpose({ focus: () => input.value?.focus() });

const enabled = computed(() => props.desktop && props.activeChat && !props.busy);
const availableCommands = computed(() =>
  chatCommands.filter(({ token }) => token !== "/compare" || !!props.poe2CompareEnabled),
);
const suggestions = computed(() => {
  if (!enabled.value || !composerFocused.value || commandMenuDismissed.value) return [];

  return availableCommands.value.filter(({ token }) => draft.value.startsWith("/") && token.startsWith(draft.value));
});
const selectedCommand = computed(() => suggestions.value[selectedCommandIndex.value]);
const exactCommand = computed(() => availableCommands.value.find(({ token }) => token === draft.value));
const commandToRun = computed(() => selectedCommand.value ?? exactCommand.value);
const canSendMessage = computed(() => props.canSubmit && props.canSend);

watch(draft, () => {
  selectedCommandIndex.value = 0;
  commandMenuDismissed.value = false;
});

function commandOptionId(command: ChatCommand): string {
  return `${commandMenuId}-${command.slice(1)}`;
}

function executeCommand(command: ChatCommand) {
  if (!enabled.value) return;

  commandMenuDismissed.value = true;
  emit("executeCommand", command);
}

function submitComposer() {
  if (!enabled.value) return;

  if (commandToRun.value) {
    executeCommand(commandToRun.value.token);
    return;
  }

  if (canSendMessage.value) emit("send");
}

const sendLabel = computed(() =>
  props.activeProvider === "opencode_go" ? t("composer.sendOpencode") : t("composer.sendChatgpt"),
);
const sendTooltip = computed(() => {
  if (props.activeProvider === "opencode_go") {
    if (props.canSend) return t("composer.sendOpencode");

    if (props.providerStarting) return t("composer.sendOpencodeLoading");

    return t("composer.sendOpencodeConfigure");
  }

  if (props.canSend) return t("composer.sendChatgptSubscription");

  if (props.providerStarting) return t("composer.sendChatgptConnecting");

  return t("composer.sendChatgptConfigure");
});

function isPasteShortcut(event: KeyboardEvent): boolean {
  if ((!event.ctrlKey && !event.metaKey) || event.altKey) return false;

  return event.key.toLowerCase() === "v";
}

function applyPasteText(text: string): boolean {
  const field = input.value;
  if (!field || field.disabled) return false;

  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  const result = insertComposerText(draft.value, start, end, text);
  if (!result) return false;

  draft.value = result.value;
  void nextTick(() => {
    const updated = input.value;
    if (!updated) return;

    updated.focus();
    updated.setSelectionRange(result.caret, result.caret);
  });

  return true;
}

async function pasteFromClipboard() {
  if (pastePending) return;

  const field = input.value;
  if (!field || field.disabled) return;

  pastePending = true;
  let text: string;
  try {
    text = await readClipboardText();
  } catch {
    text = "";
  } finally {
    pastePending = false;
  }

  if (text) {
    applyPasteText(text);
    return;
  }

  emit("pasteImage");
}

function clampMenuPosition(position: number, maximum: number): number {
  return Math.max(CONTEXT_MENU_MARGIN, Math.min(position, maximum - CONTEXT_MENU_MARGIN));
}

function openContextMenu(event: MouseEvent) {
  if (!props.desktop || props.busy || !props.activeChat) return;

  event.preventDefault();
  if (document.activeElement !== input.value) input.value?.focus();

  commandMenuDismissed.value = true;
  contextMenu.value = {
    x: clampMenuPosition(event.clientX, window.innerWidth - CONTEXT_MENU_WIDTH),
    y: clampMenuPosition(event.clientY, window.innerHeight - CONTEXT_MENU_HEIGHT),
  };
}

function closeContextMenu() {
  contextMenu.value = null;
}

function pasteFromMenu() {
  closeContextMenu();
  void pasteFromClipboard();
}

function hasClipboardImage(data: DataTransfer | null | undefined): boolean {
  if (!data) return false;

  const items = Array.from(data.items);
  const hasItem = items.some((item) => item.kind === "file" && item.type.startsWith("image/"));
  if (hasItem) return true;

  return Array.from(data.files).some((file) => file.type.startsWith("image/"));
}

function onComposerPaste(event: ClipboardEvent) {
  const data = event.clipboardData;
  const text = data?.getData("text/plain") ?? "";
  if (text && applyPasteText(text)) {
    event.preventDefault();
    return;
  }

  if (!text && hasClipboardImage(data)) {
    event.preventDefault();
    emit("pasteImage");
  }
}

function onWindowPointerDown(event: PointerEvent) {
  if (!contextMenu.value) return;

  const target = event.target;
  if (target instanceof Node && contextMenuEl.value?.contains(target)) return;

  closeContextMenu();
}

function onWindowKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.isComposing) return;

  if (contextMenu.value) {
    event.preventDefault();
    event.stopImmediatePropagation();
    closeContextMenu();
  }
}

function handleCommandMenuKey(event: KeyboardEvent): boolean {
  const selected = selectedCommand.value;
  if (!selected || event.shiftKey || event.metaKey || event.ctrlKey || event.altKey) return false;

  switch (event.key) {
    case "ArrowUp":
    case "ArrowDown": {
      const count = suggestions.value.length;
      const step = { ArrowUp: count - 1, ArrowDown: 1 }[event.key];
      selectedCommandIndex.value = (selectedCommandIndex.value + step) % count;
      break;
    }
    case "Tab":
      draft.value = selected.token;
      void nextTick(() => { commandMenuDismissed.value = true; });
      break;
    case "Escape":
      commandMenuDismissed.value = true;
      event.stopPropagation();
      break;
    default:
      return false;
  }

  event.preventDefault();

  return true;
}

function onComposerKeydown(event: KeyboardEvent) {
  if (event.isComposing) return;

  if (handleCommandMenuKey(event)) return;

  if (isPasteShortcut(event)) {
    event.preventDefault();
    void pasteFromClipboard();
    return;
  }

  if (event.key !== "Enter" || event.shiftKey) return;

  event.preventDefault();
  if (!event.repeat || !commandToRun.value) submitComposer();
}

onMounted(() => {
  window.addEventListener("pointerdown", onWindowPointerDown, true);
  window.addEventListener("keydown", onWindowKeydown, true);
});

onUnmounted(() => {
  window.removeEventListener("pointerdown", onWindowPointerDown, true);
  window.removeEventListener("keydown", onWindowKeydown, true);
});
</script>

<template>
  <div class="input-bar" :aria-busy="busy">
    <div
      v-if="suggestions.length"
      :id="commandMenuId"
      class="chat-command-menu"
      role="listbox"
      :aria-label="t('composer.commandsAria')"
    >
      <div
        v-for="(command, index) in suggestions"
        :id="commandOptionId(command.token)"
        :key="command.token"
        class="chat-command-option"
        role="option"
        :aria-selected="index === selectedCommandIndex"
        @mousedown.prevent
        @click="executeCommand(command.token)"
      >
        <code>{{ command.token }}</code>
        <span>{{ t(command.labelKey) }}</span>
      </div>
    </div>

    <button
      type="button"
      class="bar-icon-btn"
      :disabled="busy || !desktop || !activeChat"
      :title="cameraTooltip"
      :aria-label="cameraTooltip"
      @click="emit('capture')"
    >
      <OverlayIcons name="camera" :size="18" />
    </button>

    <button
      v-if="poe2CompareEnabled"
      type="button"
      class="bar-subtle-btn compare-trigger"
      :class="{ active: poe2CompareOpen }"
      :disabled="busy || !activeChat"
      :title="t('poe2.compare.buttonTitle')"
      :aria-pressed="poe2CompareOpen"
      @click="emit('toggleCompare')"
    >
      <OverlayIcons name="compare" :size="14" />
      <span>{{ t("poe2.compare.buttonLabel") }}</span>
    </button>

    <div
      v-if="attachments.length"
      class="inline-chips"
      :aria-label="t('composer.attachmentsAria')"
    >
      <div
        v-for="(image, index) in attachments"
        :key="image.id"
        class="capture-chip"
        :class="{ broken: !image.available }"
        :title="image.name"
      >
        <button
          v-if="image.available"
          type="button"
          class="chip-thumb"
          :aria-label="t('composer.expandCaptureAria', { index: index + 1 })"
          @click="emit('preview', image)"
        >
          <img :src="image.previewDataUrl" :alt="image.name" />
        </button>
        <span v-else class="chip-broken" role="alert">!</span>
        <span class="chip-label">
          {{ image.available ? t("composer.captureChip", { index: index + 1 }) : t("composer.missingChip") }}
        </span>
        <button
          type="button"
          class="chip-remove"
          :disabled="busy"
          :aria-label="t('composer.removeCaptureAria', { index: index + 1 })"
          @click="emit('remove', image.id)"
        >
          <OverlayIcons name="close" :size="11" />
        </button>
      </div>
      <span v-if="maxAttachments !== undefined && attachments.length > 1" class="chips-count">
        {{ attachments.length }}/{{ maxAttachments }}
      </span>
    </div>

    <textarea
      ref="input"
      v-model="draft"
      rows="1"
      :maxlength="MAX_COMPOSER_LENGTH"
      :disabled="busy || !desktop || !activeChat"
      :placeholder="t('composer.placeholder')"
      :aria-label="t('composer.inputAria')"
      aria-autocomplete="list"
      :aria-controls="suggestions.length ? commandMenuId : undefined"
      :aria-activedescendant="selectedCommand ? commandOptionId(selectedCommand.token) : undefined"
      @focus="composerFocused = true"
      @blur="composerFocused = false"
      @keydown="onComposerKeydown"
      @paste="onComposerPaste"
      @contextmenu="openContextMenu"
    ></textarea>

    <button
      v-if="dirty && activeChat && !commandToRun"
      type="button"
      class="bar-subtle-btn"
      :disabled="busy"
      :title="t('composer.saveDraftTitle')"
      @click="emit('save')"
    >
      {{ t("common.save") }}
    </button>

    <button
      v-if="canSubmit && !canSend && activeChat && !commandToRun"
      type="button"
      class="bar-subtle-btn"
      :disabled="busy"
      :title="t('composer.localBtnTitle')"
      @click="emit('submitLocal')"
    >
      {{ t("composer.localBtn") }}
    </button>

    <ModelProviderSelector
      :desktop="desktop"
      :disabled="busy || !activeChat || !!providerBusy"
      :active-provider="activeProvider ?? 'chatgpt'"
      :provider="provider ?? null"
      :opencode-go="opencodeGo ?? null"
      :model="model ?? ''"
      @select="(providerKind, modelId) => emit('selectProviderModel', providerKind, modelId)"
      @select-provider="(providerKind) => emit('selectProvider', providerKind)"
      @refresh="emit('refreshModels')"
      @configure="(providerKind) => emit('configureProvider', providerKind)"
    />

    <button
      type="button"
      class="bar-send-btn"
      :class="{ ready: commandToRun || canSendMessage }"
      :disabled="!enabled || (!commandToRun && !canSendMessage)"
      :title="commandToRun ? t(commandToRun.labelKey) : sendTooltip"
      :aria-label="commandToRun ? t(commandToRun.labelKey) : sendLabel"
      @mousedown.prevent
      @click="submitComposer"
    >
      <OverlayIcons name="send" :size="16" />
    </button>
  </div>

  <Teleport to="body">
    <div
      v-if="contextMenu"
      ref="contextMenuEl"
      class="composer-context-menu"
      role="menu"
      :aria-label="t('composer.contextMenuAria')"
      :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
      @contextmenu.prevent
    >
      <button type="button" role="menuitem" class="context-menu-item" @click="pasteFromMenu">
        {{ t("composer.paste") }}
      </button>
    </div>
  </Teleport>
</template>

<style scoped>
/* Input Bar with Inline Capture Chips (PR #23) */
.input-bar {
  position: relative;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: var(--overlay-surface-background);
  backdrop-filter: blur(22px) saturate(1.15);
  -webkit-backdrop-filter: blur(22px) saturate(1.15);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.12),
    0 14px 40px rgba(0, 0, 0, 0.56);
}
.chat-command-menu {
  position: absolute;
  z-index: 1;
  bottom: calc(100% + 6px);
  left: 0;
  width: min(340px, 100%);
  padding: 5px;
  border: 1px solid rgba(56, 189, 248, 0.28);
  border-radius: 12px;
  background: #101d26;
  box-shadow: 0 12px 24px rgba(0, 0, 0, 0.5);
}
.chat-command-option {
  display: grid;
  grid-template-columns: 5.1em 1fr;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 7px;
  color: #c7d5dc;
  cursor: pointer;
  font-size: 13px;
}
.chat-command-option code {
  color: #7dd3fc;
}
.chat-command-option[aria-selected="true"],
.chat-command-option:hover {
  background: rgba(56, 189, 248, 0.17);
  color: #fff;
}
.input-bar:focus-within {
  border-color: rgba(56, 189, 248, 0.52);
}
.bar-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  border: 0;
  background: transparent;
  color: #c7d5dc;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease;
}
.bar-icon-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
  color: #ffffff;
}
.inline-chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.capture-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 6px 3px 4px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
  font-size: 12px;
}
.capture-chip.broken {
  border-color: rgba(251, 113, 133, 0.55);
  background: rgba(127, 29, 29, 0.35);
}
.chip-thumb {
  width: 28px;
  height: 20px;
  padding: 0;
  border: 0;
  border-radius: 5px;
  overflow: hidden;
  background: #000;
  flex-shrink: 0;
}
.chip-thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.chip-broken {
  font-size: 11px;
  font-weight: 700;
  color: #fecdd3;
  padding: 0 4px;
}
.chip-label {
  white-space: nowrap;
}
.chip-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 999px;
  border: 0;
  background: transparent;
  color: #9fb0b8;
}
.chip-remove:hover {
  background: rgba(255, 255, 255, 0.16);
  color: #ffffff;
}
.chips-count {
  font-size: 11px;
  color: #7dd3fc;
}

.input-bar textarea {
  flex: 1 1 200px;
  min-width: 0;
  resize: none;
  border: 0;
  background: transparent;
  color: #f1f5f7;
  font-size: 14px;
  line-height: 1.4;
  padding: 6px 4px;
  max-height: 110px;
}
.input-bar textarea::placeholder {
  color: #8fa3ad;
}
.input-bar textarea:focus-visible {
  outline: none;
}
.bar-subtle-btn {
  padding: 5px 10px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #d5e0e5;
  font-size: 11px;
  flex-shrink: 0;
}
.bar-send-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 999px;
  border: 0;
  background: rgba(255, 255, 255, 0.1);
  color: #9fb0b8;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease, scale 140ms ease;
}
.bar-send-btn.ready {
  background: #2da8ff;
  color: #ffffff;
  box-shadow: 0 0 14px rgba(45, 168, 255, 0.45);
}
.bar-send-btn.ready:hover:not(:disabled) {
  background: #53bcff;
}
.bar-send-btn:active:not(:disabled) {
  scale: 0.95;
}
.composer-context-menu {
  position: fixed;
  z-index: 1000;
  min-width: 120px;
  padding: 4px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: var(--overlay-surface-background);
  backdrop-filter: blur(18px);
  -webkit-backdrop-filter: blur(18px);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
}
.context-menu-item {
  width: 100%;
  padding: 7px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #e6eef2;
  font-size: 12px;
  text-align: left;
}
.context-menu-item:hover,
.context-menu-item:focus-visible {
  background: rgba(56, 189, 248, 0.18);
  color: #ffffff;
}
.compare-trigger {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.compare-trigger.active {
  border-color: rgba(56, 189, 248, 0.5);
  background: rgba(45, 168, 255, 0.16);
  color: #e0f2fe;
}
</style>
