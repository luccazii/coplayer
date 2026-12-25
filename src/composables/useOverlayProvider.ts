import { computed, onUnmounted, ref, type Ref } from "vue";
import { chatAnalysisStatus, type Workspace } from "../lib/campaigns";
import { createOverlayRefresh } from "../lib/overlayRefresh";
import { providerStatus, type ProviderStatus } from "../lib/provider";
import { analysisActive } from "../lib/analysis";

export function useOverlayProvider(props: { desktop: boolean }, workspace: Ref<Workspace | null>) {
  const provider = ref<ProviderStatus | null>(null);
  const model = ref("");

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
  }

  const { refresh, stop } = createOverlayRefresh(readProviderAndAnalysis);
  onUnmounted(stop);

  return {
    provider, model, canSend, activeModelName, activeAnalysisMessage,
    featuredAnalysisMessage, refreshProvider: refresh,
  };
}
