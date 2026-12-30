<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "../../i18n";
import {
  formatConfirmationReason,
  formatSourceKind,
  type BranchCampaignInput,
  type Campaign,
  type CampaignMemoryView,
  type Configuration,
  type CorrectMemoryInput,
  type MemoryRecordView,
  type UpdateCampaignConfiguration,
} from "../../lib/campaigns";
import { bindDialogLightDismiss } from "../../lib/dialog";
import {
  isAlwaysLatestGame,
  isLatestGameVersion,
  LATEST_GAME_VERSION,
  type GameCatalogEntry,
} from "../../lib/games";
import CampaignDlcs from "./CampaignDlcs.vue";
import GameVersionCombobox from "./GameVersionCombobox.vue";
import OverlayIcons from "../overlay/OverlayIcons.vue";

interface Props {
  catalog: GameCatalogEntry[];
  campaign: Campaign | null;
  configuration?: Configuration | null;
  memory?: CampaignMemoryView | null;
  busy: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  resolveConfirmation: [confirmationId: string, confirm: boolean, editedValue?: string];
  resolveOpenQuestion: [questionId: string];
  correctMemory: [input: CorrectMemoryInput];
  updateConfiguration: [input: UpdateCampaignConfiguration];
  branchFromSave: [input: BranchCampaignInput];
}>();
const { t, formatTime } = useI18n();

type MemoryTab = "summary" | "config";

const dialog = ref<HTMLDialogElement | null>(null);
const versionCombobox = ref<InstanceType<typeof GameVersionCombobox> | null>(null);
const activeTab = ref<MemoryTab>("summary");
const editingRecordId = ref("");
const editingTargetKind = ref<"item" | "observation">("observation");
const correctionValue = ref("");
const correctionUnit = ref("");

const configVersion = ref("");
const configDlcs = ref<string[]>([]);
const editorRevision = ref(0);
const configConfirmed = ref(false);
const configNoDlcsConfirmed = ref(false);

const branchName = ref("");
const branchCopyObjectives = ref(true);
const formError = ref("");

let unbindDismiss = () => {};

const summary = computed(() => props.memory?.summary ?? null);
const pendingList = computed(() => props.memory?.pendingConfirmations ?? []);
const historicalList = computed(() => props.memory?.historicalRecords ?? []);
const game = computed(() => props.campaign?.game);
const entry = computed(() => props.catalog.find((item) => item.gameId === game.value?.gameId));
const alwaysLatest = computed(() => isAlwaysLatestGame(game.value));
const showConfigUpdateSection = computed(
  () => !alwaysLatest.value || game.value?.dlcPolicy !== "unsupported",
);
const canSaveConfig = computed(() => {
  if (!game.value || !entry.value) return false;

  if (!alwaysLatest.value && game.value.versionRequired && !configVersion.value.trim()) return false;

  if (game.value.dlcPolicy !== "confirmable_checklist") return true;

  if (!configConfirmed.value) return false;

  if (configDlcs.value.length === 0) return configNoDlcsConfirmed.value;

  return true;
});

function syncConfigForm() {
  configVersion.value = props.configuration?.gameVersion ?? "";
  configDlcs.value = [...(props.configuration?.activeDlcs ?? [])];
  editorRevision.value++;
  configConfirmed.value = false;
  configNoDlcsConfirmed.value = false;
  branchName.value = "";
  branchCopyObjectives.value = true;
  formError.value = "";
}

function open(tab: MemoryTab = "summary") {
  const alreadyMounted = activeTab.value === "config";
  activeTab.value = tab;
  editingRecordId.value = "";
  syncConfigForm();

  if (alreadyMounted && tab === "config") {
    versionCombobox.value?.refresh();
  }

  if (!dialog.value || dialog.value.open) return;

  dialog.value.showModal();
}

function selectTab(tab: MemoryTab) {
  activeTab.value = tab;
}

function close() {
  editingRecordId.value = "";
  formError.value = "";
  dialog.value?.close();
}

function startCorrection(record: MemoryRecordView) {
  editingRecordId.value = record.id;
  editingTargetKind.value = record.targetKind;
  correctionValue.value = record.displayValue;
  correctionUnit.value = record.unit ?? "";
  formError.value = "";
}

function cancelCorrection() {
  editingRecordId.value = "";
  correctionValue.value = "";
  correctionUnit.value = "";
}

