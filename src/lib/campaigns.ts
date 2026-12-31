import type { Attachment } from "./attachments";
import { invoke } from "@tauri-apps/api/core";
import { t, type MessageKey } from "../i18n";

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

export type RetrievalOutcome =
  | "not_used"
  | "disabled"
  | "attached"
  | "no_results"
  | "unavailable";

export type CitationStatus =
  | "not_applicable"
  | "pending"
  | "verified"
  | "none_cited"
  | "unverified";

export interface KnowledgeSourceView {
  citationId: string;
  kind: string;
  label: string;
  sourceLabel: string;
  provenanceId: string;
  patch?: string | null;
  limitations?: string[];
  staleDependencies?: boolean;
}

export interface ChatAnalysis {
  status: "pending" | "starting" | "running" | "cancelling" | "completed" | "cancelled" | "failed";
  provider?: ActiveProviderKind;
  model: string;
  text: string;
  reasoning?: string;
  detail: string;
  retrievalStatus?: "not_used" | "disabled" | "attached" | "fallback";
  retrievalOutcome?: RetrievalOutcome;
  citationStatus?: CitationStatus;
  retrievalDetail?: string;
  retrievalSnapshotId?: number | null;
  retrievalEvidenceCount?: number;
  retrievalSources?: KnowledgeSourceView[];
  citedSources?: KnowledgeSourceView[];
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

const sourceLabelKeys: Record<string, MessageKey> = {
  player: "memory.source.player",
  statement: "memory.source.statement",
  observation: "memory.source.observation",
  inference: "memory.source.inference",
  correction: "memory.source.correction",
};

const reasonLabelKeys: Record<string, MessageKey> = {
  goal_target_requires_confirmation: "memory.reason.goal_target_requires_confirmation",
  priority_change_requires_confirmation: "memory.reason.priority_change_requires_confirmation",
  goal_conflict: "memory.reason.goal_conflict",
  country_change_requires_confirmation: "memory.reason.country_change_requires_confirmation",
  mcp_review: "memory.reason.mcp_review",
  configuration_confirmation: "memory.reason.configuration_confirmation",
  context_confirmation: "memory.reason.context_confirmation",
  mcp_sensitive: "memory.reason.mcp_sensitive",
  mcp_uncertain: "memory.reason.mcp_uncertain",
  uncertain_reading: "memory.reason.uncertain_reading",
  suggestion_requires_confirmation: "memory.reason.suggestion_requires_confirmation",
  stale_conflict: "memory.reason.stale_conflict",
};

export function formatSourceKind(sourceKind: string): string {
  const key = sourceLabelKeys[sourceKind];

  return t(key ?? "memory.source.default");
}

export function formatConfirmationReason(reason: string): string {
  const key = reasonLabelKeys[reason];

  return t(key ?? "memory.reason.default");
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

export type Poe2EconomyMode = "trade" | "ssf";

export interface Poe2ChatEconomyPrompt {
  knownLeagues: string[];
  currentLeague: string | null;
  currentMode: Poe2EconomyMode | null;
  missingLeague: boolean;
  missingMode: boolean;
  message: string;
}

export const campaignResolveConfirmation = (
  campaignId: string,
  confirmationId: string,
  confirm: boolean,
  editedValue?: string,
) => {
  const payload: {
    campaignId: string;
    confirmationId: string;
    confirm: boolean;
    editedValue?: string;
  } = { campaignId, confirmationId, confirm };
  const trimmed = editedValue?.trim();
  if (trimmed) payload.editedValue = trimmed;

  return invoke<Workspace>("campaign_resolve_confirmation", payload);
};

export const campaignResolveOpenQuestion = (
  campaignId: string,
  questionId: string,
) => invoke<Workspace>("campaign_resolve_open_question", { campaignId, questionId });

export const poe2CheckChatEconomyPrompt = (
  campaignId: string,
  text: string,
) => invoke<Poe2ChatEconomyPrompt | null>("poe2_check_chat_economy_prompt", { campaignId, text });

export const poe2SetEconomyConfig = (input: {
  campaignId: string;
  league?: string | null;
  mode: Poe2EconomyMode;
  livePricesEnabled?: boolean;
}) => invoke("poe2_set_economy_config", { input });

export const campaignCorrectMemory = (input: CorrectMemoryInput) =>
  invoke<Workspace>("campaign_correct_memory", { input });

export const campaignUpdateConfiguration = (input: UpdateCampaignConfiguration) =>
  invoke<Workspace>("campaign_update_configuration", { input });

export const campaignBranchFromSave = (input: BranchCampaignInput) =>
  invoke<Workspace>("campaign_branch_from_save", { input });
