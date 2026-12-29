import type { IconName } from "../components/overlay/OverlayIcons.vue";
import type { MessageKey } from "../i18n";

export type OnboardingStep = 1 | 2 | 3 | 4;

export type OnboardingProviderId = "openai-chatgpt" | "opencode" | "custom-byok";

export type OnboardingProviderStatus = "available" | "coming_soon";

export interface OnboardingStepMeta {
  step: OnboardingStep;
  number: string;
  labelKey: MessageKey;
}

export interface OnboardingProviderOption {
  id: OnboardingProviderId;
  icon: IconName;
  name: string;
  subtitleKey: MessageKey;
  badgeKey: MessageKey;
  status: OnboardingProviderStatus;
}

export const ONBOARDING_STEPS: readonly OnboardingStepMeta[] = [
  { step: 1, number: "01", labelKey: "onboarding.step.welcome" },
  { step: 2, number: "02", labelKey: "onboarding.step.provider" },
  { step: 3, number: "03", labelKey: "onboarding.step.account" },
  { step: 4, number: "04", labelKey: "onboarding.step.game" },
];

export const ONBOARDING_PROVIDERS: readonly OnboardingProviderOption[] = [
  {
    id: "openai-chatgpt",
    icon: "provider-openai",
    name: "OpenAI / ChatGPT",
    subtitleKey: "onboarding.provider.openai.subtitle",
    badgeKey: "onboarding.provider.badge.available",
    status: "available",
  },
  {
    id: "opencode",
    icon: "provider-opencode",
    name: "OpenCode Go",
    subtitleKey: "onboarding.provider.opencode.subtitle",
    badgeKey: "onboarding.provider.badge.available",
    status: "available",
  },
  {
    id: "custom-byok",
    icon: "provider-custom",
    name: "Custom (BYOK)",
    subtitleKey: "onboarding.provider.custom.subtitle",
    badgeKey: "onboarding.provider.badge.comingSoon",
    status: "coming_soon",
  },
];

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined") return false;

  if (typeof window.matchMedia !== "function") return false;

  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}
