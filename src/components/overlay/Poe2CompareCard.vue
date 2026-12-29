<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import {
  poe2CompareEquipment,
  type EquipmentComparisonReport,
  type ThreatDelivery,
} from "../../lib/poe2Compare";
import OverlayIcons from "./OverlayIcons.vue";

const props = defineProps<{
  campaignId: string;
  version: string;
  busy: boolean;
}>();

const emit = defineEmits<{
  close: [];
  compared: [report: EquipmentComparisonReport];
}>();

const { t } = useI18n();

const equippedText = ref("");
const candidateText = ref("");
const totalsIncludeEquipped = ref(true);
const fireRes = ref("");
const coldRes = ref("");
const lightningRes = ref("");
const chaosRes = ref("");
const strength = ref("");
const dexterity = ref("");
const intelligence = ref("");
const threatDescription = ref("");
const threatDamageType = ref("");
const threatDelivery = ref<ThreatDelivery>("unknown");

const comparing = ref(false);
const compareError = ref("");
let activeRequestId = 0;

const hasInput = computed(
  () => !!equippedText.value.trim() || !!candidateText.value.trim(),
);

watch(() => props.campaignId, () => {
  activeRequestId += 1;
  compareError.value = "";
  comparing.value = false;
});

function parseOptionalNumber(raw: string): number | null {
  const cleaned = raw.trim().replace(",", ".");
  if (!cleaned) return null;

  const value = Number(cleaned);
  if (Number.isNaN(value)) return null;

  return value;
}

function buildThreat() {
  const threatText = threatDescription.value.trim();
  if (!threatText) return null;

  return {
    description: threatText,
    damageType: threatDamageType.value.trim() || null,
    delivery: threatDelivery.value,
    ailment: null,
  };
}

async function runComparison() {
  if (comparing.value || props.busy || !hasInput.value) return;

  const requestId = activeRequestId + 1;
  activeRequestId = requestId;
  const originCampaignId = props.campaignId;
  comparing.value = true;
  compareError.value = "";

  const threat = buildThreat();

  try {
    const next = await poe2CompareEquipment({
      campaignId: originCampaignId,
      equippedText: equippedText.value.trim() || null,
      candidateText: candidateText.value.trim() || null,
      character: {
        totalsIncludeEquipped: totalsIncludeEquipped.value,
        fireRes: parseOptionalNumber(fireRes.value),
        coldRes: parseOptionalNumber(coldRes.value),
        lightningRes: parseOptionalNumber(lightningRes.value),
        chaosRes: parseOptionalNumber(chaosRes.value),
        strength: parseOptionalNumber(strength.value),
        dexterity: parseOptionalNumber(dexterity.value),
        intelligence: parseOptionalNumber(intelligence.value),
      },
      threat,
      captureStale: false,
      unknownBuffs: false,
    });

    // Discard late results if the user switched campaigns mid-request.
    if (requestId !== activeRequestId || props.campaignId !== originCampaignId) return;

    emit("compared", next);
  } catch (cause) {
    if (requestId !== activeRequestId || props.campaignId !== originCampaignId) return;

    compareError.value = String(cause);
  } finally {
    if (requestId === activeRequestId) {
      comparing.value = false;
    }
  }
}

function onWindowKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.isComposing) return;

  event.preventDefault();
  emit("close");
}

onMounted(() => {
  window.addEventListener("keydown", onWindowKeydown);
});

onUnmounted(() => {
  window.removeEventListener("keydown", onWindowKeydown);
});
</script>

