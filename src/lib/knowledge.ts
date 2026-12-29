import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";

export interface DlcOption {
  key: string;
  displayName: string;
}

export interface KnownGame {
  gameId: string;
  displayName: string;
  supportedForRetrieval: boolean;
  optionalDlcs: DlcOption[];
}

export type TokenSource = "env" | "oauth" | "keychain" | "none";

export interface KnowledgeAccount {
  id: number;
  name: string;
  email: string;
  role: string;
}

export interface KnowledgeStatus {
  enabled: boolean;
  apiUrl: string;
  tokenConfigured: boolean;
  tokenSource: TokenSource;
  account?: KnowledgeAccount | null;
  sessionId?: number | null;
  loginPending?: boolean;
  loginUrl?: string | null;
  loginMessage?: string | null;
  loginError?: string | null;
  knownGames: KnownGame[];
}

export interface RemoteReleaseSummary {
  version: string;
  build: string;
  activeSnapshotId: number;
  previousSnapshotId: number | null;
}

export interface RemoteGameSummary {
  gameId: string;
  displayName: string;
  capabilities: string[];
  releases: RemoteReleaseSummary[];
}

export interface ConnectionTestResult {
  ok: boolean;
  message: string;
  games: RemoteGameSummary[];
}

export const DEFAULT_KNOWN_GAMES: KnownGame[] = [
  {
    gameId: "victoria_3",
    displayName: "Victoria 3",
    supportedForRetrieval: true,
    optionalDlcs: [
      { key: "voice_of_the_people", displayName: "Voice of the People" },
      { key: "colossus_of_the_south", displayName: "Colossus of the South" },
      { key: "sphere_of_influence", displayName: "Sphere of Influence" },
      { key: "pivot_of_empire", displayName: "Pivot of Empire" },
      { key: "charters_of_commerce", displayName: "Charters of Commerce" },
    ],
  },
  {
    gameId: "poe2",
    displayName: "Path of Exile 2",
    supportedForRetrieval: true,
    optionalDlcs: [],
  },
  {
    gameId: "frontier_ledger",
    displayName: "Frontier Ledger (Sintético)",
    supportedForRetrieval: true,
    optionalDlcs: [],
  },
];

export const knowledgeStatus = () => invoke<KnowledgeStatus>("knowledge_status");

export const knowledgeSaveSettings = (enabled: boolean, apiUrl: string) =>
  invoke<KnowledgeStatus>("knowledge_save_settings", { enabled, apiUrl });

export const knowledgeSaveToken = (token: string) =>
  invoke<KnowledgeStatus>("knowledge_save_token", { token });

export const knowledgeClearToken = () =>
  invoke<KnowledgeStatus>("knowledge_clear_token");

export const knowledgeStartLogin = (apiUrl?: string) =>
  invoke<KnowledgeStatus>("knowledge_start_login", { apiUrl });

export const knowledgeCancelLogin = () =>
  invoke<KnowledgeStatus>("knowledge_cancel_login");

export const knowledgeDisconnect = () =>
  invoke<KnowledgeStatus>("knowledge_disconnect");

export const knowledgeRefreshAccount = () =>
  invoke<KnowledgeStatus>("knowledge_refresh_account");

export const knowledgeTestConnection = () =>
  invoke<ConnectionTestResult>("knowledge_test_connection");

export function gameDisplayName(
  gameId: string | null | undefined,
  knownGames: KnownGame[] = DEFAULT_KNOWN_GAMES,
): string {
  if (!gameId) return t("settings.knowledge.unconfirmedGame");

  const matched = knownGames.find((item) => item.gameId === gameId);
  if (matched) return matched.displayName;

  return gameId;
}
