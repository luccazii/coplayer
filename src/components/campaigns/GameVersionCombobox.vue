<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import {
  gameAvailableVersions,
  isLatestGameVersion,
  LATEST_GAME_VERSION,
  type VersionOption,
  type VersionSource,
} from "../../lib/games";
import OverlayIcons from "../overlay/OverlayIcons.vue";

interface Props {
  inputId: string;
  gameId?: string | null;
  customName?: string | null;
  required?: boolean;
  placeholder?: string;
  disabled?: boolean;
}

const props = withDefaults(defineProps<Props>(), {
  gameId: null,
  customName: null,
  required: false,
  placeholder: "",
  disabled: false,
});

const modelValue = defineModel<string>({ default: "" });
const { t } = useI18n();

const rootRef = ref<HTMLElement | null>(null);
const inputRef = ref<HTMLInputElement | null>(null);

const options = ref<VersionOption[]>([]);
const loading = ref(false);
const kbError = ref<string | null>(null);
const isOpen = ref(false);
const isFiltering = ref(false);
const activeIndex = ref(-1);
const dropUp = ref(false);

let requestSeq = 0;
let debounceTimer: ReturnType<typeof setTimeout> | null = null;

const listboxId = computed(() => `${props.inputId}-listbox`);
const latestLabel = computed(() => t("campaigns.version.latestLabel"));
const inputValue = computed(() =>
  isLatestGameVersion(modelValue.value) ? latestLabel.value : modelValue.value,
);
const trimmedValue = computed(() => modelValue.value.trim());

interface DisplayOption {
  kind: "latest" | "version";
  version: string;
  label: string;
  build: string | null;
  sources: VersionSource[];
}

const allOptions = computed<DisplayOption[]>(() => [
  {
    kind: "latest",
    version: LATEST_GAME_VERSION,
    label: latestLabel.value,
    build: null,
    sources: [],
  },
  ...options.value
    .filter((option) => !isLatestGameVersion(option.version))
    .map((option) => ({
      kind: "version" as const,
      version: option.version,
      label: option.version,
      build: option.build,
      sources: option.sources,
    })),
]);

const hasDropdownContent = computed(() => true);

const filteredOptions = computed(() => {
  if (!isFiltering.value || !trimmedValue.value) {
    return allOptions.value;
  }

  const needle = inputValue.value.trim().toLowerCase();

  return allOptions.value.filter(
    (option) =>
      option.version.toLowerCase().includes(needle) ||
      option.label.toLowerCase().includes(needle) ||
      (option.build?.toLowerCase().includes(needle) ?? false),
  );
});

const exactMatch = computed(
  () =>
    isLatestGameVersion(modelValue.value) ||
    options.value.some((option) => option.version === trimmedValue.value),
);

const showCustomOption = computed(() => Boolean(trimmedValue.value) && !exactMatch.value);

const totalSelectableItems = computed(
  () => filteredOptions.value.length + (showCustomOption.value ? 1 : 0),
);

const activeOptionId = computed(() => {
  if (!isOpen.value || activeIndex.value < 0 || activeIndex.value >= totalSelectableItems.value) {
    return undefined;
  }

  return `${props.inputId}-opt-${activeIndex.value}`;
});

function sourceLabel(source: VersionSource): string {
  if (source === "knowledge_base") return t("campaigns.version.source.knowledge_base");

  if (source === "local_catalog") return t("campaigns.version.source.local_catalog");

  return t("campaigns.version.source.campaign_history");
}

function sourceClass(source: VersionSource): string {
  if (source === "knowledge_base") return "badge-kb";

  if (source === "local_catalog") return "badge-local";

  return "badge-recent";
}

function findScrollContainer(element: HTMLElement): HTMLElement | null {
  let parent = element.parentElement;

  while (parent && parent !== document.body) {
    const style = window.getComputedStyle(parent);
    const overflowY = style.overflowY;

    if (overflowY === "auto" || overflowY === "scroll" || parent.tagName === "DIALOG") {
      return parent;
    }

    parent = parent.parentElement;
  }

  return null;
}

function updatePlacement() {
  const input = inputRef.value;
  if (!input) {
    dropUp.value = false;
    return;
  }

  const rect = input.getBoundingClientRect();
  if (rect.width === 0 && rect.height === 0) {
    dropUp.value = false;
    return;
  }

  const container = findScrollContainer(input);
  const containerRect = container?.getBoundingClientRect();
  const topBound = containerRect ? Math.max(0, containerRect.top) : 0;
  const bottomBound = containerRect
    ? Math.min(window.innerHeight, containerRect.bottom)
    : window.innerHeight;

  const spaceBelow = bottomBound - rect.bottom;
  const spaceAbove = rect.top - topBound;

  dropUp.value = spaceBelow < 220 && spaceAbove > spaceBelow;
}

