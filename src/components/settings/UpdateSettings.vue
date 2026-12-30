<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "../../i18n";
import type { AppInfo } from "../../lib/desktop";
import type {
  UpdaterPreferences,
  UpdaterProgress,
  UpdaterStatus,
} from "../../lib/updater";

interface Props {
  info: AppInfo | null;
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  status: UpdaterStatus | null;
  progress: UpdaterProgress | null;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  check: [];
  install: [];
  savePreferences: [preferences: UpdaterPreferences];
}>();
const { locale, t } = useI18n();
const cardRef = ref<HTMLElement | null>(null);

const currentVersion = computed(
  () => props.status?.currentVersion ?? props.info?.version ?? "0.1.0",
);
const isChecking = computed(() => props.status?.state === "checking");
const isDownloading = computed(() => props.status?.state === "downloading");
const isInstalling = computed(() => props.status?.state === "installing");
const isUpdating = computed(() => isDownloading.value || isInstalling.value);
const configured = computed(() => props.status?.configured ?? false);
const supported = computed(() => props.status?.supported ?? props.desktop);

const statusPill = computed(() => {
  const state = props.status?.state;
  if (!props.desktop || !supported.value || state === "unsupported") {
    return { label: t("settings.updates.status.unsupported"), tone: "" };
  }

  if (!configured.value) {
    return { label: t("settings.updates.status.unconfigured"), tone: "" };
  }

  if (state === "checking") {
    return { label: t("settings.updates.status.checking"), tone: "connecting" };
  }

  if (state === "available") {
    return { label: t("settings.updates.status.available"), tone: "online" };
  }

  if (state === "downloading") {
    return { label: t("settings.updates.status.downloading"), tone: "connecting" };
  }

  if (state === "installing") {
    return { label: t("settings.updates.status.installing"), tone: "connecting" };
  }

  if (state === "upToDate") {
    return { label: t("settings.updates.status.upToDate"), tone: "online" };
  }

  if (state === "error") {
    return { label: t("settings.updates.status.error"), tone: "failed" };
  }

  return { label: t("settings.updates.status.idle"), tone: "" };
});

const formattedPublishedAt = computed(() => {
  const raw = props.status?.available?.publishedAt;
  if (!raw) return "";

  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return raw;

  return new Intl.DateTimeFormat(locale.value, {
    dateStyle: "medium",
  }).format(parsed);
});

const progressLabel = computed(() => {
  const p = props.progress;
  if (!p) return t("settings.updates.downloadingIndeterminate");

  const downloadedMb = (p.downloadedBytes / (1024 * 1024)).toFixed(1);
  if (p.totalBytes && p.totalBytes > 0 && p.percent !== null) {
    const totalMb = (p.totalBytes / (1024 * 1024)).toFixed(1);

    return t("settings.updates.downloadingProgress", {
      percent: String(p.percent),
      downloaded: downloadedMb,
      total: totalMb,
    });
  }

  return t("settings.updates.downloadingBytes", { downloaded: downloadedMb });
});

function toggleAutoCheck(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;

  const current = props.status?.preferences ?? { autoCheck: true, includePrereleases: true };
  emit("savePreferences", {
    autoCheck: event.target.checked,
    includePrereleases: current.includePrereleases,
  });
}

function toggleIncludePrereleases(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;

  const current = props.status?.preferences ?? { autoCheck: true, includePrereleases: true };
  emit("savePreferences", {
    autoCheck: current.autoCheck,
    includePrereleases: event.target.checked,
  });
}

function scrollIntoView() {
  cardRef.value?.scrollIntoView({ behavior: "smooth", block: "nearest" });
}

defineExpose({ scrollIntoView });
</script>

