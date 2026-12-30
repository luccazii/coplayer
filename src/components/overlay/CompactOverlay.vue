<script setup lang="ts">
import "./overlay.css";
import AdvisorCard from "./AdvisorCard.vue";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import { analysisActive } from "../../lib/analysis";
import { attachmentPolicy, type Attachment } from "../../lib/attachments";
import {
  campaignBranchFromSave,
  campaignCorrectMemory,
  campaignCreate,
  campaignResolveConfirmation,
  campaignResolveOpenQuestion,
  campaignSelect,
  campaignUpdateConfiguration,
  campaignWorkspace,
  chatCancelAnalysis,
  chatCreate,
  chatFork,
  chatMessageAttachments,
  chatPasteClipboardImage,
  chatRemoveAttachment,
  chatSelect,
  chatSend,
  chatSubmitMessage,
  poe2CheckChatEconomyPrompt,
  poe2SetEconomyConfig,
  type BranchCampaignInput,
  type ChatSubmission,
  type CorrectMemoryInput,
  type MemoryRecordView,
  type NewCampaign,
  type LocalMessage,
  type Poe2ChatEconomyPrompt,
  type Poe2EconomyMode,
  type SubmitMessage,
  type UpdateCampaignConfiguration,
  type Workspace,
} from "../../lib/campaigns";
import type { ChatCommand } from "../../lib/chatCommands";
import { useCampaignWorkspace } from "../../composables/useCampaignWorkspace";
import { useOverlayNavigation } from "../../composables/useOverlayNavigation";
import { useOverlayProvider } from "../../composables/useOverlayProvider";
import { useOverlayCapture } from "../../composables/useOverlayCapture";
import { useAppUpdater } from "../../composables/useAppUpdater";
import type { AppInfo } from "../../lib/desktop";
import { gameCatalog, type GameCatalogEntry } from "../../lib/games";
import { knowledgeStatus, type KnowledgeStatus } from "../../lib/knowledge";
import type { ActiveProviderKind } from "../../lib/provider";
import type { EquipmentComparisonReport } from "../../lib/poe2Compare";
import CampaignMemoryDialog from "../campaigns/CampaignMemoryDialog.vue";
import CreateCampaignDialog from "../campaigns/CreateCampaignDialog.vue";
import OnboardingFlow from "../onboarding/OnboardingFlow.vue";
import OverlaySettingsDialog from "../settings/OverlaySettingsDialog.vue";
import ConversationsPanel from "./ConversationsPanel.vue";
import CampaignPanel from "./CampaignPanel.vue";
import ConversationHistory from "./ConversationHistory.vue";
import ResponseCard from "./ResponseCard.vue";
import Poe2CompareCard from "./Poe2CompareCard.vue";
import Poe2EconomyPromptCard from "./Poe2EconomyPromptCard.vue";
import type { OpenQuestionSubmission } from "./ChatOpenQuestionList.vue";
import MessageComposer from "./MessageComposer.vue";
import AttachmentPreview from "./AttachmentPreview.vue";
import UpdateBanner from "./UpdateBanner.vue";

const props = defineProps<{ info: AppInfo | null; desktop: boolean }>();
const { t } = useI18n();

const { workspace, draft, activeChat, target, dirty, applyWorkspace, saveDraft, changeSelection } =
  useCampaignWorkspace(resetPreview);
const busy = ref(false);
const error = ref("");
const notice = ref("");
const workspaceReady = ref(!props.desktop);
const pendingSendStartedAt = ref<number | null>(null);
const submittedAnalysis = ref<{ messageId: string; startedAt: number; firstRendered: boolean } | null>(null);

const onboardingActive = computed(
  () =>
    props.desktop &&
    workspaceReady.value &&
    workspace.value !== null &&
    workspace.value.campaigns.length === 0,
);
const showOverlayChrome = computed(() => workspaceReady.value && !onboardingActive.value);

const {
  advisor, leftOpen, rightOpen, threadOpen, campaignMenuOpen,
  onBackdropClick,
} = useOverlayNavigation(props, error, onboardingActive);

const {
  activeProvider, provider, opencodeGo, providerBusy, providerStarting, model, selectModel,
  selectProvider, selectProviderModel, refreshModels,
  canSend, activeModelName, activeAnalysisMessage,
  featuredAnalysisMessage, refreshProvider, listenForProviderEvents, releaseProviderSubscriptions,
} = useOverlayProvider(props, workspace, applyWorkspace);

