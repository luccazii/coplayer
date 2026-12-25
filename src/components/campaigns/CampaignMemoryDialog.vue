<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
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
import OverlayIcons from "../overlay/OverlayIcons.vue";

interface Props {
  campaign: Campaign | null;
  configuration?: Configuration | null;
  memory?: CampaignMemoryView | null;
  busy: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  resolveConfirmation: [confirmationId: string, confirm: boolean];
  correctMemory: [input: CorrectMemoryInput];
  updateConfiguration: [input: UpdateCampaignConfiguration];
  branchFromSave: [input: BranchCampaignInput];
}>();

type MemoryTab = "summary" | "config";

const dialog = ref<HTMLDialogElement | null>(null);
const activeTab = ref<MemoryTab>("summary");
const editingRecordId = ref("");
const editingTargetKind = ref<"item" | "observation">("observation");
const correctionValue = ref("");
const correctionUnit = ref("");

const configVersion = ref("");
const configDlcs = ref<string[]>([]);
const newDlcInput = ref("");
const configConfirmed = ref(false);
const configNoDlcsConfirmed = ref(false);

const branchName = ref("");
const branchCopyObjectives = ref(true);
const formError = ref("");

let unbindDismiss = () => {};

const summary = computed(() => props.memory?.summary ?? null);
const pendingList = computed(() => props.memory?.pendingConfirmations ?? []);
const historicalList = computed(() => props.memory?.historicalRecords ?? []);
const canSaveConfig = computed(() => {
  if (!configVersion.value.trim() || !configConfirmed.value) return false;

  if (configDlcs.value.length === 0) return configNoDlcsConfirmed.value;

  return true;
});

function syncConfigForm() {
  configVersion.value = props.configuration?.gameVersion ?? "";
  configDlcs.value = [...(props.configuration?.activeDlcs ?? [])];
  newDlcInput.value = "";
  configConfirmed.value = false;
  configNoDlcsConfirmed.value = false;
  branchName.value = "";
  branchCopyObjectives.value = true;
  formError.value = "";
}

function open(tab: MemoryTab = "summary") {
  activeTab.value = tab;
  editingRecordId.value = "";
  syncConfigForm();
  if (!dialog.value || dialog.value.open) return;

  dialog.value.showModal();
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
    formError.value = "Informe o valor corrigido.";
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

function addConfigDlc() {
  const value = newDlcInput.value.trim();
  if (!value) return;

  const exists = configDlcs.value.some((item) => item.toLowerCase() === value.toLowerCase());
  if (exists) {
    formError.value = "Esta DLC já está na lista.";
    return;
  }

  configDlcs.value.push(value);
  configNoDlcsConfirmed.value = false;
  newDlcInput.value = "";
  formError.value = "";
}

function removeConfigDlc(index: number) {
  configDlcs.value.splice(index, 1);
  if (configDlcs.value.length > 0) configNoDlcsConfirmed.value = false;
}

function submitConfigurationUpdate() {
  if (!props.campaign || !canSaveConfig.value) return;

  formError.value = "";
  emit("updateConfiguration", {
    campaignId: props.campaign.id,
    gameVersion: configVersion.value.trim(),
    activeDlcs: [...configDlcs.value],
    dlcsConfirmed: configConfirmed.value,
    noDlcsConfirmed: configDlcs.value.length === 0 && configNoDlcsConfirmed.value,
  });
}

function submitBranchFromSave() {
  if (!props.campaign || !props.configuration) return;

  if (!branchName.value.trim()) {
    formError.value = "Informe o nome da nova campanha para o save anterior.";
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
      dlcsConfirmed: true,
      noDlcsConfirmed: props.configuration.activeDlcs.length === 0,
    },
  });
  close();
}

function historyStatusLabel(status: string): string {
  if (status === "corrected") return "Corrigido";

  return "Histórico";
}

