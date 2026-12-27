import { invoke } from "@tauri-apps/api/core";

export interface McpStdio {
  command: string;
  args: string[];
}

interface McpSettings {
  endpoint: string;
  stdio: McpStdio;
  catalog: string;
  extension: string | null;
}

export function getMcpSettings() {
  return invoke<McpSettings>("mcp_settings");
}
