<script setup lang="ts">
import { computed, watch } from "vue";
import type { LocalMessage } from "../../lib/campaigns";
import { useStreamingScroll } from "../../composables/useStreamingScroll";
import MarkdownContent from "../markdown/MarkdownContent.vue";
import OverlayIcons from "./OverlayIcons.vue";
import { analysisActive, analysisLabels } from "../../lib/analysis";

interface Props {
  chatTitle?: string;
  hasHistory: boolean;
  firstCampaign: boolean;
  desktop: boolean;
  busy: boolean;
  error: string;
  notice: string;
  message: LocalMessage | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  expand: [];
  dismiss: [];
  cancel: [message: LocalMessage];
  createCampaign: [];
}>();

const responseBodyEl = useStreamingScroll(() => props.message);
const activeAnalysisMessage = computed(() => {
  if (analysisActive(props.message?.analysis ?? null)) return props.message;

  return null;
});

watch(() => props.message?.id, () => {
  if (responseBodyEl.value) responseBodyEl.value.scrollTop = 0;
}, { flush: "post" });

const cardStatusBadge = computed(() => {
  const analysis = props.message?.analysis;
  if (!analysis) return "";

  if (analysis.status === "completed") return analysis.model || "Concluída";

  return analysisLabels[analysis.status];
});

const cardCautionNote = computed(() => {
  const analysis = props.message?.analysis;
  if (!analysis || analysis.status === "completed") return "";

  if (analysis.text && (analysis.status === "cancelled" || analysis.status === "failed")) {
    return `Resposta parcial · ${analysis.detail || analysisLabels[analysis.status]}`;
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
          :class="{
            pulsing: !!activeAnalysisMessage,
            isError: !!error,
          }"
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
          Cancelar
        </button>

        <button
          v-if="error"
          type="button"
          class="icon-action small"
          aria-label="Dispensar erro"
          @click="emit('dismiss')"
        >
          <OverlayIcons name="close" :size="14" />
        </button>
        <button
          v-else-if="notice"
          type="button"
          class="icon-action small"
          aria-label="Dispensar aviso"
          @click="emit('dismiss')"
        >
          <OverlayIcons name="close" :size="14" />
        </button>

        <button
          v-if="hasHistory"
          type="button"
          class="icon-action small"
          aria-label="Expandir histórico da conversa"
          title="Expandir conversa completa"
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
    <template v-if="message?.analysis">
      <div ref="responseBodyEl" class="response-card-body">
        <MarkdownContent
          v-if="message.analysis.text.trim()"
          :source="message.analysis.text"
        />
        <p v-else class="response-card-pending">
          {{ analysisLabels[message.analysis.status] }} ·
          {{ message.analysis.model }}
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
      v-else-if="!error && !notice && firstCampaign"
      class="response-card-onboarding"
    >
      <p class="response-card-notice">
        Crie sua primeira campanha para iniciar conversas com contexto isolado.
      </p>
      <button type="button" class="mini-primary" @click="emit('createCampaign')">
        Criar campanha
      </button>
    </div>
  </article>
</template>

<style scoped>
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
.response-card-onboarding {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
</style>
