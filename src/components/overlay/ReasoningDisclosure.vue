<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "../../i18n";

interface Props {
  reasoning: string;
  active: boolean;
  hasReply: boolean;
  elapsedSeconds?: number;
}

const props = defineProps<Props>();
const { t } = useI18n();

const isOpen = ref(false);
const thinking = computed(() => props.active && !props.hasReply);
const summaryLabel = computed(() =>
  thinking.value ? t("overlay.reasoning.thinking") : t("overlay.reasoning.label"),
);
const showElapsed = computed(() => props.active && (props.elapsedSeconds ?? 0) > 0);
const previewText = computed(() => {
  const lines = props.reasoning
    .trim()
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);

  return lines.slice(-3).join("\n");
});

function onToggle(event: Event) {
  isOpen.value = (event.target as HTMLDetailsElement).open;
}
</script>

<template>
  <div class="reasoning-disclosure">
    <details class="reasoning-details" @toggle="onToggle">
      <summary class="reasoning-summary">
        <span
          v-if="thinking"
          class="reasoning-dot"
          aria-hidden="true"
        ></span>
        <span class="reasoning-label">{{ summaryLabel }}</span>
        <span v-if="showElapsed" class="reasoning-elapsed">
          · {{ elapsedSeconds }}s
        </span>
      </summary>
      <div class="reasoning-body">{{ reasoning }}</div>
    </details>
    <div
      v-if="thinking && !isOpen && previewText"
      class="reasoning-preview"
    >
      {{ previewText }}
    </div>
  </div>
</template>

<style scoped>
.reasoning-disclosure {
  margin-bottom: 8px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.035);
}
.reasoning-summary {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 5px 10px;
  font-size: 11.5px;
  color: #9fb0b8;
  cursor: pointer;
  user-select: none;
  list-style: none;
}
.reasoning-summary::-webkit-details-marker {
  display: none;
}
.reasoning-summary::after {
  content: "▸";
  margin-left: auto;
  font-size: 10px;
  color: #7c9099;
  transition: transform 0.15s ease;
}
.reasoning-details[open] > .reasoning-summary::after {
  transform: rotate(90deg);
}
.reasoning-summary:hover {
  color: #cbd5dc;
}
.reasoning-elapsed {
  font-variant-numeric: tabular-nums;
  color: #8da1ab;
}
.reasoning-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #38bdf8;
  flex-shrink: 0;
  animation: reasoning-pulse 1.3s ease-in-out infinite;
}
@keyframes reasoning-pulse {
  0%, 100% {
    opacity: 0.35;
    transform: scale(0.85);
  }
  50% {
    opacity: 1;
    transform: scale(1.1);
  }
}
@media (prefers-reduced-motion: reduce) {
  .reasoning-dot {
    animation: none;
    opacity: 0.85;
  }
}
.reasoning-preview {
  padding: 5px 10px 7px;
  border-top: 1px solid rgba(255, 255, 255, 0.06);
  font-size: 11px;
  line-height: 1.4;
  color: #8da1ab;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.reasoning-body {
  padding: 6px 10px 8px;
  border-top: 1px solid rgba(255, 255, 255, 0.07);
  max-height: 160px;
  overflow-y: auto;
  overscroll-behavior: contain;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-size: 11.5px;
  line-height: 1.45;
  color: #9fb0b8;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.4) transparent;
}
@supports not (scrollbar-color: auto) {
  .reasoning-body {
    scrollbar-width: auto;
  }
  .reasoning-body::-webkit-scrollbar {
    width: 5px;
  }
  .reasoning-body::-webkit-scrollbar-thumb {
    background: rgba(159, 176, 184, 0.4);
    border-radius: 5px;
  }
}
</style>
