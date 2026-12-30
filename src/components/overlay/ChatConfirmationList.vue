<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "../../i18n";
import {
  formatConfirmationReason,
  type PendingConfirmationView,
} from "../../lib/campaigns";

interface Props {
  items: PendingConfirmationView[];
  busy: boolean;
  listLabel: string;
}

defineProps<Props>();
const emit = defineEmits<{
  resolve: [confirmationId: string, confirm: boolean, editedValue?: string];
}>();
const { t } = useI18n();

const editingId = ref<string | null>(null);
const editedText = ref("");

function canEdit(item: PendingConfirmationView): boolean {
  return item.concept !== "game_configuration";
}

function startEdit(item: PendingConfirmationView) {
  editingId.value = item.id;
  editedText.value = item.displayValue;
}

function cancelEdit() {
  editingId.value = null;
  editedText.value = "";
}

function submitEdit(item: PendingConfirmationView) {
  const value = editedText.value.trim();
  if (!value) return;

  editingId.value = null;
  editedText.value = "";
  emit("resolve", item.id, true, value);
}
</script>

<template>
  <ul
    v-if="items.length"
    class="chat-confirmations card-confirmations"
    :aria-label="listLabel"
  >
    <li v-for="item in items" :key="item.id" class="chat-confirm-row">
      <div class="chat-confirm-copy">
        <strong>{{ item.label }}: {{ item.displayValue }}</strong>
        <span class="chat-confirm-reason">{{ formatConfirmationReason(item.reason) }}</span>
        <span v-if="item.rationale?.trim()" class="chat-confirm-rationale">
          {{ item.rationale }}
        </span>
      </div>

      <form
        v-if="editingId === item.id"
        class="chat-confirm-edit-form"
        @submit.prevent="submitEdit(item)"
      >
        <input
          v-model="editedText"
          type="text"
          class="chat-confirm-input"
          :aria-label="t('overlay.confirmation.editAria', { label: item.label })"
          :disabled="busy"
          @keydown.esc.stop.prevent="cancelEdit"
        />
        <div class="chat-confirm-actions">
          <button
            type="submit"
            class="confirm-btn primary"
            :disabled="busy || !editedText.trim()"
          >
            {{ t("overlay.confirmation.saveAndConfirm") }}
          </button>
          <button
            type="button"
            class="confirm-btn"
            :disabled="busy"
            @click="cancelEdit"
          >
            {{ t("common.cancel") }}
          </button>
        </div>
      </form>

      <div v-else class="chat-confirm-actions">
        <button
          type="button"
          class="confirm-btn primary mini-confirm"
          :disabled="busy"
          @click="emit('resolve', item.id, true)"
        >
          {{ t("common.confirm") }}
        </button>
        <button
          v-if="canEdit(item)"
          type="button"
          class="confirm-btn mini-edit"
          :disabled="busy"
          @click="startEdit(item)"
        >
          {{ t("overlay.confirmation.editBtn") }}
        </button>
        <button
          type="button"
          class="confirm-btn mini-dismiss"
          :disabled="busy"
          @click="emit('resolve', item.id, false)"
        >
          {{ t("common.dismiss") }}
        </button>
      </div>
    </li>
  </ul>
</template>

<style scoped>
.chat-confirmations {
  list-style: none;
  margin: 4px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 190px;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
.chat-confirm-row {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px 10px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.28);
  background: rgba(56, 189, 248, 0.08);
}
.chat-confirm-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.chat-confirm-copy strong {
  font-size: 12px;
  color: #f1f5f7;
}
.chat-confirm-reason {
  font-size: 11px;
  color: #a9bbc4;
}
.chat-confirm-rationale {
  font-size: 11px;
  color: #8fa6b2;
  line-height: 1.35;
}
.chat-confirm-edit-form {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.chat-confirm-input {
  width: 100%;
  box-sizing: border-box;
  padding: 6px 8px;
  border-radius: 8px;
  border: 1px solid rgba(56, 189, 248, 0.45);
  background: rgba(15, 23, 28, 0.72);
  color: #f1f5f7;
  font-size: 12px;
}
.chat-confirm-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  flex-shrink: 0;
}
.confirm-btn {
  padding: 4px 9px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.07);
  color: #d6e2e8;
  font-size: 11px;
  cursor: pointer;
}
.confirm-btn.primary {
  border-color: rgba(56, 189, 248, 0.45);
  background: rgba(56, 189, 248, 0.18);
  color: #d8f2ff;
  font-weight: 600;
}
.confirm-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.14);
}
.confirm-btn.primary:hover:not(:disabled) {
  background: rgba(56, 189, 248, 0.28);
}
.confirm-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
