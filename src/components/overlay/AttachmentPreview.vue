<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "../../i18n";
import type { Attachment } from "../../lib/attachments";
import { bindDialogLightDismiss } from "../../lib/dialog";

const { t } = useI18n();
const preview = ref<Attachment | null>(null);
const previewDialog = ref<HTMLDialogElement | null>(null);
let stopPreviewDismiss = () => {};

async function openPreview(image: Attachment) {
  preview.value = image;
  await nextTick();
  previewDialog.value?.showModal();
}

function closePreview() {
  if (previewDialog.value?.open) previewDialog.value.close();
  preview.value = null;
}

onMounted(() => {
  if (previewDialog.value) stopPreviewDismiss = bindDialogLightDismiss(previewDialog.value);
});
onUnmounted(() => stopPreviewDismiss());

defineExpose({ openPreview, closePreview });
</script>

<template>
  <dialog
    ref="previewDialog"
    class="preview-dialog"
    closedby="any"
    :aria-label="t('overlay.preview.dialogAria')"
    @close="preview = null"
  >
    <div class="preview-head">
      <span>{{ preview?.name }}</span>
      <button type="button" class="mini-ghost" autofocus @click="closePreview">{{ t("common.close") }}</button>
    </div>
    <img v-if="preview" :src="preview.previewDataUrl" :alt="preview.name" />
  </dialog>
</template>

<style scoped>
/* Image Preview Dialog */
.preview-dialog[open] {
  display: flex;
  flex-direction: column;
  gap: 12px;
  align-items: center;
}
.preview-dialog {
  max-width: min(92vw, 1280px);
  max-height: 90vh;
  padding: 16px;
  border-radius: 18px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(11, 16, 19, 0.96);
  color: #f1f5f7;
  overscroll-behavior: contain;
}
.preview-dialog::backdrop {
  background: rgba(0, 0, 0, 0.72);
  backdrop-filter: blur(4px);
  -webkit-backdrop-filter: blur(4px);
  overflow: hidden;
  overscroll-behavior: contain;
}
.preview-head {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  font-size: 12px;
  color: #b7c6ce;
}
.preview-dialog img {
  max-width: 100%;
  max-height: calc(90vh - 80px);
  object-fit: contain;
  border-radius: 10px;
}
</style>
