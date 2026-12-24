<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { attachmentPolicy, type Attachment, type AttachmentPolicy } from "../lib/attachments";
import {
  campaignSelect,
  campaignWorkspace,
  chatAnalysisStatus,
  chatCancelAnalysis,
  chatCapture,
  chatCreate,
  chatMessageAttachments,
  chatRemoveAttachment,
  chatSaveDraft,
  chatSelect,
  chatSend,
  chatSendSaved,
  chatSubmitMessage,
  type ChatAnalysis,
  type ChatCaptureEvent,
  type DraftTarget,
  type Workspace,
} from "../lib/campaigns";
import type { AppInfo } from "../lib/desktop";
import { bindDialogLightDismiss } from "../lib/dialog";
import { hideOverlay, platformStatus, type PlatformStatus } from "../lib/platform";
import { providerStatus, type ProviderStatus } from "../lib/provider";
import CreateCampaignDialog from "./CreateCampaignDialog.vue";
import MarkdownContent from "./MarkdownContent.vue";
import OverlayIcons from "./OverlayIcons.vue";
import OverlaySettingsDialog from "./OverlaySettingsDialog.vue";

const props = defineProps<{ info: AppInfo | null; desktop: boolean }>();

const workspace = ref<Workspace | null>(null);
const platform = ref<PlatformStatus | null>(null);
const provider = ref<ProviderStatus | null>(null);
const policy = ref<AttachmentPolicy | null>(null);
const model = ref("");
const draft = ref("");
const busy = ref(false);
const error = ref("");
const notice = ref("");

const leftOpen = ref(true);
const rightOpen = ref(true);
const threadOpen = ref(false);
const campaignMenuOpen = ref(false);
const addingChat = ref(false);
const newChatTitle = ref("");
const newChatInput = ref<HTMLInputElement | null>(null);

const historyImages = ref<Attachment[]>([]);
const historyMessageId = ref("");
const preview = ref<Attachment | null>(null);
const previewDialog = ref<HTMLDialogElement | null>(null);
const threadListEl = ref<HTMLOListElement | null>(null);
const responseBodyEl = ref<HTMLDivElement | null>(null);
const settingsDialog = ref<InstanceType<typeof OverlaySettingsDialog> | null>(null);
const createCampaignDialog = ref<InstanceType<typeof CreateCampaignDialog> | null>(null);

let pollTimer: ReturnType<typeof setTimeout> | undefined;
let disposed = false;
const subscriptions: UnlistenFn[] = [];
let stopPreviewDismiss = () => {};

const analysisLabels: Record<ChatAnalysis["status"], string> = {
  pending: "Preparando",
  starting: "Preparando",
  running: "Em andamento",
  cancelling: "Cancelamento solicitado",
  completed: "Concluída",
  cancelled: "Interrompida",
  failed: "Falhou",
};

function analysisActive(analysis: ChatAnalysis | null): boolean {
  return !!analysis && ["pending", "starting", "running", "cancelling"].includes(analysis.status);
}

