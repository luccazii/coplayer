import { createApp } from "vue";
import App from "../../src/App.vue";
import CompactOverlay from "../../src/components/overlay/CompactOverlay.vue";
import FloatingIcon from "../../src/components/overlay/FloatingIcon.vue";

export function mount(info = null) {
  const app = createApp(CompactOverlay, { desktop: true, info });
  app.mount("#app");

  return () => app.unmount();
}

export function mountFloatingIcon() {
  const app = createApp(FloatingIcon);
  app.mount("#app");

  return () => app.unmount();
}

export function mountApp() {
  const app = createApp(App);
  app.mount("#app");

  return () => app.unmount();
}
