<script setup lang="ts">
import { computed } from "vue";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  CapStatus,
  ComparisonVerdict,
  EquipmentComparisonReport,
  ParsedItemSummary,
  StatDeltaView,
} from "../../lib/poe2Compare";
import OverlayIcons from "./OverlayIcons.vue";

const props = defineProps<{
  report: EquipmentComparisonReport;
}>();

const { t, formatNumber } = useI18n();

const verdictKeys: Record<ComparisonVerdict, MessageKey> = {
  tradeoff: "poe2.compare.verdict.tradeoff",
  risk_warning: "poe2.compare.verdict.risk_warning",
  equal: "poe2.compare.verdict.equal",
  uncertain: "poe2.compare.verdict.uncertain",
};

const verdictLabel = computed(() => t(verdictKeys[props.report.verdict]));

const topRemedy = computed(() => props.report.craftingRemedies[0] ?? null);

function formatValue(value: number, unit: string): string {
  const formatted = formatNumber(value, { maximumFractionDigits: 1 });

  return `${formatted}${unit}`;
}

function formatSignedDelta(value: number, unit: string): string {
  const formatted = formatNumber(value, {
    maximumFractionDigits: 1,
    signDisplay: "exceptZero",
  });

  return `${formatted}${unit}`;
}

function capShortLabel(row: StatDeltaView): string {
  const cap = row.cap ?? 75;
  const map: Record<Exclude<CapStatus, "not_applicable">, MessageKey> = {
    dropped_below_cap: "poe2.compare.capShort.dropped_below_cap",
    below_cap: "poe2.compare.capShort.below_cap",
    at_cap: "poe2.compare.capShort.at_cap",
    above_cap: "poe2.compare.capShort.above_cap",
    recovered_to_cap: "poe2.compare.capShort.recovered_to_cap",
  };
  if (row.capStatus === "not_applicable") return "";

  return t(map[row.capStatus], { cap });
}

function splitItemTitle(item: ParsedItemSummary | null): { title: string; meta: string } {
  if (!item) return { title: "—", meta: "" };

  const parts = item.name.split(" — ");
  const title = parts[0];
  const bits: string[] = [];
  if (item.itemLevel !== null) bits.push(`ilvl ${item.itemLevel}`);

  if (item.socketsTotal !== null && item.socketsTotal > 0) {
    const filled = item.socketsFilled ?? 0;
    const open = Math.max(0, item.socketsTotal - filled);
    bits.push(`${"●".repeat(filled)}${"○".repeat(open)}`);
  }

  return { title, meta: bits.join(" · ") };
}
</script>

<template>
  <section class="compare-inline-card" aria-label="PoE2 comparison">
    <div class="matchup-row">
      <div class="matchup-side">
        <strong class="item-name">{{ splitItemTitle(report.equipped).title }}</strong>
        <span v-if="splitItemTitle(report.equipped).meta" class="item-meta">
          {{ splitItemTitle(report.equipped).meta }}
        </span>
      </div>

      <span class="matchup-arrow" aria-hidden="true">
        <OverlayIcons name="arrow-right" :size="13" />
      </span>

      <div class="matchup-side side-right">
        <strong class="item-name">{{ splitItemTitle(report.candidate).title }}</strong>
        <span v-if="splitItemTitle(report.candidate).meta" class="item-meta">
          {{ splitItemTitle(report.candidate).meta }}
        </span>
      </div>

      <span class="verdict-pill" :class="`verdict-${report.verdict}`">
        {{ verdictLabel }}
      </span>
    </div>

    <div v-if="report.requirementAlerts.length" class="req-chips" role="alert">
      <span
        v-for="(alert, idx) in report.requirementAlerts"
        :key="idx"
        class="req-chip"
      >
        <OverlayIcons name="warning" :size="12" />
        <span>
          {{ alert.sourceName }} · {{ alert.attribute }}
          {{ formatValue(alert.afterValue, "") }}/{{ alert.required }}
          (-{{ formatValue(alert.shortfall, "") }})
        </span>
      </span>
    </div>

    <div
      v-if="report.deltas.length"
      tabindex="0"
      role="region"
      :aria-label="t('poe2.compare.tableCaption')"
      class="table-wrap"
    >
      <table class="delta-table">
        <thead>
          <tr>
            <th scope="col">{{ t("poe2.compare.colStat") }}</th>
            <th scope="col" class="change">{{ t("poe2.compare.colChange") }}</th>
            <th scope="col" class="num delta-col">{{ t("poe2.compare.colDelta") }}</th>
            <th scope="col" class="cap">{{ t("poe2.compare.colCap") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in report.deltas"
            :key="row.statKey"
            :class="{ critical: row.severity === 'critical' }"
          >
            <th scope="row">{{ row.label }}</th>
            <td class="change">
              <span class="change-pair">
                <span class="before">{{ formatValue(row.before, row.unit) }}</span>
                <span class="sep" aria-hidden="true">→</span>
                <span class="after">{{ formatValue(row.after, row.unit) }}</span>
              </span>
            </td>
            <td class="num delta-col delta" :class="`d-${row.severity}`">
              {{ formatSignedDelta(row.delta, row.unit) }}
            </td>
            <td class="cap">
              <span
                v-if="capShortLabel(row)"
                class="cap-pill"
                :class="`c-${row.severity}`"
              >
                {{ capShortLabel(row) }}
              </span>
              <span v-else class="dash" aria-hidden="true">—</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="topRemedy" class="remedy-strip">
      <OverlayIcons name="sparkles" :size="12" class="remedy-icon" />
      <strong class="remedy-name">{{ topRemedy.actionName }}</strong>
      <span class="remedy-effect">{{ topRemedy.slotEffect }}</span>
    </div>
  </section>
</template>

<style scoped>
.compare-inline-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 13px;
  background: rgba(255, 255, 255, 0.035);
  border: 1px solid rgba(255, 255, 255, 0.09);
  margin: 4px 0 8px;
  font-variant-numeric: tabular-nums;
}

.matchup-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.matchup-side {
  display: flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
}

.item-name {
  font-size: 12.5px;
  font-weight: 600;
  color: #f3d28c;
}

.item-meta {
  font-size: 11px;
  color: #7d929d;
}

.matchup-arrow {
  color: #64748b;
  display: inline-flex;
}

.verdict-pill {
  margin-left: auto;
  font-size: 10.5px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: 999px;
}

.verdict-pill.verdict-risk_warning {
  background: rgba(244, 63, 94, 0.16);
  color: #fda4af;
  border: 1px solid rgba(251, 113, 133, 0.34);
}

.verdict-pill.verdict-tradeoff {
  background: rgba(45, 168, 255, 0.14);
  color: #7dd3fc;
}

.verdict-pill.verdict-equal {
  background: rgba(255, 255, 255, 0.08);
  color: #cbd5e1;
}

.verdict-pill.verdict-uncertain {
  background: rgba(245, 158, 11, 0.16);
  color: #fcd34d;
}

.req-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.req-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 8px;
  background: rgba(244, 63, 94, 0.12);
  border: 1px solid rgba(251, 113, 133, 0.3);
  color: #fecdd3;
  font-size: 11.5px;
  font-weight: 500;
}

