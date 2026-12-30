<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import type { NewCampaign } from "../../lib/campaigns";
import {
  isAlwaysLatestGame,
  LATEST_GAME_VERSION,
  type GameCatalogEntry,
  type GameSelection,
} from "../../lib/games";
import CampaignDlcs from "../campaigns/CampaignDlcs.vue";
import GameVersionCombobox from "../campaigns/GameVersionCombobox.vue";
import OverlayIcons from "../overlay/OverlayIcons.vue";

interface Props {
  catalog: GameCatalogEntry[];
  create: (input: NewCampaign) => Promise<void>;
}

const props = defineProps<Props>();
const emit = defineEmits<{ back: [] }>();
const { t } = useI18n();

function defaultVersionFor(entry: GameCatalogEntry | null | undefined): string {
  return isAlwaysLatestGame(entry) || entry?.versionRequired ? LATEST_GAME_VERSION : "";
}

const selectedIndex = ref(0);
const name = ref("");
const version = ref(defaultVersionFor(props.catalog[0]));
const customName = ref("");
const processHint = ref("");
const activeDlcs = ref<string[]>([]);
const confirmed = ref(false);
const noDlcs = ref(false);
const busy = ref(false);
const error = ref("");

const selectedGame = computed(() => props.catalog[selectedIndex.value] ?? null);

watch(
  selectedGame,
  (entry, previous) => {
    if (!previous && !version.value && entry) {
      version.value = defaultVersionFor(entry);
    }
  },
  { immediate: true },
);

function gameCardSubtitle(entry: GameCatalogEntry): string {
  if (entry.kind === "custom") {
    return t("onboarding.game.subtitle.custom");
  }

  return t("onboarding.game.subtitle.builtin");
}

function selectGame(index: number) {
  if (index === selectedIndex.value) return;

  selectedIndex.value = index;
  version.value = defaultVersionFor(props.catalog[index]);
  activeDlcs.value = [];
  confirmed.value = false;
  noDlcs.value = false;
  error.value = "";
}

function buildSelection(entry: GameCatalogEntry): GameSelection {
  if (entry.gameId) return { kind: "builtin", gameId: entry.gameId };

  return { kind: "custom", customName: customName.value, processHint: processHint.value };
}

