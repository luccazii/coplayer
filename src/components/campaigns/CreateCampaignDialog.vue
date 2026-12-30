<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "../../i18n";
import CampaignDlcs from "./CampaignDlcs.vue";
import GameVersionCombobox from "./GameVersionCombobox.vue";
import {
  isAlwaysLatestGame,
  LATEST_GAME_VERSION,
  type GameCatalogEntry,
  type GameSelection,
} from "../../lib/games";
import type { NewCampaign } from "../../lib/campaigns";
import { bindDialogLightDismiss } from "../../lib/dialog";
import OverlayIcons from "../overlay/OverlayIcons.vue";

const props = defineProps<{ catalog: GameCatalogEntry[]; create: (input: NewCampaign) => Promise<void> }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
function defaultVersionFor(entry: GameCatalogEntry | undefined): string {
  return isAlwaysLatestGame(entry) || entry?.versionRequired ? LATEST_GAME_VERSION : "";
}

const dialog = ref<HTMLDialogElement | null>(null);
const versionCombobox = ref<InstanceType<typeof GameVersionCombobox> | null>(null);
const name = ref("");
const gameIndex = ref(0);
const game = computed(() => props.catalog[gameIndex.value]);
const version = ref(defaultVersionFor(props.catalog[0]));
const customName = ref("");
const processHint = ref("");
const activeDlcs = ref<string[]>([]);
const confirmed = ref(false);
const noDlcs = ref(false);
const busy = ref(false);
const error = ref("");
let stopDismiss = () => {};

function selection(): GameSelection {
  const gameId = game.value.gameId;
  if (gameId) return { kind: "builtin", gameId };

  return { kind: "custom", customName: customName.value, processHint: processHint.value };
}

function resetConfiguration() {
  version.value = defaultVersionFor(game.value);
  activeDlcs.value = [];
  confirmed.value = false;
  noDlcs.value = false;
  error.value = "";
}

