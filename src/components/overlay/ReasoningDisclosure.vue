<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  reasoning?: string;
  thinking?: boolean;
  startedAt?: number | null;
}

const props = defineProps<Props>();
const { t } = useI18n();
const elapsedSeconds = ref(0);
const hasDetails = computed(() => !!props.reasoning?.trim());
const showElapsed = computed(() => props.thinking && props.startedAt != null);

watch(
  () => [props.thinking, props.startedAt] as const,
  ([thinking, startedAt], _previous, onCleanup) => {
    if (!thinking || startedAt == null) return;

    const updateElapsed = () => {
      elapsedSeconds.value = Math.floor((globalThis.performance.now() - startedAt) / 1000);
    };

    updateElapsed();
    const timer = globalThis.setInterval(updateElapsed, 1000);
    onCleanup(() => globalThis.clearInterval(timer));
  },
  { immediate: true },
);
</script>

<template>
  <component
    :is="hasDetails ? 'details' : 'div'"
    v-if="thinking || hasDetails"
    class="reasoning-disclosure"
    :class="{ 'is-thinking': thinking }"
  >
    <component :is="hasDetails ? 'summary' : 'div'" class="reasoning-summary">
      <span v-if="thinking" class="reasoning-pulse" aria-hidden="true">
        <span v-for="bar in 5" :key="bar"></span>
      </span>
      <span class="reasoning-label">
        {{ thinking ? t("overlay.reasoning.thinking") : t("overlay.reasoning.label") }}
      </span>
      <span v-if="showElapsed" class="reasoning-elapsed" aria-live="off">
        {{ elapsedSeconds }} s
      </span>
      <OverlayIcons v-if="hasDetails" class="reasoning-chevron" name="chevron" :size="14" />
    </component>
    <div v-if="hasDetails" class="reasoning-body">{{ reasoning }}</div>
  </component>
</template>

<style scoped>
.reasoning-disclosure {
  margin-bottom: 8px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.035);
}
.reasoning-disclosure.is-thinking {
  border-color: rgba(56, 189, 248, 0.2);
  background: rgba(56, 189, 248, 0.055);
}
.reasoning-summary {
  display: flex;
  align-items: center;
  gap: 9px;
  min-height: 30px;
  padding: 0 10px;
  color: #a8bdc9;
  font-size: 12px;
  list-style: none;
}
.is-thinking > .reasoning-summary {
  min-height: 36px;
  color: #e2edf4;
  font-weight: 600;
}
summary.reasoning-summary {
  cursor: pointer;
  user-select: none;
  border-radius: 7px;
}
summary.reasoning-summary:hover {
  background: rgba(255, 255, 255, 0.04);
}
summary.reasoning-summary::-webkit-details-marker {
  display: none;
}
.reasoning-label {
  margin-right: auto;
}
.reasoning-chevron,
.reasoning-elapsed {
  color: #a8bdc9;
  flex-shrink: 0;
}
.reasoning-elapsed {
  font-variant-numeric: tabular-nums;
  font-weight: 400;
}
details[open] > .reasoning-summary .reasoning-chevron {
  transform: rotate(180deg);
}
.reasoning-pulse {
  display: flex;
  align-items: center;
  gap: 2px;
  height: 16px;
  flex-shrink: 0;
}
.reasoning-pulse span {
  width: 2px;
  height: 14px;
  border-radius: 2px;
  background: #38bdf8;
  box-shadow: 0 0 5px rgba(56, 189, 248, 0.35);
  transform: scaleY(0.45);
}
.reasoning-pulse span:nth-child(even) {
  transform: scaleY(0.75);
}
@media (prefers-reduced-motion: no-preference) {
  .reasoning-pulse span {
    animation: reasoning-pulse 1.6s ease-in-out infinite;
  }
  .reasoning-pulse span:nth-child(2) { animation-delay: -1.45s; }
  .reasoning-pulse span:nth-child(3) { animation-delay: -1.3s; }
  .reasoning-pulse span:nth-child(4) { animation-delay: -1.15s; }
  .reasoning-pulse span:nth-child(5) { animation-delay: -1s; }
}
@keyframes reasoning-pulse {
  0%, 100% { transform: scaleY(0.3); opacity: 0.65; }
  50% { transform: scaleY(1); opacity: 1; }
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
