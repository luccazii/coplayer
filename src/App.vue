<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { initLocale } from "./i18n";
import { getAppInfo, isDesktop, type AppInfo } from "./lib/desktop";
import CompactOverlay from "./components/overlay/CompactOverlay.vue";
import FloatingIcon from "./components/overlay/FloatingIcon.vue";

const iconSurface = new URLSearchParams(window.location.search).get("surface") === "icon";
const desktop = isDesktop();
const info = ref<AppInfo | null>(null);
let stopLocaleListener = () => {};

onMounted(async () => {
  stopLocaleListener = await initLocale(desktop);

  if (iconSurface) {
    document.documentElement.classList.add("native-overlay");
    return;
  }

  if (!desktop) return;

  try {
    info.value = await getAppInfo();
    if (info.value.overlayTransparent) {
      document.documentElement.classList.add("native-overlay");
    }
  } catch {
    // Non-fatal: CompactOverlay surfaces connection/IPC errors on user actions.
  }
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
  background: #0b1114;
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
