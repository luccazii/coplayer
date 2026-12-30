<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import type { Poe2ChatEconomyPrompt, Poe2EconomyMode } from "../../lib/campaigns";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  prompt: Poe2ChatEconomyPrompt;
  busy: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  confirm: [selection: { league: string | null; mode: Poe2EconomyMode }];
  cancel: [];
}>();
const { t } = useI18n();

const selectedMode = ref<Poe2EconomyMode>(props.prompt.currentMode ?? "trade");
const selectedLeague = ref(props.prompt.currentLeague ?? props.prompt.knownLeagues[0] ?? "");
const customLeague = ref("");

watch(
  () => props.prompt,
  (next) => {
    selectedMode.value = next.currentMode ?? "trade";
    selectedLeague.value = next.currentLeague ?? next.knownLeagues[0] ?? "";
    customLeague.value = "";
  },
);

const effectiveLeague = computed(() => {
  const custom = customLeague.value.trim();
  if (custom) return custom;

  const picked = selectedLeague.value.trim();

  return picked || null;
});

const canSubmit = computed(() => {
  if (props.busy) return false;

  if (selectedMode.value === "ssf") return true;

  return !!effectiveLeague.value;
});

function pickLeague(league: string) {
  selectedLeague.value = league;
  customLeague.value = "";
}

function submit() {
  if (!canSubmit.value) return;

  emit("confirm", {
    league: effectiveLeague.value,
    mode: selectedMode.value,
  });
}
</script>

<template>
  <section
    class="glass-panel economy-prompt-card"
    role="region"
    :aria-label="t('poe2.economy.promptTitle')"
  >
    <header class="economy-prompt-head">
      <div class="economy-prompt-title">
        <span class="prompt-dot" aria-hidden="true"></span>
        <strong>{{ t("poe2.economy.promptTitle") }}</strong>
      </div>
      <button
        type="button"
        class="icon-action small"
        :aria-label="t('common.cancel')"
        :disabled="busy"
        @click="emit('cancel')"
      >
        <OverlayIcons name="close" :size="14" />
      </button>
    </header>

    <p class="economy-prompt-message">{{ prompt.message }}</p>

    <div class="prompt-group">
      <span class="prompt-label">{{ t("poe2.economy.modeLabel") }}</span>
      <div class="chip-row" role="radiogroup" :aria-label="t('poe2.economy.modeLabel')">
        <button
          type="button"
          class="choice-chip"
          role="radio"
          :aria-checked="selectedMode === 'trade'"
          :class="{ selected: selectedMode === 'trade' }"
          :disabled="busy"
          @click="selectedMode = 'trade'"
        >
          {{ t("poe2.economy.modeTrade") }}
        </button>
        <button
          type="button"
          class="choice-chip"
          role="radio"
          :aria-checked="selectedMode === 'ssf'"
          :class="{ selected: selectedMode === 'ssf' }"
          :disabled="busy"
          @click="selectedMode = 'ssf'"
        >
          {{ t("poe2.economy.modeSsf") }}
        </button>
      </div>
    </div>

    <div v-if="selectedMode === 'trade'" class="prompt-group">
      <span class="prompt-label">{{ t("poe2.economy.leagueLabel") }}</span>
      <div v-if="prompt.knownLeagues.length" class="chip-row">
        <button
          v-for="league in prompt.knownLeagues"
          :key="league"
          type="button"
          class="choice-chip"
          :class="{ selected: !customLeague.trim() && selectedLeague === league }"
          :disabled="busy"
          @click="pickLeague(league)"
        >
          {{ league }}
        </button>
      </div>
      <input
        v-model="customLeague"
        type="text"
        class="custom-league-input"
        :placeholder="t('poe2.economy.customLeaguePlaceholder')"
        :disabled="busy"
        @keydown.enter.prevent="submit"
      />
    </div>
    <p v-else class="ssf-note">{{ t("poe2.economy.ssfLeagueOptional") }}</p>

    <footer class="economy-prompt-actions">
      <button
        type="button"
        class="action-btn primary"
        :disabled="!canSubmit"
        @click="submit"
      >
        {{ t("poe2.economy.saveAndContinue") }}
      </button>
      <button
        type="button"
        class="action-btn"
        :disabled="busy"
        @click="emit('cancel')"
      >
        {{ t("common.cancel") }}
      </button>
    </footer>
  </section>
</template>

<style scoped>
.economy-prompt-card {
  border-radius: 16px;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 9px;
  border-color: rgba(56, 189, 248, 0.36);
}
.economy-prompt-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.economy-prompt-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: #e2f2fb;
}
.prompt-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #38bdf8;
  box-shadow: 0 0 8px rgba(56, 189, 248, 0.7);
}
.economy-prompt-message {
  margin: 0;
  font-size: 12px;
  color: #cbd8df;
  line-height: 1.4;
}
.prompt-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.prompt-label {
  font-size: 10px;
  letter-spacing: 0.8px;
  text-transform: uppercase;
  color: #8fa6b2;
}
.chip-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.choice-chip {
  padding: 5px 10px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #d6e2e8;
  font-size: 12px;
  cursor: pointer;
}
.choice-chip.selected {
  border-color: rgba(56, 189, 248, 0.65);
  background: rgba(56, 189, 248, 0.22);
  color: #f0f9ff;
  font-weight: 600;
}
.choice-chip:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.13);
}
.custom-league-input {
  width: 100%;
  box-sizing: border-box;
  padding: 6px 10px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(15, 23, 28, 0.72);
  color: #f1f5f7;
  font-size: 12px;
}
.ssf-note {
  margin: 0;
  font-size: 11px;
  color: #9bb1bc;
}
.economy-prompt-actions {
  display: flex;
  gap: 8px;
  padding-top: 2px;
}
.action-btn {
  padding: 6px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.07);
  color: #d6e2e8;
  font-size: 12px;
  cursor: pointer;
}
.action-btn.primary {
  border-color: rgba(56, 189, 248, 0.55);
  background: rgba(56, 189, 248, 0.22);
  color: #f0f9ff;
  font-weight: 600;
}
.action-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
