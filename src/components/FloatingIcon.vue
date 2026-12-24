<script setup lang="ts">
import { ref } from "vue";
import { dragIcon, togglePanel } from "../lib/platform";

const error = ref("");
async function openPanel() {
  try {
    await togglePanel();
    error.value = "";
  } catch (cause) {
    error.value = String(cause);
  }
}
async function moveIcon(event: MouseEvent) {
  if (event.button !== 0) return;
  try {
    await dragIcon();
  } catch (cause) {
    error.value = String(cause);
  }
}
</script>

<template>
  <div class="floating-icon" :title="error || 'Coplayer · abrir/fechar overlay'">
    <div class="drag-handle" title="Arraste para reposicionar" @mousedown="moveIcon" aria-hidden="true">⠿</div>
    <button class="open-panel" type="button" aria-label="Abrir ou fechar overlay do Coplayer" @click="openPanel">
      c<span>.</span>
    </button>
    <span v-if="error" class="icon-error" role="alert">!</span>
  </div>
</template>

<style scoped>
.floating-icon {
  position: fixed;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  background: rgba(13, 18, 20, 0.88);
  border: 1px solid rgba(56, 189, 248, 0.42);
  border-radius: 14px;
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14);
  user-select: none;
}
.drag-handle {
  cursor: move;
  color: #8fa3ad;
  height: 23px;
  width: 100%;
  text-align: center;
  font-size: 21px;
  line-height: 20px;
}
.open-panel {
  padding: 0;
  margin: 0;
  width: 50px;
  height: 54px;
  border: 0;
  border-radius: 8px;
  font-size: 36px;
  line-height: 1;
  font-weight: 700;
  background: transparent;
  color: #f1f5f7;
  cursor: pointer;
}
.open-panel span {
  color: #2da8ff;
}
.open-panel:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: -4px;
}
.icon-error {
  position: absolute;
  top: 1px;
  right: 5px;
  color: #fda4af;
}
</style>
