import type { Attachment } from "./attachments";
import { invoke } from "@tauri-apps/api/core";

import type { CampaignGameView, GameSelection } from "./games";
import type { ActiveProviderKind } from "./provider";

export interface Campaign {
  game: CampaignGameView;
  id: string;
  name: string;
  createdAtMs: number;
}

export interface Configuration {
  id: string;
  campaignId: string;
  gameVersion: string;
  activeDlcs: string[];
  dlcsConfirmed: boolean;
  noDlcsConfirmed: boolean;
  source: "player";
  createdAtMs: number;
}

export interface Chat {
  id: string;
  campaignId: string;
  configurationId: string;
  title: string;
  draft: string;
  revision: number;
  draftGeneration: number;
  createdAtMs: number;
}

export interface MemoryProvenance {
  sourceKind: "player" | "statement" | "observation" | "inference" | "correction";
  evidenceSource: string;
  evidenceId: string | null;
  observedAtMs: number;
  observedInGameDate: string | null;
  configurationId: string;
  gameVersion: string;
  activeDlcs: string[];
  configurationMatchesCurrent: boolean;
  isStale: boolean;
  needsReevaluation: boolean;
  correctedFromValue: string | null;
  replacesId: string | null;
}

export interface MemoryRecordView {
  id: string;
  targetKind: "item" | "observation";
  concept: string;
  key: string;
  label: string;
  displayValue: string;
  rawValue: unknown;
  valueType: string;
  unit: string | null;
  targetMetric: string | null;
  targetDeadline: string | null;
  relatedObjectiveKey: string | null;
  status: "active" | "current" | "historical" | "corrected" | "superseded";
  provenance: MemoryProvenance;
}

export interface PendingConfirmationView {
  id: string;
  chatId: string;
  messageId: string | null;
  concept: string;
  key: string;
  label: string;
  displayValue: string;
  unit: string | null;
  targetMetric: string | null;
  targetDeadline: string | null;
  reason: string;
  rationale: string;
  evidenceSource: string;
  evidenceId: string;
  observedAtMs: number;
  gameVersion: string;
  createdAtMs: number;
}

export interface CampaignSummaryView {
  country: MemoryRecordView | null;
  inGameDate: MemoryRecordView | null;
  mainObjective: MemoryRecordView | null;
  objectives: MemoryRecordView[];
  priorities: string[];
  priorityRecord: MemoryRecordView | null;
  confirmedTargets: MemoryRecordView[];
  knownSituation: MemoryRecordView[];
  decisions: MemoryRecordView[];
  openQuestions: MemoryRecordView[];
  updatedAtMs: number;
}

export interface CampaignMemoryView {
  campaignId: string;
  memoryRevision: number;
  summary: CampaignSummaryView;
  pendingConfirmations: PendingConfirmationView[];
  historicalRecords: MemoryRecordView[];
}

export interface CampaignMemoryUpdatedEvent {
  campaignId: string;
}

export interface Workspace {
  campaigns: Campaign[];
  campaignId: string | null;
  chatId: string | null;
  chats: Chat[];
  configuration: Configuration | null;
  memory?: CampaignMemoryView | null;
  attachments: Attachment[];
  messages: LocalMessage[];
}

export interface NewCampaign {
  game: GameSelection;
  name: string;
  gameVersion: string;
  activeDlcs: string[];
  dlcsConfirmed: boolean;
  noDlcsConfirmed: boolean;
}

export interface CorrectMemoryInput {
  campaignId: string;
  targetKind: "item" | "observation";
  recordId: string;
  newValue: string;
  unit?: string | null;
}

export interface UpdateCampaignConfiguration {
  campaignId: string;
  gameVersion: string;
  activeDlcs: string[];
  dlcsConfirmed: boolean;
  noDlcsConfirmed: boolean;
}

export interface BranchCampaignInput {
  sourceCampaignId: string;
  copyObjectives: boolean;
  campaign: Omit<NewCampaign, "game">;
}

export interface DraftTarget {
  campaignId: string;
  chatId: string;
  generation: number;
}

export interface LocalMessage {
  externalAuthor?: "codex" | "chatgpt" | "claude" | "player" | "other" | null;
  externalKind?: "note" | "summary" | "answer" | "question" | null;
  id: string;
  campaignId: string;
  chatId: string;
  configurationId: string;
  text: string;
  status: "local_only" | "analysis_requested";
  createdAtMs: number;
  attachmentCount: number;
  analysis: ChatAnalysis | null;
}

export interface ChatAnalysis {
  status: "pending" | "starting" | "running" | "cancelling" | "completed" | "cancelled" | "failed";
  provider?: ActiveProviderKind;
  model: string;
  text: string;
  reasoning?: string;
  detail: string;
  retrievalStatus?: "not_used" | "disabled" | "attached" | "fallback";
  retrievalDetail?: string;
  retrievalSnapshotId?: number | null;
  retrievalEvidenceCount?: number;
}