const activeChat = computed(
  () => workspace.value?.chats.find((chat) => chat.id === workspace.value?.chatId) ?? null,
);
const activeCampaign = computed(
  () => workspace.value?.campaigns.find((item) => item.id === workspace.value?.campaignId) ?? null,
);
const target = computed<DraftTarget | null>(() =>
  activeChat.value
    ? {
        campaignId: activeChat.value.campaignId,
        chatId: activeChat.value.id,
        generation: activeChat.value.draftGeneration,
      }
    : null,
);
const dirty = computed(() => !!activeChat.value && activeChat.value.draft !== draft.value);
const ready = computed(() => provider.value?.runtime === "ready");
const providerStarting = computed(() => provider.value?.runtime === "starting");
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
const canCaptureNow = computed(
  () =>
    props.desktop &&
    !!platform.value?.supported &&
    !!platform.value.permissionGranted &&
    (platform.value.captureMode === "display" || !!platform.value.selected) &&
    !!target.value &&
    !atAttachmentLimit.value,
);
const captureStatusReady = computed(
  () =>
    !!platform.value?.supported &&
    !!platform.value.permissionGranted &&
    (platform.value.captureMode === "display" || !!platform.value.selected),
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
const providerStatusLabel = computed(() => {
  if (provider.value?.authenticated) return activeModelName.value;
  if (providerStarting.value) return "Conectando…";
  if (provider.value?.runtime === "failed") return "Falha ao conectar";
  return "Conectar assinatura";
});
const providerStatusTooltip = computed(
  () => provider.value?.message || "Configurar assinatura ChatGPT (⚙)",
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
const cardStatusBadge = computed(() => {
  const analysis = featuredAnalysisMessage.value?.analysis;
  if (!analysis) return "";
  if (analysis.status === "completed") return analysis.model || "Concluída";
  return analysisLabels[analysis.status];
});
const cardCautionNote = computed(() => {
  const analysis = featuredAnalysisMessage.value?.analysis;
  if (!analysis || analysis.status === "completed") return "";
  if (analysis.text && (analysis.status === "cancelled" || analysis.status === "failed")) {
    return `Resposta parcial · ${analysis.detail || analysisLabels[analysis.status]}`;
  }
  if (analysis.detail && (analysis.status === "cancelled" || analysis.status === "failed")) {
    return analysis.detail;
  }
  return "";
});

function formatIndex(index: number): string {
  return String(index + 1).padStart(2, "0");
}

function isNearBottom(element: HTMLElement | null): boolean {
  if (!element) return true;
  return element.scrollHeight - element.scrollTop - element.clientHeight < 48;
}

function scrollToBottom(element: HTMLElement | null) {
  if (element) element.scrollTop = element.scrollHeight;
}

watch(threadOpen, async (open) => {
  if (open) {
    await nextTick();
    scrollToBottom(threadListEl.value);
  }
});

watch(
  () => workspace.value?.chatId,
  async () => {
    await nextTick();
    if (threadOpen.value) {
      scrollToBottom(threadListEl.value);
    } else if (responseBodyEl.value) {
      responseBodyEl.value.scrollTop = 0;
    }
  },
);

watch(
  () => workspace.value?.messages.length,
  async () => {
    if (!threadOpen.value) return;
    await nextTick();
    scrollToBottom(threadListEl.value);
  },
);

watch(
  () => featuredAnalysisMessage.value?.id,
  async () => {
    if (threadOpen.value) return;
    await nextTick();
    if (responseBodyEl.value) responseBodyEl.value.scrollTop = 0;
  },
);

function applyWorkspace(value: Workspace, preserveDraft = false) {
  const previousDraft = draft.value;
  const sameDraft =
    value.chatId === workspace.value?.chatId &&
    value.chats.find((chat) => chat.id === value.chatId)?.draftGeneration ===
      activeChat.value?.draftGeneration;
  historyImages.value = [];
  historyMessageId.value = "";
  closePreview();
  workspace.value = value;
  draft.value =
    preserveDraft && sameDraft
      ? previousDraft
      : value.chats.find((chat) => chat.id === value.chatId)?.draft ?? "";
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

async function saveDraft() {
  if (!activeChat.value || !workspace.value?.campaignId || !dirty.value) return;
  applyWorkspace(
    await chatSaveDraft(
      workspace.value.campaignId,
      activeChat.value.id,
      activeChat.value.revision,
      draft.value,
    ),
  );
}

async function switchCampaign(id: string) {
  campaignMenuOpen.value = false;
  await saveDraft();
  applyWorkspace(await campaignSelect(id));
}

async function switchChat(id: string) {
  if (!workspace.value?.campaignId) return;
  await saveDraft();
  applyWorkspace(await chatSelect(workspace.value.campaignId, id));
}

async function openNewChatForm() {
  if (!activeCampaign.value) {
    createCampaignDialog.value?.open();
    return;
  }
  addingChat.value = true;
  await nextTick();
  newChatInput.value?.focus();
}

async function submitNewChat() {
  if (!workspace.value?.campaignId || !newChatTitle.value.trim()) return;
  await saveDraft();
  applyWorkspace(await chatCreate(workspace.value.campaignId, newChatTitle.value));
  newChatTitle.value = "";
  addingChat.value = false;
}

function onCampaignCreated(created: Workspace) {
  applyWorkspace(created);
  campaignMenuOpen.value = false;
  notice.value = "Campanha criada neste dispositivo. Nenhuma análise foi iniciada.";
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
  const ids = workspace.value.attachments.map((item) => item.id);
  const value = sendToProvider
    ? await chatSend(target.value, activeChat.value.revision, draft.value, ids, model.value)
    : await chatSubmitMessage(target.value, activeChat.value.revision, draft.value, ids);
  applyWorkspace(value);
  if (!sendToProvider) {
    notice.value = "Mensagem registrada neste dispositivo.";
  }
}

async function sendSavedMessage(message: Workspace["messages"][number]) {
  applyWorkspace(
    await chatSendSaved(message.campaignId, message.chatId, message.id, model.value),
    true,
  );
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

async function openPreview(image: Attachment) {
  preview.value = image;
  await nextTick();
  previewDialog.value?.showModal();
}

function closePreview() {
  if (previewDialog.value?.open) previewDialog.value.close();
  preview.value = null;
}

async function refreshPlatform() {
  if (!props.desktop) return;
  try {
    platform.value = await platformStatus();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function refreshProviderAndAnalysis() {
  if (!props.desktop || disposed) return;
  clearTimeout(pollTimer);
  try {
    const status = await providerStatus();
    if (disposed) return;
    provider.value = status;
    if (!status.models.some((option) => option.id === model.value)) {
      model.value =
        status.models.find((option) => option.isDefault)?.id ?? status.models[0]?.id ?? "";
    }
    const activeMsg = workspace.value?.messages.find((item) => analysisActive(item.analysis));
    if (activeMsg) {
      const analysis = await chatAnalysisStatus(
        activeMsg.campaignId,
        activeMsg.chatId,
        activeMsg.id,
      );
      const current = workspace.value?.messages.find((item) => item.id === activeMsg.id);
      if (!disposed && current) {
        const shouldFollowThread = threadOpen.value && isNearBottom(threadListEl.value);
        const shouldFollowCard = !threadOpen.value && isNearBottom(responseBodyEl.value);
        const textChanged = current.analysis?.text !== analysis.text;
        current.analysis = analysis;
        if (textChanged && (shouldFollowThread || shouldFollowCard)) {
          await nextTick();
          if (shouldFollowThread) scrollToBottom(threadListEl.value);
          if (shouldFollowCard) scrollToBottom(responseBodyEl.value);
        }
      }
    }
  } catch {
    // Polling errors stay non-blocking; explicit user actions surface errors immediately.
  } finally {
    if (!disposed) {
      clearTimeout(pollTimer);
      pollTimer = setTimeout(refreshProviderAndAnalysis, 650);
    }
  }
}

function onComposerKeydown(event: KeyboardEvent) {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    if (!busy.value && canSubmit.value && canSend.value) {
      void run(() => submitMessage(true));
    }
  }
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
      addingChat.value = false;
      newChatTitle.value = "";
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

onMounted(async () => {
  window.addEventListener("keydown", onWindowKeydown);
  if (previewDialog.value) stopPreviewDismiss = bindDialogLightDismiss(previewDialog.value);
  if (!props.desktop) return;
  await run(async () => {
    const webview = getCurrentWebviewWindow();
    for (const stop of [
      await webview.listen<ChatCaptureEvent>("chat-capture", (event) =>
        rememberCapture(event.payload),
      ),
      await webview.listen<string>("chat-capture-error", (event) => {
        error.value = event.payload;
      }),
      await webview.listen<string>("platform-error", (event) => {
        error.value = event.payload;
      }),
      await webview.listen("platform-updated", () => {
        void refreshPlatform();
      }),
      await webview.listen("provider-updated", () => {
        void refreshProviderAndAnalysis();
      }),
    ]) {
      if (disposed) stop();
      else subscriptions.push(stop);
    }
    if (disposed) return;
    const [loadedPolicy, loadedWorkspace, loadedPlatform] = await Promise.all([
      attachmentPolicy(),
      campaignWorkspace(),
      platformStatus(),
    ]);
    policy.value = loadedPolicy;
    platform.value = loadedPlatform;
    applyWorkspace(loadedWorkspace);
    void refreshProviderAndAnalysis();
  });
});

onUnmounted(() => {
  disposed = true;
  clearTimeout(pollTimer);
  window.removeEventListener("keydown", onWindowKeydown);
  stopPreviewDismiss();
  subscriptions.forEach((stop) => stop());
});
</script>

<template>
  <div
    class="overlay-stage"
    :class="{ 'opaque-stage': !info?.overlayTransparent }"
    @click="onBackdropClick"
  >
    <!-- Left Floating Panel: Conversas (F1) — PR #23 -->
    <aside
      v-if="leftOpen"
      class="glass-panel left-panel"
      aria-label="Conversas da campanha"
    >
      <div class="panel-header">
        <div class="panel-title">
          <OverlayIcons name="brand" :size="17" class="brand-glyph" />
          <h2>Conversas</h2>
        </div>
        <button
          type="button"
          class="icon-action"
          :disabled="busy || !desktop"
          aria-label="Nova conversa"
          title="Nova conversa"
          @click="openNewChatForm"
        >
          <OverlayIcons name="plus" :size="16" />
        </button>
      </div>

      <form v-if="addingChat" class="inline-chat-form" @submit.prevent="run(submitNewChat)">
        <input
          ref="newChatInput"
          v-model="newChatTitle"
          maxlength="120"
          required
          placeholder="Título da conversa…"
          aria-label="Título da nova conversa"
        />
        <div class="inline-chat-actions">
          <button type="submit" class="mini-primary" :disabled="busy || !newChatTitle.trim()">
            Criar
          </button>
          <button
            type="button"
            class="mini-ghost"
            @click="addingChat = false; newChatTitle = ''"
          >
            Cancelar
          </button>
        </div>
      </form>

      <ul v-if="workspace?.chats.length" class="chat-list" role="list">
        <li v-for="chat in workspace.chats" :key="chat.id">
          <button
            type="button"
            class="chat-row"
            :class="{ active: workspace.chatId === chat.id }"
            :aria-current="workspace.chatId === chat.id ? 'true' : undefined"
            :disabled="busy"
            @click="run(() => switchChat(chat.id))"
          >
            <span
              v-if="workspace.chatId === chat.id"
              class="active-dot"
              :class="{ pulsing: !!activeAnalysisMessage }"
              aria-hidden="true"
            ></span>
            <OverlayIcons v-else name="chat" :size="15" class="row-icon" />
            <span class="row-label">{{ chat.title }}</span>
          </button>
        </li>
      </ul>
      <p v-else class="panel-empty">
        {{ desktop ? "Nenhuma conversa ainda." : "Abra no app desktop." }}
      </p>

      <div class="panel-divider"></div>

      <button
        type="button"
        class="history-btn"
        :aria-expanded="threadOpen"
        :disabled="!activeChat"
        @click="threadOpen = !threadOpen"
      >
        <OverlayIcons name="history" :size="15" />
        <span>Histórico</span>
        <span v-if="workspace?.messages.length" class="count-badge">
          {{ workspace.messages.length }}
        </span>
      </button>

      <button
        type="button"
        class="edge-key edge-right"
        aria-label="Recolher Conversas (F1)"
        title="Alternar Conversas (F1)"
        @click="leftOpen = false"
      >
        <span class="led-bar" aria-hidden="true"></span>
        <span>F1</span>
      </button>
    </aside>

    <button
      v-else
      type="button"
      class="collapsed-tab tab-left"
      aria-label="Abrir Conversas (F1)"
      title="Abrir Conversas (F1)"
      @click="leftOpen = true"
    >
      <span class="led-bar" aria-hidden="true"></span>
      <span>F1</span>
    </button>

    <!-- Right Floating Panel: Campanha (F2) — PR #23 with real 1.1–1.3 data only -->
    <aside
      v-if="rightOpen"
      class="glass-panel right-panel"
      aria-label="Campanha ativa"
    >
      <button
        type="button"
        class="edge-key edge-left"
        aria-label="Recolher Campanha (F2)"
        title="Alternar Campanha (F2)"
        @click="rightOpen = false"
      >
        <span>F2</span>
        <span class="led-bar" aria-hidden="true"></span>
      </button>

      <div class="campaign-header">
        <div class="campaign-title-wrap">
          <button
            type="button"
            class="campaign-trigger"
            :disabled="busy || !desktop"
            :aria-expanded="campaignMenuOpen"
            @click="
              activeCampaign
                ? (campaignMenuOpen = !campaignMenuOpen)
                : createCampaignDialog?.open()
            "
          >
            <span class="campaign-dot" aria-hidden="true"></span>
            <span class="campaign-name">{{ activeCampaign?.name ?? "Criar campanha" }}</span>
            <OverlayIcons name="chevron" :size="14" class="chevron-icon" />
          </button>
          <span class="game-subtitle">
            Victoria 3<template v-if="workspace?.configuration"> · {{ workspace.configuration.gameVersion }}</template>
          </span>
        </div>

        <button
          type="button"
          class="icon-action"
          aria-label="Configurações do overlay"
          title="Configurações (assinatura, captura e provas)"
          @click="settingsDialog?.open('settings')"
        >
          <OverlayIcons name="gear" :size="16" />
        </button>
      </div>

      <div
        v-if="campaignMenuOpen && workspace"
        class="campaign-dropdown"
        role="region"
        aria-label="Selecionar campanha"
      >
        <ul class="campaign-options" role="list">
          <li v-for="item in workspace.campaigns" :key="item.id">
            <button
              type="button"
              class="campaign-option"
              :class="{ selected: item.id === workspace.campaignId }"
              @click="run(() => switchCampaign(item.id))"
            >
              <span>{{ item.name }}</span>
              <OverlayIcons v-if="item.id === workspace.campaignId" name="check" :size="13" />
            </button>
          </li>
        </ul>
        <button
          type="button"
          class="new-campaign-option"
          @click="campaignMenuOpen = false; createCampaignDialog?.open()"
        >
          <OverlayIcons name="plus" :size="14" />
          <span>Nova campanha</span>
        </button>
      </div>

      <div v-if="workspace?.configuration" class="config-body">
        <div class="config-block">
          <p class="section-label">DLCS ATIVAS</p>
          <ol v-if="workspace.configuration.activeDlcs.length" class="dlc-items">
            <li v-for="(dlc, index) in workspace.configuration.activeDlcs" :key="dlc">
              <span class="dlc-idx">{{ formatIndex(index) }}</span>
              <span class="dlc-text">{{ dlc }}</span>
            </li>
          </ol>
          <p v-else class="config-muted">Sem DLCs · confirmação explícita</p>
        </div>

        <p class="origin-note">Origem: informada pelo jogador</p>
      </div>
      <div v-else class="config-body">
        <p class="config-muted">
          {{
            desktop
              ? "Nenhuma campanha selecionada. Crie uma campanha informando versão e DLCs ativas."
              : "Conecte no aplicativo desktop para carregar campanhas locais."
          }}
        </p>
        <button
          v-if="desktop"
          type="button"
          class="mini-primary full-btn"
          @click="createCampaignDialog?.open()"
        >
          Nova campanha
        </button>
      </div>

      <div class="panel-divider"></div>

      <div class="status-links">
        <button
          type="button"
          class="status-link"
          :title="cameraTooltip"
          @click="settingsDialog?.open('settings')"
        >
          <span class="status-dot" :class="{ ok: captureStatusReady }"></span>
          <span class="status-text">{{ captureStatusLabel }}</span>
        </button>
        <button
          type="button"
          class="status-link"
          :title="providerStatusTooltip"
          @click="settingsDialog?.open('settings')"
        >
          <span
            class="status-dot"
            :class="{
              ok: !!provider?.authenticated,
              connecting: providerStarting,
              failed: provider?.runtime === 'failed',
            }"
          ></span>
          <span class="status-text">{{ providerStatusLabel }}</span>
        </button>
      </div>
    </aside>

    <button
      v-else
      type="button"
      class="collapsed-tab tab-right"
      aria-label="Abrir Campanha (F2)"
      title="Abrir Campanha (F2)"
      @click="rightOpen = true"
    >
      <span>F2</span>
      <span class="led-bar" aria-hidden="true"></span>
    </button>

    <!-- Bottom Floating Chat Dock (PR #23) -->
    <section class="bottom-dock" aria-label="Chat compacto do Coplayer">
      <!-- Expandable Full Conversation Thread -->
      <div v-if="threadOpen && activeChat && workspace" class="glass-panel thread-drawer">
        <div class="thread-header">
          <div class="thread-title-group">
            <span
              class="card-dot"
              :class="{ pulsing: !!activeAnalysisMessage }"
              aria-hidden="true"
            ></span>
            <div>
              <p class="thread-kicker">{{ activeCampaign?.name }}</p>
              <h3>{{ activeChat.title }}</h3>
            </div>
          </div>
          <button
            type="button"
            class="icon-action"
            aria-label="Recolher histórico"
            title="Recolher histórico (Esc)"
            @click="threadOpen = false"
          >
            <OverlayIcons name="collapse" :size="15" />
          </button>
        </div>

        <div v-if="error || notice" class="thread-banner" :class="{ isError: !!error }">
          <p v-if="error" role="alert" class="response-card-alert">{{ error }}</p>
          <p v-else role="status" class="response-card-notice">{{ notice }}</p>
          <button
            type="button"
            class="icon-action small"
            :aria-label="error ? 'Dispensar erro' : 'Dispensar aviso'"
            @click="error ? (error = '') : (notice = '')"
          >
            <OverlayIcons name="close" :size="14" />
          </button>
        </div>

        <ol v-if="workspace.messages.length" ref="threadListEl" class="thread-list">
          <li v-for="message in workspace.messages" :key="message.id" class="thread-item">
            <div class="user-turn">
              <p class="turn-text">{{ message.text || "Mensagem com capturas" }}</p>
              <div class="turn-meta">
                <span v-if="!message.analysis" class="muted-tag">
                  Registrada apenas neste dispositivo
                </span>
                <button
                  v-if="message.attachmentCount"
                  type="button"
                  class="inline-link"
                  :disabled="busy"
                  @click="run(() => loadHistoryImages(message.id))"
                >
                  <OverlayIcons name="image" :size="13" />
                  <span>
                    {{
                      historyMessageId === message.id
                        ? "Ocultar anexos"
                        : `Ver ${message.attachmentCount} anexo(s)`
                    }}
                  </span>
                </button>
                <button
                  v-if="!message.analysis && canSend"
                  type="button"
                  class="inline-link accent"
                  :disabled="busy"
                  @click="run(() => sendSavedMessage(message))"
                >
                  Enviar ao ChatGPT
                </button>
              </div>

              <div
                v-if="historyMessageId === message.id && historyImages.length"
                class="history-thumbs"
              >
                <figure v-for="image in historyImages" :key="image.id">
                  <button
                    v-if="image.available"
                    type="button"
                    class="thumb-btn"
                    @click="openPreview(image)"
                  >
                    <img :src="image.previewDataUrl" :alt="image.name" />
                  </button>
                  <p v-else role="alert" class="missing-file">Arquivo ausente ou alterado.</p>
                  <figcaption>{{ image.name }}</figcaption>
                </figure>
              </div>
            </div>

            <div v-if="message.analysis" class="assistant-turn">
              <div class="analysis-meta">
                <span class="analysis-status" :data-status="message.analysis.status">
                  {{ analysisLabels[message.analysis.status] }}
                </span>
                <span>{{ message.analysis.model }}</span>
                <span v-if="message.analysis.detail">· {{ message.analysis.detail }}</span>
                <button
                  v-if="analysisActive(message.analysis)"
                  type="button"
                  class="cancel-chip"
                  :disabled="busy || message.analysis.status === 'cancelling'"
                  @click="
                    run(() => chatCancelAnalysis(message.campaignId, message.chatId, message.id))
                  "
                >
                  Cancelar
                </button>
              </div>
              <p
                v-if="message.analysis.text && message.analysis.status !== 'completed'"
                class="partial-tag"
              >
                Resposta parcial
              </p>
              <MarkdownContent
                v-if="message.analysis.text.trim()"
                class="assistant-body"
                :source="message.analysis.text"
              />
            </div>
          </li>
        </ol>
        <p v-else class="panel-empty">Nenhuma mensagem nesta conversa ainda.</p>
      </div>

      <!-- Compact Response Card (PR #23 — legible over any map terrain) -->
      <article v-else-if="showResponseCard" class="glass-panel response-card" aria-live="polite">
        <header class="response-card-head">
          <div class="response-card-identity">
            <span
              class="card-dot"
              :class="{
                pulsing: !!activeAnalysisMessage,
                isError: !!error,
              }"
              aria-hidden="true"
            ></span>
            <span class="response-card-title">
              Coplayer<template v-if="activeChat"> · {{ activeChat.title }}</template>
            </span>
          </div>

          <div class="response-card-actions">
            <span v-if="cardStatusBadge" class="status-badge">
              {{ cardStatusBadge }}
            </span>

            <button
              v-if="activeAnalysisMessage"
              type="button"
              class="cancel-chip"
              :disabled="busy || activeAnalysisMessage.analysis?.status === 'cancelling'"
              @click="
                run(() =>
                  chatCancelAnalysis(
                    activeAnalysisMessage!.campaignId,
                    activeAnalysisMessage!.chatId,
                    activeAnalysisMessage!.id,
                  ),
                )
              "
            >
              Cancelar
            </button>

            <button
              v-if="error"
              type="button"
              class="icon-action small"
              aria-label="Dispensar erro"
              @click="error = ''"
            >
              <OverlayIcons name="close" :size="14" />
            </button>
            <button
              v-else-if="notice"
              type="button"
              class="icon-action small"
              aria-label="Dispensar aviso"
              @click="notice = ''"
            >
              <OverlayIcons name="close" :size="14" />
            </button>

            <button
              v-if="activeChat && workspace?.messages.length"
              type="button"
              class="icon-action small"
              aria-label="Expandir histórico da conversa"
              title="Expandir conversa completa"
              @click="threadOpen = true"
            >
              <OverlayIcons name="expand" :size="14" />
            </button>
          </div>
        </header>

        <div
          v-if="error || notice"
          class="response-card-banner"
          :class="{ isError: !!error, hasBody: !!featuredAnalysisMessage?.analysis }"
        >
          <p v-if="error" role="alert" class="response-card-alert">{{ error }}</p>
          <p v-else role="status" class="response-card-notice">{{ notice }}</p>
        </div>
        <template v-if="featuredAnalysisMessage?.analysis">
          <div ref="responseBodyEl" class="response-card-body">
            <MarkdownContent
              v-if="featuredAnalysisMessage.analysis.text.trim()"
              :source="featuredAnalysisMessage.analysis.text"
            />
            <p v-else class="response-card-pending">
              {{ analysisLabels[featuredAnalysisMessage.analysis.status] }} ·
              {{ featuredAnalysisMessage.analysis.model }}
            </p>
          </div>
          <p v-if="cardCautionNote" class="response-card-caution">
            <span class="caution-dot" aria-hidden="true"></span>
            <span>{{ cardCautionNote }}</span>
          </p>
        </template>
        <div v-else-if="!error && !notice && !desktop" class="response-card-onboarding">
          <p class="response-card-notice">
            Prévia visual no navegador · abra o aplicativo desktop para captura, foco e assinatura.
          </p>
        </div>
        <div
          v-else-if="!error && !notice && workspace && !workspace.campaigns.length"
          class="response-card-onboarding"
        >
          <p class="response-card-notice">
            Crie sua primeira campanha para iniciar conversas com contexto isolado.
          </p>
          <button type="button" class="mini-primary" @click="createCampaignDialog?.open()">
            Criar campanha
          </button>
        </div>
      </article>

      <!-- Bottom Input Bar with Inline Capture Chips (PR #23) -->
      <div class="input-bar" :aria-busy="busy">
        <button
          type="button"
          class="bar-icon-btn"
          :disabled="busy || !desktop || !activeChat"
          :title="cameraTooltip"
          :aria-label="cameraTooltip"
          @click="handleCameraClick"
        >
          <OverlayIcons name="camera" :size="18" />
        </button>

        <div
          v-if="workspace?.attachments.length"
          class="inline-chips"
          aria-label="Capturas anexadas ao rascunho"
        >
          <div
            v-for="(image, index) in workspace.attachments"
            :key="image.id"
            class="capture-chip"
            :class="{ broken: !image.available }"
            :title="image.name"
          >
            <button
              v-if="image.available"
              type="button"
              class="chip-thumb"
              :aria-label="`Ampliar Captura ${index + 1}`"
              @click="openPreview(image)"
            >
              <img :src="image.previewDataUrl" :alt="image.name" />
            </button>
            <span v-else class="chip-broken" role="alert">!</span>
            <span class="chip-label">
              {{ image.available ? `Captura ${index + 1}` : "Ausente" }}
            </span>
            <button
              type="button"
              class="chip-remove"
              :disabled="busy"
              :aria-label="`Remover Captura ${index + 1}`"
              @click="run(() => removeAttachment(image.id))"
            >
              <OverlayIcons name="close" :size="11" />
            </button>
          </div>
          <span v-if="policy && workspace.attachments.length > 1" class="chips-count">
            {{ workspace.attachments.length }}/{{ policy.maxAttachments }}
          </span>
        </div>

        <textarea
          v-model="draft"
          rows="1"
          maxlength="16000"
          :disabled="busy || !desktop || !activeChat"
          placeholder="Pergunte ao Coplayer ou compare caminhos..."
          aria-label="Pergunte ao Coplayer ou compare caminhos"
          @keydown="onComposerKeydown"
        ></textarea>

        <button
          v-if="dirty && activeChat"
          type="button"
          class="bar-subtle-btn"
          :disabled="busy"
          title="Salvar rascunho neste dispositivo"
          @click="
            run(async () => {
              await saveDraft();
              notice = 'Rascunho salvo neste dispositivo.';
            })
          "
        >
          Salvar
        </button>

        <button
          v-if="canSubmit && !canSend && activeChat"
          type="button"
          class="bar-subtle-btn"
          :disabled="busy"
          title="Registrar mensagem localmente sem enviar à IA"
          @click="run(() => submitMessage(false))"
        >
          Local
        </button>

        <button
          type="button"
          class="bar-send-btn"
          :class="{ ready: canSubmit && canSend }"
          :disabled="busy || !canSubmit || !canSend"
          :title="
            canSend
              ? 'Enviar ao ChatGPT pela assinatura'
              : providerStarting
                ? 'Conectando assinatura ChatGPT em segundo plano…'
                : 'Conecte sua assinatura ChatGPT nas configurações (⚙)'
          "
          aria-label="Enviar ao ChatGPT"
          @click="run(() => submitMessage(true))"
        >
          <OverlayIcons name="send" :size="16" />
        </button>
      </div>
    </section>

    <!-- Modals -->
    <CreateCampaignDialog ref="createCampaignDialog" @created="onCampaignCreated" />
    <OverlaySettingsDialog
      ref="settingsDialog"
      :info="info"
      :desktop="desktop"
      :provider="provider"
      :platform="platform"
      :model="model"
      @update:model="model = $event"
      @refresh-platform="refreshPlatform"
      @refresh-provider="refreshProviderAndAnalysis"
    />

    <dialog
      ref="previewDialog"
      class="preview-dialog"
      closedby="any"
      aria-label="Prévia da captura"
      @close="preview = null"
    >
      <div class="preview-head">
        <span>{{ preview?.name }}</span>
        <button type="button" class="mini-ghost" autofocus @click="closePreview">Fechar</button>
      </div>
      <img v-if="preview" :src="preview.previewDataUrl" :alt="preview.name" />
    </dialog>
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

/* Shared frosted dark glass (PR #23) */
.glass-panel {
  border-radius: 20px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(14, 20, 23, 0.82);
  backdrop-filter: blur(22px) saturate(1.15);
  -webkit-backdrop-filter: blur(22px) saturate(1.15);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.12),
    0 18px 48px rgba(0, 0, 0, 0.56);
}

/* Side Panels */
.left-panel,
.right-panel {
  position: fixed;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  flex-direction: column;
  padding: 18px 16px 14px;
  max-height: min(450px, calc(100vh - 210px));
  z-index: 4;
}
.left-panel {
  left: 20px;
  width: 248px;
}
.right-panel {
  right: 20px;
  width: 270px;
}

.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 12px;
  padding: 0 2px;
}
.panel-title {
  display: flex;
  align-items: center;
  gap: 8px;
}
.brand-glyph {
  color: #cbd5dc;
}
.panel-header h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 500;
  letter-spacing: -0.2px;
  color: #f1f5f7;
}
.icon-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 999px;
  border: 0;
  background: transparent;
  color: #b7c6ce;
  transition: background 140ms ease, color 140ms ease, scale 140ms ease;
}
.icon-action.small {
  width: 26px;
  height: 26px;
}
.icon-action:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
  color: #f1f5f7;
}
.icon-action:active:not(:disabled) {
  scale: 0.95;
}

/* Edge F1/F2 + Blue Micro-LED (PR #23 — flush outside card edge) */
.edge-key {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 8px 2px;
  border: 0;
  background: transparent;
  color: #38bdf8;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.4px;
  text-shadow: 0 0 10px rgba(45, 168, 255, 0.7);
}
.edge-right {
  right: -25px;
}
.edge-left {
  left: -25px;
}
.led-bar {
  display: block;
  width: 2.5px;
  height: 46px;
  border-radius: 999px;
  background: linear-gradient(
    180deg,
    transparent,
    #38bdf8 26%,
    #7dd3fc 50%,
    #38bdf8 74%,
    transparent
  );
  box-shadow: 0 0 12px rgba(45, 168, 255, 0.85);
}

.collapsed-tab {
  position: fixed;
  top: 50%;
  transform: translateY(-50%);
  z-index: 4;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 10px 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(14, 20, 23, 0.84);
  backdrop-filter: blur(18px);
  -webkit-backdrop-filter: blur(18px);
  color: #38bdf8;
  font-size: 11px;
  font-weight: 600;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
}
.tab-left {
  left: 0;
  border-left: 0;
  border-radius: 0 14px 14px 0;
}
.tab-right {
  right: 0;
  border-right: 0;
  border-radius: 14px 0 0 14px;
}

/* Chat list */
.inline-chat-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 10px;
  padding: 10px;
  border-radius: 14px;
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
}
.inline-chat-form input {
  width: 100%;
  padding: 7px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.72);
  color: #f1f5f7;
  font-size: 12px;
}
.inline-chat-actions {
  display: flex;
  gap: 6px;
  justify-content: flex-end;
}

