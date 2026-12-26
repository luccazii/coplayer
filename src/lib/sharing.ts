import { invoke } from "@tauri-apps/api/core";

interface McpSettings {
  socket: string;
  catalog: string;
  extension: string;
}

export function getMcpSettings() {
  return invoke<McpSettings>("mcp_settings");
}
