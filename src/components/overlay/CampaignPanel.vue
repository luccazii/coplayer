<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "../../i18n";
import { isLatestGameVersion } from "../../lib/games";
import type { Campaign, CampaignMemoryView, Configuration } from "../../lib/campaigns";
import type {
  ActiveProviderKind,
  OpenCodeGoStatus,
  ProviderStatus,
} from "../../lib/provider";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  desktop: boolean;
  busy: boolean;
  campaigns: Campaign[];
  activeCampaign: Campaign | null;
  configuration?: Configuration | null;
  memory?: CampaignMemoryView | null;
  captureStatusReady: boolean;
  captureStatusLabel: string;
  cameraTooltip: string;
  activeProvider?: ActiveProviderKind;
  provider: ProviderStatus | null;
  opencodeGo?: OpenCodeGoStatus | null;
  activeModelName: string;
}

const props = defineProps<Props>();
const open = defineModel<boolean>("open", { required: true });
const menuOpen = defineModel<boolean>("menuOpen", { required: true });
const emit = defineEmits<{
  createCampaign: [];
  selectCampaign: [id: string];
  openSettings: [];
  openMemory: [];
  editConfiguration: [];
}>();
const { t } = useI18n();

const gameSubtitle = computed(() => {
  const title = props.activeCampaign?.game.displayName ?? "";
  const version = props.configuration?.gameVersion;
  if (!version) return title;

  const formatted = isLatestGameVersion(version) ? t("campaigns.version.latestLabel") : version;

  return [title, formatted].join(" · ");
});
const multipleGames = computed(() => new Set(
  props.campaigns.map(({ game }) => game.gameId ?? game.displayName),
).size > 1);

const summary = computed(() => props.memory?.summary ?? null);
const compactIndicators = computed(() => summary.value?.knownSituation.slice(0, 4) ?? []);
const pendingCount = computed(() => props.memory?.pendingConfirmations.length ?? 0);
const isOpenCode = computed(() => props.activeProvider === "opencode_go");
const providerStarting = computed(() =>
  isOpenCode.value ? props.opencodeGo?.state === "loading" : props.provider?.runtime === "starting",
);
const providerFailed = computed(() =>
  isOpenCode.value ? props.opencodeGo?.state === "failed" : props.provider?.runtime === "failed",
);
const providerAuthenticated = computed(() =>
  isOpenCode.value ? !!props.opencodeGo?.authenticated : !!props.provider?.authenticated,
);
const providerTooltip = computed(() => {
  if (isOpenCode.value) {
    return props.opencodeGo?.message || t("overlay.panel.campaign.configureOpencodeTooltip");
  }

  return props.provider?.message || t("overlay.panel.campaign.connectChatgptTooltip");
});
const providerLabel = computed(() => {
  if (isOpenCode.value) {
    if (providerStarting.value) return t("common.loading");

    if (providerFailed.value) return t("overlay.panel.campaign.providerFailed");

    if (providerAuthenticated.value) return props.activeModelName;

    return t("overlay.panel.campaign.configureOpencode");
  }

  if (providerStarting.value) return t("common.connecting");

  if (providerFailed.value) return t("overlay.panel.campaign.providerFailed");

  if (providerAuthenticated.value) return props.activeModelName;

  return t("overlay.panel.campaign.connectSubscription");
});
const hasAnyFacts = computed(() => {
  const s = summary.value;
  if (!s) return false;

  return (
    !!s.country ||
    !!s.inGameDate ||
    !!s.mainObjective ||
    s.priorities.length > 0 ||
    s.knownSituation.length > 0 ||
    s.decisions.length > 0 ||
    s.openQuestions.length > 0
  );
});

function toggleCampaignMenu() {
  if (!props.activeCampaign) return emit("createCampaign");

  menuOpen.value = !menuOpen.value;
}

function formatIndex(index: number): string {
  return String(index + 1).padStart(2, "0");
}
</script>