async function fetchVersions() {
  const seq = ++requestSeq;
  const gameId = props.gameId?.trim() || null;
  const customName = gameId ? null : props.customName?.trim() || null;

  if (!gameId && !customName) {
    options.value = [];
    kbError.value = null;
    loading.value = false;
    return;
  }

  loading.value = true;

  try {
    const response = await gameAvailableVersions({ gameId, customName });
    if (seq !== requestSeq) return;

    options.value = response?.versions ?? [];
    kbError.value = response?.knowledgeBaseError ?? null;
  } catch {
    if (seq !== requestSeq) return;

    options.value = [];
    kbError.value = null;
  } finally {
    if (seq === requestSeq) {
      loading.value = false;
    }
  }
}

function scheduleFetch(immediate: boolean) {
  if (debounceTimer) {
    clearTimeout(debounceTimer);
    debounceTimer = null;
  }

  if (immediate) {
    void fetchVersions();
    return;
  }

  debounceTimer = setTimeout(() => {
    debounceTimer = null;
    void fetchVersions();
  }, 220);
}

function refresh() {
  scheduleFetch(true);
}

function openDropdown(filtering: boolean) {
  if (props.disabled || !hasDropdownContent.value) return;

  isFiltering.value = filtering;
  isOpen.value = true;
  updatePlacement();
}

function closeDropdown() {
  isOpen.value = false;
  isFiltering.value = false;
  activeIndex.value = -1;
}

function scrollActiveIntoView() {
  void nextTick(() => {
    const id = activeOptionId.value;
    if (!id) return;

    const optionEl = document.getElementById(id);
    optionEl?.scrollIntoView?.({ block: "nearest" });
  });
}

function isOptionSelected(option: DisplayOption): boolean {
  if (option.kind === "latest") {
    return isLatestGameVersion(modelValue.value);
  }

  return option.version === trimmedValue.value;
}

function selectValue(value: string) {
  modelValue.value = value;
  closeDropdown();
  inputRef.value?.focus();
}

function handleInput(event: Event) {
  const target = event.target as HTMLInputElement;
  const raw = target.value;
  const normalized = raw.trim().toLowerCase();

  if (normalized === LATEST_GAME_VERSION || normalized === latestLabel.value.toLowerCase()) {
    modelValue.value = LATEST_GAME_VERSION;
  } else {
    modelValue.value = raw;
  }

  isFiltering.value = true;
  activeIndex.value = -1;

  if (hasDropdownContent.value) {
    isOpen.value = true;
    updatePlacement();
  }
}

function handleInputClick() {
  if (!hasDropdownContent.value) return;

  if (!isOpen.value) {
    openDropdown(false);
  }
}

function toggleDropdown() {
  if (props.disabled || !hasDropdownContent.value) return;

  if (isOpen.value) {
    closeDropdown();
  } else {
    openDropdown(false);
    inputRef.value?.focus();
  }
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    if (isOpen.value) {
      event.preventDefault();
      event.stopPropagation();
      closeDropdown();
    }

    return;
  }

  if (event.key === "Tab") {
    if (isOpen.value) {
      closeDropdown();
    }

    return;
  }

  if (event.key === "Enter") {
    if (event.isComposing) return;

    if (isOpen.value && activeIndex.value >= 0 && activeIndex.value < totalSelectableItems.value) {
      event.preventDefault();

      if (activeIndex.value < filteredOptions.value.length) {
        selectValue(filteredOptions.value[activeIndex.value].version);
      } else if (showCustomOption.value) {
        selectValue(trimmedValue.value);
      }
    }

    return;
  }

  if (!hasDropdownContent.value) return;

  if (event.key === "ArrowDown") {
    event.preventDefault();

    if (!isOpen.value) {
      openDropdown(false);
      activeIndex.value = totalSelectableItems.value > 0 ? 0 : -1;
      scrollActiveIntoView();
      return;
    }

    if (totalSelectableItems.value > 0) {
      activeIndex.value = (activeIndex.value + 1) % totalSelectableItems.value;
      scrollActiveIntoView();
    }

    return;
  }

  if (event.key === "ArrowUp") {
    event.preventDefault();

    if (!isOpen.value) {
      openDropdown(false);
      activeIndex.value = totalSelectableItems.value - 1;
      scrollActiveIntoView();
      return;
    }

    if (totalSelectableItems.value > 0) {
      activeIndex.value =
        (activeIndex.value - 1 + totalSelectableItems.value) % totalSelectableItems.value;
      scrollActiveIntoView();
    }

    return;
  }

  if (event.key === "Home" && isOpen.value && totalSelectableItems.value > 0) {
    event.preventDefault();
    activeIndex.value = 0;
    scrollActiveIntoView();
    return;
  }

  if (event.key === "End" && isOpen.value && totalSelectableItems.value > 0) {
    event.preventDefault();
    activeIndex.value = totalSelectableItems.value - 1;
    scrollActiveIntoView();
  }
}

