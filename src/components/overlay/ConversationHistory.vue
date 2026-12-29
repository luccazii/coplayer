<script setup lang="ts">
import { watch } from "vue";
import { useI18n, type MessageKey } from "../../i18n";
import type { Attachment } from "../../lib/attachments";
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

const authorKeys: Record<NonNullable<LocalMessage["externalAuthor"]>, MessageKey> = {
  codex: "overlay.history.author.codex",
  chatgpt: "overlay.history.author.chatgpt",
  claude: "overlay.history.author.claude",
  player: "overlay.history.author.player",
  other: "overlay.history.author.other",
};
const kindKeys: Record<NonNullable<LocalMessage["externalKind"]>, MessageKey> = {
  note: "overlay.history.kind.note",
  summary: "overlay.history.kind.summary",
  answer: "overlay.history.kind.answer",
  question: "overlay.history.kind.question",
};
const { t } = useI18n();

interface Props {
  campaignName?: string;
  chatId: string;
  chatTitle: string;
  messages: LocalMessage[];
  pendingConfirmations?: PendingConfirmationView[];
  featuredMessage: LocalMessage | null;
  pendingSendStartedAt: number | null;
  analysisStartedAt: number | null;
  historyMessageId: string;
  historyImages: Attachment[];
  busy: boolean;
  canSend: boolean;
  error: string;
  notice: string;
  comparison?: EquipmentComparisonReport | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  collapse: [];
  dismiss: [];
  toggleAttachments: [messageId: string];
  sendSaved: [message: LocalMessage];
  preview: [image: Attachment];
  cancel: [message: LocalMessage];
  resolveConfirmation: [confirmationId: string, confirm: boolean];
}>();

function confirmationsForMessage(messageId: string): PendingConfirmationView[] {
  const list = props.pendingConfirmations ?? [];

  return list.filter((item) => item.messageId === messageId);
}

const { displayedText: featuredDisplayedText } = useAnimatedResponseText(
  () => props.featuredMessage,
);
const threadListEl = useStreamingScroll(
  () => props.featuredMessage,
  () => featuredDisplayedText.value,
);

function messageResponseText(message: LocalMessage): string {
  if (props.featuredMessage && message.id === props.featuredMessage.id) {
    return featuredDisplayedText.value;
  }

  return message.analysis?.text ?? "";
}
watch(
  [threadListEl, () => props.chatId, () => props.messages.length],
  ([list]) => {
    if (list) list.scrollTop = list.scrollHeight;
  },
  { flush: "post" },
);
</script>