function formatTime(ms: number): string {
  if (!ms) return "";

  return new Date(ms).toLocaleString("pt-BR", {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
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
  <dialog ref="dialog" class="memory-dialog" closedby="any" aria-label="Memória completa da campanha">
    <div class="dialog-shell">
      <header class="dialog-head">
        <div>
          <p class="dialog-kicker">Memória da campanha</p>
          <h2>{{ campaign?.name ?? "Campanha" }}</h2>
        </div>
        <button
          type="button"
          class="icon-btn"
          aria-label="Fechar memória completa"
          @click="close"
        >
          <OverlayIcons name="close" :size="16" />
        </button>
      </header>

      <nav class="tab-bar" aria-label="Seções da memória">
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'summary' }"
          @click="activeTab = 'summary'"
        >
          Resumo e fatos
        </button>
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'config' }"
          @click="activeTab = 'config'"
        >
          Versão, DLCs e save anterior
        </button>
      </nav>

      <p v-if="formError" role="alert" class="dialog-error">{{ formError }}</p>

      <div v-if="activeTab === 'summary'" class="dialog-body">
        <section v-if="pendingList.length" class="mem-section">
          <h3>Confirmações pendentes ({{ pendingList.length }})</h3>
          <ul class="mem-list">
            <li v-for="item in pendingList" :key="item.id" class="mem-card pending-card">
              <div class="card-top">
                <strong>{{ item.label }}</strong>
                <span class="badge warn">{{ formatConfirmationReason(item.reason) }}</span>
              </div>
              <p class="card-value">{{ item.displayValue }}</p>
              <p v-if="item.targetMetric || item.targetDeadline" class="card-meta">
                Indicador: {{ item.targetMetric ?? "—" }} · Prazo: {{ item.targetDeadline ?? "—" }}
              </p>
              <p class="card-meta">{{ item.rationale }} · v{{ item.gameVersion }}</p>
              <div class="card-actions">
                <button
                  type="button"
                  class="primary-btn small"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, true)"
                >
                  Confirmar
                </button>
                <button
                  type="button"
                  class="secondary-btn small"
                  :disabled="busy"
                  @click="emit('resolveConfirmation', item.id, false)"
                >
                  Dispensar
                </button>
              </div>
            </li>
          </ul>
        </section>

        <section class="mem-section">
          <h3>Objetivos e prioridades</h3>
          <div v-if="summary?.country || summary?.inGameDate" class="meta-strip">
            <span v-if="summary.country" class="chip">
              País: {{ summary.country.displayValue }}
              ({{ formatSourceKind(summary.country.provenance.sourceKind) }})
            </span>
            <span v-if="summary.inGameDate" class="chip">
              Data: {{ summary.inGameDate.displayValue }}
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
                v{{ obj.provenance.gameVersion }} · {{ formatTime(obj.provenance.observedAtMs) }}
              </p>
            </li>
          </ul>
          <p v-else class="empty-note">Nenhum objetivo registrado ainda.</p>

          <ol v-if="summary?.priorities.length" class="priority-list">
            <li v-for="(prio, idx) in summary.priorities" :key="prio">
              <span class="prio-num">{{ idx + 1 }}.</span>
              <span>{{ prio }}</span>
            </li>
          </ol>

          <ul v-if="summary?.confirmedTargets.length" class="mem-list">
            <li v-for="target in summary.confirmedTargets" :key="target.id" class="mem-card">
              <div class="card-top">
                <strong>Meta: {{ target.label }}</strong>
                <span v-if="target.provenance.needsReevaluation" class="badge warn">Reavaliar</span>
              </div>
              <p class="card-value">{{ target.displayValue }}</p>
              <p class="card-meta">
                Indicador: {{ target.targetMetric ?? "—" }} · Prazo: {{ target.targetDeadline ?? "—" }}
              </p>
            </li>
          </ul>
        </section>

        <section class="mem-section">
          <h3>Situação conhecida e indicadores</h3>
          <ul v-if="summary?.knownSituation.length" class="mem-list">
            <li v-for="obs in summary.knownSituation" :key="obs.id" class="mem-card">
              <div class="card-top">
                <strong>{{ obs.label }}</strong>
                <div class="badge-group">
                  <span class="badge">{{ formatSourceKind(obs.provenance.sourceKind) }}</span>
                  <span v-if="obs.provenance.needsReevaluation" class="badge warn">
                    Reavaliar (v{{ obs.provenance.gameVersion }})
                  </span>
                </div>
              </div>
              <p class="card-value">{{ obs.displayValue }}</p>
              <p class="card-meta">
                v{{ obs.provenance.gameVersion }}
                <template v-if="obs.provenance.observedInGameDate">
                  · {{ obs.provenance.observedInGameDate }}
                </template>
                · {{ formatTime(obs.provenance.observedAtMs) }}
                <template v-if="obs.provenance.correctedFromValue">
                  · Corrigiu: {{ obs.provenance.correctedFromValue }}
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
                  placeholder="Novo valor corrigido"
                  aria-label="Novo valor corrigido"
                />
                <input
                  v-model="correctionUnit"
                  type="text"
                  class="unit-input"
                  placeholder="Unidade (opcional)"
                  aria-label="Unidade opcional"
                />
                <button type="submit" class="primary-btn small" :disabled="busy">Salvar</button>
                <button type="button" class="ghost-btn small" @click="cancelCorrection">
                  Cancelar
                </button>
              </form>
              <div v-else class="card-actions">
                <button
                  type="button"
                  class="secondary-btn small"
                  :disabled="busy"
                  @click="startCorrection(obs)"
                >
                  Corrigir
                </button>
              </div>
            </li>
          </ul>
          <p v-else class="empty-note">Nenhum indicador observado ainda.</p>
        </section>

        <section class="mem-section">
          <h3>Decisões e dúvidas pendentes</h3>
          <ul v-if="summary?.decisions.length" class="mem-list">
            <li v-for="dec in summary.decisions" :key="dec.id" class="mem-card">
              <div class="card-top">
                <strong>{{ dec.label }}</strong>
                <span v-if="dec.provenance.needsReevaluation" class="badge warn">
                  Reavaliar após mudança de versão/DLCs
                </span>
              </div>
              <p class="card-value">{{ dec.displayValue }}</p>
              <p class="card-meta">
                {{ formatSourceKind(dec.provenance.sourceKind) }} · v{{ dec.provenance.gameVersion }}
              </p>
            </li>
          </ul>
          <ul v-if="summary?.openQuestions.length" class="mem-list">
            <li v-for="q in summary.openQuestions" :key="q.id" class="mem-card">
              <div class="card-top">
                <strong>Dúvida: {{ q.label }}</strong>
              </div>
              <p class="card-value">{{ q.displayValue }}</p>
            </li>
          </ul>
          <p
            v-if="!summary?.decisions.length && !summary?.openQuestions.length"
            class="empty-note"
          >
            Nenhuma decisão ou dúvida pendente registrada.
          </p>
        </section>

        <details v-if="historicalList.length" class="mem-history">
          <summary>Histórico de observações e correções ({{ historicalList.length }})</summary>
          <ul class="mem-list">
            <li v-for="hist in historicalList" :key="hist.id" class="mem-card muted-card">
              <div class="card-top">
                <strong>{{ hist.label }}</strong>
                <span class="badge">{{ historyStatusLabel(hist.status) }}</span>
              </div>
              <p class="card-value">{{ hist.displayValue }}</p>
              <p class="card-meta">
                {{ formatSourceKind(hist.provenance.sourceKind) }} · v{{ hist.provenance.gameVersion }}
                · {{ formatTime(hist.provenance.observedAtMs) }}
              </p>
            </li>
          </ul>
        </details>
      </div>

      <div v-else class="dialog-body">
        <section class="mem-section">
          <h3>Atualizar versão ou DLCs da campanha</h3>
          <p class="empty-note">
            Preserva a configuração histórica de origem das observações anteriores e marca
            orientações afetadas para reavaliação.
          </p>
          <form class="config-form" @submit.prevent="submitConfigurationUpdate">
            <label class="field">
              <span>Nova versão do Victoria 3</span>
              <input v-model="configVersion" type="text" placeholder="Ex.: 1.16.0" />
            </label>
            <div class="dlc-add-row">
              <input
                v-model="newDlcInput"
                type="text"
                placeholder="Adicionar DLC ativa"
                @keydown.enter.prevent="addConfigDlc"
              />
              <button type="button" class="secondary-btn small" @click="addConfigDlc">
                Adicionar
              </button>
            </div>
            <ul v-if="configDlcs.length" class="dlc-chips">
              <li v-for="(dlc, idx) in configDlcs" :key="dlc" class="chip">
                <span>{{ dlc }}</span>
                <button type="button" class="chip-remove" @click="removeConfigDlc(idx)">×</button>
              </li>
            </ul>
            <label class="check-row">
              <input v-model="configConfirmed" type="checkbox" />
              <span>Confirmo que revisei a lista de DLCs ativas.</span>
            </label>
            <label v-if="!configDlcs.length" class="check-row">
              <input v-model="configNoDlcsConfirmed" type="checkbox" />
              <span>Confirmo explicitamente que esta campanha continua sem DLCs ativas.</span>
            </label>
            <button
              type="submit"
              class="primary-btn"
              :disabled="busy || !canSaveConfig"
            >
              Salvar nova configuração
            </button>
          </form>
        </section>

        <section class="mem-section">
          <h3>Voltar a um save anterior</h3>
          <p class="empty-note">
            Cria uma nova campanha separada com histórico vazio, preservando a campanha atual
            intacta.
          </p>
          <form class="config-form" @submit.prevent="submitBranchFromSave">
            <label class="field">
              <span>Nome da nova campanha</span>
              <input
                v-model="branchName"
                type="text"
                placeholder="Ex.: Brasil — Save 1840"
              />
            </label>
            <label class="check-row">
              <input v-model="branchCopyObjectives" type="checkbox" />
              <span>Copiar objetivos, prioridades e metas confirmadas desta campanha</span>
            </label>
            <button type="submit" class="secondary-btn" :disabled="busy || !branchName.trim()">
              Criar nova campanha para save anterior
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
.dlc-add-row {
  display: flex;
  gap: 8px;
}
.dlc-chips {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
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