function handleFocusOut(event: FocusEvent) {
  const nextTarget = event.relatedTarget as Node | null;
  if (nextTarget && rootRef.value?.contains(nextTarget)) return;

  closeDropdown();
}

function handleDocumentPointerDown(event: MouseEvent) {
  if (!isOpen.value) return;

  const target = event.target as Node | null;
  if (target && rootRef.value?.contains(target)) return;

  closeDropdown();
}

watch(
  () => [props.gameId, props.customName] as const,
  ([nextGameId, nextCustomName], previous) => {
    const prevGameId = previous?.[0];
    const gameSwitched = !previous || nextGameId !== prevGameId;

    closeDropdown();
    scheduleFetch(gameSwitched || !nextCustomName);
  },
  { immediate: true },
);

watch(totalSelectableItems, (count) => {
  if (activeIndex.value >= count) {
    activeIndex.value = count > 0 ? count - 1 : -1;
  }
});

onMounted(() => {
  document.addEventListener("mousedown", handleDocumentPointerDown);
});

onBeforeUnmount(() => {
  document.removeEventListener("mousedown", handleDocumentPointerDown);
  if (debounceTimer) clearTimeout(debounceTimer);
});

defineExpose({ refresh });
</script>

<template>
  <div ref="rootRef" class="version-combobox" @focusout="handleFocusOut">
    <div class="combobox-control">
      <input
        :id="inputId"
        ref="inputRef"
        type="text"
        class="combobox-input"
        :class="{ 'has-toggle': hasDropdownContent }"
        :value="inputValue"
        role="combobox"
        aria-autocomplete="list"
        :aria-expanded="isOpen ? 'true' : 'false'"
        :aria-controls="listboxId"
        :aria-activedescendant="activeOptionId"
        autocomplete="off"
        autocorrect="off"
        autocapitalize="none"
        spellcheck="false"
        maxlength="80"
        :required="required"
        :placeholder="placeholder"
        :disabled="disabled"
        @input="handleInput"
        @click="handleInputClick"
        @keydown="handleKeydown"
      />
      <button
        v-if="hasDropdownContent"
        type="button"
        class="combobox-toggle"
        :class="{ open: isOpen }"
        tabindex="-1"
        :disabled="disabled"
        :aria-label="t('campaigns.version.toggleAria')"
        @mousedown.prevent
        @click="toggleDropdown"
      >
        <OverlayIcons name="chevron" :size="14" />
      </button>
    </div>

    <div
      v-if="isOpen && hasDropdownContent"
      class="combobox-popover"
      :class="{ 'drop-up': dropUp }"
    >
      <div class="popover-head">
        <span class="popover-title">{{ t("campaigns.version.header") }}</span>
        <button
          type="button"
          class="popover-refresh"
          :disabled="loading"
          :aria-label="t('campaigns.version.refreshAria')"
          @mousedown.prevent
          @click="refresh"
        >
          <OverlayIcons name="refresh" :size="12" />
        </button>
      </div>

      <div
        :id="listboxId"
        class="popover-list"
        role="listbox"
        :aria-label="t('campaigns.version.listboxAria')"
      >
        <p v-if="loading && !filteredOptions.length" class="popover-status">
          {{ t("campaigns.version.loading") }}
        </p>

        <button
          v-for="(option, index) in filteredOptions"
          :id="`${inputId}-opt-${index}`"
          :key="option.version"
          type="button"
          role="option"
          class="version-option"
          :class="{
            active: activeIndex === index,
            selected: isOptionSelected(option),
          }"
          :aria-selected="isOptionSelected(option) ? 'true' : 'false'"
          @mousedown.prevent
          @mouseenter="activeIndex = index"
          @click="selectValue(option.version)"
        >
          <span class="option-main">
            <span class="option-check" aria-hidden="true">
              <OverlayIcons v-if="isOptionSelected(option)" name="check" :size="13" />
            </span>
            <span class="option-labels">
              <span class="option-version">{{ option.label }}</span>
              <span
                v-if="option.build && option.build !== option.version"
                class="option-build"
              >
                {{ option.build }}
              </span>
            </span>
          </span>
          <span class="option-badges">
            <span
              v-if="option.kind === 'latest'"
              class="source-badge badge-default"
            >
              {{ t("campaigns.version.latestBadge") }}
            </span>
            <span
              v-for="source in option.sources"
              :key="source"
              class="source-badge"
              :class="sourceClass(source)"
            >
              {{ sourceLabel(source) }}
            </span>
          </span>
        </button>

        <button
          v-if="showCustomOption"
          :id="`${inputId}-opt-${filteredOptions.length}`"
          type="button"
          role="option"
          class="version-option custom-option"
          :class="{ active: activeIndex === filteredOptions.length }"
          aria-selected="false"
          @mousedown.prevent
          @mouseenter="activeIndex = filteredOptions.length"
          @click="selectValue(trimmedValue)"
        >
          <span class="custom-option-label">
            {{ t("campaigns.version.useCustom", { version: trimmedValue }) }}
          </span>
        </button>
      </div>

      <div v-if="kbError" class="popover-footer">
        <span class="footer-note">{{ t("campaigns.version.kbOffline") }}</span>
        <button
          type="button"
          class="footer-retry"
          :disabled="loading"
          @mousedown.prevent
          @click="refresh"
        >
          <OverlayIcons name="refresh" :size="11" />
          <span>{{ t("campaigns.version.refreshBtn") }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.version-combobox {
  position: relative;
  width: 100%;
}

.combobox-control {
  position: relative;
  display: flex;
  align-items: center;
  width: 100%;
}

.combobox-input {
  width: 100%;
  padding: 9px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.76);
  color: #f1f5f7;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}

.combobox-input.has-toggle {
  padding-right: 34px;
}

.combobox-input:focus-visible {
  outline: 2px solid rgba(56, 189, 248, 0.4);
  outline-offset: 1px;
  border-color: rgba(56, 189, 248, 0.7);
}

.combobox-toggle {
  position: absolute;
  right: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #9fb0b8;
  cursor: pointer;
  transition: transform 140ms ease, color 140ms ease, background 140ms ease;
}

.combobox-toggle:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
}

