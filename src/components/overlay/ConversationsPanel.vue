<script setup lang="ts">
import { useI18n } from "../../i18n";
import type { Chat } from "../../lib/campaigns";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  chats: Chat[];
  activeChatId?: string;
  desktop: boolean;
  busy: boolean;
  analyzing: boolean;
  threadOpen: boolean;
  messageCount: number;
}

defineProps<Props>();
const open = defineModel<boolean>("open", { required: true });
const emit = defineEmits<{
  createChat: [];
  selectChat: [id: string];
  toggleHistory: [];
}>();
const { t } = useI18n();
</script>

<template>
  <aside
    v-if="open"
    class="glass-panel left-panel"
    :aria-label="t('overlay.panel.conversations.aria')"
  >
    <div class="panel-header">
      <div class="panel-title">
        <img src="/coplayer.png" alt="" width="20" height="20" draggable="false" />
        <h2>{{ t("overlay.panel.conversations.title") }}</h2>
      </div>
      <button
        type="button"
        class="icon-action"
        :disabled="busy || !desktop"
        :aria-label="t('overlay.panel.conversations.new')"
        :title="t('overlay.panel.conversations.new')"
        @click="emit('createChat')"
      >
        <OverlayIcons name="plus" :size="16" />
      </button>
    </div>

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
      {{ desktop ? t("overlay.panel.conversations.emptyDesktop") : t("overlay.panel.conversations.emptyWeb") }}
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
      <span>{{ t("overlay.panel.conversations.history") }}</span>
      <span v-if="messageCount" class="count-badge">
        {{ messageCount }}
      </span>
    </button>

    <button
      type="button"
      class="edge-key edge-right"
      :aria-label="t('overlay.panel.conversations.collapseAria')"
      :title="t('overlay.panel.conversations.toggleTitle')"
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
    :aria-label="t('overlay.panel.conversations.openAria')"
    :title="t('overlay.panel.conversations.openAria')"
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
.panel-header h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 500;
  letter-spacing: -0.2px;
  color: #f1f5f7;
}
/* Chat list */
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
