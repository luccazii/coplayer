import type { IconName } from "../components/overlay/OverlayIcons.vue";

export type OnboardingStep = 1 | 2 | 3 | 4;

export type OnboardingProviderId = "openai-chatgpt" | "opencode" | "custom-byok";

export type OnboardingProviderStatus = "available" | "coming_soon";

export interface OnboardingStepMeta {
  step: OnboardingStep;
  number: string;
  label: string;
}

export interface OnboardingProviderOption {
  id: OnboardingProviderId;
  icon: IconName;
  name: string;
  subtitle: string;
  badge: string;
  status: OnboardingProviderStatus;
}

export const ONBOARDING_STEPS: readonly OnboardingStepMeta[] = [
  { step: 1, number: "01", label: "Bem-vindo" },
  { step: 2, number: "02", label: "Provedor" },
  { step: 3, number: "03", label: "Conta" },
  { step: 4, number: "04", label: "Jogo" },
];

export const ONBOARDING_PROVIDERS: readonly OnboardingProviderOption[] = [
  {
    id: "openai-chatgpt",
    icon: "provider-openai",
    name: "OpenAI / ChatGPT",
    subtitle: "Assinatura ChatGPT · runtime local isolado",
    badge: "Disponível",
    status: "available",
  },
  {
    id: "opencode",
    icon: "provider-opencode",
    name: "OpenCode Go",
    subtitle: "Assinatura OpenCode Go · conexão HTTPS direta",
    badge: "Disponível",
    status: "available",
  },
  {
    id: "custom-byok",
    icon: "provider-custom",
    name: "Custom (BYOK)",
    subtitle: "Endpoint da API personalizado · Bring your own key",
    badge: "Em breve",
    status: "coming_soon",
  },
];

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined") return false;

  if (typeof window.matchMedia !== "function") return false;

  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}
