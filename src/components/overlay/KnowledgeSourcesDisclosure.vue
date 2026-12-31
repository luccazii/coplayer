<script setup lang="ts">
import { computed } from "vue";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  ChatAnalysis,
  CitationStatus,
  KnowledgeSourceView,
  RetrievalOutcome,
} from "../../lib/campaigns";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  analysis: ChatAnalysis;
  variant?: "card" | "history";
}

const props = withDefaults(defineProps<Props>(), { variant: "card" });
const { t } = useI18n();

const kindKeys: Record<string, MessageKey> = {
  fact: "overlay.sources.kind.fact",
  note: "overlay.sources.kind.note",
  removal_notice: "overlay.sources.kind.removal_notice",
  wiki: "overlay.sources.kind.wiki",
};

const limitationKeys: Record<string, MessageKey> = {
  partial_export_only: "overlay.sources.limitation.partial_export_only",
  export_description_only: "overlay.sources.limitation.export_description_only",
  unverified_details: "overlay.sources.limitation.unverified_details",
  stale_dependencies: "overlay.sources.limitation.stale_dependencies",
  unverified_patch_applicability: "overlay.sources.limitation.unverified_patch_applicability",
  carried_from_earlier_patch: "overlay.sources.limitation.carried_from_earlier_patch",
  conditional_rule: "overlay.sources.limitation.conditional_rule",
  dlc_scoped: "overlay.sources.limitation.dlc_scoped",
  removed_in_patch: "overlay.sources.limitation.removed_in_patch",
  budget_truncated: "overlay.sources.limitation.budget_truncated",
};

function resolveOutcome(analysis: ChatAnalysis): RetrievalOutcome {
  if (analysis.retrievalOutcome) return analysis.retrievalOutcome;

  if (analysis.retrievalStatus === "attached") return "attached";

  if (analysis.retrievalStatus === "fallback") return "unavailable";

  if (analysis.retrievalStatus === "disabled") return "disabled";

  return "not_used";
}

function resolveCitationStatus(analysis: ChatAnalysis): CitationStatus {
  if (analysis.citationStatus) return analysis.citationStatus;

  return "not_applicable";
}

function resolveStatusLabel(
  outcome: RetrievalOutcome,
  citationStatus: CitationStatus,
  citedCount: number,
): string {
  if (outcome === "no_results") return t("overlay.sources.status.noResults");

  if (outcome === "unavailable") return t("overlay.sources.status.unavailable");

  if (outcome !== "attached") return "";

  if (citationStatus === "verified" && citedCount > 0) return t("overlay.sources.status.verified");

  if (citationStatus === "unverified") return t("overlay.sources.status.unverified");

  if (citationStatus === "none_cited") return t("overlay.sources.status.noneCited");

  return t("overlay.sources.status.pending");
}

function kindLabel(kind: string): string {
  const key = kindKeys[kind];
  if (!key) return kind;

  return t(key);
}

function limitationLabel(code: string): string {
  const key = limitationKeys[code];
  if (!key) return code;

  return t(key);
}

function patchText(source: KnowledgeSourceView): string {
  const patch = source.patch?.trim();
  if (!patch) return t("overlay.sources.patchUnverified");

  return t("overlay.sources.patchLabel", { patch });
}

const outcome = computed(() => resolveOutcome(props.analysis));
const citationStatus = computed(() => resolveCitationStatus(props.analysis));
const attachedSources = computed(() => props.analysis.retrievalSources ?? []);
const citedSources = computed(() => props.analysis.citedSources ?? []);
const isVerified = computed(
  () => citationStatus.value === "verified" && citedSources.value.length > 0,
);
const uncitedSources = computed(() => {
  if (!isVerified.value) return attachedSources.value;

  const citedIds = new Set(citedSources.value.map((source) => source.citationId));

  return attachedSources.value.filter((source) => !citedIds.has(source.citationId));
});
const detailText = computed(() => props.analysis.retrievalDetail?.trim() ?? "");
const statusLabel = computed(() =>
  resolveStatusLabel(outcome.value, citationStatus.value, citedSources.value.length),
);
const hasVisibleState = computed(() => !!statusLabel.value || !!detailText.value);
const hasExpandableSources = computed(
  () => citedSources.value.length > 0 || attachedSources.value.length > 0,
);
const attachedHeading = computed(() => {
  if (citationStatus.value === "pending") return t("overlay.sources.pendingHeading");

  return t("overlay.sources.attachedHeading");
});
const summaryCount = computed(() => {
  if (isVerified.value) return citedSources.value.length;

  return attachedSources.value.length;
});
function resolveBaseClass(variant: "card" | "history"): string {
  if (variant === "history") return "retrieval-meta";

  return "retrieval-note";
}

const containerClasses = computed(() => [
  "knowledge-sources",
  resolveBaseClass(props.variant),
  {
    attached: outcome.value === "attached",
    verified: isVerified.value,
    warning: outcome.value === "unavailable" || citationStatus.value === "unverified",
  },
]);
</script>