<template>
  <article class="glass-panel compare-card" aria-live="polite">
    <header class="compare-head">
      <div class="compare-identity">
        <span class="card-dot" aria-hidden="true"></span>
        <span class="compare-title">{{ t("poe2.compare.title") }}</span>
        <span class="version-tag">{{ version }}</span>
      </div>

      <button
        type="button"
        class="icon-action small"
        :aria-label="t('poe2.compare.closeAria')"
        @click="emit('close')"
      >
        <OverlayIcons name="close" :size="14" />
      </button>
    </header>

    <div class="compare-body">
      <div class="compare-inputs">
        <label class="item-field">
          <span class="field-eyebrow">{{ t("poe2.compare.equippedLabel") }}</span>
          <textarea
            v-model="equippedText"
            rows="4"
            :placeholder="t('poe2.compare.itemPlaceholder')"
          ></textarea>
        </label>

        <label class="item-field">
          <span class="field-eyebrow">{{ t("poe2.compare.candidateLabel") }}</span>
          <textarea
            v-model="candidateText"
            rows="4"
            :placeholder="t('poe2.compare.itemPlaceholder')"
          ></textarea>
        </label>
      </div>

      <details class="subtle-disclosure">
        <summary>{{ t("poe2.compare.characterDetails") }}</summary>
        <div class="totals-body">
          <label class="checkbox-row">
            <input v-model="totalsIncludeEquipped" type="checkbox" />
            <span>{{ t("poe2.compare.totalsIncludeEquipped") }}</span>
          </label>

          <div class="totals-grid">
            <label>
              <span>{{ t("poe2.compare.fireRes") }}</span>
              <input v-model="fireRes" inputmode="decimal" placeholder="78" />
            </label>
            <label>
              <span>{{ t("poe2.compare.coldRes") }}</span>
              <input v-model="coldRes" inputmode="decimal" placeholder="75" />
            </label>
            <label>
              <span>{{ t("poe2.compare.lightningRes") }}</span>
              <input v-model="lightningRes" inputmode="decimal" placeholder="75" />
            </label>
            <label>
              <span>{{ t("poe2.compare.chaosRes") }}</span>
              <input v-model="chaosRes" inputmode="decimal" placeholder="20" />
            </label>
            <label>
              <span>{{ t("poe2.compare.strength") }}</span>
              <input v-model="strength" inputmode="numeric" placeholder="60" />
            </label>
            <label>
              <span>{{ t("poe2.compare.dexterity") }}</span>
              <input v-model="dexterity" inputmode="numeric" placeholder="112" />
            </label>
            <label>
              <span>{{ t("poe2.compare.intelligence") }}</span>
              <input v-model="intelligence" inputmode="numeric" placeholder="45" />
            </label>
          </div>

          <div class="threat-row">
            <input
              v-model="threatDescription"
              :placeholder="t('poe2.compare.threatPlaceholder')"
            />
            <select v-model="threatDelivery" aria-label="Threat delivery">
              <option value="unknown">Hit / DoT</option>
              <option value="hit">Hit</option>
              <option value="damage_over_time">DoT</option>
            </select>
          </div>
        </div>
      </details>

      <div class="editor-actions">
        <button
          type="button"
          class="mini-primary"
          :disabled="comparing || busy || !hasInput"
          @click="runComparison"
        >
          {{ comparing ? t("poe2.compare.comparingBtn") : t("poe2.compare.compareBtn") }}
        </button>
      </div>

      <p v-if="compareError" class="response-card-alert" role="alert">{{ compareError }}</p>
    </div>
  </article>
</template>

<style scoped>
.compare-card {
  display: flex;
  flex-direction: column;
  max-height: min(60vh, 480px);
  overflow: hidden;
  color: #f1f5f7;
}

.compare-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 14px 9px 16px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}

.compare-identity {
  display: flex;
  align-items: center;
  gap: 8px;
}

.compare-title {
  font-size: 13px;
  font-weight: 600;
  color: #f1f5f7;
}

.version-tag {
  font-size: 11px;
  color: #8fa3ad;
}

.compare-body {
  padding: 12px 16px 14px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.compare-inputs {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.item-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.field-eyebrow {
  font-size: 11px;
  font-weight: 600;
  color: #9cb2bd;
}

.item-field textarea {
  resize: vertical;
  min-height: 76px;
  background: rgba(255, 255, 255, 0.04);
  color: #f1f5f7;
  border: 1px solid rgba(255, 255, 255, 0.12);
  border-radius: 11px;
  padding: 8px 10px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11.5px;
  line-height: 1.4;
}

.editor-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.subtle-disclosure summary {
  list-style: none;
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  font-size: 11.5px;
  color: #8fa3ad;
  user-select: none;
}

.subtle-disclosure summary::before {
  content: "▸";
  display: inline-block;
  font-size: 11px;
  transition: transform 0.16s ease;
}

.subtle-disclosure[open] > summary::before {
  transform: rotate(90deg);
}

@media (prefers-reduced-motion: reduce) {
  .subtle-disclosure summary::before {
    transition: none;
  }
}

.totals-body {
  margin-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.checkbox-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: #b7c6ce;
}

.totals-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(74px, 1fr));
  gap: 6px;
}

.totals-grid label {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 10.5px;
  color: #8fa3ad;
}

.totals-grid input,
.threat-row input,
.threat-row select {
  background: rgba(255, 255, 255, 0.04);
  color: #f1f5f7;
  border: 1px solid rgba(255, 255, 255, 0.12);
  border-radius: 8px;
  padding: 5px 7px;
  font-size: 12px;
}

.threat-row {
  display: grid;
  grid-template-columns: 1fr auto;
  gap: 6px;
}
</style>