.combobox-toggle.open {
  transform: rotate(180deg);
  color: #7dd3fc;
}

.combobox-popover {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  right: 0;
  z-index: 40;
  display: flex;
  flex-direction: column;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(11, 17, 21, 0.98);
  box-shadow: 0 18px 42px rgba(0, 0, 0, 0.62);
  overflow: hidden;
}

.combobox-popover.drop-up {
  top: auto;
  bottom: calc(100% + 6px);
}

.popover-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 7px 10px 6px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}

.popover-title {
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: 0.6px;
  text-transform: uppercase;
  color: #8fa3ad;
}

.popover-refresh {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #8fa3ad;
  cursor: pointer;
}

.popover-refresh:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
}

.popover-list {
  display: flex;
  flex-direction: column;
  max-height: 210px;
  overflow-y: auto;
  padding: 4px;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}

.popover-status {
  margin: 0;
  padding: 8px 10px;
  font-size: 12px;
  color: #9fb0b8;
}

.version-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  padding: 7px 8px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #e9f1f5;
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
}

.version-option:hover,
.version-option.active {
  background: rgba(56, 189, 248, 0.14);
}

.version-option.selected {
  color: #f4f8fa;
}

.option-main {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.option-check {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  color: #38bdf8;
  flex-shrink: 0;
}

.option-labels {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.option-version {
  font-variant-numeric: tabular-nums;
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.option-build {
  font-size: 10.5px;
  color: #8fa3ad;
  font-variant-numeric: tabular-nums;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.option-badges {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.source-badge {
  padding: 1.5px 6px;
  border-radius: 999px;
  font-size: 10px;
  font-weight: 500;
  border: 1px solid transparent;
}

.badge-default {
  color: #e0f2fe;
  background: rgba(14, 165, 233, 0.22);
  border-color: rgba(56, 189, 248, 0.45);
}

.badge-kb {
  color: #bae6fd;
  background: rgba(56, 189, 248, 0.14);
  border-color: rgba(56, 189, 248, 0.35);
}

.badge-local {
  color: #a7f3d0;
  background: rgba(16, 185, 129, 0.14);
  border-color: rgba(16, 185, 129, 0.35);
}

.badge-recent {
  color: #cbd5e1;
  background: rgba(255, 255, 255, 0.06);
  border-color: rgba(255, 255, 255, 0.14);
}

.custom-option {
  border-top: 1px solid rgba(255, 255, 255, 0.08);
  margin-top: 3px;
  padding-top: 8px;
  color: #7dd3fc;
}

.custom-option-label {
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.popover-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 10px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
  background: rgba(255, 255, 255, 0.03);
}

.footer-note {
  font-size: 11px;
  color: #9fb0b8;
}

.footer-retry {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 7px;
  border-radius: 6px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #d5e0e5;
  font-size: 10.5px;
  cursor: pointer;
  flex-shrink: 0;
}

.footer-retry:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.12);
}

@media (prefers-reduced-motion: reduce) {
  .combobox-toggle {
    transition: none;
  }
}
</style>
