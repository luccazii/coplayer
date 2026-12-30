import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, onUnmounted, ref, watch, type Ref } from "vue";
import { t } from "../i18n";
import {
  campaignWorkspace,
  chatAnalysisStatus,
  type CampaignMemoryUpdatedEvent,
  type ChatAnalysis,
  type Workspace,
} from "../lib/campaigns";
import { createOverlayRefresh } from "../lib/overlayRefresh";
import {
  chatProviderStatus,
  opencodeGoRefreshModels,
  opencodeGoSetModel,
  providerSetActive,
  providerStatus,
  type ActiveProviderKind,
  type ChatProviderStatus,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../lib/provider";
import { analysisActive } from "../lib/analysis";
import { playResponseSound } from "../lib/sound";

function defaultOpenCodeGo(): OpenCodeGoStatus {
  return {
    state: "unconfigured",
    authenticated: false,
    keyConfigured: false,
    keySource: "none",
    message: t("onboarding.auth.opencode.defaultMessage"),
    models: [],
    selectedModel: "",
  };
}

export function useOverlayProvider(
  props: { desktop: boolean },
  workspace: Ref<Workspace | null>,
  applyWorkspace?: (value: Workspace, preserveDraft?: boolean) => void,
) {
  const activeProvider = ref<ActiveProviderKind>("chatgpt");
  const provider = ref<ProviderStatus | null>(null);
  const opencodeGo = ref<OpenCodeGoStatus | null>(null);
  const providerBusy = ref(false);
  const model = ref("");
  const subscriptions: UnlistenFn[] = [];
  let disposed = false;
  let trackedAnalysisId: string | null = null;
  const notifiedAnalysisIds = new Set<string>();

  function notifyAnalysisOutcome(messageId: string, status: ChatAnalysis["status"]) {
    if (notifiedAnalysisIds.has(messageId)) return;

    notifiedAnalysisIds.add(messageId);
    if (trackedAnalysisId === messageId) trackedAnalysisId = null;

    if (status === "completed") {
      playResponseSound("success");
      return;
    }

    if (status === "failed") {
      playResponseSound("error");
    }
  }

  watch(
    () => workspace.value,
    (current) => {
      const active = current?.messages.find((item) => analysisActive(item.analysis));
      if (active) {
        trackedAnalysisId = active.id;
        return;
      }

      if (!trackedAnalysisId || !current) return;

      const finished = current.messages.find((item) => item.id === trackedAnalysisId);
      if (!finished?.analysis || analysisActive(finished.analysis)) return;

      notifyAnalysisOutcome(finished.id, finished.analysis.status);
    },
    { immediate: true },
  );

  const activeModels = computed(() =>
    activeProvider.value === "opencode_go"
      ? (opencodeGo.value?.models ?? [])
      : (provider.value?.models ?? []),
  );
  const providerStarting = computed(() =>
    activeProvider.value === "opencode_go"
      ? opencodeGo.value?.state === "loading"
      : provider.value?.runtime === "starting",
  );
  const canSend = computed(() => {
    if (!model.value || providerBusy.value) return false;

    if (activeProvider.value === "opencode_go") {
      return opencodeGo.value?.state === "ready" && !!opencodeGo.value.authenticated;
    }

    return provider.value?.runtime === "ready" && !!provider.value.authenticated;
  });
  const activeModelName = computed(
    () => activeModels.value.find((item) => item.id === model.value)?.name ?? t("provider.modelReady"),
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

  function applyChatProvider(status: ChatProviderStatus) {
    activeProvider.value = status.activeProvider;
    provider.value = status.chatgpt;
    opencodeGo.value = status.opencodeGo;
    providerBusy.value = status.busy;

    if (status.activeProvider === "opencode_go") {
      const models = status.opencodeGo.models;
      if (status.opencodeGo.selectedModel && models.some((o) => o.id === status.opencodeGo.selectedModel)) {
        model.value = status.opencodeGo.selectedModel;
        return;
      }

      if (models.some((option) => option.id === model.value)) return;

      model.value = models.find((option) => option.isDefault)?.id ?? models[0]?.id ?? "";
      return;
    }

    const models = status.chatgpt.models;
    if (models.some((option) => option.id === model.value)) return;

    model.value = models.find((option) => option.isDefault)?.id ?? models[0]?.id ?? "";
  }

  async function selectModel(nextModel: string) {
    model.value = nextModel;
    if (activeProvider.value !== "opencode_go" || !props.desktop || !nextModel) return;

    const updated = await opencodeGoSetModel(nextModel);
    if (!disposed) applyChatProvider(updated);
  }

  async function selectProvider(nextProvider: ActiveProviderKind) {
    if (activeProvider.value === nextProvider) return;

    if (!props.desktop) {
      activeProvider.value = nextProvider;
      return;
    }

    const updated = await providerSetActive(nextProvider);
    if (!disposed) applyChatProvider(updated);
  }

  async function selectProviderModel(
    nextProvider: ActiveProviderKind,
    nextModel: string,
  ) {
    if (!nextModel) return;

    if (!props.desktop) {
      activeProvider.value = nextProvider;
      model.value = nextModel;
      return;
    }

    if (activeProvider.value !== nextProvider) {
      const updated = await providerSetActive(nextProvider);
      if (disposed) return;

      applyChatProvider(updated);
    }

    model.value = nextModel;
    if (nextProvider !== "opencode_go") return;

    const updated = await opencodeGoSetModel(nextModel);
    if (!disposed) applyChatProvider(updated);
  }

  async function refreshModels() {
    if (!props.desktop) return;

    if (opencodeGo.value?.keyConfigured) {
      const updated = await opencodeGoRefreshModels();
      if (!disposed) applyChatProvider(updated);
      return;
    }

    const status = await fetchChatStatus();
    if (!disposed) applyChatProvider(status);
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

  async function fetchChatStatus(): Promise<ChatProviderStatus> {
    try {
      return await chatProviderStatus();
    } catch {
      const legacy = await providerStatus();

      return {
        activeProvider: "chatgpt",
        busy: legacy.busy,
        chatgpt: legacy,
        opencodeGo: defaultOpenCodeGo(),
      };
    }
  }

  async function readProviderAndAnalysis(isCurrent: () => boolean) {
    if (!props.desktop) return;

    const origin = workspace.value;
    const status = await fetchChatStatus();
    if (!isCurrent() || origin !== workspace.value) return;

    applyChatProvider(status);

    const message = activeAnalysisMessage.value;
    if (!message) return;

    const analysis = await chatAnalysisStatus(message.campaignId, message.chatId, message.id);

    // Switching away and back can load a newer snapshot with the same message ID.
    if (!isCurrent() || origin !== workspace.value || message !== activeAnalysisMessage.value) return;

    message.analysis = analysis;

    if (!analysisActive(analysis)) {
      notifyAnalysisOutcome(message.id, analysis.status);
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
    activeProvider,
    provider,
    opencodeGo,
    providerBusy,
    providerStarting,
    model,
    selectModel,
    selectProvider,
    selectProviderModel,
    refreshModels,
    canSend,
    activeModelName,
    activeAnalysisMessage,
    featuredAnalysisMessage,
    refreshProvider: refresh,
    listenForProviderEvents,
    releaseProviderSubscriptions,
  };
}
