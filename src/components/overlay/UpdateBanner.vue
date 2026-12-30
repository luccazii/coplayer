<script setup lang="ts">
import { useI18n } from "../../i18n";

interface Props {
  version: string;
}

defineProps<Props>();
const emit = defineEmits<{
  update: [];
  dismiss: [];
}>();
const { t } = useI18n();
</script>

<template>
  <aside class="update-banner" role="status" :aria-label="t('overlay.updateBanner.aria')">
    <span class="update-banner-text">
      {{ t("overlay.updateBanner.message", { version: `v${version}` }) }}
    </span>
    <div class="update-banner-actions">
      <button type="button" class="update-banner-primary" @click="emit('update')">
        {{ t("overlay.updateBanner.updateBtn") }}
      </button>
      <button type="button" class="update-banner-secondary" @click="emit('dismiss')">
        {{ t("overlay.updateBanner.laterBtn") }}
      </button>
    </div>
  </aside>
</template>

<style scoped>
.update-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
  border-radius: 14px;
  border: 1px solid rgba(56, 189, 248, 0.42);
  background: rgba(14, 24, 31, 0.92);
  backdrop-filter: blur(12px);
  -webkit-backdrop-filter: blur(12px);
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.45);
  font-size: 12px;
  color: #e6f4ff;
}
.update-banner-text {
  font-weight: 500;
}
.update-banner-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}
.update-banner-primary,
.update-banner-secondary {
  border-radius: 9px;
  padding: 5px 10px;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
.update-banner-primary {
  border: 1px solid rgba(56, 189, 248, 0.65);
  background: #2da8ff;
  color: #06131c;
}
.update-banner-primary:hover {
  background: #53bcff;
}
.update-banner-secondary {
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #cbd5e1;
}
.update-banner-secondary:hover {
  background: rgba(255, 255, 255, 0.12);
}
</style>