const {
  updaterStatus, updaterProgress, showBanner: showUpdateBanner,
  refreshUpdater, checkForUpdates, installUpdate, saveUpdaterPreferences,
  dismissBanner: dismissUpdateBanner, listenForUpdaterEvents, releaseUpdaterSubscriptions,
} = useAppUpdater(props);

const analysisStartedAt = computed(() => {
  const submission = submittedAnalysis.value;
  if (!submission || submission.messageId !== activeAnalysisMessage.value?.id) return null;

  return submission.startedAt;
});

const {
  platform, policy, captureStatusReady, captureStatusLabel, cameraTooltip,
  atAttachmentLimit, canCaptureNow, captureDraft, refreshPlatform,
  listenForOverlayEvents, releaseSubscriptions,
} = useOverlayCapture(props, { workspace, target, error, notice, showAdvisor(card) {
  if (card.campaignId !== workspace.value?.campaignId) return;

  threadOpen.value = false;
  campaignMenuOpen.value = false;
  advisor.value = card;
} });

watch(() => workspace.value?.campaignId, () => {
  advisor.value = null;
  compareOpen.value = false;
  activeComparison.value = null;
  pendingEconomyPrompt.value = null;
});

watch(() => activeChat.value?.id, () => {
  activeComparison.value = null;
  pendingEconomyPrompt.value = null;
});

const compareOpen = ref(false);
const activeComparison = ref<{
  campaignId: string;
  chatId: string;
  report: EquipmentComparisonReport;
} | null>(null);
const pendingEconomyPrompt = ref<{
  campaignId: string;
  prompt: Poe2ChatEconomyPrompt;
  submission: ChatSubmission;
} | null>(null);

const historyImages = ref<Attachment[]>([]);
const historyMessageId = ref("");
const knowledge = ref<KnowledgeStatus | null>(null);
const previewDialog = ref<InstanceType<typeof AttachmentPreview> | null>(null);
const settingsDialog = ref<InstanceType<typeof OverlaySettingsDialog> | null>(null);
const catalog = ref<GameCatalogEntry[]>([]);
const createCampaignDialog = ref<InstanceType<typeof CreateCampaignDialog> | null>(null);
const memoryDialog = ref<InstanceType<typeof CampaignMemoryDialog> | null>(null);

let disposed = false;

const activeCampaign = computed(
  () => workspace.value?.campaigns.find((item) => item.id === workspace.value?.campaignId) ?? null,
);
const isPoe2Campaign = computed(() => activeCampaign.value?.game.gameId === "poe2");
const visibleComparison = computed(() => {
  const current = activeComparison.value;
  if (!current || !isPoe2Campaign.value) return null;

  if (current.campaignId !== workspace.value?.campaignId) return null;

  if (current.chatId !== activeChat.value?.id) return null;

  return current.report;
});
const activeChatConfirmations = computed(() => {
  const chatId = activeChat.value?.id;
  if (!chatId) return [];

  const list = workspace.value?.memory?.pendingConfirmations ?? [];

  return list.filter((item) => item.chatId === chatId && item.concept !== "open_question");
});
const legacyOpenQuestionConfirmationIds = computed(() => {
  const chatId = activeChat.value?.id;
  if (!chatId) return new Set<string>();

  const list = workspace.value?.memory?.pendingConfirmations ?? [];

  return new Set(
    list
      .filter((item) => item.chatId === chatId && item.concept === "open_question")
      .map((item) => item.id),
  );
});
const activeOpenQuestions = computed<MemoryRecordView[]>(() => {
  const summaryQuestions = workspace.value?.memory?.summary.openQuestions ?? [];
  const chatId = activeChat.value?.id;
  if (!chatId) return summaryQuestions;

  const legacyPending = (workspace.value?.memory?.pendingConfirmations ?? [])
    .filter((item) => item.chatId === chatId && item.concept === "open_question")
    .map<MemoryRecordView>((item) => ({
      id: item.id,
      targetKind: "item",
      concept: "open_question",
      key: item.key,
      label: item.label,
      displayValue: item.displayValue,
      rawValue: item.displayValue,
      valueType: "text",
      unit: item.unit,
      targetMetric: item.targetMetric,
      targetDeadline: item.targetDeadline,
      relatedObjectiveKey: null,
      status: "active",
      provenance: {
        sourceKind: "inference",
        evidenceSource: item.evidenceSource,
        evidenceId: item.evidenceId,
        observedAtMs: item.observedAtMs,
        observedInGameDate: null,
        configurationId: "",
        gameVersion: item.gameVersion,
        activeDlcs: [],
        configurationMatchesCurrent: true,
        isStale: false,
        needsReevaluation: false,
        correctedFromValue: null,
        replacesId: null,
      },
    }));

  return [...summaryQuestions, ...legacyPending];
});