.chat-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
  min-height: 0;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .chat-list { scrollbar-width: auto; }
  .chat-list::-webkit-scrollbar { width: 5px; }
  .chat-list::-webkit-scrollbar-thumb { background: rgba(159, 176, 184, 0.45); border-radius: 5px; }
}
.chat-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 11px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: transparent;
  color: #cfdbe0;
  font-size: 13px;
  text-align: left;
  transition: background 140ms ease, color 140ms ease;
}
.chat-row:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.07);
  color: #f1f5f7;
}
.chat-row.active {
  background: rgba(255, 255, 255, 0.1);
  border-color: rgba(255, 255, 255, 0.09);
  color: #ffffff;
  font-weight: 500;
}
.active-dot,
.card-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #2da8ff;
  box-shadow: 0 0 8px rgba(45, 168, 255, 0.8);
  flex-shrink: 0;
}
.card-dot.isError {
  background: #fb7185;
  box-shadow: 0 0 8px rgba(251, 113, 133, 0.75);
}
@media (prefers-reduced-motion: no-preference) {
  .active-dot.pulsing,
  .card-dot.pulsing,
  .status-dot.connecting {
    animation: pulse-dot 1.15s ease-in-out infinite alternate;
  }
}
@keyframes pulse-dot {
  from { opacity: 0.4; }
  to { opacity: 1; }
}
.row-icon {
  color: #8fa3ad;
  flex-shrink: 0;
}
.row-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.panel-divider {
  height: 1px;
  margin: 12px 2px;
  background: rgba(255, 255, 255, 0.1);
}
.history-btn {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: #b7c6ce;
  font-size: 13px;
  text-align: left;
}
.history-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  color: #f1f5f7;
}
.count-badge {
  margin-left: auto;
  padding: 2px 7px;
  border-radius: 999px;
  background: rgba(45, 168, 255, 0.18);
  color: #7dd3fc;
  font-size: 11px;
}
.panel-empty {
  margin: 8px 4px;
  font-size: 12px;
  color: #8fa3ad;
}