<template>
  <div class="glass-panel thread-drawer">
    <div class="thread-header">
      <div class="thread-title-group">
        <span class="card-dot" aria-hidden="true"></span>
        <div>
          <p class="thread-kicker">{{ campaignName }}</p>
          <h3>{{ chatTitle }}</h3>
        </div>
      </div>
      <button
        type="button"
        class="icon-action"
        :aria-label="t('overlay.history.collapseAria')"
        :title="t('overlay.history.collapseTitle')"
        @click="emit('collapse')"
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
        :aria-label="error ? t('overlay.history.dismissError') : t('overlay.history.dismissNotice')"
        @click="emit('dismiss')"
      >
        <OverlayIcons name="close" :size="14" />
      </button>
    </div>

    <ol v-if="messages.length" ref="threadListEl" class="thread-list">
      <li v-for="message in messages" :key="message.id" class="thread-item">
        <div class="user-turn">
          <span v-if="message.externalAuthor && message.externalKind" class="muted-tag">
            {{
              t("overlay.history.externalTag", {
                kind: t(kindKeys[message.externalKind]),
                author: t(authorKeys[message.externalAuthor]),
              })
            }}
          </span>
          <p class="turn-text">{{ message.text || t("overlay.history.messageWithCaptures") }}</p>
          <div class="turn-meta">
            <span v-if="!message.analysis && !message.externalAuthor" class="muted-tag">
              {{ t("overlay.history.localOnly") }}
            </span>
            <button
              v-if="message.attachmentCount"
              type="button"
              class="inline-link"
              :disabled="busy"
              @click="emit('toggleAttachments', message.id)"
            >
              <OverlayIcons name="image" :size="13" />
              <span>
                {{
                  historyMessageId === message.id
                    ? t("overlay.history.hideAttachments")
                    : t("overlay.history.viewAttachments", { count: message.attachmentCount })
                }}
              </span>
            </button>
            <button
              v-if="!message.analysis && canSend"
              type="button"
              class="inline-link accent"
              :disabled="busy"
              @click="emit('sendSaved', message)"
            >
              {{ t("overlay.history.sendToProvider") }}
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
                @click="emit('preview', image)"
              >
                <img :src="image.previewDataUrl" :alt="image.name" />
              </button>
              <p v-else role="alert" class="missing-file">{{ t("overlay.history.missingFile") }}</p>
              <figcaption>{{ image.name }}</figcaption>
            </figure>
          </div>
        </div>

        <div v-if="message.analysis" class="assistant-turn">
          <div class="analysis-meta">
            <span class="analysis-status" :data-status="message.analysis.status">
              {{ analysisStatusLabel(message.analysis.status) }}
            </span>
            <span>{{ message.analysis.model }}</span>
            <span v-if="message.analysis.detail">· {{ message.analysis.detail }}</span>
            <button
              v-if="analysisActive(message.analysis)"
              type="button"
              class="cancel-chip"
              :disabled="busy || message.analysis.status === 'cancelling'"
              @click="emit('cancel', message)"
            >
              {{ t("common.cancel") }}
            </button>
          </div>
          <p
            v-if="message.analysis.retrievalDetail?.trim()"
            class="retrieval-meta"
            :class="{ attached: message.analysis.retrievalStatus === 'attached' }"
          >
            {{ message.analysis.retrievalDetail }}
          </p>
          <p
            v-if="message.analysis.text && message.analysis.status !== 'completed'"
            class="partial-tag"
          >
            {{ t("overlay.history.partialReply") }}
          </p>
          <ReasoningDisclosure
            v-if="message.analysis.reasoning?.trim() || analysisThinking(message.analysis)"
            :reasoning="message.analysis.reasoning"
            :thinking="analysisThinking(message.analysis)"
            :started-at="message.id === featuredMessage?.id ? analysisStartedAt : null"
          />
          <Poe2CompareSnapshot
            v-if="comparison && message.id === featuredMessage?.id"
            :report="comparison"
          />
          <MarkdownContent
            v-if="messageResponseText(message).trim()"
            class="assistant-body"
            :source="messageResponseText(message)"
          />

          <ul
            v-if="confirmationsForMessage(message.id).length"
            class="inline-confirmations"
            :aria-label="t('overlay.history.pendingConfirmationsAria')"
          >
            <li
              v-for="item in confirmationsForMessage(message.id)"
              :key="item.id"
              class="inline-confirm-card"
            >
              <div class="confirm-copy">
                <strong>{{ item.label }}: {{ item.displayValue }}</strong>
                <span class="confirm-reason">{{ formatConfirmationReason(item.reason) }}</span>
              </div>
              <div class="confirm-buttons">
                <button
                  type="button"
                  class="inline-link accent"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, true)"
                >
                  {{ t("common.confirm") }}
                </button>
                <button
                  type="button"
                  class="inline-link"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, false)"
                >
                  {{ t("common.dismiss") }}
                </button>
              </div>
            </li>
          </ul>
        </div>
      </li>
      <li v-if="comparison && !featuredMessage?.analysis" class="thread-item">
        <div class="assistant-turn">
          <Poe2CompareSnapshot :report="comparison" />
          <MarkdownContent
            v-if="formatComparisonChatNotes(comparison)"
            class="assistant-body"
            :source="formatComparisonChatNotes(comparison)"
          />
        </div>
      </li>
    </ol>
    <p v-else-if="pendingSendStartedAt === null" class="panel-empty">{{ t("overlay.history.empty") }}</p>
    <ReasoningDisclosure
      v-if="pendingSendStartedAt !== null"
      class="thread-pending-send"
      :started-at="pendingSendStartedAt"
      thinking
    />
  </div>
</template>

<style scoped>
/* Expandable Thread Drawer */
.thread-drawer {
  border-radius: 16px;
  display: flex;
  flex-direction: column;
  max-height: min(64vh, 580px);
  padding: 14px 16px;
  user-select: text;
}
.thread-pending-send {
  margin: 8px 0 0;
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
.retrieval-meta {
  margin: 0 0 6px;
  font-size: 11px;
  color: #9fb0b8;
}
.retrieval-meta.attached {
  color: #7dd3fc;
}
.assistant-body {
  color: #e6eef2;
}
.inline-confirmations {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.inline-confirm-card {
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
.confirm-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12px;
}
.confirm-reason {
  font-size: 11px;
  color: #fde68a;
}
.confirm-buttons {
  display: flex;
  gap: 6px;
}
</style>
