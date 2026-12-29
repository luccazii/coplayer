<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { SUPPORTED_LOCALES, useI18n, type Locale } from "../../i18n";
import type { NewCampaign } from "../../lib/campaigns";
import { quitApp } from "../../lib/desktop";
import type { GameCatalogEntry } from "../../lib/games";
import {
  ONBOARDING_STEPS,
  type OnboardingProviderId,
  type OnboardingStep,
} from "../../lib/onboarding";
import {
  providerSetActive,
  type ActiveProviderKind,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../../lib/provider";
import GameSelectStep from "./GameSelectStep.vue";
import ProviderAuthStep from "./ProviderAuthStep.vue";
import ProviderSelectStep from "./ProviderSelectStep.vue";
import WelcomeStep from "./WelcomeStep.vue";

interface Props {
  desktop: boolean;
  activeProvider: ActiveProviderKind;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  catalog: GameCatalogEntry[];
  createCampaign: (input: NewCampaign) => Promise<void>;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  refreshProvider: [];
  localeChanged: [];
}>();
const { locale, t, setLocale } = useI18n();

const step = ref<OnboardingStep>(1);
const direction = ref<"forward" | "back">("forward");
const selectedProvider = ref<OnboardingProviderId>(
  props.activeProvider === "opencode_go" ? "opencode" : "openai-chatgpt",
);

watch(
  () => props.activeProvider,
  (active) => {
    if (step.value > 2) return;

    selectedProvider.value = active === "opencode_go" ? "opencode" : "openai-chatgpt";
  },
);

const transitionName = computed(() => {
  if (direction.value === "back") return "step-back";

  return "step-forward";
});

const progressWidth = computed(() => `${(step.value / ONBOARDING_STEPS.length) * 100}%`);

function goTo(targetStep: OnboardingStep) {
  if (targetStep === step.value) return;

  if (targetStep < step.value) {
    direction.value = "back";
  }

  if (targetStep > step.value) {
    direction.value = "forward";
  }

  step.value = targetStep;
}

async function confirmProviderAndContinue() {
  const targetKind: ActiveProviderKind =
    selectedProvider.value === "opencode" ? "opencode_go" : "chatgpt";

  if (props.desktop && props.activeProvider !== targetKind) {
    try {
      await providerSetActive(targetKind);
      emit("refreshProvider");
    } catch {
      // Fallback: Step 3 will surface any provider error on action.
    }
  }

  goTo(3);
}

async function onLocaleChange(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;

  const next = event.target.value as Locale;
  await setLocale(next, { desktop: props.desktop, persist: true });
  emit("localeChanged");
}

function exitApp() {
  void quitApp();
}
</script>

<template>
  <div class="onboarding-backdrop" @click.stop>
    <div class="onboarding-shell" role="region" :aria-label="t('onboarding.shellAria')">
      <div class="shell-topbar">
        <div class="brand-lockup">
          <img src="/coplayer.png" alt="" width="22" height="22" class="brand-icon" />
          <span class="brand-name">Coplayer</span>
        </div>
        <div class="topbar-actions">
          <select
            class="locale-select"
            :value="locale"
            :aria-label="t('common.languageAria')"
            @change="onLocaleChange"
          >
            <option v-for="item in SUPPORTED_LOCALES" :key="item.code" :value="item.code">
              {{ item.label }}
            </option>
          </select>
          <button
            v-if="desktop"
            type="button"
            class="exit-btn"
            @click="exitApp"
          >
            {{ t("common.exit") }}
          </button>
        </div>
      </div>

      <nav class="step-progress" :aria-label="t('onboarding.stepsAria')">
        <ol class="step-list">
          <li
            v-for="item in ONBOARDING_STEPS"
            :key="item.step"
            class="step-item"
            :class="{
              active: item.step === step,
              done: item.step < step,
            }"
            :aria-current="item.step === step ? 'step' : undefined"
          >
            <span class="step-num">{{ item.number }}</span>
            <span class="step-label">{{ t(item.labelKey) }}</span>
          </li>
        </ol>
        <div class="progress-track" aria-hidden="true">
          <div class="progress-fill" :style="{ width: progressWidth }"></div>
        </div>
      </nav>

      <div class="step-viewport">
        <Transition :name="transitionName" mode="out-in">
          <WelcomeStep v-if="step === 1" key="step-1" @next="goTo(2)" />
          <ProviderSelectStep
            v-else-if="step === 2"
            key="step-2"
            v-model="selectedProvider"
            @back="goTo(1)"
            @next="confirmProviderAndContinue"
          />
          <ProviderAuthStep
            v-else-if="step === 3"
            key="step-3"
            :selected-provider="selectedProvider"
            :provider="provider"
            :opencode-go="opencodeGo"
            :desktop="desktop"
            @back="goTo(2)"
            @next="goTo(4)"
            @refresh-provider="emit('refreshProvider')"
          />
          <GameSelectStep
            v-else
            key="step-4"
            :catalog="catalog"
            :create="createCampaign"
            @back="goTo(3)"
          />
        </Transition>
      </div>
    </div>
  </div>
</template>