<template>
  <aside
    v-if="open"
    class="glass-panel right-panel"
    :aria-label="t('overlay.panel.campaign.aria')"
  >
    <button
      type="button"
      class="edge-key edge-left"
      :aria-label="t('overlay.panel.campaign.collapseAria')"
      :title="t('overlay.panel.campaign.toggleTitle')"
      @click="open = false"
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
          :aria-expanded="menuOpen"
          @click="toggleCampaignMenu"
        >
          <span class="campaign-dot" aria-hidden="true"></span>
          <span class="campaign-name">{{ activeCampaign?.name ?? t("overlay.panel.campaign.createPrompt") }}</span>
          <OverlayIcons name="chevron" :size="14" class="chevron-icon" />
        </button>
        <span class="game-subtitle">
          {{ gameSubtitle }}
        </span>
      </div>

      <button
        type="button"
        class="icon-action"
        :aria-label="t('overlay.panel.campaign.settingsAria')"
        :title="t('overlay.panel.campaign.settingsTitle')"
        @click="emit('openSettings')"
      >
        <OverlayIcons name="gear" :size="16" />
      </button>
    </div>

    <div
      v-if="menuOpen"
      class="campaign-dropdown"
      role="region"
      :aria-label="t('overlay.panel.campaign.selectAria')"
    >
      <ul class="campaign-options" role="list">
        <li v-for="item in campaigns" :key="item.id">
          <button
            type="button"
            class="campaign-option"
            :class="{ selected: item.id === activeCampaign?.id }"
            @click="emit('selectCampaign', item.id)"
          >
            <span>{{ item.name }}<template v-if="multipleGames"> · {{ item.game.displayName }}</template></span>
            <OverlayIcons v-if="item.id === activeCampaign?.id" name="check" :size="13" />
          </button>
        </li>
      </ul>
      <button
        type="button"
        class="new-campaign-option"
        @click="emit('createCampaign')"
      >
        <OverlayIcons name="plus" :size="14" />
        <span>{{ t("overlay.panel.campaign.newCampaign") }}</span>
      </button>
    </div>

    <div v-if="configuration" class="config-body">
      <div v-if="activeCampaign?.game.dlcPolicy !== 'unsupported'" class="config-block">
        <p class="section-label">{{ t("overlay.panel.campaign.activeDlcs") }}</p>
        <ol v-if="configuration.activeDlcs.length" class="dlc-items">
          <li v-for="(dlc, index) in configuration.activeDlcs" :key="dlc">
            <span class="dlc-idx">{{ formatIndex(index) }}</span>
            <span class="dlc-text">{{ dlc }}</span>
          </li>
        </ol>
        <p v-else-if="configuration.noDlcsConfirmed" class="config-muted">
          {{ t("overlay.panel.campaign.noDlcsConfirmed") }}
        </p>
        <p v-else class="config-muted">{{ t("overlay.panel.campaign.noDlcs") }}</p>
      </div>

      <p v-if="configuration.gameVersion || configuration.activeDlcs.length || configuration.dlcsConfirmed" class="origin-note">
        {{ t("overlay.panel.campaign.originPlayer") }}
      </p>

      <div class="memory-compact">
        <div class="memory-compact-head">
          <p class="section-label">{{ t("overlay.panel.campaign.memoryHeading") }}</p>
          <span v-if="pendingCount" class="pending-pill">
            {{ t("overlay.panel.campaign.pendingCount", { count: pendingCount }) }}
          </span>
        </div>

        <template v-if="hasAnyFacts && summary">
          <p v-if="summary.country || summary.inGameDate" class="memory-line">
            <strong v-if="summary.country">{{ activeCampaign?.game.entityLabel }}: {{ summary.country.displayValue }}</strong>
            <template v-if="summary.inGameDate"><span v-if="summary.country"> · </span>{{ activeCampaign?.game.dateLabel }}: {{ summary.inGameDate.displayValue }}</template>
          </p>

          <div v-if="summary.mainObjective" class="memory-sub">
            <span class="memory-sub-label">{{ t("overlay.panel.campaign.mainObjective") }}</span>
            <p class="memory-line">{{ summary.mainObjective.displayValue }}</p>
          </div>

          <div v-if="summary.priorities.length" class="memory-sub">
            <span class="memory-sub-label">{{ t("overlay.panel.campaign.priorities") }}</span>
            <ol class="dlc-items">
              <li v-for="(prio, idx) in summary.priorities" :key="prio">
                <span class="dlc-idx">{{ formatIndex(idx) }}</span>
                <span class="dlc-text">{{ prio }}</span>
              </li>
            </ol>
          </div>

          <div v-if="compactIndicators.length" class="memory-sub">
            <span class="memory-sub-label">{{ t("overlay.panel.campaign.knownSituation") }}</span>
            <ul class="indicator-list">
              <li v-for="ind in compactIndicators" :key="ind.id" class="indicator-row">
                <span class="ind-label">{{ ind.label }}</span>
                <span class="ind-val">
                  {{ ind.displayValue }}
                  <span v-if="ind.provenance.sourceKind === 'correction'" class="ind-tag">
                    {{ t("overlay.panel.campaign.tagCorrected") }}
                  </span>
                  <span v-else-if="ind.provenance.needsReevaluation" class="ind-tag warn">
                    {{ t("overlay.panel.campaign.tagReevaluate") }}
                  </span>
                </span>
              </li>
            </ul>
          </div>

          <div v-if="summary.openQuestions.length" class="memory-sub">
            <span class="memory-sub-label">{{ t("overlay.panel.campaign.openQuestions") }}</span>
            <ul class="indicator-list">
              <li v-for="q in summary.openQuestions.slice(0, 3)" :key="q.id" class="indicator-row">
                <span class="ind-label">{{ q.label }}</span>
                <span v-if="q.displayValue && q.displayValue !== q.label" class="ind-val">
                  {{ q.displayValue }}
                </span>
              </li>
            </ul>
          </div>
        </template>
        <p v-else class="config-muted">{{ t("overlay.panel.campaign.noFacts") }}</p>

        <div class="memory-actions">
          <button
            type="button"
            class="memory-link-btn"
            :disabled="busy || !desktop"
            @click="emit('openMemory')"
          >
            {{ t("overlay.panel.campaign.viewMemory") }}
          </button>
          <button
            type="button"
            class="memory-link-btn subtle"
            :disabled="busy || !desktop"
            @click="emit('editConfiguration')"
          >
            {{ t("overlay.panel.campaign.versionDlcs") }}
          </button>
        </div>
      </div>
    </div>
    <div v-else class="config-body">
      <p v-if="desktop" class="config-muted">{{ t("overlay.panel.campaign.firstCampaignHint") }}</p>
      <p v-else class="config-muted">{{ t("overlay.panel.campaign.webHint") }}</p>
      <button
        v-if="desktop"
        type="button"
        class="mini-primary full-btn"
        @click="emit('createCampaign')"
      >
        {{ t("overlay.panel.campaign.newCampaign") }}
      </button>
    </div>

    <div class="panel-divider"></div>

    <div class="status-links">
      <button
        type="button"
        class="status-link"
        :title="cameraTooltip"
        @click="emit('openSettings')"
      >
        <span class="status-dot" :class="{ ok: captureStatusReady }"></span>
        <span class="status-text">{{ captureStatusLabel }}</span>
      </button>
      <button
        type="button"
        class="status-link"
        :title="providerTooltip"
        @click="emit('openSettings')"
      >
        <span
          class="status-dot"
          :class="{ ok: providerAuthenticated, connecting: providerStarting, failed: providerFailed }"
        ></span>
        <span class="status-text">{{ providerLabel }}</span>
      </button>
    </div>
  </aside>

  <button
    v-else
    type="button"
    class="collapsed-tab tab-right"
    :aria-label="t('overlay.panel.campaign.openAria')"
    :title="t('overlay.panel.campaign.openAria')"
    @click="open = true"
  >
    <span>F2</span>
    <span class="led-bar" aria-hidden="true"></span>
  </button>
