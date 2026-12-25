<script setup lang="ts">
import "./overlay.css";
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { attachmentPolicy, type Attachment, type AttachmentPolicy } from "../../lib/attachments";
import {
  campaignCreate,
  campaignSelect,
  campaignWorkspace,
  chatAnalysisStatus,
  chatCancelAnalysis,
  chatCapture,
  chatCreate,
  chatMessageAttachments,
  chatRemoveAttachment,
  chatSelect,
  chatSend,
  chatSubmitMessage,
  type ChatCaptureEvent,
  type NewCampaign,
  type LocalMessage,
  type SubmitMessage,
} from "../../lib/campaigns";
import { createOverlayRefresh } from "../../lib/overlayRefresh";
import { useCampaignWorkspace } from "../../composables/useCampaignWorkspace";
import { analysisActive } from "./analysis";
import type { AppInfo } from "../../lib/desktop";
import { hideOverlay, platformStatus, type PlatformStatus } from "../../lib/platform";
import { providerStatus, type ProviderStatus } from "../../lib/provider";
import CreateCampaignDialog from "../campaigns/CreateCampaignDialog.vue";
import OverlaySettingsDialog from "../settings/OverlaySettingsDialog.vue";

import ConversationsPanel from "./ConversationsPanel.vue";
import CampaignPanel from "./CampaignPanel.vue";

import ConversationHistory from "./ConversationHistory.vue";
import ResponseCard from "./ResponseCard.vue";

import MessageComposer from "./MessageComposer.vue";
import AttachmentPreview from "./AttachmentPreview.vue";

const props = defineProps<{ info: AppInfo | null; desktop: boolean }>();

const { workspace, draft, activeChat, target, dirty, applyWorkspace, saveDraft, changeSelection } =
  useCampaignWorkspace(resetPreview);
const platform = ref<PlatformStatus | null>(null);
const provider = ref<ProviderStatus | null>(null);
const policy = ref<AttachmentPolicy | null>(null);
const model = ref("");
const busy = ref(false);
const error = ref("");
const notice = ref("");

const leftOpen = ref(true);
const rightOpen = ref(true);
const threadOpen = ref(false);
const campaignMenuOpen = ref(false);
const addingChat = ref(false);
const newChatTitle = ref("");

const historyImages = ref<Attachment[]>([]);
const historyMessageId = ref("");
const previewDialog = ref<InstanceType<typeof AttachmentPreview> | null>(null);
const settingsDialog = ref<InstanceType<typeof OverlaySettingsDialog> | null>(null);
const createCampaignDialog = ref<InstanceType<typeof CreateCampaignDialog> | null>(null);

const providerRefresh = createOverlayRefresh(readProviderAndAnalysis);
let platformRevision = 0;
let disposed = false;
const subscriptions: UnlistenFn[] = [];

const activeCampaign = computed(
  () => workspace.value?.campaigns.find((item) => item.id === workspace.value?.campaignId) ?? null,
);
const ready = computed(() => provider.value?.runtime === "ready");
const canSend = computed(
  () => !!model.value && ready.value && !!provider.value?.authenticated && !provider.value.busy,
);
const canSubmit = computed(
  () =>
    !!workspace.value &&
    !!activeChat.value &&
    (!!draft.value.trim() || workspace.value.attachments.length > 0) &&
    workspace.value.attachments.every((item) => item.available),
);
const atAttachmentLimit = computed(
  () => !policy.value || (workspace.value?.attachments.length ?? 0) >= policy.value.maxAttachments,
);
const captureStatusReady = computed(
  () =>
    !!platform.value?.supported &&
    !!platform.value.permissionGranted &&
    (platform.value.captureMode === "display" || !!platform.value.selected),
);
const canCaptureNow = computed(
  () => props.desktop && captureStatusReady.value && !!target.value && !atAttachmentLimit.value,
);
const captureStatusLabel = computed(() => {
  if (props.info?.platform === "linux") return "Captura Linux pendente";
  if (!platform.value?.supported) return "Selecionar janela";
  if (!platform.value.permissionGranted) return "Permitir captura de tela";
  if (platform.value.captureMode === "display") return "Monitor inteiro";
  if (platform.value.selected) {
    return platform.value.autoDetected
      ? `${platform.value.selected.appName} · automático`
      : platform.value.selected.appName;
  }
  return "Selecionar janela";
});
const cameraTooltip = computed(() => {
  if (!props.desktop || !platform.value?.supported) {
    return "Configurar captura nas configurações (⚙)";
  }
  if (!platform.value.permissionGranted) {
    return "Configurar permissão de captura (⚙)";
  }
  if (atAttachmentLimit.value) {
    return "Limite de capturas atingido neste rascunho";
  }
  if (platform.value.captureMode === "display") {
    return "Capturar monitor inteiro (Coplayer oculto) (⌘⇧9)";
  }
  if (platform.value.selected) {
    return platform.value.autoDetected
      ? `Capturar ${platform.value.selected.appName} · automático (⌘⇧9)`
      : `Capturar ${platform.value.selected.appName} (⌘⇧9)`;
  }
  return "Configurar janela de captura (⚙)";
});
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
const showResponseCard = computed(
  () =>
    !threadOpen.value &&
    (!!error.value ||
      !!notice.value ||
      !!featuredAnalysisMessage.value ||
      !props.desktop ||
      (!!workspace.value && !workspace.value.campaigns.length)),
);
function resetPreview() {
  historyImages.value = [];
  historyMessageId.value = "";
  previewDialog.value?.closePreview();
}

