<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "../../i18n";
import type {
  ActiveProviderKind,
  OpenCodeGoStatus,
  ProviderStatus,
} from "../../lib/provider";
import OverlayIcons from "./OverlayIcons.vue";
import ProviderIcon from "./ProviderIcon.vue";

const MENU_WIDTH = 320;
const MENU_MARGIN = 12;

type ProviderState = "ok" | "connecting" | "failed" | "idle";

interface Props {
  desktop: boolean;
  disabled?: boolean;
  activeProvider: ActiveProviderKind;
  provider?: ProviderStatus | null;
  opencodeGo?: OpenCodeGoStatus | null;
  model?: string;
}

interface ProviderGroup {
  kind: ActiveProviderKind;
  label: string;
  state: ProviderState;
  stateLabel: string;
  emptyMessage: string;
  models: { id: string; name: string; isDefault: boolean }[];
}

const props = withDefaults(defineProps<Props>(), {
  disabled: false,
  provider: null,
  opencodeGo: null,
  model: "",
});
const emit = defineEmits<{
  select: [provider: ActiveProviderKind, model: string];
  selectProvider: [provider: ActiveProviderKind];
  refresh: [];
  configure: [provider: ActiveProviderKind];
}>();
const { t } = useI18n();

const open = ref(false);
const trigger = ref<HTMLButtonElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const menuPosition = ref({ left: MENU_MARGIN, bottom: MENU_MARGIN });

function stateLabel(
  state: ProviderState,
  ok: string,
  connecting: string,
  failed: string,
  idle: string,
): string {
  if (state === "ok") return ok;

  if (state === "connecting") return connecting;

  if (state === "failed") return failed;

  return idle;
}

const chatGptState = computed<ProviderState>(() => {
  if (props.provider?.runtime === "ready" && props.provider.authenticated) return "ok";

  if (props.provider?.runtime === "starting") return "connecting";

  if (props.provider?.runtime === "failed") return "failed";

  return "idle";
});
const opencodeState = computed<ProviderState>(() => {
  if (props.opencodeGo?.authenticated && props.opencodeGo.state === "ready") return "ok";

  if (props.opencodeGo?.state === "loading") return "connecting";

  if (props.opencodeGo?.state === "failed") return "failed";

  return "idle";
});

const groups = computed<ProviderGroup[]>(() => [
  {
    kind: "chatgpt",
    label: "OpenAI / ChatGPT",
    state: chatGptState.value,
    stateLabel: stateLabel(
      chatGptState.value,
      t("provider.state.connectedFem"),
      t("common.connecting"),
      t("provider.state.failed"),
      t("provider.state.disconnected"),
    ),
    emptyMessage: props.provider?.message || t("provider.selector.chatgptEmpty"),
    models: props.provider?.models ?? [],
  },
  {
    kind: "opencode_go",
    label: "OpenCode Go",
    state: opencodeState.value,
    stateLabel: stateLabel(
      opencodeState.value,
      t("provider.state.connectedMasc"),
      t("common.loading"),
      t("provider.state.failed"),
      t("provider.state.unconfigured"),
    ),
    emptyMessage: props.opencodeGo?.message || t("provider.selector.opencodeEmpty"),
    models: props.opencodeGo?.models ?? [],
  },
]);

const currentModelLabel = computed(() => {
  const models = props.activeProvider === "opencode_go"
    ? props.opencodeGo?.models ?? []
    : props.provider?.models ?? [];
  const selected = models.find((option) => option.id === props.model);
  if (selected) return selected.name;

  return props.activeProvider === "opencode_go" ? "OpenCode Go" : "ChatGPT";
});
const triggerLabel = computed(() => {
  const providerLabel = props.activeProvider === "opencode_go" ? "OpenCode Go" : "OpenAI / ChatGPT";

  return t("provider.selector.triggerAria", {
    provider: providerLabel,
    model: currentModelLabel.value,
  });
});
const menuStyle = computed(() => ({
  left: `${menuPosition.value.left}px`,
  bottom: `${menuPosition.value.bottom}px`,
}));

function isSelected(providerKind: ActiveProviderKind, modelId: string): boolean {
  return props.activeProvider === providerKind && props.model === modelId;
}

