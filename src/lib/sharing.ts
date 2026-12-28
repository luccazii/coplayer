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

export interface MemoryPolicy {
  automatic: boolean;
  activeOnly: boolean;
}

export interface MemoryChange {
  id: string;
  campaignId: string;
  label: string;
  value: string;
  statement: string;
  at: number;
  source: string;
  category: string;
  current: boolean;
  undone: boolean;
  review: string | null;
}

export function getMcpPreferences() {
  return invoke<{ policy: MemoryPolicy; history: MemoryChange[] }>("mcp_preferences");
}

export function saveMcpPolicy(policy: MemoryPolicy) {
  return invoke<void>("mcp_save_policy", { policy });
}

export function undoMcpChange({ campaignId, id }: MemoryChange) {
  return invoke<void>("mcp_undo", { campaignId, id });
}
