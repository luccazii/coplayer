<script setup lang="ts">
import { useI18n, type MessageKey } from "../../i18n";

interface Reading {
  label: string;
  gameDate: string | null;
  value: number | string;
  unit: string | null;
  stale: boolean;
}

export interface AdvisorContent {
  campaignId: string;
  kind: "plan" | "comparison" | "priorities";
  content: {
    version?: number;
    actions?: { id: string; text: string; priority: number; status: "pending" | "in_progress" | "completed" }[];
    priorities?: string[];
    current?: Reading;
    baseline?: Reading;
    delta?: number;
    percent?: number | null;
    status?: string;
  };
}

defineProps<{ card: AdvisorContent }>();
defineEmits<{ close: [] }>();
const { t, formatNumber } = useI18n();
const titleKeys: Record<AdvisorContent["kind"], MessageKey> = {
  plan: "overlay.advisor.title.plan",
  priorities: "overlay.advisor.title.priorities",
  comparison: "overlay.advisor.title.comparison",
};
const stateKeys: Record<"pending" | "in_progress" | "completed", MessageKey> = {
  pending: "overlay.advisor.state.pending",
  in_progress: "overlay.advisor.state.in_progress",
  completed: "overlay.advisor.state.completed",
};

function formatSigned(value: number): string {
  return formatNumber(value, { maximumFractionDigits: 2, signDisplay: "exceptZero" });
}
</script>

<template>
  <article class="advisor" aria-live="polite">
    <header>
      <strong>{{ t(titleKeys[card.kind]) }}</strong>
      <small v-if="card.content.version">{{ t("overlay.advisor.version", { version: card.content.version }) }}</small>
      <button type="button" :aria-label="t('overlay.advisor.closeAria')" @click="$emit('close')">
        {{ t("overlay.advisor.closeEsc") }}
      </button>
    </header>
    <ol v-if="card.kind === 'plan'">
      <li v-for="action in card.content.actions" :key="action.id">
        <small>P{{ action.priority }} · {{ t(stateKeys[action.status]) }}</small>
        {{ action.text }}
      </li>
    </ol>
    <ol v-else-if="card.kind === 'priorities'">
      <li v-for="(item, index) in card.content.priorities" :key="index">{{ item }}</li>
    </ol>
    <template v-else>
      <strong>{{ card.content.current?.label ?? card.content.baseline?.label }}</strong>
      <table>
        <thead>
          <tr>
            <th>{{ t("overlay.advisor.colDate") }}</th>
            <th>{{ t("overlay.advisor.colValue") }}</th>
            <th>{{ t("overlay.advisor.colStatus") }}</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="(reading, index) in [card.content.baseline, card.content.current]" :key="index">
            <tr v-if="reading">
              <td>{{ reading.gameDate ?? t("common.unknown") }}</td>
              <td>{{ reading.value }} {{ reading.unit }}</td>
              <td>
                <span v-if="reading.stale">{{ t("overlay.advisor.review") }}</span>
                <span v-else>{{ t("overlay.advisor.recorded") }}</span>
              </td>
            </tr>
          </template>
        </tbody>
      </table>
      <p v-if="card.content.delta != null">
        {{ t("overlay.advisor.variation", { delta: formatSigned(card.content.delta) }) }} {{ card.content.current?.unit }}
        <span v-if="card.content.percent != null">({{ formatSigned(card.content.percent) }}%)</span>
      </p>
      <p v-else-if="card.content.status === 'missing_baseline'">{{ t("overlay.advisor.missingBaseline") }}</p>
      <p v-else>{{ t("overlay.advisor.needTwoReadings") }}</p>
    </template>
  </article>
</template>

<style scoped>
.advisor { background: #081a2bf5; border: 1px solid #278fc2; color: #e2f2ff; border-radius: 16px; padding: 16px 20px; max-height: 46vh; overflow: auto; overflow-wrap: anywhere; box-shadow: 0 10px 32px #0005; }
header { display: flex; align-items: center; gap: 12px; margin-bottom: 10px; }
strong { color: #7dd3fc; }
button { margin-left: auto; color: #bfeaff; border: 1px solid #335f7c; background: #123047; padding: 5px 10px; border-radius: 8px; cursor: pointer; }
ol { padding-left: 22px; margin: 0; }
li, td, th { padding: 7px 0; border-bottom: 1px solid #ffffff19; }
small { color: #8dd5ff; margin-right: 8px; }
table { width: 100%; text-align: left; border-collapse: collapse; }
</style>
