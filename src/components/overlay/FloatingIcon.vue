<script setup lang="ts">
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "../../i18n";
import { dragIcon, openPanelWithCapture } from "../../lib/platform";

const { t } = useI18n();
const error = ref("");
const capturing = ref(false);
let unlisten: UnlistenFn | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;

onMounted(async () => {
  unlisten = await listen<boolean>("mcp-capturing", ({ payload }) => {
    clearTimeout(timer);
    if (payload) capturing.value = true;
    else timer = setTimeout(() => { capturing.value = false; }, 1200);
  });
});

onUnmounted(() => {
  unlisten?.();
  clearTimeout(timer);
});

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
    :aria-label="t('overlay.floatingIcon.aria')"
    :title="error || t('overlay.floatingIcon.title')"
    @pointerdown="press"
    @pointermove="move"
    @lostpointercapture="origin = undefined"
    @click="($event.detail === 0 || !dragged) && run(openPanelWithCapture)"
  >
    <img src="/coplayer-floating.png" alt="" width="38" height="38" draggable="false" />
    <span v-if="capturing" role="status" :aria-label="t('overlay.floatingIcon.mcpStatusAria')">●</span>
    <span v-else-if="error" role="alert">!</span>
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
  border-radius: 24%;
  user-select: none;
  -webkit-user-select: none;
  touch-action: none;
  cursor: grab;
}
button:active { cursor: grabbing; }
button:focus-visible { outline-offset: -3px; }
img {
  pointer-events: none;
  filter: drop-shadow(0 1px 2px #0008);
}
button:hover img { filter: drop-shadow(0 1px 3px #000c); }
[role="alert"] {
  position: absolute;
  right: 3px;
  top: 2px;
  color: #ff887d;
}
</style>
