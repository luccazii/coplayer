import { invoke } from "@tauri-apps/api/core";

export type GameSelection =
  | { kind: "builtin"; gameId: string }
  | { kind: "custom"; customName: string; processHint?: string };

export interface CampaignGameView {
  kind: GameSelection["kind"];
  gameId: string | null;
  displayName: string;
  processHint: string | null;
  versionRequired: boolean;
  dlcPolicy: "confirmable_checklist" | "optional_list" | "unsupported";
  entityLabel: string;
  dateLabel: string;
  campaignPlaceholder: string;
  versionPlaceholder: string;
}

export interface GameCatalogEntry extends CampaignGameView {
  knownDlcs: string[];
}

export const gameCatalog = () => invoke<GameCatalogEntry[]>("game_catalog");