async function submit() {
  if (busy.value) return;

  busy.value = true;
  error.value = "";

  try {
    await props.create({
      game: selection(),
      name: name.value,
      gameVersion: isAlwaysLatestGame(game.value) ? LATEST_GAME_VERSION : version.value,
      activeDlcs: [...activeDlcs.value],
      dlcsConfirmed: confirmed.value,
      noDlcsConfirmed: noDlcs.value,
    });

    name.value = "";
    customName.value = "";
    processHint.value = "";
    gameIndex.value = 0;
    resetConfiguration();
    dialog.value?.close();
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}

function open() {
  error.value = "";
  if (!version.value && (isAlwaysLatestGame(game.value) || game.value?.versionRequired)) {
    version.value = LATEST_GAME_VERSION;
  }
  dialog.value?.showModal();
  versionCombobox.value?.refresh();
}

function close() {
  dialog.value?.close();
}

onMounted(() => {
  if (dialog.value) stopDismiss = bindDialogLightDismiss(dialog.value);
});
onBeforeUnmount(() => stopDismiss());

defineExpose({ open, close });
</script>

<template>
  <dialog
    ref="dialog"
    class="overlay-dialog"
    closedby="any"
    aria-labelledby="create-campaign-title"
    @close="emit('close')"
  >
    <div class="dialog-head">
      <div>
        <p class="dialog-kicker">
          <template v-if="game.kind === 'custom'">{{ t("campaigns.customKicker") }}</template>
          <template v-else>{{ game.displayName }}</template>
        </p>
        <h1 id="create-campaign-title">{{ t("campaigns.newTitle") }}</h1>
      </div>
      <button type="button" class="icon-btn" :aria-label="t('common.close')" @click="close">
        <OverlayIcons name="close" :size="16" />
      </button>
    </div>

    <p class="dialog-note">
      {{ t("campaigns.createNote") }}
    </p>

    <p v-if="error" role="alert" class="dialog-error">{{ error }}</p>

    <form @submit.prevent="submit">
      <fieldset :disabled="busy">
        <label for="ov-game">{{ t("campaigns.field.game") }}</label>
        <select id="ov-game" v-model="gameIndex" @change="resetConfiguration">
          <option v-for="(entry, index) in catalog" :key="entry.gameId ?? entry.kind" :value="index">
            {{ entry.displayName }}
          </option>
        </select>
        <template v-if="game.kind === 'custom'">
          <label for="ov-game-name">{{ t("campaigns.field.gameName") }}</label>
          <input id="ov-game-name" v-model="customName" required maxlength="120" />
          <label for="ov-game-app">{{ t("campaigns.field.gameApp") }}</label>
          <input
            id="ov-game-app"
            v-model="processHint"
            maxlength="120"
            :placeholder="t('campaigns.field.gameAppPlaceholder')"
          />
          <p class="dialog-note">{{ t("campaigns.field.gameAppHint") }}</p>
        </template>

        <label for="ov-campaign-name">{{ t("campaigns.field.campaignName") }}</label>
        <input
          id="ov-campaign-name"
          v-model="name"
          autofocus
          maxlength="120"
          required
          autocomplete="off"
          :placeholder="game.campaignPlaceholder"
        />

        <template v-if="!isAlwaysLatestGame(game)">
          <label for="ov-game-version">
            {{ t("campaigns.field.gameVersion") }}<span v-if="!game.versionRequired"> ({{ t("common.optional") }})</span>
          </label>
          <GameVersionCombobox
            ref="versionCombobox"
            v-model="version"
            input-id="ov-game-version"
            :game-id="game.gameId"
            :custom-name="game.kind === 'custom' ? customName : null"
            :required="game.versionRequired"
            :placeholder="game.versionPlaceholder"
            :disabled="busy"
          />
        </template>

        <CampaignDlcs
          :key="gameIndex"
          v-model:active="activeDlcs"
          v-model:confirmed="confirmed"
          v-model:none="noDlcs"
          :game="game"
        />

        <div class="dialog-actions">
          <button type="button" class="secondary-btn" @click="close">{{ t("common.cancel") }}</button>
          <button type="submit" class="primary-btn" :disabled="busy">{{ t("campaigns.createBtn") }}</button>
        </div>
      </fieldset>
    </form>
  </dialog>
</template>

<style scoped>
.overlay-dialog[open] {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.overlay-dialog {
  width: min(520px, calc(100vw - 32px));
  max-height: calc(100vh - 48px);
  overflow-y: auto;
  padding: 22px 24px;
  border-radius: 20px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(14, 19, 22, 0.94);
  color: #f1f5f7;
  box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
  overscroll-behavior: contain;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .overlay-dialog { scrollbar-width: auto; }
  .overlay-dialog::-webkit-scrollbar { width: 6px; }
  .overlay-dialog::-webkit-scrollbar-thumb { background: rgba(159, 176, 184, 0.45); border-radius: 6px; }
}
.overlay-dialog::backdrop {
  background: rgba(6, 10, 12, 0.56);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
  overflow: hidden;
  overscroll-behavior: contain;
}
.dialog-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}
.dialog-kicker {
  text-transform: uppercase;
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.6px;
  color: #38bdf8;
}
h1 {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
}
h2 {
  margin: 18px 0 6px;
  font-size: 14px;
  font-weight: 600;
  color: #e2eaee;
}
.dialog-note {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: #9fb0b8;
}
.dialog-error {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 12px;
}
fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}
label {
  display: block;
  margin: 12px 0 6px;
  font-size: 12px;
  color: #d5e0e5;
}
select, input {
  width: 100%;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.72);
  color: #f1f5f7;
  font-size: 13px;
}
.dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 18px;
}
.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #d5e0e5;
}
.primary-btn,
.secondary-btn,
.ghost-btn {
  border-radius: 10px;
  padding: 9px 14px;
  font-size: 12px;
  font-weight: 500;
}
.primary-btn {
  border: 1px solid rgba(56, 189, 248, 0.65);
  background: #2da8ff;
  color: #06131c;
}
.primary-btn:hover:not(:disabled) {
  background: #53bcff;
}
.secondary-btn {
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
}
.secondary-btn:hover:not(:disabled),
.icon-btn:hover:not(:disabled),
.ghost-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.12);
}
.ghost-btn {
  border: 0;
  background: transparent;
  color: #9fb0b8;
  padding: 5px 8px;
}
</style>