.table-wrap {
  overflow-x: auto;
  flex-shrink: 0;
}

.delta-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.delta-table thead th {
  padding: 2px 6px 5px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: #7d929d;
  border-bottom: 1px solid rgba(255, 255, 255, 0.09);
  text-align: left;
}

.delta-table thead th.change {
  text-align: center;
}

.delta-table thead th.num,
.delta-table thead th.cap {
  text-align: right;
}

.delta-table tbody th,
.delta-table tbody td {
  padding: 5px 6px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
  white-space: nowrap;
}

.delta-table tbody tr:last-child th,
.delta-table tbody tr:last-child td {
  border-bottom: 0;
}

.delta-table tbody th {
  font-weight: 500;
  color: #dce6ec;
  text-align: left;
}

.delta-table tbody tr.critical {
  background: rgba(244, 63, 94, 0.07);
}

.change {
  text-align: center;
  padding-left: 12px;
  padding-right: 12px;
}

.change-pair {
  display: grid;
  grid-template-columns: minmax(4.5ch, 1fr) auto minmax(4.5ch, 1fr);
  align-items: baseline;
  column-gap: 6px;
}

.num {
  text-align: right;
}

.delta-col {
  padding-left: 14px;
}

.cap {
  padding-left: 14px;
  text-align: right;
  width: 1%;
}

.before {
  color: #7d929d;
  text-align: right;
}

.sep {
  color: #52646e;
  text-align: center;
}

.after {
  color: #f1f5f7;
  font-weight: 500;
  text-align: left;
}

.delta {
  font-weight: 600;
}

.d-positive {
  color: #4ade80;
}

.d-warning {
  color: #fbbf24;
}

.d-critical {
  color: #fb7185;
}

.d-neutral {
  color: #8fa3ad;
}

.cap-pill {
  display: inline-block;
  font-size: 10px;
  font-weight: 600;
  padding: 1.5px 6px;
  border-radius: 999px;
}

.c-critical {
  background: rgba(244, 63, 94, 0.18);
  color: #fda4af;
}

.c-warning {
  background: rgba(245, 158, 11, 0.16);
  color: #fde68a;
}

.c-positive {
  background: rgba(34, 197, 94, 0.16);
  color: #86efac;
}

.c-neutral {
  background: rgba(255, 255, 255, 0.08);
  color: #b7c6ce;
}

.dash {
  color: #485963;
}

.remedy-strip {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  border-radius: 8px;
  background: rgba(34, 197, 94, 0.08);
  border: 1px solid rgba(74, 222, 128, 0.22);
  font-size: 11.5px;
  flex-wrap: wrap;
}

.remedy-icon {
  color: #4ade80;
  flex-shrink: 0;
}

.remedy-name {
  color: #f1f5f7;
  font-weight: 600;
}

.remedy-effect {
  color: #86efac;
}
</style>
