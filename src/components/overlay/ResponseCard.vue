<script setup lang="ts">
import { computed, watch } from "vue";
import { useI18n } from "../../i18n";
import {
  formatConfirmationReason,
  type LocalMessage,
  type PendingConfirmationView,
} from "../../lib/campaigns";
import { useAnimatedResponseText } from "../../composables/useAnimatedResponseText";
import { useStreamingScroll } from "../../composables/useStreamingScroll";
import MarkdownContent from "../markdown/MarkdownContent.vue";
import OverlayIcons from "./OverlayIcons.vue";
import Poe2CompareSnapshot from "./Poe2CompareSnapshot.vue";
import ReasoningDisclosure from "./ReasoningDisclosure.vue";
import { analysisActive, analysisStatusLabel, analysisThinking } from "../../lib/analysis";
import {
  formatComparisonChatNotes,
  type EquipmentComparisonReport,
} from "../../lib/poe2Compare";

interface Props {
  chatTitle?: string;
  hasHistory: boolean;
  firstCampaign: boolean;
  desktop: boolean;
  busy: boolean;
  error: string;
  notice: string;
  message: LocalMessage | null;
  pendingSendStartedAt: number | null;
  analysisStartedAt: number | null;
  pendingConfirmations?: PendingConfirmationView[];
  comparison?: EquipmentComparisonReport | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  expand: [];
  dismiss: [];
  cancel: [message: LocalMessage];
  createCampaign: [];
  resolveConfirmation: [confirmationId: string, confirm: boolean];
  editComparison: [];
  dismissComparison: [];
  askComparison: [summary: string];
}>();
const { t } = useI18n();

const messageConfirmations = computed(() => {
  const id = props.message?.id;
  if (!id) return [];

  const list = props.pendingConfirmations ?? [];

  return list.filter((item) => item.messageId === id);
});

const { displayedText } = useAnimatedResponseText(() => props.message);
const responseBodyEl = useStreamingScroll(() => props.message, () => displayedText.value);
const activeAnalysisMessage = computed(() => {
  if (analysisActive(props.message?.analysis ?? null)) return props.message;

  return null;
});

const thinking = computed(() => analysisThinking(props.message?.analysis ?? null));

const comparisonChatNotes = computed(() => {
  if (!props.comparison) return "";

  return formatComparisonChatNotes(props.comparison);
});

watch(() => props.message?.id, () => {
  if (responseBodyEl.value) responseBodyEl.value.scrollTop = 0;
}, { flush: "post" });

const cardStatusBadge = computed(() => {
  const analysis = props.message?.analysis;
  if (!analysis || props.pendingSendStartedAt !== null) return "";

  if (analysis.status === "completed") return analysis.model || analysisStatusLabel("completed");

  return analysisStatusLabel(analysis.status);
});

const cardCautionNote = computed(() => {
  const analysis = props.message?.analysis;
  if (!analysis || analysis.status === "completed") return "";

  if (analysis.text && (analysis.status === "cancelled" || analysis.status === "failed")) {
    return t("overlay.response.partialDetail", {
      detail: analysis.detail || analysisStatusLabel(analysis.status),
    });
  }

  if (analysis.detail && (analysis.status === "cancelled" || analysis.status === "failed")) {
    return analysis.detail;
  }

  return "";
});
</script>

