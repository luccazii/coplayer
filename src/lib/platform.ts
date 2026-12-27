import { invoke } from "@tauri-apps/api/core";

export interface WindowTarget {
  id: number;
  pid: number;
  title: string;
  appName: string;
  width: number;
  height: number;
}

import type { Attachment } from "./attachments";
export type CaptureArtifact = Attachment;

export type CaptureMode = "window" | "display";

export interface PlatformStatus {
  supported: boolean;
  permissionGranted: boolean;
  selected: WindowTarget | null;
  autoDetected: boolean;
  captureMode: CaptureMode;
  mcpCapture: boolean;
  captures: CaptureArtifact[];
  busy: boolean;
  iconVisible: boolean;
  shortcutError: string | null;
  panelShortcut?: string;
  captureShortcut?: string;
  captureShortcutCustom?: boolean;
}

export const platformStatus = () => invoke<PlatformStatus>("platform_status");
export const setCaptureShortcut = (shortcut: string | null) =>
  invoke<string>("platform_set_capture_shortcut", { shortcut });
export const requestScreenPermission = () => invoke<void>("platform_request_permission");
export const listCaptureWindows = () => invoke<WindowTarget[]>("platform_list_windows");
export const selectCaptureWindow = (target: WindowTarget) =>
  invoke<WindowTarget>("platform_select_window", { windowId: target.id, pid: target.pid });
export const setCaptureMode = (mode: CaptureMode) =>
  invoke<CaptureMode>("platform_set_capture_mode", { mode });
export const autoDetectCaptureTarget = () =>
  invoke<WindowTarget | null>("platform_auto_detect_target");
export const captureWindow = () => invoke<CaptureArtifact>("platform_capture");
export const togglePanel = () => invoke<void>("platform_toggle_panel");
export const openPanelWithCapture = () => invoke<void>("platform_open_panel_with_capture");
export const hideOverlay = () => invoke<void>("platform_hide_overlay");
export const dragIcon = () => invoke<void>("platform_drag_icon");
export const setIconVisible = (visible: boolean) => invoke<void>("platform_set_icon_visible", { visible });
export const removeCapture = (id: string) => invoke<void>("platform_remove_capture", { id });

export function setMcpCapture(enabled: boolean, selected: WindowTarget | null) {
  return invoke<void>("platform_set_mcp_capture", {
    enabled, windowId: selected?.id ?? null, pid: selected?.pid ?? null,
  });
}