<style scoped>
.onboarding-backdrop {
  position: fixed;
  inset: 0;
  z-index: 20;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background:
    radial-gradient(circle at 24% 20%, rgba(45, 168, 255, 0.16), transparent 46%),
    radial-gradient(circle at 78% 82%, rgba(14, 116, 144, 0.18), transparent 48%),
    rgba(6, 10, 13, 0.78);
  backdrop-filter: blur(18px);
  -webkit-backdrop-filter: blur(18px);
}

.onboarding-shell {
  width: min(640px, 100%);
  max-height: calc(100vh - 48px);
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 22px 26px 24px;
  border-radius: 24px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(14, 20, 23, 0.9);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.12),
    0 28px 80px rgba(0, 0, 0, 0.68),
    0 0 60px rgba(45, 168, 255, 0.08);
  color: #f1f5f7;
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}

.shell-topbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.brand-lockup {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.brand-icon {
  width: 22px;
  height: 22px;
  border-radius: 6px;
}

.brand-name {
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.2px;
  color: #dce7ec;
}

.topbar-actions {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.locale-select {
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.05);
  color: #dce7ec;
  font-size: 11.5px;
  font-weight: 500;
  cursor: pointer;
}

.locale-select:hover {
  border-color: rgba(56, 189, 248, 0.45);
  background: rgba(255, 255, 255, 0.09);
}

.exit-btn {
  padding: 5px 11px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
  color: #9fb0b8;
  font-size: 11.5px;
  font-weight: 500;
  transition: background 150ms ease, color 150ms ease, border-color 150ms ease;
}

.exit-btn:hover {
  border-color: rgba(255, 255, 255, 0.22);
  background: rgba(255, 255, 255, 0.1);
  color: #f1f5f7;
}

.step-progress {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.step-list {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
  list-style: none;
  margin: 0;
  padding: 0;
}

.step-item {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: #7c909b;
  transition: color 220ms ease;
}

.step-item.active {
  color: #f4f8fa;
  font-weight: 600;
}

.step-item.done {
  color: #7dd3fc;
}

.step-num {
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.5px;
  opacity: 0.85;
}

.progress-track {
  width: 100%;
  height: 3px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.1);
  overflow: hidden;
}

.progress-fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, #2da8ff, #38bdf8);
  box-shadow: 0 0 12px rgba(56, 189, 248, 0.65);
  transition: width 320ms cubic-bezier(0.22, 1, 0.36, 1);
}

.step-viewport {
  position: relative;
}

.onboarding-shell :deep(.step-actions) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.onboarding-shell :deep(.ob-primary-btn),
.onboarding-shell :deep(.ob-secondary-btn),
.onboarding-shell :deep(.ob-ghost-btn) {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border-radius: 11px;
  font-size: 13px;
  font-weight: 600;
  transition:
    background 160ms ease,
    border-color 160ms ease,
    color 160ms ease,
    transform 160ms cubic-bezier(0.22, 1, 0.36, 1);
}

.onboarding-shell :deep(.ob-primary-btn) {
  padding: 10px 18px;
  border: 1px solid rgba(56, 189, 248, 0.65);
  background: #2da8ff;
  color: #05131c;
  box-shadow: 0 6px 20px rgba(45, 168, 255, 0.28);
}

.onboarding-shell :deep(.ob-primary-btn:hover:not(:disabled)) {
  background: #53bcff;
}

.onboarding-shell :deep(.ob-primary-btn:active:not(:disabled)) {
  transform: scale(0.98);
}

.onboarding-shell :deep(.ob-primary-btn:disabled) {
  opacity: 0.42;
  cursor: not-allowed;
  box-shadow: none;
}

.onboarding-shell :deep(.ob-secondary-btn) {
  padding: 10px 15px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.06);
  color: #e6eef2;
}

.onboarding-shell :deep(.ob-secondary-btn.compact) {
  padding: 7px 12px;
  font-size: 12px;
}

.onboarding-shell :deep(.ob-secondary-btn:hover:not(:disabled)) {
  background: rgba(255, 255, 255, 0.12);
}

.onboarding-shell :deep(.ob-ghost-btn) {
  padding: 7px 10px;
  border: 0;
  background: transparent;
  color: #9fb0b8;
  font-size: 12px;
  font-weight: 500;
}

.onboarding-shell :deep(.ob-ghost-btn:hover:not(:disabled)) {
  background: rgba(255, 255, 255, 0.08);
  color: #e6eef2;
}

/* Directional step transitions */
.step-forward-enter-active,
.step-forward-leave-active,
.step-back-enter-active,
.step-back-leave-active {
  transition:
    opacity 260ms cubic-bezier(0.22, 1, 0.36, 1),
    transform 280ms cubic-bezier(0.22, 1, 0.36, 1);
}

.step-forward-enter-from {
  opacity: 0;
  transform: translateX(18px);
}

.step-forward-leave-to {
  opacity: 0;
  transform: translateX(-18px);
}

.step-back-enter-from {
  opacity: 0;
  transform: translateX(-18px);
}

.step-back-leave-to {
  opacity: 0;
  transform: translateX(18px);
}

@media (prefers-reduced-motion: reduce) {
  .progress-fill,
  .step-forward-enter-active,
  .step-forward-leave-active,
  .step-back-enter-active,
  .step-back-leave-active {
    transition: none;
  }

  .step-forward-enter-from,
  .step-forward-leave-to,
  .step-back-enter-from,
  .step-back-leave-to {
    transform: none;
  }
}
</style>
