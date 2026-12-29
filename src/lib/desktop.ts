import { invoke, isTauri } from "@tauri-apps/api/core";

export type LocaleCode = "en" | "pt-BR";

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
  architecture: string;
  overlayTransparent: boolean;
}

export function isDesktop(): boolean {
  return isTauri();
}

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("get_app_info");
}

export function quitApp(): Promise<void> {
  return invoke<void>("app_quit");
}

export function appGetLocale(): Promise<LocaleCode | null> {
  return invoke<LocaleCode | null>("app_get_locale");
}

export function appSetLocale(locale: LocaleCode, persist: boolean): Promise<LocaleCode> {
  return invoke<LocaleCode>("app_set_locale", { locale, persist });
}