</template>

<style scoped>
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
.campaign-option span, .game-subtitle { overflow-wrap: anywhere; }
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

.full-btn {
  width: 100%;
}
.memory-compact {
  margin-top: 4px;
  padding-top: 10px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.memory-compact-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
.memory-compact-head .section-label {
  margin: 0;
}
.pending-pill {
  padding: 2px 7px;
  border-radius: 999px;
  background: rgba(245, 158, 11, 0.16);
  border: 1px solid rgba(245, 158, 11, 0.45);
  color: #fde68a;
  font-size: 10px;
}
.memory-sub {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.memory-sub-label {
  font-size: 10px;
  color: #7c929e;
  text-transform: uppercase;
  letter-spacing: 0.6px;
}
.memory-line {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
  color: #e2eaee;
}
.indicator-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.indicator-row {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 8px;
  font-size: 12px;
}
.ind-label {
  color: #9fb0b8;
}
.ind-val {
  color: #f1f5f7;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.ind-tag {
  margin-left: 4px;
  padding: 1px 5px;
  border-radius: 6px;
  font-size: 9px;
  background: rgba(45, 168, 255, 0.18);
  color: #7dd3fc;
}
.ind-tag.warn {
  background: rgba(245, 158, 11, 0.18);
  color: #fde68a;
}
.memory-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 2px;
}
.memory-link-btn {
  padding: 5px 9px;
  border-radius: 8px;
  border: 1px solid rgba(56, 189, 248, 0.4);
  background: rgba(45, 168, 255, 0.12);
  color: #bae6fd;
  font-size: 11px;
}
.memory-link-btn:hover:not(:disabled) {
  background: rgba(45, 168, 255, 0.22);
}
.memory-link-btn.subtle {
  border-color: rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #cbd5dc;
}
</style>