async function run(action: () => Promise<unknown>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  notice.value = "";
  try {
    await action();
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}

async function switchCampaign(id: string) {
  campaignMenuOpen.value = false;
  await changeSelection(() => campaignSelect(id));
}

async function switchChat(id: string) {
  const campaignId = workspace.value?.campaignId;
  if (!campaignId) return;
  await changeSelection(() => chatSelect(campaignId, id));
}

function openCampaignForm() {
  if (busy.value) return;
  campaignMenuOpen.value = false;
  createCampaignDialog.value?.open();
}

function openNewChatForm() {
  if (!activeCampaign.value) {
    openCampaignForm();
    return;
  }
  addingChat.value = true;
}

function cancelNewChat() {
  addingChat.value = false;
  newChatTitle.value = "";
}

async function submitNewChat() {
  const campaignId = workspace.value?.campaignId;
  const title = newChatTitle.value;
  if (!campaignId || !title.trim()) return;
  await changeSelection(() => chatCreate(campaignId, title));
  newChatTitle.value = "";
  addingChat.value = false;
}

async function createCampaign(input: NewCampaign) {
  if (busy.value) throw new Error("Aguarde o término da operação em andamento.");
  busy.value = true;
  error.value = "";
  try {
    await changeSelection(() => campaignCreate(input));
    notice.value = "Campanha criada neste dispositivo. Nenhuma análise foi iniciada.";
  } finally {
    busy.value = false;
  }
}

function rememberCapture(event: ChatCaptureEvent) {
  if (
    target.value?.chatId === event.target.chatId &&
    target.value.campaignId === event.target.campaignId &&
    target.value.generation === event.target.generation &&
    workspace.value
  ) {
    if (!workspace.value.attachments.some((item) => item.id === event.attachment.id)) {
      workspace.value.attachments.push(event.attachment);
    }
    notice.value = "Captura adicionada ao rascunho. Nenhuma análise foi iniciada.";
  } else {
    notice.value = "Captura salva no chat de origem. A conversa atual não foi alterada.";
  }
}

async function handleCameraClick() {
  if (atAttachmentLimit.value) {
    notice.value = "Limite de anexos atingido para este rascunho.";
    return;
  }
  if (!canCaptureNow.value) {
    settingsDialog.value?.open("settings");
    return;
  }
  await run(async () => {
    await saveDraft();
    if (!target.value) return;
    const destination = { ...target.value };
    rememberCapture({ target: destination, attachment: await chatCapture(destination) });
  });
}

async function removeAttachment(id: string) {
  if (!target.value) return;
  applyWorkspace(await chatRemoveAttachment(target.value, id), true);
  notice.value = "Anexo removido do rascunho e do armazenamento local.";
}

async function submitMessage(sendToProvider: boolean) {
  if (!target.value || !activeChat.value || !workspace.value) return;
  const message: SubmitMessage = {
    target: target.value,
    revision: activeChat.value.revision,
    text: draft.value,
    attachmentIds: workspace.value.attachments.map((item) => item.id),
  };
  if (sendToProvider) {
    applyWorkspace(await chatSend({ kind: "draft", message }, model.value));
    return;
  }
  applyWorkspace(await chatSubmitMessage(message));
  notice.value = "Mensagem registrada neste dispositivo.";
}

async function sendSavedMessage({ campaignId, chatId, id }: LocalMessage) {
  const message = { campaignId, chatId, messageId: id };
  applyWorkspace(await chatSend({ kind: "saved", message }, model.value), true);
}

function cancelAnalysis({ campaignId, chatId, id }: LocalMessage) {
  return run(() => chatCancelAnalysis(campaignId, chatId, id));
}

async function saveDraftWithNotice() {
  await saveDraft();
  notice.value = "Rascunho salvo neste dispositivo.";
}

function dismissBanner() {
  if (error.value) {
    error.value = "";
    return;
  }
  notice.value = "";
}

async function loadHistoryImages(messageId: string) {
  if (!target.value) return;
  if (historyMessageId.value === messageId) {
    historyMessageId.value = "";
    historyImages.value = [];
    return;
  }
  historyImages.value = await chatMessageAttachments(
    target.value.campaignId,
    target.value.chatId,
    messageId,
  );
  historyMessageId.value = messageId;
}

async function refreshPlatform() {
  if (!props.desktop || disposed) return;
  const revision = ++platformRevision;
  try {
    const status = await platformStatus();
    if (!disposed && revision === platformRevision) platform.value = status;
  } catch (cause) {
    if (!disposed && revision === platformRevision) error.value = String(cause);
  }
}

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

function hasOpenModal(): boolean {
  return !!document.querySelector("dialog[open]");
}

async function hideOverlaySurface() {
  if (!props.desktop) return;
  try {
    await hideOverlay();
  } catch (cause) {
    error.value = String(cause);
  }
}

function onBackdropClick(event: MouseEvent) {
  if (event.target !== event.currentTarget) return;
  if (hasOpenModal()) return;
  if (campaignMenuOpen.value) {
    campaignMenuOpen.value = false;
    return;
  }
  if (threadOpen.value) {
    threadOpen.value = false;
    return;
  }
  void hideOverlaySurface();
}

function onWindowKeydown(event: KeyboardEvent) {
  if (event.key === "F1") {
    event.preventDefault();
    leftOpen.value = !leftOpen.value;
    return;
  }
  if (event.key === "F2") {
    event.preventDefault();
    rightOpen.value = !rightOpen.value;
    return;
  }
  if (event.key === "Escape") {
    if (hasOpenModal()) return;
    if (addingChat.value) {
      cancelNewChat();
      return;
    }
    if (campaignMenuOpen.value) {
      campaignMenuOpen.value = false;
      return;
    }
    if (threadOpen.value) {
      threadOpen.value = false;
      return;
    }
    if (props.desktop) {
      event.preventDefault();
      void hideOverlaySurface();
    }
  }
}

function releaseSubscriptions() {
  for (const stop of subscriptions.splice(0)) stop();
}

async function listenForOverlayEvents() {
  const webview = getCurrentWebviewWindow();
  const listeners = [
    () => webview.listen<ChatCaptureEvent>("chat-capture", (event) => rememberCapture(event.payload)),
    () => webview.listen<string>("chat-capture-error", (event) => { error.value = event.payload; }),
    () => webview.listen<string>("platform-error", (event) => { error.value = event.payload; }),
    () => webview.listen("platform-updated", () => { void refreshPlatform(); }),
  ];
  for (const listen of listeners) {
    const stop = await listen();
    if (disposed) return stop();
    subscriptions.push(stop);
  }
}

async function initializeOverlay() {
  try {
    await listenForOverlayEvents();
    if (disposed) return;
    const [loadedPolicy, loadedWorkspace] = await Promise.all([
      attachmentPolicy(), campaignWorkspace(), refreshPlatform(),
    ]);
    if (disposed) return;
    policy.value = loadedPolicy;
    applyWorkspace(loadedWorkspace);
    void providerRefresh.refresh();
  } catch (cause) {
    releaseSubscriptions();
    throw cause;
  }
}

onMounted(() => {
  window.addEventListener("keydown", onWindowKeydown);
  if (props.desktop) void run(initializeOverlay);
});

onUnmounted(() => {
  disposed = true;
  providerRefresh.stop();
  window.removeEventListener("keydown", onWindowKeydown);
  releaseSubscriptions();
});
</script>

<template>
  <div
    class="overlay-stage"
    :class="{ 'opaque-stage': !info?.overlayTransparent }"
    @click="onBackdropClick"
  >
    <ConversationsPanel
      v-model:open="leftOpen"
      v-model:title="newChatTitle"
      :chats="workspace?.chats ?? []"
      :active-chat-id="activeChat?.id"
      :desktop="desktop"
      :busy="busy"
      :analyzing="!!activeAnalysisMessage"
      :adding-chat="addingChat"
      :thread-open="threadOpen"
      :message-count="workspace?.messages.length ?? 0"
      @start-chat="openNewChatForm"
      @create-chat="run(submitNewChat)"
      @cancel-chat="cancelNewChat"
      @select-chat="(id) => run(() => switchChat(id))"
      @toggle-history="threadOpen = !threadOpen"
    />
    <CampaignPanel
      v-model:open="rightOpen"
      v-model:menu-open="campaignMenuOpen"
      :campaigns="workspace?.campaigns ?? []"
      :active-campaign="activeCampaign"
      :configuration="workspace?.configuration"
      :desktop="desktop"
      :busy="busy"
      :capture-status-ready="captureStatusReady"
      :capture-status-label="captureStatusLabel"
      :camera-tooltip="cameraTooltip"
      :authenticated="!!provider?.authenticated"
      :active-model-name="activeModelName"
      @open-settings="settingsDialog?.open('settings')"
      @create-campaign="openCampaignForm"
      @select-campaign="(id) => run(() => switchCampaign(id))"
    />

    <!-- Bottom Floating Chat Dock (PR #23) -->
    <section class="bottom-dock" aria-label="Chat compacto do Coplayer">
      <ConversationHistory
        v-if="threadOpen && activeChat && workspace"
        :campaign-name="activeCampaign?.name"
        :chat-id="activeChat.id"
        :chat-title="activeChat.title"
        :messages="workspace.messages"
        :featured-message="featuredAnalysisMessage"
        :history-message-id="historyMessageId"
        :history-images="historyImages"
        :busy="busy"
        :can-send="canSend"
        :error="error"
        :notice="notice"
        @collapse="threadOpen = false"
        @dismiss="dismissBanner"
        @toggle-attachments="(id) => run(() => loadHistoryImages(id))"
        @send-saved="(message) => run(() => sendSavedMessage(message))"
        @preview="previewDialog?.openPreview($event)"
        @cancel="cancelAnalysis"
      />
      <ResponseCard
        v-else-if="showResponseCard"
        :chat-title="activeChat?.title"
        :has-history="!!activeChat && !!workspace?.messages.length"
        :first-campaign="!!workspace && !workspace.campaigns.length"
        :message="featuredAnalysisMessage"
        :desktop="desktop"
        :busy="busy"
        :error="error"
        :notice="notice"
        @expand="threadOpen = true"
        @dismiss="dismissBanner"
        @cancel="cancelAnalysis"
        @create-campaign="openCampaignForm"
      />

      <MessageComposer
        v-model:draft="draft"
        :attachments="workspace?.attachments ?? []"
        :max-attachments="policy?.maxAttachments"
        :camera-tooltip="cameraTooltip"
        :desktop="desktop"
        :active-chat="!!activeChat"
        :busy="busy"
        :dirty="dirty"
        :can-submit="canSubmit"
        :can-send="canSend"
        @capture="handleCameraClick"
        @preview="previewDialog?.openPreview($event)"
        @remove="(id) => run(() => removeAttachment(id))"
        @save="run(saveDraftWithNotice)"
        @submit-local="run(() => submitMessage(false))"
        @send="run(() => submitMessage(true))"
      />
    </section>

    <!-- Modals -->
    <CreateCampaignDialog ref="createCampaignDialog" :create="createCampaign" />
    <OverlaySettingsDialog
      ref="settingsDialog"
      :info="info"
      :desktop="desktop"
      :provider="provider"
      :platform="platform"
      :model="model"
      @update:model="model = $event"
      @refresh-platform="refreshPlatform"
      @refresh-provider="providerRefresh.refresh"
    />

    <AttachmentPreview ref="previewDialog" />
  </div>
</template>

<style scoped>
.overlay-stage {
  position: fixed;
  inset: 0;
  overflow: hidden;
  user-select: none;
  color: #f1f5f7;
}
.overlay-stage.opaque-stage {
  background:
    radial-gradient(circle at 20% 25%, rgba(28, 56, 74, 0.35), transparent 52%),
    radial-gradient(circle at 80% 70%, rgba(20, 44, 54, 0.38), transparent 55%),
    #0b1114;
}

/* Bottom Floating Chat Dock (PR #23) */
.bottom-dock {
  position: fixed;
  left: 50%;
  bottom: 20px;
  transform: translateX(-50%);
  width: min(690px, calc(100vw - 48px));
  display: flex;
  flex-direction: column;
  gap: 8px;
  z-index: 5;
}
</style>
