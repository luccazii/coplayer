import { createApp } from "vue";
import CompactOverlay from "../../src/components/overlay/CompactOverlay.vue";
import FloatingIcon from "../../src/components/overlay/FloatingIcon.vue";

export function mount() {
  const app = createApp(CompactOverlay, { desktop: true, info: null });
  app.mount("#app");

  return () => app.unmount();
}

export function mountFloatingIcon() {
  const app = createApp(FloatingIcon);
  app.mount("#app");

  return () => app.unmount();
}