function positionMenu() {
  const rect = trigger.value?.getBoundingClientRect();
  if (!rect) return;

  const width = Math.min(MENU_WIDTH, Math.max(240, window.innerWidth - MENU_MARGIN * 2));
  const left = Math.max(MENU_MARGIN, Math.min(rect.right - width, window.innerWidth - width - MENU_MARGIN));
  const bottom = Math.max(MENU_MARGIN, window.innerHeight - rect.top + 8);
  menuPosition.value = { left, bottom };
}

function closeMenu() {
  open.value = false;
}

function toggleMenu() {
  if (props.disabled || !props.desktop) return;

  if (open.value) {
    closeMenu();
    return;
  }

  positionMenu();
  open.value = true;
}

function chooseModel(providerKind: ActiveProviderKind, modelId: string) {
  closeMenu();
  emit("select", providerKind, modelId);
}

function chooseProvider(providerKind: ActiveProviderKind) {
  if (providerKind === props.activeProvider) return;

  emit("selectProvider", providerKind);
}

function configure(providerKind: ActiveProviderKind) {
  closeMenu();
  emit("configure", providerKind);
}

function refresh() {
  emit("refresh");
}

function onWindowPointerDown(event: PointerEvent) {
  if (!open.value) return;

  const target = event.target;
  if (target instanceof Node && (menu.value?.contains(target) || trigger.value?.contains(target))) return;

  closeMenu();
}

function onWindowKeydown(event: KeyboardEvent) {
  if (!open.value || event.key !== "Escape") return;

  event.preventDefault();
  event.stopImmediatePropagation();
  closeMenu();
  trigger.value?.focus();
}

function onWindowResize() {
  if (open.value) positionMenu();
}

onMounted(() => {
  window.addEventListener("pointerdown", onWindowPointerDown, true);
  window.addEventListener("keydown", onWindowKeydown, true);
  window.addEventListener("resize", onWindowResize);
});

onUnmounted(() => {
  window.removeEventListener("pointerdown", onWindowPointerDown, true);
  window.removeEventListener("keydown", onWindowKeydown, true);
  window.removeEventListener("resize", onWindowResize);
});
</script>