async function submit() {
  if (busy.value) return;

  const entry = selectedGame.value;
  if (!entry) return;

  busy.value = true;
  error.value = "";

  try {
    await props.create({
      game: buildSelection(entry),
      name: name.value,
      gameVersion: isAlwaysLatestGame(entry) ? LATEST_GAME_VERSION : version.value,
      activeDlcs: [...activeDlcs.value],
      dlcsConfirmed: confirmed.value,
      noDlcsConfirmed: noDlcs.value,
    });
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <section class="game-step" aria-labelledby="onboarding-game-title">
    <header class="step-header">
      <p class="step-kicker">{{ t("onboarding.game.kicker") }}</p>
      <h1 id="onboarding-game-title">{{ t("onboarding.game.title") }}</h1>
      <p class="step-lead">
        {{ t("onboarding.game.lead") }}
      </p>
    </header>

    <div class="game-cards" role="group" :aria-label="t('onboarding.game.groupAria')">
      <button
        v-for="(entry, index) in catalog"
        :key="entry.gameId ?? entry.kind"
        type="button"
        class="game-card"
        :class="{ selected: index === selectedIndex }"
        :aria-pressed="index === selectedIndex"
        @click="selectGame(index)"
      >
        <span class="game-card-icon">
          <OverlayIcons name="gamepad" :size="17" />
        </span>
        <div class="game-card-text">
          <span class="game-card-title">{{ entry.displayName }}</span>
          <span class="game-card-sub">{{ gameCardSubtitle(entry) }}</span>
        </div>
        <span v-if="index === selectedIndex" class="game-card-check" aria-hidden="true">
          <OverlayIcons name="check" :size="14" />
        </span>
      </button>
    </div>

    <p v-if="error" role="alert" class="ob-error">{{ error }}</p>

    <form v-if="selectedGame" class="campaign-form" @submit.prevent="submit">
      <fieldset :disabled="busy">
        <template v-if="selectedGame.kind === 'custom'">
          <div class="field-row">
            <div class="field-group">
              <label for="ob-game-name">{{ t("campaigns.field.gameName") }}</label>
              <input id="ob-game-name" v-model="customName" required maxlength="120" autocomplete="off" />
            </div>
            <div class="field-group">
              <label for="ob-game-app">{{ t("campaigns.field.gameApp") }}</label>
              <input
                id="ob-game-app"
                v-model="processHint"
                maxlength="120"
                autocomplete="off"
                :placeholder="t('campaigns.field.gameAppPlaceholder')"
              />
            </div>
          </div>
        </template>

        <div class="field-row" :class="{ 'single-field': isAlwaysLatestGame(selectedGame) }">
          <div class="field-group">
            <label for="ob-campaign-name">{{ t("campaigns.field.campaignName") }}</label>
            <input
              id="ob-campaign-name"
              v-model="name"
              maxlength="120"
              required
              autocomplete="off"
              :placeholder="selectedGame.campaignPlaceholder"
            />
          </div>
          <div v-if="!isAlwaysLatestGame(selectedGame)" class="field-group">
            <label for="ob-game-version">
              {{ t("campaigns.field.gameVersion") }}<span v-if="!selectedGame.versionRequired"> ({{ t("common.optional") }})</span>
            </label>
            <GameVersionCombobox
              v-model="version"
              input-id="ob-game-version"
              :game-id="selectedGame.gameId"
              :custom-name="selectedGame.kind === 'custom' ? customName : null"
              :required="selectedGame.versionRequired"
              :placeholder="selectedGame.versionPlaceholder"
              :disabled="busy"
            />
          </div>
        </div>

        <CampaignDlcs
          :key="selectedIndex"
          v-model:active="activeDlcs"
          v-model:confirmed="confirmed"
          v-model:none="noDlcs"
          :game="selectedGame"
        />

        <div class="step-actions form-actions">
          <button type="button" class="ob-secondary-btn" :disabled="busy" @click="emit('back')">
            <OverlayIcons name="arrow-left" :size="14" />
            <span>{{ t("common.back") }}</span>
          </button>
          <button type="submit" class="ob-primary-btn" :disabled="busy">
            <span>{{ t("onboarding.game.submit") }}</span>
            <OverlayIcons name="arrow-right" :size="15" />
          </button>
        </div>
      </fieldset>
    </form>
  </section>
</template>

<style scoped>
.game-step {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.step-kicker {
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.8px;
  color: #38bdf8;
}

h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 650;
  color: #f4f8fa;
}

.step-lead {
  margin: 6px 0 0;
  font-size: 13px;
  line-height: 1.5;
  color: #a9bac3;
}

.game-cards {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.game-card {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  padding: 13px 14px;
  border-radius: 14px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
  color: #e9f1f5;
  text-align: left;
  transition: border-color 180ms ease, background 180ms ease, box-shadow 180ms ease;
}

.game-card:hover {
  border-color: rgba(56, 189, 248, 0.45);
  background: rgba(45, 168, 255, 0.08);
}

.game-card.selected {
  border-color: rgba(56, 189, 248, 0.72);
  background: rgba(45, 168, 255, 0.12);
  box-shadow: 0 0 0 1px rgba(56, 189, 248, 0.2);
}

.game-card-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.28);
  background: rgba(45, 168, 255, 0.14);
  color: #7dd3fc;
  flex-shrink: 0;
}

.game-card-text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
  min-width: 0;
}

.game-card-title {
  font-size: 13.5px;
  font-weight: 600;
  color: #f4f8fa;
}

.game-card-sub {
  font-size: 11.5px;
  line-height: 1.4;
  color: #97aab4;
}

.game-card-check {
  color: #7dd3fc;
  flex-shrink: 0;
}

.ob-error {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 12px;
}

.campaign-form fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}

.field-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 10px;
}

.field-row.single-field {
  grid-template-columns: 1fr;
}

.field-group {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.field-group label {
  font-size: 12px;
  color: #d5e0e5;
}

.field-group input {
  width: 100%;
  padding: 9px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.76);
  color: #f1f5f7;
  font-size: 13px;
}

.field-group input:focus-visible {
  outline: none;
  border-color: rgba(56, 189, 248, 0.65);
}

.form-actions {
  margin-top: 16px;
}

@media (max-width: 640px) {
  .game-cards,
  .field-row {
    grid-template-columns: 1fr;
  }
}
</style>