/* Right Panel: Campanha (PR #23) */
.campaign-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
}
.campaign-title-wrap {
  min-width: 0;
  flex: 1;
}
.campaign-trigger {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  max-width: 100%;
  padding: 2px 6px 2px 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #f1f5f7;
  font-size: 15px;
  font-weight: 600;
  text-align: left;
}
.campaign-trigger:hover:not(:disabled) {
  color: #7dd3fc;
}
.campaign-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: #2da8ff;
  box-shadow: 0 0 8px rgba(45, 168, 255, 0.7);
  flex-shrink: 0;
}
.campaign-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.chevron-icon {
  color: #9fb0b8;
  flex-shrink: 0;
}
.game-subtitle {
  display: block;
  margin-top: 3px;
  font-size: 12px;
  color: #96aab4;
}
.campaign-dropdown {
  margin-top: 10px;
  padding: 8px;
  border-radius: 14px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(8, 12, 15, 0.9);
}
.campaign-options {
  list-style: none;
  margin: 0;
  padding: 0;
  max-height: 150px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.campaign-option,
.new-campaign-option {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 9px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #d5e0e5;
  font-size: 12px;
  text-align: left;
}
.campaign-option:hover,
.new-campaign-option:hover {
  background: rgba(255, 255, 255, 0.08);
}
.campaign-option.selected {
  color: #7dd3fc;
  background: rgba(45, 168, 255, 0.12);
}
.new-campaign-option {
  justify-content: flex-start;
  margin-top: 6px;
  padding-top: 8px;
  border-top: 1px solid rgba(255, 255, 255, 0.1);
  color: #7dd3fc;
}

.config-body {
  margin-top: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow-y: auto;
  min-height: 0;
}
.section-label {
  margin: 0 0 6px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.2px;
  color: #80949f;
}
.dlc-items {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.dlc-items li {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: 13px;
  color: #e2eaee;
}
.dlc-idx {
  font-size: 11px;
  font-weight: 600;
  color: #2da8ff;
  font-variant-numeric: tabular-nums;
}
.dlc-text {
  overflow-wrap: anywhere;
}
.config-muted,
.origin-note {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: #8fa3ad;
}
.origin-note {
  font-size: 11px;
  color: #738893;
}

.status-links {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.status-link {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 8px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #b7c6ce;
  font-size: 12px;
  text-align: left;
}
.status-link:hover {
  background: rgba(255, 255, 255, 0.08);
  color: #f1f5f7;
}
.status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #64748b;
  flex-shrink: 0;
}
.status-dot.ok {
  background: #2da8ff;
  box-shadow: 0 0 8px rgba(45, 168, 255, 0.75);
}
.status-dot.connecting {
  background: #38bdf8;
  box-shadow: 0 0 8px rgba(56, 189, 248, 0.7);
}
.status-dot.failed {
  background: #fb7185;
  box-shadow: 0 0 8px rgba(251, 113, 133, 0.7);
}
.status-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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

/* Compact Response Card (PR #23) */
.response-card {
  border-radius: 16px;
  padding: 12px 14px;
  background: rgba(14, 20, 23, 0.88);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.response-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.response-card-identity {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.response-card-title {
  font-size: 12px;
  color: #b7c6ce;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.response-card-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}
.status-badge {
  padding: 3px 9px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #d5e0e5;
  font-size: 11px;
}
.response-card-body {
  max-height: min(50vh, 460px);
  overflow-y: auto;
  padding-right: 4px;
  user-select: text;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .response-card-body { scrollbar-width: auto; }
  .response-card-body::-webkit-scrollbar { width: 5px; }
  .response-card-body::-webkit-scrollbar-thumb {
    background: rgba(159, 176, 184, 0.45);
    border-radius: 5px;
  }
}
.response-card-pending {
  margin: 0;
  font-size: 13.5px;
  line-height: 1.5;
  color: #b7c6ce;
}
.response-card-caution {
  margin: 2px 0 0;
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: #cbd5dc;
}
.caution-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #f59e0b;
  flex-shrink: 0;
}
.response-card-banner.hasBody {
  padding: 7px 10px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.05);
}
.response-card-banner.hasBody.isError {
  border-color: rgba(251, 113, 133, 0.4);
  background: rgba(127, 29, 29, 0.25);
}
.response-card-alert {
  margin: 0;
  font-size: 13px;
  line-height: 1.45;
  color: #fecdd3;
}
.response-card-notice {
  margin: 0;
  font-size: 13px;
  line-height: 1.45;
  color: #d5e0e5;
}
.response-card-onboarding {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

/* Expandable Thread Drawer */
.thread-drawer {
  border-radius: 16px;
  display: flex;
  flex-direction: column;
  max-height: min(64vh, 580px);
  padding: 14px 16px;
  background: rgba(14, 20, 23, 0.9);
  user-select: text;
}
.thread-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 10px;
  padding: 7px 10px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.05);
}
.thread-banner.isError {
  border-color: rgba(251, 113, 133, 0.4);
  background: rgba(127, 29, 29, 0.25);
}
.thread-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
}
.thread-title-group {
  display: flex;
  align-items: center;
  gap: 9px;
}
.thread-kicker {
  margin: 0;
  font-size: 10px;
  letter-spacing: 1px;
  text-transform: uppercase;
  color: #38bdf8;
}
.thread-header h3 {
  margin: 2px 0 0;
  font-size: 14px;
  font-weight: 600;
}
.thread-list {
  list-style: none;
  margin: 10px 0 0;
  padding: 0 4px 0 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  display: flex;
  flex-direction: column;
  gap: 14px;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .thread-list { scrollbar-width: auto; }
  .thread-list::-webkit-scrollbar { width: 5px; }
  .thread-list::-webkit-scrollbar-thumb { background: rgba(159, 176, 184, 0.45); border-radius: 5px; }
}
.thread-item {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-bottom: 12px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}
.thread-item:last-child {
  border-bottom: 0;
  padding-bottom: 0;
}
.user-turn {
  align-self: flex-end;
  max-width: 90%;
  padding: 10px 13px;
  border-radius: 14px 14px 4px 14px;
  background: rgba(255, 255, 255, 0.08);
  border: 1px solid rgba(255, 255, 255, 0.1);
}
.turn-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.55;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.turn-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-top: 6px;
}
.muted-tag {
  font-size: 11px;
  color: #9fb0b8;
}
.inline-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #d5e0e5;
  font-size: 11px;
}
.inline-link.accent {
  border-color: rgba(56, 189, 248, 0.45);
  color: #7dd3fc;
}
.history-thumbs {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
}
.history-thumbs figure {
  margin: 0;
  width: 110px;
}
.history-thumbs figcaption {
  margin-top: 4px;
  font-size: 10px;
  color: #9fb0b8;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.thumb-btn {
  display: block;
  width: 100%;
  padding: 0;
  border: 1px solid rgba(255, 255, 255, 0.14);
  border-radius: 8px;
  overflow: hidden;
  background: rgba(0, 0, 0, 0.4);
}
.thumb-btn img {
  display: block;
  width: 100%;
  height: 64px;
  object-fit: cover;
}
.missing-file {
  margin: 0;
  font-size: 11px;
  color: #fecdd3;
}
.assistant-turn {
  padding-left: 12px;
  border-left: 2px solid rgba(45, 168, 255, 0.55);
}
.analysis-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: #9fb0b8;
  margin-bottom: 6px;
}
.analysis-status {
  font-weight: 600;
  color: #7dd3fc;
}
.analysis-status[data-status="failed"],
.analysis-status[data-status="cancelled"] {
  color: #fda4af;
}
.partial-tag {
  margin: 0 0 4px;
  font-size: 11px;
  color: #fbbf24;
}
.assistant-body {
  color: #e6eef2;
}
.cancel-chip {
  padding: 3px 9px;
  border-radius: 8px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 11px;
  flex-shrink: 0;
}

