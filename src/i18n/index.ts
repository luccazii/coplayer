import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { readonly, ref } from "vue";
import { appGetLocale, appSetLocale, type LocaleCode } from "../lib/desktop";
import { en, type MessageKey } from "./messages/en";
import { ptBR } from "./messages/pt-BR";

export type Locale = LocaleCode;
export type { MessageKey };

export interface LocaleOption {
  code: Locale;
  label: string;
}

export const SUPPORTED_LOCALES: readonly LocaleOption[] = [
  { code: "en", label: "English" },
  { code: "pt-BR", label: "Português (Brasil)" },
];

const STORAGE_KEY = "coplayer.locale";

const catalogs: Record<Locale, Record<MessageKey, string>> = {
  en,
  "pt-BR": ptBR,
};

const currentLocale = ref<Locale>("pt-BR");

export function isLocale(value: unknown): value is Locale {
  return value === "en" || value === "pt-BR";
}

export function detectSystemLocale(raw?: string | null): Locale {
  const candidate =
    raw ??
    (typeof navigator !== "undefined" ? (navigator.languages?.[0] ?? navigator.language) : "");
  if (candidate.trim().toLowerCase().startsWith("pt")) return "pt-BR";

  return "en";
}

export function applyLocale(next: Locale) {
  currentLocale.value = next;

  if (typeof document !== "undefined") {
    document.documentElement.lang = next;
  }

  if (typeof localStorage !== "undefined") {
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Ignore storage quota or private-mode errors.
    }
  }
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const template = catalogs[currentLocale.value][key];
  if (!params) return template;

  return template.replace(/\{(\w+)\}/g, (_, token: string) => {
    const value = params[token];

    return value === undefined ? `{${token}}` : String(value);
  });
}

export function formatDate(ms: number, options?: Intl.DateTimeFormatOptions): string {
  if (!ms) return "";

  return new Date(ms).toLocaleString(currentLocale.value, options);
}

export function formatTime(ms: number): string {
  return formatDate(ms, {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(currentLocale.value, options).format(value);
}

export async function setLocale(
  next: Locale,
  options: { desktop?: boolean; persist?: boolean } = {},
): Promise<Locale> {
  const { desktop = false, persist = true } = options;
  applyLocale(next);

  if (desktop) {
    try {
      await appSetLocale(next, persist);
    } catch {
      // Keep local reactive state even if IPC is unavailable in preview/tests.
    }
  }

  return next;
}

export async function initLocale(desktop: boolean): Promise<UnlistenFn> {
  let stopListening: UnlistenFn = () => {};

  if (desktop) {
    try {
      stopListening = await listen<Locale>("locale-updated", ({ payload }) => {
        if (isLocale(payload)) applyLocale(payload);
      });
    } catch {
      // Ignore listener setup failures in non-Tauri environments.
    }

    try {
      const saved = await appGetLocale();
      if (isLocale(saved)) {
        applyLocale(saved);

        return stopListening;
      }

      const detected = detectSystemLocale();
      applyLocale(detected);
      await appSetLocale(detected, false);

      return stopListening;
    } catch {
      // Fall through to localStorage/navigator detection.
    }
  }

  let stored: string | null = null;
  if (typeof localStorage !== "undefined") {
    try {
      stored = localStorage.getItem(STORAGE_KEY);
    } catch {
      stored = null;
    }
  }

  applyLocale(isLocale(stored) ? stored : detectSystemLocale());

  return stopListening;
}

export function useI18n() {
  return {
    locale: readonly(currentLocale),
    t,
    setLocale,
    formatDate,
    formatTime,
    formatNumber,
  };
}
