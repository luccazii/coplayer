<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { initLocale } from "./i18n";
import { getAppInfo, isDesktop, type AppInfo } from "./lib/desktop";
import CompactOverlay from "./components/overlay/CompactOverlay.vue";
import FloatingIcon from "./components/overlay/FloatingIcon.vue";

const surface = new URLSearchParams(window.location.search).get("surface");
const iconSurface = surface === "icon";
const desktop = isDesktop();
const info = ref<AppInfo | null>(null);
let stopLocaleListener = () => {};

if (iconSurface || (desktop && surface === "overlay")) {
  document.documentElement.classList.add("native-overlay");
}

async function loadAppInfo() {
  try {
    info.value = await getAppInfo();
  } catch {
    // Non-fatal: CompactOverlay surfaces connection/IPC errors on user actions.
  }
}

onMounted(async () => {
  if (desktop && !iconSurface) void loadAppInfo();

  stopLocaleListener = await initLocale(desktop);
});

onUnmounted(() => {
  stopLocaleListener();
  document.documentElement.classList.remove("native-overlay");
});
</script>

<template>
  <FloatingIcon v-if="iconSurface" />
  <CompactOverlay v-else :info="info" :desktop="desktop" />
</template>

<style>
:root {
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif;
  color: #f1f5f7;
  background:
    radial-gradient(circle at 20% 25%, rgba(28, 56, 74, 0.35), transparent 52%),
    radial-gradient(circle at 80% 70%, rgba(20, 44, 54, 0.38), transparent 55%),
    #0b1114;
  font-synthesis: none;
  text-rendering: optimizeLegibility;
  -webkit-font-smoothing: antialiased;
  color-scheme: dark;
}
html.native-overlay,
html.native-overlay body {
  background: transparent !important;
  overflow: hidden;
}
* {
  box-sizing: border-box;
}
body {
  margin: 0;
}
button,
input,
select,
textarea {
  font: inherit;
}
button {
  cursor: pointer;
}
button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
button:focus-visible,
input:focus-visible,
select:focus-visible,
textarea:focus-visible,
a:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: 2px;
}
</style>