/* Input Bar with Inline Capture Chips (PR #23) */
.input-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(14, 20, 23, 0.9);
  backdrop-filter: blur(22px) saturate(1.15);
  -webkit-backdrop-filter: blur(22px) saturate(1.15);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.12),
    0 14px 40px rgba(0, 0, 0, 0.56);
}
.input-bar:focus-within {
  border-color: rgba(56, 189, 248, 0.52);
}
.bar-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  border: 0;
  background: transparent;
  color: #c7d5dc;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease;
}
.bar-icon-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
  color: #ffffff;
}
.inline-chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.capture-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 6px 3px 4px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
  font-size: 12px;
}
.capture-chip.broken {
  border-color: rgba(251, 113, 133, 0.55);
  background: rgba(127, 29, 29, 0.35);
}
.chip-thumb {
  width: 28px;
  height: 20px;
  padding: 0;
  border: 0;
  border-radius: 5px;
  overflow: hidden;
  background: #000;
  flex-shrink: 0;
}
.chip-thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.chip-broken {
  font-size: 11px;
  font-weight: 700;
  color: #fecdd3;
  padding: 0 4px;
}
.chip-label {
  white-space: nowrap;
}
.chip-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 999px;
  border: 0;
  background: transparent;
  color: #9fb0b8;
}
.chip-remove:hover {
  background: rgba(255, 255, 255, 0.16);
  color: #ffffff;
}
.chips-count {
  font-size: 11px;
  color: #7dd3fc;
}

