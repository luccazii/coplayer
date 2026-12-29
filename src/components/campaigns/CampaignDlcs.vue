<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "../../i18n";
import type { GameCatalogEntry } from "../../lib/games";

const props = defineProps<{ game: GameCatalogEntry }>();
const { t } = useI18n();
const active = defineModel<string[]>("active", { required: true });
const confirmed = defineModel<boolean>("confirmed", { required: true });
const none = defineModel<boolean>("none", { required: true });
const draft = ref("");
const checklist = computed(() => props.game.dlcPolicy === "confirmable_checklist");
const extra = computed(() => active.value.filter((name) => !props.game.knownDlcs.includes(name)));

function clearConfirmation() {
  confirmed.value = false;
  none.value = false;
}

function addDlc() {
  const name = draft.value.trim();
  if (!name) return;

  const matches = (item: string) => item.toLowerCase() === name.toLowerCase();
  if (!active.value.some(matches)) {
    active.value = [...active.value, props.game.knownDlcs.find(matches) ?? name];
    clearConfirmation();
  }

  draft.value = "";
}

function removeDlc(name: string) {
  active.value = active.value.filter((item) => item !== name);
  clearConfirmation();
}
</script>

<template>
  <section v-if="game.dlcPolicy !== 'unsupported'" class="dlc-fields">
    <template v-if="checklist">
      <h3>{{ t("campaigns.dlcs.checklistTitle") }}</h3>
      <p>{{ t("campaigns.dlcs.checklistHint") }}</p>
      <ul class="dlc-list">
        <li v-for="name in game.knownDlcs" :key="name">
          <label class="check-row">
            <input v-model="active" type="checkbox" :value="name" @change="clearConfirmation" />
            {{ name }}
          </label>
        </li>
      </ul>
    </template>
    <h3 v-else>{{ t("campaigns.dlcs.optionalTitle") }}</h3>
    <div class="dlc-entry dlc-add-row">
      <input
        v-model="draft"
        maxlength="120"
        autocomplete="off"
        :aria-label="t('campaigns.dlcs.inputAria')"
        :placeholder="t('campaigns.dlcs.inputPlaceholder')"
        @keydown.enter.prevent="addDlc"
      />
      <button type="button" :disabled="!draft.trim()" @click="addDlc">{{ t("common.add") }}</button>
    </div>
    <ul v-if="extra.length" class="dlc-chips">
      <li v-for="name in extra" :key="name">
        {{ name }}
        <button type="button" :aria-label="t('campaigns.dlcs.removeAria', { name })" @click="removeDlc(name)">×</button>
      </li>
    </ul>
    <template v-if="checklist">
      <label class="check-row confirm-row">
        <input v-model="confirmed" type="checkbox" required />
        {{ t("campaigns.dlcs.confirmChecklist") }}
      </label>
      <label v-if="!active.length" class="check-row confirm-row">
        <input v-model="none" type="checkbox" required />
        {{ t("campaigns.dlcs.confirmNone") }}
      </label>
    </template>
  </section>
</template>

<style scoped>
.dlc-fields { font-size: 12px; color: #d5e0e5; }
h3 { margin: 14px 0 6px; font-size: 14px; }
p { margin: 0; color: #9fb0b8; }
button, .dlc-entry input {
  color: inherit;
  border-radius: 9px;
  background: #ffffff0b;
  border: 1px solid #ffffff20;
  padding: 9px;
  font-size: inherit;
}
button:hover { background: #ffffff20; }
.dlc-chips { display: flex; flex-wrap: wrap; gap: 6px; padding: 0; list-style: none; }
.dlc-chips li { border-radius: 12px; background: #ffffff12; padding-left: 9px; overflow-wrap: anywhere; }
.dlc-chips button { background: transparent; border: none; padding: 5px 9px; }
.dlc-entry {
  display: flex;
  gap: 8px;
  align-items: center;
}
.dlc-entry input {
  flex: 1;
  min-width: 0;
}
.dlc-list {
  list-style: none;
  margin: 10px 0 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(190px, 100%), 1fr));
  gap: 6px;
}
.dlc-list li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 7px 10px;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.04);
  border: 1px solid rgba(255, 255, 255, 0.08);
}
.check-row {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  cursor: pointer;
}
.check-row input {
  margin-top: 2px;
  accent-color: #2da8ff;
}
.confirm-row {
  margin-top: 12px;
}
</style>