<template>
  <details
    v-if="hasVisibleState && hasExpandableSources"
    :class="containerClasses"
  >
    <summary class="sources-summary">
      <span class="retrieval-dot" aria-hidden="true"></span>
      <span class="sources-copy">
        <span v-if="statusLabel" class="sources-status">{{ statusLabel }}</span>
        <span v-if="detailText" class="sources-detail">{{ detailText }}</span>
      </span>
      <span class="sources-count">{{ t("overlay.sources.expandHint", { count: summaryCount }) }}</span>
      <OverlayIcons class="sources-chevron" name="chevron" :size="13" />
    </summary>

    <div class="sources-body">
      <p class="sources-counts">
        {{
          t("overlay.sources.counts", {
            attached: attachedSources.length,
            cited: citedSources.length,
          })
        }}
      </p>

      <div v-if="citedSources.length" class="sources-group">
        <p class="sources-group-title">{{ t("overlay.sources.citedHeading") }}</p>
        <ul class="sources-list" role="list">
          <li v-for="source in citedSources" :key="source.citationId" class="source-item">
            <div class="source-head">
              <span class="source-kind">{{ kindLabel(source.kind) }}</span>
              <span class="source-label">{{ source.label }}</span>
            </div>
            <div class="source-meta">
              <span>{{ source.sourceLabel }}</span>
              <span>{{ patchText(source) }}</span>
              <code>{{ source.citationId }}</code>
              <code>{{ source.provenanceId }}</code>
            </div>
            <div v-if="source.limitations?.length" class="source-limitations">
              <span
                v-for="item in source.limitations"
                :key="item"
                class="limitation-tag"
              >
                {{ limitationLabel(item) }}
              </span>
            </div>
          </li>
        </ul>
      </div>

      <div v-if="uncitedSources.length" class="sources-group">
        <p class="sources-group-title">{{ attachedHeading }}</p>
        <ul class="sources-list" role="list">
          <li v-for="source in uncitedSources" :key="source.citationId" class="source-item">
            <div class="source-head">
              <span class="source-kind">{{ kindLabel(source.kind) }}</span>
              <span class="source-label">{{ source.label }}</span>
            </div>
            <div class="source-meta">
              <span>{{ source.sourceLabel }}</span>
              <span>{{ patchText(source) }}</span>
              <code>{{ source.citationId }}</code>
              <code>{{ source.provenanceId }}</code>
            </div>
            <div v-if="source.limitations?.length" class="source-limitations">
              <span
                v-for="item in source.limitations"
                :key="item"
                class="limitation-tag"
              >
                {{ limitationLabel(item) }}
              </span>
            </div>
          </li>
        </ul>
      </div>
    </div>
  </details>
  <div v-else-if="hasVisibleState" :class="containerClasses">
    <div class="sources-static">
      <span class="retrieval-dot" aria-hidden="true"></span>
      <span class="sources-copy">
        <span v-if="statusLabel" class="sources-status">{{ statusLabel }}</span>
        <span v-if="detailText" class="sources-detail">{{ detailText }}</span>
      </span>
    </div>
  </div>
</template>

<style scoped>
.knowledge-sources {
  margin: 0;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.04);
  font-size: 11px;
  color: #b7c6ce;
}
.retrieval-meta {
  margin-bottom: 6px;
}
.knowledge-sources.attached {
  border-color: rgba(56, 189, 248, 0.25);
  background: rgba(45, 168, 255, 0.06);
  color: #bae6fd;
}
.knowledge-sources.verified {
  border-color: rgba(52, 211, 153, 0.35);
  background: rgba(16, 185, 129, 0.08);
  color: #a7f3d0;
}
.knowledge-sources.warning {
  border-color: rgba(245, 158, 11, 0.3);
  background: rgba(245, 158, 11, 0.08);
  color: #fde68a;
}
.sources-summary,
.sources-static {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  padding: 5px 9px;
}
.sources-summary {
  cursor: pointer;
  list-style: none;
  user-select: none;
  border-radius: 7px;
}
.sources-summary::-webkit-details-marker {
  display: none;
}
.sources-summary:hover {
  background: rgba(255, 255, 255, 0.04);
}
.sources-summary:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: 2px;
}
.retrieval-dot {
  width: 6px;
  height: 6px;
  margin-top: 5px;
  border-radius: 50%;
  background: #94a3b8;
  flex-shrink: 0;
}
.knowledge-sources.attached .retrieval-dot {
  background: #38bdf8;
}
.knowledge-sources.verified .retrieval-dot {
  background: #34d399;
}
.knowledge-sources.warning .retrieval-dot {
  background: #f59e0b;
}
.sources-copy {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  margin-right: auto;
}
.sources-status {
  font-weight: 600;
}
.sources-detail {
  font-size: 10.5px;
  color: #b7c6ce;
}
.sources-count {
  white-space: nowrap;
  font-size: 10.5px;
  opacity: 0.9;
  flex-shrink: 0;
  padding-top: 1px;
}
.sources-chevron {
  flex-shrink: 0;
  margin-top: 1px;
}
details[open] > .sources-summary .sources-chevron {
  transform: rotate(180deg);
}
@media (prefers-reduced-motion: no-preference) {
  .sources-chevron {
    transition: transform 0.2s ease;
  }
}
.sources-body {
  padding: 6px 9px 8px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 180px;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.sources-counts {
  margin: 0;
  font-size: 10.5px;
  color: #cbd5dc;
}
.sources-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.sources-group-title {
  margin: 0;
  font-size: 10.5px;
  font-weight: 600;
  color: #e2edf4;
}
.sources-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.source-item {
  padding: 5px 7px;
  border-radius: 6px;
  background: rgba(0, 0, 0, 0.2);
  border: 1px solid rgba(255, 255, 255, 0.08);
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.source-head {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.source-kind {
  font-size: 10px;
  font-weight: 600;
  padding: 1px 5px;
  border-radius: 4px;
  background: rgba(255, 255, 255, 0.08);
  color: #e2edf4;
}
.source-label {
  font-weight: 600;
  color: #e6eef2;
}
.source-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  font-size: 10px;
  color: #9fb0b8;
}
.source-meta code {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 9.5px;
  padding: 0 4px;
  border-radius: 3px;
  background: rgba(255, 255, 255, 0.06);
  color: #cbd5dc;
}
.source-limitations {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.limitation-tag {
  font-size: 9.5px;
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid rgba(245, 158, 11, 0.35);
  background: rgba(245, 158, 11, 0.1);
  color: #fde68a;
}
</style>
