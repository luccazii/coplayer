<script setup lang="ts">
import { computed, ref } from "vue";
import type { Attachment } from "../../lib/attachments";
import OverlayIcons from "./OverlayIcons.vue";

interface Props {
  attachments: Attachment[];
  maxAttachments?: number;
  cameraTooltip: string;
  desktop: boolean;
  activeChat: boolean;
  busy: boolean;
  dirty: boolean;
  canSubmit: boolean;
  canSend: boolean;
  providerStarting?: boolean;
}

const props = defineProps<Props>();
const draft = defineModel<string>("draft", { required: true });
const emit = defineEmits<{
  capture: [];
  preview: [image: Attachment];
  remove: [id: string];
  save: [];
  submitLocal: [];
  send: [];
}>();

const input = ref<HTMLTextAreaElement | null>(null);
defineExpose({ focus: () => input.value?.focus() });

const sendTooltip = computed(() => {
  if (props.canSend) return "Enviar ao ChatGPT pela assinatura";

  if (props.providerStarting) return "Conectando assinatura ChatGPT em segundo plano…";

  return "Conecte sua assinatura ChatGPT nas configurações (⚙)";
});

function onComposerKeydown(event: KeyboardEvent) {
  if (event.key !== "Enter" || event.shiftKey) return;

  event.preventDefault();
  if (!props.busy && props.canSubmit && props.canSend) emit("send");
}
</script>

<template>
  <div class="input-bar" :aria-busy="busy">
    <button
      type="button"
      class="bar-icon-btn"
      :disabled="busy || !desktop || !activeChat"
      :title="cameraTooltip"
      :aria-label="cameraTooltip"
      @click="emit('capture')"
    >
      <OverlayIcons name="camera" :size="18" />
    </button>

    <div
      v-if="attachments.length"
      class="inline-chips"
      aria-label="Capturas anexadas ao rascunho"
    >
      <div
        v-for="(image, index) in attachments"
        :key="image.id"
        class="capture-chip"
        :class="{ broken: !image.available }"
        :title="image.name"
      >
        <button
          v-if="image.available"
          type="button"
          class="chip-thumb"
          :aria-label="`Ampliar Captura ${index + 1}`"
          @click="emit('preview', image)"
        >
          <img :src="image.previewDataUrl" :alt="image.name" />
        </button>
        <span v-else class="chip-broken" role="alert">!</span>
        <span class="chip-label">
          {{ image.available ? `Captura ${index + 1}` : "Ausente" }}
        </span>
        <button
          type="button"
          class="chip-remove"
          :disabled="busy"
          :aria-label="`Remover Captura ${index + 1}`"
          @click="emit('remove', image.id)"
        >
          <OverlayIcons name="close" :size="11" />
        </button>
      </div>
      <span v-if="maxAttachments !== undefined && attachments.length > 1" class="chips-count">
        {{ attachments.length }}/{{ maxAttachments }}
      </span>
    </div>

    <textarea
      ref="input"
      v-model="draft"
      rows="1"
      maxlength="16000"
      :disabled="busy || !desktop || !activeChat"
      placeholder="Pergunte ao Coplayer ou compare caminhos..."
      aria-label="Pergunte ao Coplayer ou compare caminhos"
      @keydown="onComposerKeydown"
    ></textarea>

    <button
      v-if="dirty && activeChat"
      type="button"
      class="bar-subtle-btn"
      :disabled="busy"
      title="Salvar rascunho neste dispositivo"
      @click="emit('save')"
    >
      Salvar
    </button>

    <button
      v-if="canSubmit && !canSend && activeChat"
      type="button"
      class="bar-subtle-btn"
      :disabled="busy"
      title="Registrar mensagem localmente sem enviar à IA"
      @click="emit('submitLocal')"
    >
      Local
    </button>

    <button
      type="button"
      class="bar-send-btn"
      :class="{ ready: canSubmit && canSend }"
      :disabled="busy || !canSubmit || !canSend"
      :title="sendTooltip"
      aria-label="Enviar ao ChatGPT"
      @click="emit('send')"
    >
      <OverlayIcons name="send" :size="16" />
    </button>
  </div>
</template>

<style scoped>
/* Input Bar with Inline Capture Chips (PR #23) */
.input-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(14, 20, 23, 0.9);
  backdrop-filter: blur(22px) saturate(1.15);
  -webkit-backdrop-filter: blur(22px) saturate(1.15);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.12),
    0 14px 40px rgba(0, 0, 0, 0.56);
}
.input-bar:focus-within {
  border-color: rgba(56, 189, 248, 0.52);
}
.bar-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  border: 0;
  background: transparent;
  color: #c7d5dc;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease;
}
.bar-icon-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.1);
  color: #ffffff;
}
.inline-chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.capture-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 6px 3px 4px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
  font-size: 12px;
}
.capture-chip.broken {
  border-color: rgba(251, 113, 133, 0.55);
  background: rgba(127, 29, 29, 0.35);
}
.chip-thumb {
  width: 28px;
  height: 20px;
  padding: 0;
  border: 0;
  border-radius: 5px;
  overflow: hidden;
  background: #000;
  flex-shrink: 0;
}
.chip-thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.chip-broken {
  font-size: 11px;
  font-weight: 700;
  color: #fecdd3;
  padding: 0 4px;
}
.chip-label {
  white-space: nowrap;
}
.chip-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 999px;
  border: 0;
  background: transparent;
  color: #9fb0b8;
}
.chip-remove:hover {
  background: rgba(255, 255, 255, 0.16);
  color: #ffffff;
}
.chips-count {
  font-size: 11px;
  color: #7dd3fc;
}

.input-bar textarea {
  flex: 1 1 200px;
  min-width: 0;
  resize: none;
  border: 0;
  background: transparent;
  color: #f1f5f7;
  font-size: 14px;
  line-height: 1.4;
  padding: 6px 4px;
  max-height: 110px;
}
.input-bar textarea::placeholder {
  color: #8fa3ad;
}
.input-bar textarea:focus-visible {
  outline: none;
}
.bar-subtle-btn {
  padding: 5px 10px;
  border-radius: 9px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #d5e0e5;
  font-size: 11px;
  flex-shrink: 0;
}
.bar-send-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 999px;
  border: 0;
  background: rgba(255, 255, 255, 0.1);
  color: #9fb0b8;
  flex-shrink: 0;
  transition: background 140ms ease, color 140ms ease, scale 140ms ease;
}
.bar-send-btn.ready {
  background: #2da8ff;
  color: #ffffff;
  box-shadow: 0 0 14px rgba(45, 168, 255, 0.45);
}
.bar-send-btn.ready:hover:not(:disabled) {
  background: #53bcff;
}
.bar-send-btn:active:not(:disabled) {
  scale: 0.95;
}
</style>
