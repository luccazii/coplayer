<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import type { Chat } from "../../lib/campaigns";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  chats: Chat[];
  activeChatId?: string;
  desktop: boolean;
  busy: boolean;
  analyzing: boolean;
  addingChat: boolean;
  threadOpen: boolean;
  messageCount: number;
}

const props = defineProps<Props>();
const open = defineModel<boolean>("open", { required: true });
const newChatTitle = defineModel<string>("title", { required: true });
const emit = defineEmits<{
  startChat: [];
  createChat: [];
  cancelChat: [];
  selectChat: [id: string];
  toggleHistory: [];
}>();

const newChatInput = ref<HTMLInputElement | null>(null);
watch(() => props.addingChat, async (adding) => {
  if (!adding) return;

  await nextTick();
  newChatInput.value?.focus();
});
</script>

<template>
  <aside
    v-if="open"
    class="glass-panel left-panel"
    aria-label="Conversas da campanha"
  >
    <div class="panel-header">
      <div class="panel-title">
        <OverlayIcons name="brand" :size="17" class="brand-glyph" />
        <h2>Conversas</h2>
      </div>
      <button
        type="button"
        class="icon-action"
        :disabled="busy || !desktop"
        aria-label="Nova conversa"
        title="Nova conversa"
        @click="emit('startChat')"
      >
        <OverlayIcons name="plus" :size="16" />
      </button>
    </div>

    <form v-if="addingChat" class="inline-chat-form" @submit.prevent="emit('createChat')">
      <input
        ref="newChatInput"
        v-model="newChatTitle"
        maxlength="120"
        required
        placeholder="Título da conversa…"
        aria-label="Título da nova conversa"
      />
      <div class="inline-chat-actions">
        <button type="submit" class="mini-primary" :disabled="busy || !newChatTitle.trim()">
          Criar
        </button>
        <button
          type="button"
          class="mini-ghost"
          @click="emit('cancelChat')"
        >
          Cancelar
        </button>
      </div>
    </form>

    <ul v-if="chats.length" class="chat-list" role="list">
      <li v-for="chat in chats" :key="chat.id">
        <button
          type="button"
          class="chat-row"
          :class="{ active: activeChatId === chat.id }"
          :aria-current="activeChatId === chat.id ? 'true' : undefined"
          :disabled="busy"
          @click="emit('selectChat', chat.id)"
        >
          <span
            v-if="activeChatId === chat.id"
            class="active-dot"
            :class="{ pulsing: analyzing }"
            aria-hidden="true"
          ></span>
          <OverlayIcons v-else name="chat" :size="15" class="row-icon" />
          <span class="row-label">{{ chat.title }}</span>
        </button>
      </li>
    </ul>
    <p v-else class="panel-empty">
      {{ desktop ? "Nenhuma conversa ainda." : "Abra no app desktop." }}
    </p>

    <div class="panel-divider"></div>

    <button
      type="button"
      class="history-btn"
      :aria-expanded="threadOpen"
      :disabled="!activeChatId"
      @click="emit('toggleHistory')"
    >
      <OverlayIcons name="history" :size="15" />
      <span>Histórico</span>
      <span v-if="messageCount" class="count-badge">
        {{ messageCount }}
      </span>
    </button>

    <button
      type="button"
      class="edge-key edge-right"
      aria-label="Recolher Conversas (F1)"
      title="Alternar Conversas (F1)"
      @click="open = false"
    >
      <span class="led-bar" aria-hidden="true"></span>
      <span>F1</span>
    </button>
  </aside>

  <button
    v-else
    type="button"
    class="collapsed-tab tab-left"
    aria-label="Abrir Conversas (F1)"
    title="Abrir Conversas (F1)"
    @click="open = true"
  >
    <span class="led-bar" aria-hidden="true"></span>
    <span>F1</span>
  </button>
</template>

<style scoped>
.panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 12px;
  padding: 0 2px;
}
.panel-title {
  display: flex;
  align-items: center;
  gap: 8px;
}
.brand-glyph {
  color: #cbd5dc;
}
.panel-header h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 500;
  letter-spacing: -0.2px;
  color: #f1f5f7;
}
/* Chat list */
.inline-chat-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 10px;
  padding: 10px;
  border-radius: 14px;
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
}
.inline-chat-form input {
  width: 100%;
  padding: 7px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.72);
  color: #f1f5f7;
  font-size: 12px;
}
.inline-chat-actions {
  display: flex;
  gap: 6px;
  justify-content: flex-end;
}

.chat-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
  min-height: 0;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
@supports not (scrollbar-color: auto) {
  .chat-list { scrollbar-width: auto; }
  .chat-list::-webkit-scrollbar { width: 5px; }
  .chat-list::-webkit-scrollbar-thumb { background: rgba(159, 176, 184, 0.45); border-radius: 5px; }
}
.chat-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 11px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: transparent;
  color: #cfdbe0;
  font-size: 13px;
  text-align: left;
  transition: background 140ms ease, color 140ms ease;
}
.chat-row:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.07);
  color: #f1f5f7;
}
.chat-row.active {
  background: rgba(255, 255, 255, 0.1);
  border-color: rgba(255, 255, 255, 0.09);
  color: #ffffff;
  font-weight: 500;
}
.row-icon {
  color: #8fa3ad;
  flex-shrink: 0;
}
.row-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.history-btn {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: #b7c6ce;
  font-size: 13px;
  text-align: left;
}
.history-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.08);
  color: #f1f5f7;
}
.count-badge {
  margin-left: auto;
  padding: 2px 7px;
  border-radius: 999px;
  background: rgba(45, 168, 255, 0.18);
  color: #7dd3fc;
  font-size: 11px;
}
</style>
