import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, onUnmounted, ref, type Ref } from "vue";
import {
  campaignWorkspace,
  chatAnalysisStatus,
  type CampaignMemoryUpdatedEvent,
  type Workspace,
} from "../lib/campaigns";
import { createOverlayRefresh } from "../lib/overlayRefresh";
import { providerStatus, type ProviderStatus } from "../lib/provider";
import { analysisActive } from "../lib/analysis";

export function useOverlayProvider(
  props: { desktop: boolean },
  workspace: Ref<Workspace | null>,
  applyWorkspace?: (value: Workspace, preserveDraft?: boolean) => void,
) {
  const provider = ref<ProviderStatus | null>(null);
  const model = ref("");
  const subscriptions: UnlistenFn[] = [];
  let disposed = false;

  const ready = computed(() => provider.value?.runtime === "ready");
  const canSend = computed(
    () => !!model.value && ready.value && !!provider.value?.authenticated && !provider.value.busy,
  );
  const activeModelName = computed(
    () => provider.value?.models.find((item) => item.id === model.value)?.name ?? "Modelo pronto",
  );

  const activeAnalysisMessage = computed(
    () => workspace.value?.messages.find((item) => analysisActive(item.analysis)) ?? null,
  );
  const latestAnalyzedMessage = computed(() => {
    const list = workspace.value?.messages ?? [];

    for (let i = list.length - 1; i >= 0; i -= 1) {
      if (list[i].analysis) return list[i];
    }

    return null;
  });
  const featuredAnalysisMessage = computed(
    () => activeAnalysisMessage.value ?? latestAnalyzedMessage.value,
  );

  function applyProvider(status: ProviderStatus) {
    provider.value = status;
    if (status.models.some((option) => option.id === model.value)) return;

    model.value = status.models.find((option) => option.isDefault)?.id ?? status.models[0]?.id ?? "";
  }

  async function refreshOriginatingCampaign(campaignId: string) {
    if (!applyWorkspace || workspace.value?.campaignId !== campaignId) return;

    const loaded = await campaignWorkspace();
    if (disposed || workspace.value?.campaignId !== campaignId) return;

    applyWorkspace(loaded, true);
  }

  async function listenForProviderEvents() {
    if (!props.desktop || disposed || subscriptions.length) return;

    const webview = getCurrentWebviewWindow();
    const listeners = [
      () => webview.listen<CampaignMemoryUpdatedEvent>("campaign-memory-updated", ({ payload }) => {
        void refreshOriginatingCampaign(payload.campaignId);
      }),
      () => webview.listen("provider-updated", () => { void refresh(); }),
    ];

    for (const listen of listeners) {
      const unlisten = await listen();
      if (disposed) return unlisten();

      subscriptions.push(unlisten);
    }
  }

  function releaseProviderSubscriptions() {
    for (const unlisten of subscriptions.splice(0)) unlisten();
  }

  async function readProviderAndAnalysis(isCurrent: () => boolean) {
    if (!props.desktop) return;

    const origin = workspace.value;
    const status = await providerStatus();
    if (!isCurrent() || origin !== workspace.value) return;

    applyProvider(status);

    const message = activeAnalysisMessage.value;
    if (!message) return;

    const analysis = await chatAnalysisStatus(message.campaignId, message.chatId, message.id);

    // Switching away and back can load a newer snapshot with the same message ID.
    if (!isCurrent() || origin !== workspace.value || message !== activeAnalysisMessage.value) return;

    message.analysis = analysis;

    if (!analysisActive(analysis)) {
      await refreshOriginatingCampaign(message.campaignId);
    }
  }

  const { refresh, stop } = createOverlayRefresh(readProviderAndAnalysis);
  onUnmounted(() => {
    disposed = true;
    stop();
    releaseProviderSubscriptions();
  });

  return {
    provider,
    model,
    canSend,
    activeModelName,
    activeAnalysisMessage,
    featuredAnalysisMessage,
    refreshProvider: refresh,
    listenForProviderEvents,
    releaseProviderSubscriptions,
  };
}
