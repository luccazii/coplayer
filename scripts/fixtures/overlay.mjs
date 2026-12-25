import { createApp } from "vue";
import CompactOverlay from "../../src/components/overlay/CompactOverlay.vue";

export function mount() {
  const app = createApp(CompactOverlay, { desktop: true, info: null });
  app.mount("#app");

  return () => app.unmount();
}