export interface ChatCaptureEvent {
  target: DraftTarget;
  attachment: Attachment;
}

export interface SubmitMessage {
  target: DraftTarget;
  revision: number;
  text: string;
  attachmentIds: string[];
}

export interface MessageTarget {
  campaignId: string;
  chatId: string;
  messageId: string;
}

export type ChatSubmission =
  | { kind: "draft"; message: SubmitMessage }
  | { kind: "saved"; message: MessageTarget };

const sourceLabels: Record<string, string> = {
  player: "Confirmado pelo jogador",
  statement: "Declaração do jogador",
  observation: "Observação visual",
  inference: "Inferência",
  correction: "Corrigido pelo jogador",
};

const reasonLabels: Record<string, string> = {
  goal_target_requires_confirmation: "Meta proposta requer confirmação de indicador e prazo",
  priority_change_requires_confirmation: "Alteração de prioridades requer confirmação",
  goal_conflict: "Conflito entre objetivos requer decisão do jogador",
  country_change_requires_confirmation: "Mudança de país requer confirmação",
  mcp_review: "Revisão solicitada nas permissões do MCP",
  configuration_confirmation: "Confirme a versão do jogo e as DLCs ativas",
  context_confirmation: "Confirme o país ou a data da campanha",
  mcp_sensitive: "Alteração sensível ou informação externa",
  mcp_uncertain: "Informação incerta na conversa",
  uncertain_reading: "Leitura incerta na captura",
  suggestion_requires_confirmation: "Sugestão do copiloto aguarda confirmação",
  stale_conflict: "Conflito com atualização mais recente da campanha",
};

export function formatSourceKind(sourceKind: string): string {
  return sourceLabels[sourceKind] ?? "Registro local";
}

export function formatConfirmationReason(reason: string): string {
  return reasonLabels[reason] ?? "Aguardando confirmação do jogador";
}

export const campaignWorkspace = () => invoke<Workspace>("campaign_workspace");
export const campaignCreate = (input: NewCampaign) => invoke<Workspace>("campaign_create", { input });
export const campaignSelect = (campaignId: string) => invoke<Workspace>("campaign_select", { campaignId });
export const chatCreate = (campaignId: string, title: string) => invoke<Workspace>("chat_create", { campaignId, title });
export const chatFork = (campaignId: string, chatId: string) => invoke<Workspace>("chat_fork", { campaignId, chatId });
export const chatSelect = (campaignId: string, chatId: string) => invoke<Workspace>("chat_select", { campaignId, chatId });
export const chatSaveDraft = (campaignId: string, chatId: string, revision: number, draft: string) =>
  invoke<Workspace>("chat_save_draft", { campaignId, chatId, revision, draft });

export const chatCapture = (target: DraftTarget) => invoke<Attachment>("chat_capture", { target });
export const chatPasteClipboardImage = (target: DraftTarget) =>
  invoke<Workspace | null>("chat_paste_clipboard_image", { target });
export const chatRemoveAttachment = (target: DraftTarget, id: string) => invoke<Workspace>("chat_remove_attachment", { target, id });
export const chatSubmitMessage = (input: SubmitMessage) =>
  invoke<Workspace>("chat_submit_message", { input });
export const chatSend = (source: ChatSubmission, model: string) =>
  invoke<Workspace>("chat_send", { source, model });
export const chatAnalysisStatus = (campaignId: string, chatId: string, messageId: string) =>
  invoke<ChatAnalysis>("chat_analysis_status", { campaignId, chatId, messageId });
export const chatCancelAnalysis = (campaignId: string, chatId: string, messageId: string) =>
  invoke<void>("chat_cancel_analysis", { campaignId, chatId, messageId });
export const chatMessageAttachments = (campaignId: string, chatId: string, messageId: string) =>
  invoke<Attachment[]>("chat_message_attachments", { campaignId, chatId, messageId });

export const campaignResolveConfirmation = (
  campaignId: string,
  confirmationId: string,
  confirm: boolean,
) => invoke<Workspace>("campaign_resolve_confirmation", { campaignId, confirmationId, confirm });

export const campaignCorrectMemory = (input: CorrectMemoryInput) =>
  invoke<Workspace>("campaign_correct_memory", { input });

export const campaignUpdateConfiguration = (input: UpdateCampaignConfiguration) =>
  invoke<Workspace>("campaign_update_configuration", { input });

export const campaignBranchFromSave = (input: BranchCampaignInput) =>
  invoke<Workspace>("campaign_branch_from_save", { input });