function submitCorrection() {
  if (!props.campaign || !editingRecordId.value) return;

  if (!correctionValue.value.trim()) {
    formError.value = t("memory.correctRequired");
    return;
  }

  emit("correctMemory", {
    campaignId: props.campaign.id,
    targetKind: editingTargetKind.value,
    recordId: editingRecordId.value,
    newValue: correctionValue.value,
    unit: correctionUnit.value.trim() || null,
  });
  cancelCorrection();
}

function formatVersion(version: string) {
  if (!version) return t("campaigns.versionMissing");

  if (isLatestGameVersion(version)) return t("campaigns.version.latestLabel");

  return "v" + version;
}

function submitConfigurationUpdate() {
  if (!props.campaign || !canSaveConfig.value) return;

  formError.value = "";
  emit("updateConfiguration", {
    campaignId: props.campaign.id,
    gameVersion: alwaysLatest.value ? LATEST_GAME_VERSION : configVersion.value.trim(),
    activeDlcs: [...configDlcs.value],
    dlcsConfirmed: configConfirmed.value,
    noDlcsConfirmed: configDlcs.value.length === 0 && configNoDlcsConfirmed.value,
  });
}

function submitBranchFromSave() {
  if (!props.campaign || !props.configuration) return;

  if (!branchName.value.trim()) {
    formError.value = t("memory.branch.nameRequired");
    return;
  }

  formError.value = "";
  emit("branchFromSave", {
    sourceCampaignId: props.campaign.id,
    copyObjectives: branchCopyObjectives.value,
    campaign: {
      name: branchName.value.trim(),
      gameVersion: props.configuration.gameVersion,
      activeDlcs: [...props.configuration.activeDlcs],
      dlcsConfirmed: props.configuration.dlcsConfirmed,
      noDlcsConfirmed: props.configuration.noDlcsConfirmed,
    },
  });
  close();
}

function historyStatusLabel(status: string): string {
  if (status === "corrected") return t("memory.status.corrected");

  return t("memory.status.historical");
}

onMounted(() => {
  if (dialog.value) unbindDismiss = bindDialogLightDismiss(dialog.value);
});

onUnmounted(() => {
  unbindDismiss();
});

defineExpose({ open, close });
</script>

