<script setup lang="ts">
import { useI18n, type MessageKey } from "../../i18n";
import OverlayIcons, { type IconName } from "../overlay/OverlayIcons.vue";

interface HighlightItem {
  icon: IconName;
  titleKey: MessageKey;
  detailKey: MessageKey;
  stagger: number;
}

const emit = defineEmits<{ next: [] }>();
const { t } = useI18n();

const highlights: readonly HighlightItem[] = [
  {
    icon: "camera",
    titleKey: "onboarding.welcome.highlight.capture.title",
    detailKey: "onboarding.welcome.highlight.capture.detail",
    stagger: 1,
  },
  {
    icon: "sparkles",
    titleKey: "onboarding.welcome.highlight.memory.title",
    detailKey: "onboarding.welcome.highlight.memory.detail",
    stagger: 2,
  },
  {
    icon: "shield",
    titleKey: "onboarding.welcome.highlight.overlay.title",
    detailKey: "onboarding.welcome.highlight.overlay.detail",
    stagger: 3,
  },
];
</script>

<template>
  <section class="welcome-step" aria-labelledby="onboarding-welcome-title">
    <div class="hero-emblem" style="--stagger: 0">
      <span class="emblem-halo" aria-hidden="true"></span>
      <img src="/coplayer.png" alt="Coplayer" width="76" height="76" class="emblem-image" />
    </div>

    <div class="hero-copy" style="--stagger: 1">
      <p class="step-kicker">{{ t("onboarding.welcome.kicker") }}</p>
      <h1 id="onboarding-welcome-title">{{ t("onboarding.welcome.title") }}</h1>
      <p class="step-lead">{{ t("onboarding.welcome.lead") }}</p>
    </div>

    <ul class="highlights-grid" :aria-label="t('onboarding.welcome.highlightsAria')">
      <li
        v-for="item in highlights"
        :key="item.titleKey"
        class="highlight-card"
        :style="{ '--stagger': item.stagger }"
      >
        <span class="highlight-icon">
          <OverlayIcons :name="item.icon" :size="16" />
        </span>
        <div class="highlight-text">
          <h2>{{ t(item.titleKey) }}</h2>
          <p>{{ t(item.detailKey) }}</p>
        </div>
      </li>
    </ul>

    <div class="step-actions welcome-actions" style="--stagger: 4">
      <button type="button" class="ob-primary-btn" @click="emit('next')">
        <span>{{ t("onboarding.welcome.start") }}</span>
        <OverlayIcons name="arrow-right" :size="15" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.welcome-step {
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  gap: 20px;
}

.hero-emblem {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 96px;
  height: 96px;
}

.emblem-halo {
  position: absolute;
  inset: -6px;
  border-radius: 999px;
  background: radial-gradient(circle, rgba(45, 168, 255, 0.34), rgba(56, 189, 248, 0.04) 68%, transparent 72%);
}

.emblem-image {
  position: relative;
  width: 76px;
  height: 76px;
  border-radius: 20px;
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
}

.hero-copy {
  max-width: 480px;
}

.step-kicker {
  margin: 0 0 6px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.8px;
  color: #38bdf8;
}

h1 {
  margin: 0;
  font-size: 26px;
  font-weight: 650;
  letter-spacing: -0.3px;
  color: #f4f8fa;
}

.step-lead {
  margin: 10px 0 0;
  font-size: 13.5px;
  line-height: 1.6;
  color: #a9bac3;
}

.highlights-grid {
  width: 100%;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
  list-style: none;
  margin: 0;
  padding: 0;
  text-align: left;
}

.highlight-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border-radius: 14px;
  border: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(255, 255, 255, 0.04);
}

.highlight-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.3);
  background: rgba(45, 168, 255, 0.14);
  color: #7dd3fc;
}

.highlight-text h2 {
  margin: 0 0 4px;
  font-size: 13px;
  font-weight: 600;
  color: #edf4f7;
}

.highlight-text p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: #97aab4;
}

.welcome-actions {
  width: 100%;
  justify-content: center;
  margin-top: 4px;
}

@media (prefers-reduced-motion: no-preference) {
  .emblem-halo {
    animation: ob-halo-pulse 3.4s ease-in-out infinite alternate;
  }

  .hero-emblem,
  .hero-copy,
  .highlight-card,
  .welcome-actions {
    animation: ob-stagger-in 320ms cubic-bezier(0.22, 1, 0.36, 1) both;
    animation-delay: calc(var(--stagger, 0) * 55ms);
  }
}

@keyframes ob-halo-pulse {
  from {
    opacity: 0.6;
    transform: scale(0.94);
  }
  to {
    opacity: 1;
    transform: scale(1.06);
  }
}

@keyframes ob-stagger-in {
  from {
    opacity: 0;
    transform: translateY(10px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@media (max-width: 640px) {
  .highlights-grid {
    grid-template-columns: 1fr;
  }
}
</style>
