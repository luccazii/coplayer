import { invoke } from "@tauri-apps/api/core";

export type ActiveProviderKind = "chatgpt" | "opencode_go";
export type OpenCodeKeySource = "env" | "keychain" | "file" | "none";

export interface ModelOption { id: string; name: string; isDefault: boolean }
export type { Attachment as ProofImage } from "./attachments";
import type { Attachment } from "./attachments";
export interface ProofAnalysis {
  requestId: string;
  threadId: string | null;
  turnId: string | null;
  status: "starting" | "running" | "cancelling" | "completed" | "cancelled" | "failed";
  text: string;
  reasoning?: string;
  message: string;
  model: string;
  imageCount: number;
  cancelRequested: boolean;
}
export interface ProviderStatus {
  runtime: "stopped" | "starting" | "ready" | "failed";
  runtimeVersion: string;
  authenticated: boolean;
  plan: string | null;
  loginPending: boolean;
  loginUrl: string | null;
  message: string;
  models: ModelOption[];
  busy: boolean;
  analysis: ProofAnalysis | null;
}
export interface OpenCodeGoStatus {
  state: "unconfigured" | "loading" | "ready" | "failed";
  authenticated: boolean;
  keyConfigured: boolean;
  keySource: OpenCodeKeySource;
  message: string;
  models: ModelOption[];
  selectedModel: string;
}
export interface ChatProviderStatus {
  activeProvider: ActiveProviderKind;
  busy: boolean;
  chatgpt: ProviderStatus;
  opencodeGo: OpenCodeGoStatus;
}
export const providerStatus = () => invoke<ProviderStatus>("provider_status");
export const chatProviderStatus = () => invoke<ChatProviderStatus>("chat_provider_status");
export const providerSetActive = (provider: ActiveProviderKind) =>
  invoke<ChatProviderStatus>("provider_set_active", { provider });
export const opencodeGoSaveKey = (apiKey: string) =>
  invoke<ChatProviderStatus>("opencode_go_save_key", { apiKey });
export const opencodeGoClearKey = () =>
  invoke<ChatProviderStatus>("opencode_go_clear_key");
export const opencodeGoRefreshModels = () =>
  invoke<ChatProviderStatus>("opencode_go_refresh_models");
export const opencodeGoSetModel = (model: string) =>
  invoke<ChatProviderStatus>("opencode_go_set_model", { model });
export const providerStart = () => invoke<ProviderStatus>("provider_start");
export const providerLogin = () => invoke<void>("provider_login");
export const providerCancelLogin = () => invoke<void>("provider_cancel_login");
export const providerImportImages = () => invoke<Attachment[]>("provider_import_images");
export const providerRemoveImage = (id: string) => invoke<void>("provider_remove_image", { id });
export const providerAnalyze = (prompt: string, model: string, imageIds: string[]) =>
  invoke<void>("provider_analyze", { prompt, model, imageIds });
export const providerCancel = () => invoke<void>("provider_cancel");
export const providerStop = () => invoke<void>("provider_stop");

export const providerImages = () => invoke<Attachment[]>("provider_images");