const canSubmit = computed(
  () =>
    !!workspace.value &&
    !!activeChat.value &&
    (!!draft.value.trim() || workspace.value.attachments.length > 0) &&
    workspace.value.attachments.every((item) => item.available),
);

const showResponseCard = computed(
  () =>
    !threadOpen.value &&
    (!!error.value ||
      !!notice.value ||
      pendingSendStartedAt.value !== null ||
      !!featuredAnalysisMessage.value ||
      !!visibleComparison.value ||
      activeChatConfirmations.value.length > 0 ||
      activeOpenQuestions.value.length > 0 ||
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

const composer = ref<InstanceType<typeof MessageComposer> | null>(null);

async function openNewChat() {
  const campaignId = workspace.value?.campaignId;
  if (!campaignId) return openCampaignForm();

  await openChat(() => chatCreate(campaignId, t("overlay.newConversationTitle")));
}

async function openChat(select: () => Promise<Workspace>, showHistory = false) {
  await run(async () => {
    await changeSelection(select);
    campaignMenuOpen.value = false;
    threadOpen.value = showHistory;
  });

  await nextTick();
  composer.value?.focus();
}

async function executeChatCommand(command: ChatCommand) {
  const chat = activeChat.value;
  if (!chat || busy.value) return;

  draft.value = chat.draft;
  if (command === "/compare") {
    if (isPoe2Campaign.value) {
      advisor.value = null;
      threadOpen.value = false;
      compareOpen.value = true;
    }
    return;
  }

  if (command === "/fork") {
    await openChat(() => chatFork(chat.campaignId, chat.id), true);
    return;
  }

  await openNewChat();
}

function togglePoe2Compare() {
  if (!isPoe2Campaign.value) return;

  advisor.value = null;
  threadOpen.value = false;
  compareOpen.value = !compareOpen.value;
}

function handleCompared(report: EquipmentComparisonReport) {
  const campaignId = workspace.value?.campaignId;
  const chatId = activeChat.value?.id;
  if (!campaignId || !chatId) return;

  compareOpen.value = false;
  activeComparison.value = { campaignId, chatId, report };
}

async function askCompareInChat(summary: string) {
  compareOpen.value = false;
  draft.value = summary;
  await nextTick();
  composer.value?.focus();
}

async function createCampaign(input: NewCampaign) {
  if (busy.value) throw new Error(t("overlay.error.operationBusy"));

  const completingOnboarding = onboardingActive.value;

  busy.value = true;
  error.value = "";

  try {
    await changeSelection(() => campaignCreate(input));
    notice.value = t("overlay.notice.campaignCreated");
  } finally {
    busy.value = false;
  }

  if (!completingOnboarding) return;

  await nextTick();
  composer.value?.focus();
}

async function handleCameraClick() {
  if (atAttachmentLimit.value) {
    notice.value = t("overlay.notice.attachmentLimit");
    return;
  }

  if (!canCaptureNow.value) {
    settingsDialog.value?.open();
    return;
  }

  await run(async () => {
    await saveDraft();
    await captureDraft();
  });
}

async function removeAttachment(id: string) {
  if (!target.value) return;

  applyWorkspace(await chatRemoveAttachment(target.value, id), true);
  notice.value = t("overlay.notice.attachmentRemoved");
}

async function pasteClipboardImage() {
  const origin = target.value;
  if (!origin) return;

  await run(async () => {
    const next = await chatPasteClipboardImage(origin);
    if (!next) return;

    const current = target.value;
    if (
      current && current.campaignId === origin.campaignId &&
      current.chatId === origin.chatId && current.generation === origin.generation
    ) {
      applyWorkspace(next, true);
      notice.value = t("overlay.notice.imagePasted");
      return;
    }

    notice.value = t("overlay.notice.imagePastedOrigin");
  });

  await nextTick();
  composer.value?.focus();
}

function recordAnswerTiming(message: LocalMessage, complete: boolean) {
  const submission = submittedAnalysis.value;
  if (!submission || submission.messageId !== message.id) return;

  const options = { start: submission.startedAt, end: performance.now() };
  if (!submission.firstRendered) {
    submission.firstRendered = true;
    performance.clearMeasures?.("coplayer.firstAnswer");
    performance.measure?.("coplayer.firstAnswer", options);
  }

  if (!complete) return;

  performance.clearMeasures?.("coplayer.completeAnswer");
  performance.measure?.("coplayer.completeAnswer", options);
  submittedAnalysis.value = null;
}

async function sendToProvider(source: ChatSubmission) {
  const campaignId = workspace.value?.campaignId;
  const textToCheck =
    source.kind === "draft"
      ? source.message.text
      : workspace.value?.messages.find((item) => item.id === source.message.messageId)?.text ?? "";

  if (campaignId && isPoe2Campaign.value && textToCheck.trim()) {
    const economyPrompt = await poe2CheckChatEconomyPrompt(campaignId, textToCheck);
    if (economyPrompt) {
      pendingEconomyPrompt.value = { campaignId, prompt: economyPrompt, submission: source };
      return;
    }
  }

  await dispatchToProvider(source);
}

async function dispatchToProvider(source: ChatSubmission, resolveQuestionIds: string[] = []) {
  const startedAt = globalThis.performance.now();
  const previousAnalysisId = activeAnalysisMessage.value?.id;
  pendingSendStartedAt.value = startedAt;

  try {
    const next = await chatSend(source, model.value);
    const message = next.messages.find((item) =>
      item.id !== previousAnalysisId && analysisActive(item.analysis),
    );
    if (message) submittedAnalysis.value = { messageId: message.id, startedAt, firstRendered: false };

    applyWorkspace(next, source.kind === "saved");

    if (resolveQuestionIds.length && next.campaignId) {
      const legacyIds = legacyOpenQuestionConfirmationIds.value;
      for (const questionId of resolveQuestionIds) {
        try {
          const updated = legacyIds.has(questionId)
            ? await campaignResolveConfirmation(next.campaignId, questionId, false)
            : await campaignResolveOpenQuestion(next.campaignId, questionId);
          applyWorkspace(updated, true);
        } catch {
          // Ignore if the open question was already superseded.
        }
      }
    }
  } finally {
    pendingSendStartedAt.value = null;
  }
}

async function confirmEconomyPrompt(selection: { league: string | null; mode: Poe2EconomyMode }) {
  const pending = pendingEconomyPrompt.value;
  if (!pending) return;

  await poe2SetEconomyConfig({
    campaignId: pending.campaignId,
    league: selection.league,
    mode: selection.mode,
    livePricesEnabled: selection.mode === "trade",
  });
  pendingEconomyPrompt.value = null;
  applyWorkspace(await campaignWorkspace(), true);
  await dispatchToProvider(pending.submission);
}

function cancelEconomyPrompt() {
  pendingEconomyPrompt.value = null;
}

async function submitOpenQuestionAnswers(payload: OpenQuestionSubmission) {
  if (!target.value || !activeChat.value || !workspace.value) return;

  const message: SubmitMessage = {
    target: target.value,
    revision: activeChat.value.revision,
    text: payload.text,
    attachmentIds: workspace.value.attachments.map((item) => item.id),
  };

  await dispatchToProvider({ kind: "draft", message }, payload.questionIds);
}

async function dismissOpenQuestion(questionId: string) {
  const campaignId = workspace.value?.campaignId;
  if (!campaignId) return;

  const updated = legacyOpenQuestionConfirmationIds.value.has(questionId)
    ? await campaignResolveConfirmation(campaignId, questionId, false)
    : await campaignResolveOpenQuestion(campaignId, questionId);
  applyWorkspace(updated, true);
  notice.value = t("overlay.notice.openQuestionDismissed");
}

async function submitMessage(sendAnalysis: boolean) {
  if (!target.value || !activeChat.value || !workspace.value) return;

  const message: SubmitMessage = {
    target: target.value,
    revision: activeChat.value.revision,
    text: draft.value,
    attachmentIds: workspace.value.attachments.map((item) => item.id),
  };

  if (sendAnalysis) {
    await sendToProvider({ kind: "draft", message });
    return;
  }

  applyWorkspace(await chatSubmitMessage(message));
  notice.value = t("overlay.notice.messageSaved");
}

async function sendSavedMessage({ campaignId, chatId, id }: LocalMessage) {
  const message = { campaignId, chatId, messageId: id };
  await sendToProvider({ kind: "saved", message });
}

function cancelAnalysis({ campaignId, chatId, id }: LocalMessage) {
  return run(() => chatCancelAnalysis(campaignId, chatId, id));
}

async function resolveConfirmation(
  confirmationId: string,
  confirm: boolean,
  editedValue?: string,
) {
  const campaignId = workspace.value?.campaignId;
  if (!campaignId) return;

  applyWorkspace(
    await campaignResolveConfirmation(campaignId, confirmationId, confirm, editedValue),
    true,
  );
  if (confirm) {
    notice.value = t("overlay.notice.confirmationApplied");
    return;
  }

  notice.value = t("overlay.notice.confirmationDismissed");
}

async function correctMemory(input: CorrectMemoryInput) {
  applyWorkspace(await campaignCorrectMemory(input), true);
  notice.value = t("overlay.notice.correctionSaved");
}

async function updateConfiguration(input: UpdateCampaignConfiguration) {
  applyWorkspace(await campaignUpdateConfiguration(input), true);
  notice.value = t("overlay.notice.configurationUpdated");
}

async function branchFromSave(input: BranchCampaignInput) {
  await changeSelection(() => campaignBranchFromSave(input));
  notice.value = t("overlay.notice.campaignBranched");
}

async function saveDraftWithNotice() {
  await saveDraft();
  notice.value = t("overlay.notice.draftSaved");
}

async function chooseProvider(nextProvider: ActiveProviderKind) {
  await run(() => selectProvider(nextProvider));
}

async function chooseProviderModel(nextProvider: ActiveProviderKind, nextModel: string) {
  await run(() => selectProviderModel(nextProvider, nextModel));
}

async function configureProvider(nextProvider: ActiveProviderKind) {
  if (activeProvider.value !== nextProvider) {
    await run(() => selectProvider(nextProvider));
    if (error.value) return;
  }

  settingsDialog.value?.open();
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

async function refreshKnowledge() {
  if (!props.desktop) return;

  knowledge.value = await knowledgeStatus();
}

async function handleLocaleChanged() {
  if (!props.desktop || disposed) return;

  try {
    const [loadedCatalog, loadedWorkspace] = await Promise.all([
      gameCatalog(),
      campaignWorkspace(),
      refreshPlatform(),
    ]);
    if (disposed) return;

    catalog.value = loadedCatalog;
    applyWorkspace(loadedWorkspace, true);
  } catch {
    // Keep existing UI state if refresh fails while offline/in tests.
  }
}

async function initializeOverlay() {
  try {
    await listenForOverlayEvents();
    if (disposed) return;

    await listenForProviderEvents();
    if (disposed) return;

    await listenForUpdaterEvents();
    if (disposed) return;

    const [loadedPolicy, loadedWorkspace, loadedCatalog, loadedKnowledge] = await Promise.all([
      attachmentPolicy(),
      campaignWorkspace(),
      gameCatalog(),
      knowledgeStatus(),
      refreshPlatform(),
    ]);
    if (disposed) return;

    catalog.value = loadedCatalog;
    policy.value = loadedPolicy;
    knowledge.value = loadedKnowledge;
    applyWorkspace(loadedWorkspace);
    workspaceReady.value = true;
    void refreshProvider();
    void refreshUpdater();
  } catch (cause) {
    if (!disposed) workspaceReady.value = true;
    releaseSubscriptions();
    releaseProviderSubscriptions();
    releaseUpdaterSubscriptions();
    throw cause;
  }
}

onMounted(() => {
  if (props.desktop) void run(initializeOverlay);
});

onUnmounted(() => {
  disposed = true;
});
</script>

<template>
  <div
    class="overlay-stage"
    @click="onBackdropClick"
  >
    <template v-if="showOverlayChrome">
      <ConversationsPanel
        v-model:open="leftOpen"
        :chats="workspace?.chats ?? []"
        :active-chat-id="activeChat?.id"
        :desktop="desktop"
        :busy="busy"
        :analyzing="!!activeAnalysisMessage"
        :thread-open="threadOpen"
        :message-count="workspace?.messages.length ?? 0"
        @create-chat="openNewChat"
        @select-chat="(id) => run(() => switchChat(id))"
        @toggle-history="advisor = null; threadOpen = !threadOpen"
      />
      <CampaignPanel
        v-model:open="rightOpen"
        v-model:menu-open="campaignMenuOpen"
        :campaigns="workspace?.campaigns ?? []"
        :active-campaign="activeCampaign"
        :configuration="workspace?.configuration"
        :memory="workspace?.memory"
        :desktop="desktop"
        :busy="busy"
        :capture-status-ready="captureStatusReady"
        :capture-status-label="captureStatusLabel"
        :camera-tooltip="cameraTooltip"
        :active-provider="activeProvider"
        :provider="provider"
        :opencode-go="opencodeGo"
        :active-model-name="activeModelName"
        @open-settings="settingsDialog?.open()"
        @open-memory="memoryDialog?.open('summary')"
        @edit-configuration="memoryDialog?.open('config')"
        @create-campaign="openCampaignForm"
        @select-campaign="(id) => run(() => switchCampaign(id))"
      />

      <!-- Bottom Floating Chat Dock (PR #23) -->
      <section class="bottom-dock" :aria-label="t('overlay.dockAria')">
        <Poe2CompareCard
          v-if="compareOpen && isPoe2Campaign && activeCampaign && workspace?.configuration"
          :campaign-id="activeCampaign.id"
          :version="workspace.configuration.gameVersion"
          :busy="busy"
          @close="compareOpen = false"
          @compared="handleCompared"
        />
        <AdvisorCard v-else-if="advisor" :card="advisor" @close="advisor = null" />
        <ConversationHistory
          v-else-if="threadOpen && activeChat && workspace"
          :campaign-name="activeCampaign?.name"
          :chat-id="activeChat.id"
          :chat-title="activeChat.title"
          :messages="workspace.messages"
          :pending-confirmations="activeChatConfirmations"
          :open-questions="activeOpenQuestions"
          :featured-message="featuredAnalysisMessage"
          :analysis-started-at="analysisStartedAt"
          @answer-rendered="recordAnswerTiming"
          :pending-send-started-at="pendingSendStartedAt"
          :history-message-id="historyMessageId"
          :history-images="historyImages"
          :busy="busy"
          :can-send="canSend"
          :error="error"
          :notice="notice"
          :comparison="visibleComparison"
          @collapse="threadOpen = false"
          @dismiss="dismissBanner"
          @toggle-attachments="(id) => run(() => loadHistoryImages(id))"
          @send-saved="(message) => run(() => sendSavedMessage(message))"
          @preview="previewDialog?.openPreview($event)"
          @cancel="cancelAnalysis"
          @resolve-confirmation="(id, ok, edited) => run(() => resolveConfirmation(id, ok, edited))"
          @submit-open-question-answers="(payload) => run(() => submitOpenQuestionAnswers(payload))"
          @dismiss-open-question="(id) => run(() => dismissOpenQuestion(id))"
        />
        <ResponseCard
          v-else-if="showResponseCard"
          :chat-title="activeChat?.title"
          :has-history="!!activeChat && !!workspace?.messages.length"
          :first-campaign="!!workspace && !workspace.campaigns.length"
          :message="featuredAnalysisMessage"
          :analysis-started-at="analysisStartedAt"
          @answer-rendered="recordAnswerTiming"
          :pending-send-started-at="pendingSendStartedAt"
          :pending-confirmations="activeChatConfirmations"
          :open-questions="activeOpenQuestions"
          :comparison="visibleComparison"
          :desktop="desktop"
          :busy="busy"
          :can-send="canSend"
          :error="error"
          :notice="notice"
          @expand="threadOpen = true"
          @dismiss="dismissBanner"
          @cancel="cancelAnalysis"
          @create-campaign="openCampaignForm"
          @resolve-confirmation="(id, ok, edited) => run(() => resolveConfirmation(id, ok, edited))"
          @submit-open-question-answers="(payload) => run(() => submitOpenQuestionAnswers(payload))"
          @dismiss-open-question="(id) => run(() => dismissOpenQuestion(id))"
          @edit-comparison="compareOpen = true"
          @dismiss-comparison="activeComparison = null"
          @ask-comparison="askCompareInChat"
        />

        <Poe2EconomyPromptCard
          v-if="pendingEconomyPrompt"
          :prompt="pendingEconomyPrompt.prompt"
          :busy="busy"
          @confirm="(selection) => run(() => confirmEconomyPrompt(selection))"
          @cancel="cancelEconomyPrompt"
        />

        <UpdateBanner
          v-if="showUpdateBanner && updaterStatus?.available"
          :version="updaterStatus.available.version"
          @update="settingsDialog?.open('updates')"
          @dismiss="dismissUpdateBanner"
        />

        <MessageComposer
          ref="composer"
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
          :active-provider="activeProvider"
          :provider-starting="providerStarting"
          :provider="provider"
          :opencode-go="opencodeGo"
          :model="model"
          :provider-busy="providerBusy"
          :poe2-compare-enabled="isPoe2Campaign"
          :poe2-compare-open="compareOpen"
          @capture="handleCameraClick"
          @toggle-compare="togglePoe2Compare"
          @paste-image="pasteClipboardImage"
          @preview="previewDialog?.openPreview($event)"
          @remove="(id) => run(() => removeAttachment(id))"
          @save="run(saveDraftWithNotice)"
          @submit-local="run(() => submitMessage(false))"
          @send="run(() => submitMessage(true))"
          @execute-command="executeChatCommand"
          @select-provider="chooseProvider"
          @select-provider-model="chooseProviderModel"
          @refresh-models="run(refreshModels)"
          @configure-provider="configureProvider"
        />
      </section>
    </template>

    <Transition name="onboarding-exit">
      <OnboardingFlow
        v-if="onboardingActive"
        :desktop="desktop"
        :active-provider="activeProvider"
        :provider="provider"
        :opencode-go="opencodeGo"
        :catalog="catalog"
        :create-campaign="createCampaign"
        @refresh-provider="refreshProvider"
        @locale-changed="handleLocaleChanged"
      />
    </Transition>

    <!-- Modals -->
    <CreateCampaignDialog v-if="catalog.length" :catalog="catalog" ref="createCampaignDialog" :create="createCampaign" />
    <CampaignMemoryDialog
      :catalog="catalog"
      ref="memoryDialog"
      :campaign="activeCampaign"
      :configuration="workspace?.configuration"
      :memory="workspace?.memory"
      :busy="busy"
      @resolve-confirmation="(id, ok, edited) => run(() => resolveConfirmation(id, ok, edited))"
      @resolve-open-question="(id) => run(() => dismissOpenQuestion(id))"
      @correct-memory="(input) => run(() => correctMemory(input))"
      @update-configuration="(input) => run(() => updateConfiguration(input))"
      @branch-from-save="(input) => run(() => branchFromSave(input))"
    />
    <OverlaySettingsDialog
      ref="settingsDialog"
      :info="info"
      :desktop="desktop"
      :active-provider="activeProvider"
      :provider="provider"
      :opencode-go="opencodeGo"
      :provider-busy="providerBusy"
      :platform="platform"
      :knowledge="knowledge"
      :updater-status="updaterStatus"
      :updater-progress="updaterProgress"
      :model="model"
      @update:model="(value) => run(() => selectModel(value))"
      @refresh-platform="refreshPlatform"
      @refresh-provider="refreshProvider"
      @refresh-knowledge="refreshKnowledge"
      @check-updates="void checkForUpdates()"
      @install-update="void installUpdate()"
      @save-updater-preferences="(prefs) => void saveUpdaterPreferences(prefs)"
      @locale-changed="handleLocaleChanged"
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

.onboarding-exit-leave-active {
  transition: opacity 260ms cubic-bezier(0.22, 1, 0.36, 1), transform 260ms cubic-bezier(0.22, 1, 0.36, 1);
}

.onboarding-exit-leave-to {
  opacity: 0;
  transform: scale(0.98);
}

@media (prefers-reduced-motion: reduce) {
  .onboarding-exit-leave-active {
    transition: none;
  }

  .onboarding-exit-leave-to {
    transform: none;
  }
}
</style>
