<script setup lang="ts">
import { ref } from "vue";
import { dragIcon, openPanel } from "../../lib/platform";

const error = ref("");
let origin: { x: number; y: number } | undefined;
let dragged = false;

function press(event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary) return;

  dragged = false;
  origin = { x: event.screenX, y: event.screenY };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function move(event: PointerEvent) {
  if (!origin || !event.isPrimary || !(event.buttons & 1)) return;

  if (Math.hypot(event.screenX - origin.x, event.screenY - origin.y) < 4) return;

  origin = undefined;
  dragged = true;
  void run(dragIcon);
}

async function run(action: () => Promise<void>) {
  error.value = "";

  try {
    await action();
  } catch (cause) {
    error.value = String(cause);
  }
}
</script>

<template>
  <button
    type="button"
    aria-label="Abrir overlay do Coplayer"
    :title="error || 'Coplayer · Clique para abrir ou arraste para mover'"
    @pointerdown="press"
    @pointermove="move"
    @lostpointercapture="origin = undefined"
    @click="($event.detail === 0 || !dragged) && run(openPanel)"
  >
    <span class="face" aria-hidden="true"></span>
    <span v-if="error" role="alert">!</span>
  </button>
</template>

<style scoped>
button {
  position: fixed;
  inset: 0;
  display: grid;
  place-items: center;
  background: transparent;
  padding: 0;
  border: none;
  border-radius: 50%;
  user-select: none;
  -webkit-user-select: none;
  touch-action: none;
  cursor: grab;
}
button:active { cursor: grabbing; }
button:focus-visible { outline-offset: -3px; }
.face {
  width: 38px;
  height: 38px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border-radius: 50%;
  border: 1px solid #87d8ff;
  background: radial-gradient(circle at 35% 12%, #304c64, #091321 60%);
  box-shadow: inset 0 -2px 5px #168bff80, 0 1px 4px #0008;
  pointer-events: none;
}
.face::before, .face::after {
  content: "";
  width: 4px;
  height: 10px;
  border-radius: 4px;
  background: #e2fbff;
  box-shadow: 0 0 5px #25c9ff, 0 0 10px #168bff;
}
button:hover .face { border-color: white; }
[role="alert"] {
  position: absolute;
  right: 3px;
  top: 2px;
  color: #ff887d;
}
</style>
