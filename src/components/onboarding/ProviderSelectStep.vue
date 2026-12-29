<script setup lang="ts">
import { useI18n } from "../../i18n";
import {
  ONBOARDING_PROVIDERS,
  type OnboardingProviderId,
  type OnboardingProviderOption,
} from "../../lib/onboarding";
import OverlayIcons from "../overlay/OverlayIcons.vue";

const selected = defineModel<OnboardingProviderId>({ required: true });
const emit = defineEmits<{ back: []; next: [] }>();
const { t } = useI18n();

function selectProvider(option: OnboardingProviderOption) {
  if (option.status !== "available") return;

  selected.value = option.id;
}
</script>

<template>
  <section class="provider-step" aria-labelledby="onboarding-provider-title">
    <header class="step-header" style="--stagger: 0">
      <p class="step-kicker">{{ t("onboarding.provider.kicker") }}</p>
      <h1 id="onboarding-provider-title">{{ t("onboarding.provider.title") }}</h1>
      <p class="step-lead">{{ t("onboarding.provider.lead") }}</p>
    </header>

    <div class="provider-grid" role="group" :aria-label="t('onboarding.provider.groupAria')">
      <button
        v-for="(option, index) in ONBOARDING_PROVIDERS"
        :key="option.id"
        type="button"
        class="provider-card"
        :class="{
          selected: selected === option.id,
          upcoming: option.status === 'coming_soon',
        }"
        :style="{ '--stagger': index + 1 }"
        :aria-pressed="selected === option.id"
        :aria-disabled="option.status === 'coming_soon'"
        @click="selectProvider(option)"
      >
        <span class="provider-icon" :class="{ active: selected === option.id }">
          <OverlayIcons :name="option.icon" :size="20" />
        </span>

        <div class="provider-titles">
          <span class="provider-name">{{ option.name }}</span>
          <span class="provider-subtitle">{{ t(option.subtitleKey) }}</span>
        </div>

        <div class="provider-meta">
          <span
            class="provider-badge"
            :class="{ available: option.status === 'available' }"
          >
            {{ t(option.badgeKey) }}
          </span>
          <span v-if="selected === option.id" class="selected-check" aria-hidden="true">
            <OverlayIcons name="check" :size="14" />
          </span>
        </div>
      </button>
    </div>

    <div class="step-actions" style="--stagger: 4">
      <button type="button" class="ob-secondary-btn" @click="emit('back')">
        <OverlayIcons name="arrow-left" :size="14" />
        <span>{{ t("common.back") }}</span>
      </button>
      <button type="button" class="ob-primary-btn" @click="emit('next')">
        <span>{{ t("common.continue") }}</span>
        <OverlayIcons name="arrow-right" :size="15" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.provider-step {
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.step-kicker {
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.8px;
  color: #38bdf8;
}

h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 650;
  color: #f4f8fa;
}

.step-lead {
  margin: 6px 0 0;
  font-size: 13px;
  line-height: 1.5;
  color: #a9bac3;
}

.provider-grid {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.provider-card {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 14px 16px;
  border-radius: 15px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
  color: #e9f1f5;
  text-align: left;
  transition:
    border-color 180ms ease,
    background 180ms ease,
    transform 180ms cubic-bezier(0.22, 1, 0.36, 1),
    box-shadow 180ms ease;
}

.provider-card:hover:not(.upcoming) {
  border-color: rgba(56, 189, 248, 0.45);
  background: rgba(45, 168, 255, 0.08);
}

.provider-card.selected {
  border-color: rgba(56, 189, 248, 0.72);
  background: rgba(45, 168, 255, 0.12);
  box-shadow: 0 0 0 1px rgba(56, 189, 248, 0.2), 0 10px 28px rgba(45, 168, 255, 0.14);
}

.provider-card.upcoming {
  opacity: 0.56;
  cursor: not-allowed;
}

.provider-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.05);
  color: #b7c8d1;
  flex-shrink: 0;
}

.provider-icon.active {
  border-color: rgba(56, 189, 248, 0.42);
  background: rgba(45, 168, 255, 0.18);
  color: #7dd3fc;
}

.provider-titles {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
  min-width: 0;
}

.provider-name {
  font-size: 14px;
  font-weight: 600;
  color: #f4f8fa;
}

.provider-subtitle {
  font-size: 12px;
  color: #97aab4;
}

.provider-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.provider-badge {
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.06);
  color: #a9bac3;
  font-size: 11px;
  font-weight: 500;
}

.provider-badge.available {
  border-color: rgba(56, 189, 248, 0.45);
  background: rgba(45, 168, 255, 0.18);
  color: #7dd3fc;
}

.selected-check {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: 999px;
  background: rgba(45, 168, 255, 0.24);
  color: #7dd3fc;
}

@media (prefers-reduced-motion: no-preference) {
  .step-header,
  .provider-card,
  .step-actions {
    animation: ob-stagger-in 280ms cubic-bezier(0.22, 1, 0.36, 1) both;
    animation-delay: calc(var(--stagger, 0) * 50ms);
  }
}

@keyframes ob-stagger-in {
  from {
    opacity: 0;
    transform: translateY(8px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
</style>