<template>
  <article class="glass-panel response-card" aria-live="polite">
    <header class="response-card-head">
      <div class="response-card-identity">
        <span
          class="card-dot"
          :class="{ isError: !!error }"
          aria-hidden="true"
        ></span>
        <span class="response-card-title">
          Coplayer<template v-if="chatTitle !== undefined"> · {{ chatTitle }}</template>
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
          @click="emit('cancel', activeAnalysisMessage)"
        >
          {{ t("common.cancel") }}
        </button>

        <button
          v-if="error"
          type="button"
          class="icon-action small"
          :aria-label="t('overlay.history.dismissError')"
          @click="emit('dismiss')"
        >
          <OverlayIcons name="close" :size="14" />
        </button>
        <button
          v-else-if="notice"
          type="button"
          class="icon-action small"
          :aria-label="t('overlay.history.dismissNotice')"
          @click="emit('dismiss')"
        >
          <OverlayIcons name="close" :size="14" />
        </button>

        <button
          v-if="hasHistory"
          type="button"
          class="icon-action small"
          :aria-label="t('overlay.response.expandAria')"
          :title="t('overlay.response.expandTitle')"
          @click="emit('expand')"
        >
          <OverlayIcons name="expand" :size="14" />
        </button>
      </div>
    </header>

    <div
      v-if="error || notice"
      class="response-card-banner"
      :class="{ isError: !!error, hasBody: !!message?.analysis }"
    >
      <p v-if="error" role="alert" class="response-card-alert">{{ error }}</p>
      <p v-else role="status" class="response-card-notice">{{ notice }}</p>
    </div>
    <ReasoningDisclosure
      v-if="pendingSendStartedAt !== null"
      :started-at="pendingSendStartedAt"
      thinking
    />
    <template v-else-if="message?.analysis || comparison">
      <p
        v-if="message?.analysis?.retrievalDetail?.trim()"
        class="retrieval-note"
        :class="{ attached: message.analysis.retrievalStatus === 'attached' }"
      >
        <span class="retrieval-dot" aria-hidden="true"></span>
        <span>{{ message.analysis.retrievalDetail }}</span>
      </p>
      <div ref="responseBodyEl" class="response-card-body">
        <ReasoningDisclosure
          v-if="message?.analysis"
          :key="message.id"
          :reasoning="message.analysis.reasoning"
          :thinking="thinking"
          :started-at="analysisStartedAt"
        />
        <Poe2CompareSnapshot v-if="comparison" :report="comparison" />
        <MarkdownContent
          v-if="displayedText.trim()"
          :source="displayedText"
        />
        <MarkdownContent
          v-else-if="comparisonChatNotes"
          :source="comparisonChatNotes"
        />
        <p
          v-else-if="message?.analysis && !thinking && !message.analysis.reasoning?.trim()"
          class="response-card-pending"
        >
          {{ analysisStatusLabel(message.analysis.status) }} · {{ message.analysis.model }}
        </p>
      </div>
      <div v-if="comparison" class="comparison-inline-actions">
        <button type="button" class="mini-ghost" @click="emit('editComparison')">
          {{ t("poe2.compare.editBtn") }}
        </button>
        <button
          type="button"
          class="mini-primary"
          :disabled="busy"
          @click="emit('askComparison', comparison.chatSummary)"
        >
          {{ t("poe2.compare.askInChat") }}
        </button>
        <button
          type="button"
          class="icon-action small"
          :aria-label="t('poe2.compare.closeAria')"
          @click="emit('dismissComparison')"
        >
          <OverlayIcons name="close" :size="13" />
        </button>
      </div>
      <p v-if="cardCautionNote" class="response-card-caution">
        <span class="caution-dot" aria-hidden="true"></span>
        <span>{{ cardCautionNote }}</span>
      </p>
      <ul
        v-if="messageConfirmations.length"
        class="card-confirmations"
        :aria-label="t('overlay.response.pendingConfirmationsAria')"
      >
        <li v-for="item in messageConfirmations" :key="item.id" class="card-confirm-row">
          <div class="card-confirm-text">
            <strong>{{ item.label }}: {{ item.displayValue }}</strong>
            <span>{{ formatConfirmationReason(item.reason) }}</span>
          </div>
          <div class="card-confirm-actions">
            <button
              type="button"
              class="mini-confirm"
              :disabled="busy"
              @click="emit('resolveConfirmation', item.id, true)"
            >
              {{ t("common.confirm") }}
            </button>
            <button
              type="button"
              class="mini-dismiss"
              :disabled="busy"
              @click="emit('resolveConfirmation', item.id, false)"
            >
              {{ t("common.dismiss") }}
            </button>
          </div>
        </li>
      </ul>
    </template>
    <div v-else-if="!error && !notice && !desktop" class="response-card-onboarding">
      <p class="response-card-notice">
        {{ t("overlay.response.webPreviewNote") }}
      </p>
    </div>
    <div
      v-else-if="!error && !notice && firstCampaign"
      class="response-card-onboarding"
    >
      <p class="response-card-notice">
        {{ t("overlay.response.firstCampaignNote") }}
      </p>
      <button type="button" class="mini-primary" @click="emit('createCampaign')">
        {{ t("overlay.panel.campaign.createPrompt") }}
      </button>
    </div>
  </article>
</template>

<style scoped>
/* Compact Response Card (PR #23) */
.response-card {
  border-radius: 16px;
  padding: 12px 14px;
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
.comparison-inline-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 2px;
}
.comparison-inline-actions .icon-action {
  margin-left: auto;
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
.retrieval-note {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 5px 9px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.04);
  font-size: 11px;
  color: #b7c6ce;
}
.retrieval-note.attached {
  border-color: rgba(56, 189, 248, 0.3);
  background: rgba(45, 168, 255, 0.08);
  color: #bae6fd;
}
.retrieval-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #94a3b8;
  flex-shrink: 0;
}
.retrieval-note.attached .retrieval-dot {
  background: #38bdf8;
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
.response-card-onboarding {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.card-confirmations {
  list-style: none;
  margin: 4px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.card-confirm-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  padding: 7px 10px;
  border-radius: 10px;
  border: 1px solid rgba(245, 158, 11, 0.4);
  background: rgba(245, 158, 11, 0.1);
}
.card-confirm-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12px;
}
.card-confirm-text span {
  font-size: 11px;
  color: #fde68a;
}
.card-confirm-actions {
  display: flex;
  gap: 6px;
}
.mini-confirm,
.mini-dismiss {
  padding: 4px 9px;
  border-radius: 999px;
  font-size: 11px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
}
.mini-confirm {
  border-color: rgba(56, 189, 248, 0.55);
  color: #7dd3fc;
}
</style>