<template>
  <dialog ref="dialog" class="memory-dialog" closedby="any" :aria-label="t('memory.dialogAria')">
    <div class="dialog-shell">
      <header class="dialog-head">
        <div>
          <p class="dialog-kicker">{{ t("memory.kicker") }}</p>
          <h2>{{ campaign?.name ?? t("memory.fallbackTitle") }}</h2>
        </div>
        <button
          type="button"
          class="icon-btn"
          :aria-label="t('memory.closeAria')"
          @click="close"
        >
          <OverlayIcons name="close" :size="16" />
        </button>
      </header>

      <nav class="tab-bar" :aria-label="t('memory.tabsAria')">
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'summary' }"
          @click="selectTab('summary')"
        >
          {{ t("memory.tab.summary") }}
        </button>
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'config' }"
          @click="selectTab('config')"
        >
          {{ t("memory.tab.config") }}
        </button>
      </nav>

      <p v-if="formError" role="alert" class="dialog-error">{{ formError }}</p>

      <div v-if="activeTab === 'summary'" class="dialog-body">
        <section v-if="pendingList.length" class="mem-section">
          <h3>{{ t("memory.pendingTitle", { count: pendingList.length }) }}</h3>
          <ul class="mem-list">
            <li v-for="item in pendingList" :key="item.id" class="mem-card pending-card">
              <div class="card-top">
                <strong>{{ item.label }}</strong>
                <span class="badge warn">{{ formatConfirmationReason(item.reason) }}</span>
              </div>
              <p class="card-value">{{ item.displayValue }}</p>
              <p v-if="item.targetMetric || item.targetDeadline" class="card-meta">
                {{
                  t("memory.metricAndDeadline", {
                    metric: item.targetMetric ?? "—",
                    deadline: item.targetDeadline ?? "—",
                  })
                }}
              </p>
              <p class="card-meta">{{ item.rationale }} · {{ formatVersion(item.gameVersion) }}</p>
              <div class="card-actions">
                <button
                  type="button"
                  class="primary-btn small"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, true)"
                >
                  {{ t("common.confirm") }}
                </button>
                <button
                  type="button"
                  class="secondary-btn small"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, false)"
                >
                  {{ t("common.dismiss") }}
                </button>
              </div>
            </li>
          </ul>
        </section>

        <section class="mem-section">
          <h3>{{ t("memory.objectivesTitle") }}</h3>
          <div v-if="summary?.country || summary?.inGameDate" class="meta-strip">
            <span v-if="summary.country" class="chip">
              {{ game?.entityLabel }}: {{ summary.country.displayValue }}
              ({{ formatSourceKind(summary.country.provenance.sourceKind) }})
            </span>
            <span v-if="summary.inGameDate" class="chip">
              {{ game?.dateLabel }}: {{ summary.inGameDate.displayValue }}
            </span>
          </div>

          <ul v-if="summary?.objectives.length" class="mem-list">
            <li v-for="obj in summary.objectives" :key="obj.id" class="mem-card">
              <div class="card-top">
                <strong>{{ obj.label }}</strong>
                <span class="badge">{{ formatSourceKind(obj.provenance.sourceKind) }}</span>
              </div>
              <p class="card-value">{{ obj.displayValue }}</p>
              <p class="card-meta">
                {{ formatVersion(obj.provenance.gameVersion) }} · {{ formatTime(obj.provenance.observedAtMs) }}
              </p>
            </li>
          </ul>
          <p v-else class="empty-note">{{ t("memory.objectivesEmpty") }}</p>

          <ol v-if="summary?.priorities.length" class="priority-list">
            <li v-for="(prio, idx) in summary.priorities" :key="prio">
              <span class="prio-num">{{ idx + 1 }}.</span>
              <span>{{ prio }}</span>
            </li>
          </ol>

          <ul v-if="summary?.confirmedTargets.length" class="mem-list">
            <li v-for="target in summary.confirmedTargets" :key="target.id" class="mem-card">
              <div class="card-top">
                <strong>{{ t("memory.targetPrefix", { label: target.label }) }}</strong>
                <span v-if="target.provenance.needsReevaluation" class="badge warn">
                  {{ t("memory.reevaluate") }}
                </span>
              </div>
              <p class="card-value">{{ target.displayValue }}</p>
              <p class="card-meta">
                {{
                  t("memory.metricAndDeadline", {
                    metric: target.targetMetric ?? "—",
                    deadline: target.targetDeadline ?? "—",
                  })
                }}
              </p>
            </li>
          </ul>
        </section>

        <section class="mem-section">
          <h3>{{ t("memory.situationTitle") }}</h3>
          <ul v-if="summary?.knownSituation.length" class="mem-list">
            <li v-for="obs in summary.knownSituation" :key="obs.id" class="mem-card">
              <div class="card-top">
                <strong>{{ obs.label }}</strong>
                <div class="badge-group">
                  <span class="badge">{{ formatSourceKind(obs.provenance.sourceKind) }}</span>
                  <span v-if="obs.provenance.needsReevaluation" class="badge warn">
                    {{ t("memory.reevaluateVersion", { version: formatVersion(obs.provenance.gameVersion) }) }}
                  </span>
                </div>
              </div>
              <p class="card-value">{{ obs.displayValue }}</p>
              <p class="card-meta">
                {{ formatVersion(obs.provenance.gameVersion) }}
                <template v-if="obs.provenance.observedInGameDate">
                  · {{ obs.provenance.observedInGameDate }}
                </template>
                · {{ formatTime(obs.provenance.observedAtMs) }}
                <template v-if="obs.provenance.correctedFromValue">
                  · {{ t("memory.correctedFrom", { value: obs.provenance.correctedFromValue }) }}
                </template>
              </p>

              <form
                v-if="editingRecordId === obs.id"
                class="correct-form"
                @submit.prevent="submitCorrection"
              >
                <input
                  v-model="correctionValue"
                  type="text"
                  :placeholder="t('memory.correctValuePlaceholder')"
                  :aria-label="t('memory.correctValueAria')"
                />
                <input
                  v-model="correctionUnit"
                  type="text"
                  class="unit-input"
                  :placeholder="t('memory.correctUnitPlaceholder')"
                  :aria-label="t('memory.correctUnitAria')"
                />
                <button type="submit" class="primary-btn small" :disabled="busy">
                  {{ t("common.save") }}
                </button>
                <button type="button" class="ghost-btn small" @click="cancelCorrection">
                  {{ t("common.cancel") }}
                </button>
              </form>
              <div v-else class="card-actions">
                <button
                  type="button"
                  class="secondary-btn small"
                  :disabled="busy"
                  @click="startCorrection(obs)"
                >
                  {{ t("memory.correctBtn") }}
                </button>
              </div>
            </li>
          </ul>
          <p v-else class="empty-note">{{ t("memory.situationEmpty") }}</p>
        </section>

        <section class="mem-section">
          <h3>{{ t("memory.decisionsTitle") }}</h3>
          <ul v-if="summary?.decisions.length" class="mem-list">
            <li v-for="dec in summary.decisions" :key="dec.id" class="mem-card">
              <div class="card-top">
                <strong>{{ dec.label }}</strong>
                <span v-if="dec.provenance.needsReevaluation" class="badge warn">
                  {{ t("memory.reevaluateConfig") }}
                </span>
              </div>
              <p class="card-value">{{ dec.displayValue }}</p>
              <p class="card-meta">
                {{ formatSourceKind(dec.provenance.sourceKind) }} · {{ formatVersion(dec.provenance.gameVersion) }}
              </p>
            </li>
          </ul>
          <ul v-if="summary?.openQuestions.length" class="mem-list">
            <li v-for="q in summary.openQuestions" :key="q.id" class="mem-card">
              <div class="card-top">
                <strong>{{ t("memory.questionPrefix", { label: q.label }) }}</strong>
                <button
                  type="button"
                  class="ghost-btn small"
                  :disabled="busy"
                  @click="emit('resolveOpenQuestion', q.id)"
                >
                  {{ t("common.dismiss") }}
                </button>
              </div>
              <p class="card-value">{{ q.displayValue }}</p>
            </li>
          </ul>
          <p
            v-if="!summary?.decisions.length && !summary?.openQuestions.length"
            class="empty-note"
          >
            {{ t("memory.decisionsEmpty") }}
          </p>
        </section>

        <details v-if="historicalList.length" class="mem-history">
          <summary>{{ t("memory.historySummary", { count: historicalList.length }) }}</summary>
          <ul class="mem-list">
            <li v-for="hist in historicalList" :key="hist.id" class="mem-card muted-card">
              <div class="card-top">
                <strong>{{ hist.label }}</strong>
                <span class="badge">{{ historyStatusLabel(hist.status) }}</span>
              </div>
              <p class="card-value">{{ hist.displayValue }}</p>
              <p class="card-meta">
                {{ formatSourceKind(hist.provenance.sourceKind) }} · {{ formatVersion(hist.provenance.gameVersion) }}
                · {{ formatTime(hist.provenance.observedAtMs) }}
              </p>
            </li>
          </ul>
        </details>
      </div>

      <div v-else class="dialog-body">
        <section v-if="showConfigUpdateSection" class="mem-section">
          <h3>{{ t("memory.config.updateTitle") }}</h3>
          <p class="empty-note">
            {{ t("memory.config.updateNote") }}
          </p>
          <form class="config-form" @submit.prevent="submitConfigurationUpdate">
            <div v-if="!alwaysLatest" class="field">
              <label for="mem-game-version">
                {{ t("memory.config.newVersion", { game: game?.displayName ?? "" }) }}
                <template v-if="!game?.versionRequired"> ({{ t("common.optional") }})</template>
              </label>
              <GameVersionCombobox
                ref="versionCombobox"
                v-model="configVersion"
                input-id="mem-game-version"
                :game-id="game?.gameId ?? null"
                :custom-name="game?.kind === 'custom' ? game.displayName : null"
                :required="game?.versionRequired"
                :placeholder="game?.versionPlaceholder"
                :disabled="busy"
              />
            </div>
            <CampaignDlcs
              v-if="entry"
              :key="editorRevision"
              v-model:active="configDlcs"
              v-model:confirmed="configConfirmed"
              v-model:none="configNoDlcsConfirmed"
              :game="entry"
            />
            <button
              type="submit"
              class="primary-btn"
              :disabled="busy || !canSaveConfig"
            >
              {{ t("memory.config.saveBtn") }}
            </button>
          </form>
        </section>

        <section class="mem-section">
          <h3>{{ t("memory.branch.title") }}</h3>
          <p class="empty-note">
            {{ t("memory.branch.note") }}
          </p>
          <form class="config-form" @submit.prevent="submitBranchFromSave">
            <label class="field">
              <span>{{ t("memory.branch.nameLabel") }}</span>
              <input
                v-model="branchName"
                type="text"
                :placeholder="game?.campaignPlaceholder"
              />
            </label>
            <label class="check-row">
              <input v-model="branchCopyObjectives" type="checkbox" />
              <span>{{ t("memory.branch.copyObjectives") }}</span>
            </label>
            <button type="submit" class="secondary-btn" :disabled="busy || !branchName.trim()">
              {{ t("memory.branch.createBtn") }}
            </button>
          </form>
        </section>
      </div>
    </div>
  </dialog>