.input-bar textarea {
  flex: 1 1 200px;
  min-width: 0;
  resize: none;
  border: 0;
  background: transparent;
  color: #f1f5f7;
  font-size: 14px;
  line-height: 1.4;
  padding: 6px 4px;
  max-height: 110px;
}
.input-bar textarea::placeholder {
  color: #8fa3ad;
}
.input-bar textarea:focus-visible {
  outline: none;
}
.bar-subtle-btn {
  padding: 5px 10px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #d5e0e5;
  font-size: 11px;
  flex-shrink: 0;
}
.bar-send-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 999px;
  border: 0;
  background: rgba(255, 255, 255, 0.1);
  color: #9fb0b8;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease, scale 140ms ease;
}
.bar-send-btn.ready {
  background: #2da8ff;
  color: #ffffff;
  box-shadow: 0 0 14px rgba(45, 168, 255, 0.45);
}
.bar-send-btn.ready:hover:not(:disabled) {
  background: #53bcff;
}
.bar-send-btn:active:not(:disabled) {
  scale: 0.95;
}

/* Mini buttons */
.mini-primary,
.mini-ghost {
  border-radius: 9px;
  padding: 6px 11px;
  font-size: 12px;
  font-weight: 500;
}
.mini-primary {
  border: 1px solid rgba(56, 189, 248, 0.6);
  background: #2da8ff;
  color: #06131c;
}
.mini-ghost {
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e2eaee;
}
.full-btn {
  width: 100%;
}

/* Image Preview Dialog */
.preview-dialog[open] {
  display: flex;
  flex-direction: column;
  gap: 12px;
  align-items: center;
}
.preview-dialog {
  max-width: min(92vw, 1280px);
  max-height: 90vh;
  padding: 16px;
  border-radius: 18px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(11, 16, 19, 0.96);
  color: #f1f5f7;
  overscroll-behavior: contain;
}
.preview-dialog::backdrop {
  background: rgba(0, 0, 0, 0.72);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
  overflow: hidden;
  overscroll-behavior: contain;
}
.preview-head {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  font-size: 12px;
  color: #b7c6ce;
}
.preview-dialog img {
  max-width: 100%;
  max-height: calc(90vh - 80px);
  object-fit: contain;
  border-radius: 10px;
}

@media (max-width: 900px) {
  .left-panel { width: 224px; left: 12px; }
  .right-panel { width: 236px; right: 12px; }
}
</style>
