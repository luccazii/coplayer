import { invoke } from "@tauri-apps/api/core";

export type UpdaterStateKind =
  | "idle"
  | "checking"
  | "available"
  | "upToDate"
  | "downloading"
  | "installing"
  | "unsupported"
  | "error";

export interface UpdaterPreferences {
  autoCheck: boolean;
  includePrereleases: boolean;
}

export interface AvailableUpdate {
  version: string;
  currentVersion: string;
  notes: string | null;
  publishedAt: string | null;
}

export interface UpdaterProgress {
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number | null;
}

export interface UpdaterStatus {
  state: UpdaterStateKind;
  currentVersion: string;
  configured: boolean;
  supported: boolean;
  preferences: UpdaterPreferences;
  available: AvailableUpdate | null;
  message: string | null;
  checkedAtMs: number | null;
}

export function updaterStatus(): Promise<UpdaterStatus> {
  return invoke<UpdaterStatus>("updater_status");
}

export function updaterSetPreferences(preferences: UpdaterPreferences): Promise<UpdaterStatus> {
  return invoke<UpdaterStatus>("updater_set_preferences", { preferences });
}

export function updaterCheck(): Promise<UpdaterStatus> {
  return invoke<UpdaterStatus>("updater_check");
}

export function updaterInstall(): Promise<void> {
  return invoke<void>("updater_install");
}