</template>

<style scoped>
.memory-dialog {
  width: min(640px, calc(100vw - 32px));
  max-height: min(82vh, 720px);
  padding: 0;
  border: 1px solid rgba(255, 255, 255, 0.16);
  border-radius: 18px;
  background: rgba(12, 18, 22, 0.96);
  color: #f1f5f7;
  box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
}
.memory-dialog::backdrop {
  background: rgba(4, 8, 11, 0.6);
  backdrop-filter: blur(4px);
}
.dialog-shell {
  display: flex;
  flex-direction: column;
  max-height: min(82vh, 720px);
  padding: 18px 20px;
  gap: 12px;
}
.dialog-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.dialog-kicker {
  margin: 0;
  font-size: 10px;
  letter-spacing: 1px;
  text-transform: uppercase;
  color: #38bdf8;
}
.dialog-head h2 {
  margin: 2px 0 0;
  font-size: 17px;
  font-weight: 600;
}
.tab-bar {
  display: flex;
  gap: 8px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
  padding-bottom: 10px;
}
.tab-btn {
  border: 1px solid rgba(255, 255, 255, 0.14);
  border-radius: 999px;
  padding: 6px 12px;
  background: rgba(255, 255, 255, 0.04);
  color: #b7c6ce;
  font-size: 12px;
}
.tab-btn.active {
  border-color: rgba(56, 189, 248, 0.6);
  background: rgba(45, 168, 255, 0.16);
  color: #f1f5f7;
}
.dialog-error {
  margin: 0;
  padding: 8px 10px;
  border-radius: 10px;
  background: rgba(127, 29, 29, 0.35);
  border: 1px solid rgba(251, 113, 133, 0.45);
  color: #fecdd3;
  font-size: 12px;
}
.dialog-body {
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding-right: 4px;
  user-select: text;
}
.mem-section h3 {
  margin: 0 0 8px;
  font-size: 12px;
  text-transform: uppercase;
  letter-spacing: 0.8px;
  color: #8fa3ad;
}
.mem-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.mem-card {
  padding: 10px 12px;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.04);
}
.pending-card {
  border-color: rgba(245, 158, 11, 0.45);
  background: rgba(245, 158, 11, 0.08);
}
.muted-card {
  opacity: 0.8;
}
.card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.card-value {
  margin: 4px 0 0;
  font-size: 13.5px;
  color: #f1f5f7;
}
.card-meta {
  margin: 4px 0 0;
  font-size: 11px;
  color: #9fb0b8;
}
.card-actions {
  display: flex;
  gap: 8px;
  margin-top: 8px;
}
.badge-group {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
.badge {
  padding: 2px 7px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  font-size: 10px;
  color: #d5e0e5;
}
.badge.warn {
  border-color: rgba(245, 158, 11, 0.5);
  color: #fde68a;
  background: rgba(245, 158, 11, 0.14);
}
.meta-strip {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 8px;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 9px;
  border-radius: 999px;
  background: rgba(45, 168, 255, 0.14);
  border: 1px solid rgba(56, 189, 248, 0.35);
  font-size: 11px;
  color: #bae6fd;
}
.chip-remove {
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
}
.priority-list {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12.5px;
}
.prio-num {
  color: #38bdf8;
  margin-right: 6px;
  font-weight: 600;
}
.empty-note {
  margin: 0;
  font-size: 12px;
  color: #8fa3ad;
}
.correct-form {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 8px;
}
.correct-form input,
.config-form input[type="text"] {
  flex: 1;
  min-width: 140px;
  padding: 7px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(0, 0, 0, 0.35);
  color: #f1f5f7;
  font-size: 12px;
}
.unit-input {
  max-width: 120px;
}
.mem-history summary {
  cursor: pointer;
  font-size: 12px;
  color: #7dd3fc;
  margin-bottom: 8px;
}
.config-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-top: 8px;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 12px;
}
.check-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: 12px;
  cursor: pointer;
}
.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #d5e0e5;
}
.primary-btn,
.secondary-btn,
.ghost-btn {
  border-radius: 9px;
  padding: 8px 12px;
  font-size: 12px;
  font-weight: 500;
}
.small {
  padding: 5px 10px;
  font-size: 11px;
}
.primary-btn {
  border: 1px solid rgba(56, 189, 248, 0.65);
  background: #2da8ff;
  color: #06131c;
}
.secondary-btn {
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
}
.ghost-btn {
  border: 0;
  background: transparent;
  color: #9fb0b8;
}
</style>
