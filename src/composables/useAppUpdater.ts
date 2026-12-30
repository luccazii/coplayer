import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, onUnmounted, ref } from "vue";
import {
  updaterCheck,
  updaterInstall,
  updaterSetPreferences,
  updaterStatus,
  type UpdaterPreferences,
  type UpdaterProgress,
  type UpdaterStatus,
} from "../lib/updater";

export function useAppUpdater(props: { desktop: boolean }) {
  const status = ref<UpdaterStatus | null>(null);
  const progress = ref<UpdaterProgress | null>(null);
  const bannerDismissedVersion = ref<string | null>(null);
  const subscriptions: UnlistenFn[] = [];
  let disposed = false;

  const checking = computed(() => status.value?.state === "checking");
  const installing = computed(
    () => status.value?.state === "downloading" || status.value?.state === "installing",
  );
  const showBanner = computed(() => {
    const current = status.value;
    if (!current || current.state !== "available" || !current.available) return false;

    return bannerDismissedVersion.value !== current.available.version;
  });

  function applyStatus(next: UpdaterStatus) {
    status.value = next;
    if (next.state !== "downloading" && next.state !== "installing") {
      progress.value = null;
    }
  }

  async function refreshUpdater() {
    if (!props.desktop) return;

    const next = await updaterStatus();
    if (disposed) return;

    applyStatus(next);
  }

  async function checkForUpdates() {
    if (!props.desktop) return;

    const next = await updaterCheck();
    if (disposed) return;

    applyStatus(next);
  }

  async function installUpdate() {
    if (!props.desktop) return;

    await updaterInstall();
  }

  async function saveUpdaterPreferences(preferences: UpdaterPreferences) {
    if (!props.desktop) return;

    const next = await updaterSetPreferences(preferences);
    if (disposed) return;

    applyStatus(next);
  }

  function dismissBanner() {
    const version = status.value?.available?.version;
    if (!version) return;

    bannerDismissedVersion.value = version;
  }

  function releaseUpdaterSubscriptions() {
    while (subscriptions.length) subscriptions.pop()?.();
  }

  async function listenForUpdaterEvents() {
    if (!props.desktop) return;

    const currentWindow = getCurrentWebviewWindow();
    const unlistenStatus = await currentWindow.listen<UpdaterStatus>("updater-status", (event) => {
      if (disposed) return;

      applyStatus(event.payload);
    });
    if (disposed) {
      unlistenStatus();
      return;
    }

    subscriptions.push(unlistenStatus);

    const unlistenProgress = await currentWindow.listen<UpdaterProgress>(
      "updater-progress",
      (event) => {
        if (disposed) return;

        progress.value = event.payload;
      },
    );
    if (disposed) {
      unlistenProgress();
      return;
    }

    subscriptions.push(unlistenProgress);
  }

  onUnmounted(() => {
    disposed = true;
    releaseUpdaterSubscriptions();
  });

  return {
    updaterStatus: status,
    updaterProgress: progress,
    checking,
    installing,
    showBanner,
    refreshUpdater,
    checkForUpdates,
    installUpdate,
    saveUpdaterPreferences,
    dismissBanner,
    listenForUpdaterEvents,
    releaseUpdaterSubscriptions,
  };
}