<template>
  <button
    ref="trigger"
    type="button"
    class="model-trigger"
    :class="{ open }"
    :disabled="disabled || !desktop"
    :aria-expanded="open"
    aria-haspopup="dialog"
    :aria-label="triggerLabel"
    :title="triggerLabel"
    @click="toggleMenu"
  >
    <ProviderIcon :provider="activeProvider" :size="15" />
    <span class="model-trigger-label">{{ currentModelLabel }}</span>
    <OverlayIcons name="chevron" :size="13" class="model-trigger-chevron" />
  </button>

  <Teleport to="body">
    <div
      v-if="open"
      ref="menu"
      class="model-menu"
      role="dialog"
      :aria-label="t('provider.selector.dialogAria')"
      :style="menuStyle"
      @contextmenu.prevent
    >
      <header class="model-menu-head">
        <span class="model-menu-title">{{ t("provider.selector.title") }}</span>
        <button
          type="button"
          class="model-refresh"
          :disabled="disabled"
          :aria-label="t('provider.selector.refreshAria')"
          :title="t('provider.selector.refreshTitle')"
          @click="refresh"
        >
          <OverlayIcons name="refresh" :size="14" />
        </button>
      </header>

      <section
        v-for="group in groups"
        :key="group.kind"
        class="model-group"
        :aria-label="group.label"
      >
        <button
          type="button"
          class="provider-row"
          :class="{ active: activeProvider === group.kind }"
          :aria-pressed="activeProvider === group.kind"
          :disabled="disabled || !desktop"
          @click="chooseProvider(group.kind)"
        >
          <ProviderIcon :provider="group.kind" :size="18" />
          <span class="provider-name">{{ group.label }}</span>
          <span class="provider-state">
            <span class="provider-state-dot" :class="group.state" aria-hidden="true"></span>
            <span>{{ group.stateLabel }}</span>
          </span>
        </button>

        <ul
          v-if="group.models.length"
          class="model-list"
          role="listbox"
          :aria-label="t('provider.selector.modelsAria', { provider: group.label })"
        >
          <li v-for="option in group.models" :key="option.id">
            <button
              type="button"
              role="option"
              class="model-option"
              :class="{ selected: isSelected(group.kind, option.id) }"
              :aria-selected="isSelected(group.kind, option.id)"
              :disabled="disabled || !desktop"
              :title="option.name"
              @click="chooseModel(group.kind, option.id)"
            >
              <span class="model-option-name">{{ option.name }}</span>
              <OverlayIcons
                v-if="isSelected(group.kind, option.id)"
                name="check"
                :size="13"
              />
            </button>
          </li>
        </ul>
        <p v-else class="provider-empty">{{ group.emptyMessage }}</p>

        <button
          v-if="group.state === 'idle' || group.state === 'failed'"
          type="button"
          class="provider-config-btn"
          :disabled="disabled || !desktop"
          @click="configure(group.kind)"
        >
          {{
            group.kind === "opencode_go"
              ? t("provider.selector.configureOpencode")
              : t("provider.selector.configureChatgpt")
          }}
        </button>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.model-trigger {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: 190px;
  height: 34px;
  padding: 0 8px 0 9px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #d5e0e5;
  font-size: 12px;
  flex-shrink: 1;
  transition: background 140ms ease, border-color 140ms ease, color 140ms ease;
}
.model-trigger:hover:not(:disabled),
.model-trigger.open {
  border-color: rgba(56, 189, 248, 0.42);
  background: rgba(255, 255, 255, 0.11);
  color: #ffffff;
}
.model-trigger:disabled {
  opacity: 0.55;
}
.model-trigger-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.model-trigger-chevron {
  color: #9fb0b8;
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.model-trigger.open .model-trigger-chevron {
  transform: rotate(180deg);
}
.model-menu {
  position: fixed;
  z-index: 1100;
  width: min(320px, calc(100vw - 24px));
  max-height: min(430px, calc(100vh - 32px));
  overflow-y: auto;
  padding: 8px;
  border-radius: 14px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: var(--overlay-surface-background);
  backdrop-filter: blur(22px) saturate(1.15);
  -webkit-backdrop-filter: blur(22px) saturate(1.15);
  box-shadow: 0 18px 48px rgba(0, 0, 0, 0.6);
  color: #f1f5f7;
  font-size: 12px;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
.model-menu-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 4px 8px;
}
.model-menu-title {
  font-size: 12px;
  font-weight: 600;
  color: #e6eef2;
}
.model-refresh {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: 8px;
  border: 0;
  background: transparent;
  color: #9fb0b8;
}
.model-refresh:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
  color: #ffffff;
}
.model-group {
  padding-top: 6px;
}
.model-group + .model-group {
  margin-top: 6px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
}
.provider-row {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 7px 8px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #e2eaee;
  text-align: left;
}
.provider-row:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
}
.provider-row.active {
  background: rgba(45, 168, 255, 0.12);
  color: #f1f5f7;
}
.provider-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
}
.provider-state {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10px;
  color: #9fb0b8;
  flex-shrink: 0;
}
.provider-state-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #64748b;
  flex-shrink: 0;
}
.provider-state-dot.ok {
  background: #2da8ff;
  box-shadow: 0 0 8px rgba(45, 168, 255, 0.75);
}
.provider-state-dot.connecting {
  background: #38bdf8;
  box-shadow: 0 0 8px rgba(56, 189, 248, 0.7);
}
.provider-state-dot.failed {
  background: #fb7185;
  box-shadow: 0 0 8px rgba(251, 113, 133, 0.7);
}
.model-list {
  list-style: none;
  margin: 4px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.model-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  padding: 7px 9px 7px 12px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #cbd5dc;
  font-size: 12px;
  text-align: left;
}
.model-option:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  color: #ffffff;
}
.model-option.selected {
  background: rgba(45, 168, 255, 0.12);
  color: #7dd3fc;
}
.model-option-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.provider-empty {
  margin: 4px 4px 6px 12px;
  font-size: 11px;
  line-height: 1.45;
  color: #8fa3ad;
}
.provider-config-btn {
  margin: 2px 0 4px 12px;
  padding: 5px 9px;
  border-radius: 8px;
  border: 1px solid rgba(56, 189, 248, 0.4);
  background: rgba(45, 168, 255, 0.12);
  color: #bae6fd;
  font-size: 11px;
}
.provider-config-btn:hover:not(:disabled) {
  background: rgba(45, 168, 255, 0.22);
}
</style>