<template>
  <section
    ref="cardRef"
    class="settings-card updates-card"
    aria-labelledby="settings-updates-title"
  >
    <div class="card-head">
      <h2 id="settings-updates-title">{{ t("settings.updates.title") }}</h2>
      <span class="pill" :class="statusPill.tone">{{ statusPill.label }}</span>
    </div>

    <p class="muted">
      {{ t("settings.updates.currentVersion", { version: `v${currentVersion}` }) }}
    </p>

    <p v-if="desktop && supported && !configured" class="muted">
      {{ t("settings.updates.unconfiguredHint") }}
    </p>

    <div v-if="desktop && supported" class="toggle-group">
      <label class="toggle-row">
        <input
          type="checkbox"
          :checked="status?.preferences.autoCheck ?? true"
          :disabled="busy || isUpdating"
          @change="toggleAutoCheck"
        />
        <span>{{ t("settings.updates.autoCheckLabel") }}</span>
      </label>
      <label class="toggle-row">
        <input
          type="checkbox"
          :checked="status?.preferences.includePrereleases ?? true"
          :disabled="busy || isUpdating"
          @change="toggleIncludePrereleases"
        />
        <span>{{ t("settings.updates.includePrereleasesLabel") }}</span>
      </label>
    </div>

    <div v-if="status?.available" class="available-box">
      <div class="available-head">
        <strong>{{ t("settings.updates.availableTitle", { version: `v${status.available.version}` }) }}</strong>
        <span v-if="formattedPublishedAt" class="muted">{{ formattedPublishedAt }}</span>
      </div>

      <pre v-if="status.available.notes" class="release-notes">{{ status.available.notes }}</pre>

      <div v-if="isDownloading" class="progress-wrap">
        <div class="progress-track" role="progressbar" :aria-valuenow="progress?.percent ?? 0" aria-valuemin="0" aria-valuemax="100">
          <div
            class="progress-fill"
            :style="{ width: `${progress?.percent ?? 100}%` }"
          />
        </div>
        <p class="muted">{{ progressLabel }}</p>
      </div>

      <p v-else-if="isInstalling" class="muted">
        {{ t("settings.updates.installingHint") }}
      </p>

      <p v-else class="muted">
        {{ t("settings.updates.restartNotice") }}
      </p>
    </div>

    <p v-if="status?.state === 'error' && status.message" role="alert" class="update-error">
      {{ status.message }}
    </p>

    <div v-if="desktop && supported" class="action-row">
      <button
        type="button"
        class="secondary-btn"
        :disabled="busy || !configured || isChecking || isUpdating"
        @click="emit('check')"
      >
        {{ isChecking ? t("settings.updates.checkingBtn") : t("settings.updates.checkBtn") }}
      </button>
      <button
        v-if="status?.available"
        type="button"
        class="primary-btn"
        :disabled="busy || isUpdating"
        @click="emit('install')"
      >
        {{
          isDownloading
            ? t("settings.updates.downloadingBtn")
            : isInstalling
              ? t("settings.updates.installingBtn")
              : t("settings.updates.installBtn")
        }}
      </button>
    </div>
  </section>
</template>

<style scoped>
.updates-card {
  grid-column: 1 / -1;
}
.toggle-group {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.toggle-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 0;
  cursor: pointer;
}
.toggle-row input {
  width: auto;
  margin: 0;
  accent-color: #2da8ff;
}
.available-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(56, 189, 248, 0.35);
  background: rgba(45, 168, 255, 0.08);
}
.available-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  font-size: 13px;
}
.release-notes {
  margin: 0;
  padding: 10px;
  max-height: 140px;
  overflow-y: auto;
  border-radius: 8px;
  background: rgba(8, 12, 14, 0.65);
  border: 1px solid rgba(255, 255, 255, 0.08);
  font-family: inherit;
  font-size: 12px;
  line-height: 1.5;
  color: #d5e0e5;
  white-space: pre-wrap;
  word-break: break-word;
}
.progress-wrap {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.progress-track {
  width: 100%;
  height: 6px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.12);
  overflow: hidden;
}
.progress-fill {
  height: 100%;
  border-radius: 999px;
  background: #2da8ff;
  transition: width 160ms ease;
}
.update-error {
  margin: 0;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid rgba(251, 113, 133, 0.4);
  background: rgba(127, 29, 29, 0.28);
  color: #fecdd3;
  font-size: 12px;
}
</style>
