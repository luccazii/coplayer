import { invoke } from "@tauri-apps/api/core";

export function readClipboardText(): Promise<string> {
  return invoke<string>("clipboard_read_text");
}
