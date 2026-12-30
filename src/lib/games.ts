import { invoke } from "@tauri-apps/api/core";

export type GameSelection =
  | { kind: "builtin"; gameId: string }
  | { kind: "custom"; customName: string; processHint?: string };

export type VersionPolicy = "required" | "optional" | "always_latest";

export interface CampaignGameView {
  kind: GameSelection["kind"];
  gameId: string | null;
  displayName: string;
  processHint: string | null;
  versionRequired: boolean;
  versionPolicy?: VersionPolicy;
  dlcPolicy: "confirmable_checklist" | "optional_list" | "unsupported";
  entityLabel: string;
  dateLabel: string;
  campaignPlaceholder: string;
  versionPlaceholder: string;
}

export interface GameCatalogEntry extends CampaignGameView {
  knownDlcs: string[];
}

export const LATEST_GAME_VERSION = "latest";

export function isAlwaysLatestGame(
  game: Pick<CampaignGameView, "versionPolicy"> | null | undefined,
): boolean {
  return game?.versionPolicy === "always_latest";
}

export function isLatestGameVersion(version: string | null | undefined): boolean {
  return (version ?? "").trim().toLowerCase() === LATEST_GAME_VERSION;
}

export type VersionSource = "knowledge_base" | "local_catalog" | "campaign_history";

export interface VersionOption {
  version: string;
  sources: VersionSource[];
  build: string | null;
}

export interface AvailableVersionsResponse {
  versions: VersionOption[];
  knowledgeBaseChecked: boolean;
  knowledgeBaseError: string | null;
}

export const gameCatalog = () => invoke<GameCatalogEntry[]>("game_catalog");

export const gameAvailableVersions = (params: {
  gameId?: string | null;
  customName?: string | null;
}) =>
  invoke<AvailableVersionsResponse>("game_available_versions", {
    gameId: params.gameId ?? null,
    customName: params.customName ?? null,
  });
