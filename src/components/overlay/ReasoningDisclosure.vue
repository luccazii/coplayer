<script setup lang="ts">
import { computed } from "vue";

interface Props {
  reasoning: string;
  active: boolean;
  hasReply: boolean;
}

const props = defineProps<Props>();

const thinking = computed(() => props.active && !props.hasReply);
const summaryLabel = computed(() => (thinking.value ? "Pensando…" : "Raciocínio"));
</script>

<template>
  <details class="reasoning-disclosure">
    <summary class="reasoning-summary">
      <span
        v-if="thinking"
        class="reasoning-dot"
        aria-hidden="true"
      ></span>
      <span class="reasoning-label">{{ summaryLabel }}</span>
    </summary>
    <div class="reasoning-body">{{ reasoning }}</div>
  </details>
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
.reasoning-disclosure[open] > .reasoning-summary::after {
  transform: rotate(90deg);
}
.reasoning-summary:hover {
  color: #cbd5dc;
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
