<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { NewCampaign } from "../../lib/campaigns";
import { bindDialogLightDismiss } from "../../lib/dialog";
import OverlayIcons from "../overlay/OverlayIcons.vue";

const props = defineProps<{ create: (input: NewCampaign) => Promise<void> }>();
const emit = defineEmits<{ close: [] }>();
const dialog = ref<HTMLDialogElement | null>(null);
const name = ref("");
const version = ref("");
const dlcs = ref<{ name: string; active: boolean }[]>([]);
const dlcName = ref("");
const confirmed = ref(false);
const noDlcs = ref(false);
const busy = ref(false);
const error = ref("");
let stopDismiss = () => {};

const activeDlcs = computed(() => dlcs.value.filter((item) => item.active).map((item) => item.name));

function reset() {
  name.value = "";
  version.value = "";
  dlcs.value = [];
  dlcName.value = "";
  confirmed.value = false;
  noDlcs.value = false;
  error.value = "";
}

function addDlc() {
  const trimmed = dlcName.value.trim();
  if (!trimmed) return;

  dlcs.value.push({ name: trimmed, active: false });
  dlcName.value = "";
  confirmed.value = false;
  noDlcs.value = false;
}

async function submit() {
  if (busy.value) return;

  busy.value = true;
  error.value = "";

  try {
    await props.create({
      name: name.value,
      gameVersion: version.value,
      activeDlcs: activeDlcs.value,
      dlcsConfirmed: confirmed.value,
      noDlcsConfirmed: noDlcs.value,
    });

    reset();
    dialog.value?.close();
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}

function open() {
  error.value = "";
  dialog.value?.showModal();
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
        <p class="dialog-kicker">VICTORIA 3</p>
        <h1 id="create-campaign-title">Nova campanha</h1>
      </div>
      <button type="button" class="icon-btn" aria-label="Fechar" @click="close">
        <OverlayIcons name="close" :size="16" />
      </button>
    </div>

    <p class="dialog-note">
      Informe a configuração ativa no jogo. País, data e objetivos podem ficar para depois.
    </p>

    <p v-if="error" role="alert" class="dialog-error">{{ error }}</p>

    <form @submit.prevent="submit">
      <fieldset :disabled="busy">
        <label for="ov-campaign-name">Nome da campanha</label>
        <input
          id="ov-campaign-name"
          v-model="name"
          autofocus
          maxlength="120"
          required
          autocomplete="off"
          placeholder="Ex.: Brasil 1836"
        />

        <label for="ov-game-version">Versão do jogo</label>
        <input
          id="ov-game-version"
          v-model="version"
          maxlength="80"
          required
          autocomplete="off"
          placeholder="Digite a versão exibida no jogo"
        />

        <h2>Checklist de DLCs ativas</h2>
        <p class="dialog-note">
          Adicione os nomes manualmente e marque somente as DLCs ativas. Ter comprado uma DLC não significa que ela está ativa. Nenhuma começa marcada.
        </p>

        <label for="ov-dlc-name">Nome da DLC</label>
        <div class="dlc-entry">
          <input
            id="ov-dlc-name"
            v-model="dlcName"
            maxlength="120"
            autocomplete="off"
            placeholder="Adicionar DLC ao checklist"
            @keydown.enter.prevent="addDlc"
          />
          <button type="button" class="secondary-btn" :disabled="!dlcName.trim()" @click="addDlc">
            Adicionar
          </button>
        </div>

        <ul v-if="dlcs.length" class="dlc-list">
          <li v-for="(dlc, index) in dlcs" :key="index">
            <label class="check-row">
              <input
                v-model="dlc.active"
                type="checkbox"
                @change="confirmed = false; noDlcs = false"
              />
              <span>{{ dlc.name }}</span>
            </label>
            <button
              type="button"
              class="ghost-btn"
              :aria-label="`Remover ${dlc.name}`"
              @click="dlcs.splice(index, 1); confirmed = false; noDlcs = false"
            >
              Remover
            </button>
          </li>
        </ul>

        <label class="check-row confirm-row">
          <input v-model="confirmed" type="checkbox" />
          <span>Revisei e confirmo o checklist de DLCs ativas.</span>
        </label>

        <label v-if="!activeDlcs.length" class="check-row confirm-row">
          <input v-model="noDlcs" type="checkbox" />
          <span>Confirmo que esta campanha está sem DLCs ativas.</span>
        </label>

        <div class="dialog-actions">
          <button type="button" class="secondary-btn" @click="close">Cancelar</button>
          <button type="submit" class="primary-btn" :disabled="busy">Criar campanha</button>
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
input:not([type="checkbox"]) {
  width: 100%;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.72);
  color: #f1f5f7;
  font-size: 13px;
}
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
  display: flex;
  flex-direction: column;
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
