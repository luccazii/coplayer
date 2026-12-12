import type { Attachment } from "./attachments";
import { invoke } from "@tauri-apps/api/core";
export interface Campaign { id: string; name: string; createdAtMs: number }
export interface Configuration {
  id: string; campaignId: string; gameVersion: string; activeDlcs: string[];
  dlcsConfirmed: boolean; noDlcsConfirmed: boolean; source: "player"; createdAtMs: number;
}
export interface Chat {
  id: string; campaignId: string; configurationId: string; title: string;
  draft: string; revision: number; draftGeneration: number; createdAtMs: number;
}
export interface Workspace {
  campaigns: Campaign[]; campaignId: string | null; chatId: string | null;
  chats: Chat[]; configuration: Configuration | null; attachments: Attachment[]; messages: LocalMessage[];
}
export interface NewCampaign {
  name: string; gameVersion: string; activeDlcs: string[];
  dlcsConfirmed: boolean; noDlcsConfirmed: boolean;
}
export const campaignWorkspace = () => invoke<Workspace>("campaign_workspace");
export const campaignCreate = (input: NewCampaign) => invoke<Workspace>("campaign_create", { input });
export const campaignSelect = (campaignId: string) => invoke<Workspace>("campaign_select", { campaignId });
export const chatCreate = (campaignId: string, title: string) => invoke<Workspace>("chat_create", { campaignId, title });
export const chatSelect = (campaignId: string, chatId: string) => invoke<Workspace>("chat_select", { campaignId, chatId });
export const chatSaveDraft = (campaignId: string, chatId: string, revision: number, draft: string) =>
  invoke<Workspace>("chat_save_draft", { campaignId, chatId, revision, draft });

export interface DraftTarget { campaignId: string; chatId: string; generation: number }
export interface LocalMessage {
  id: string; campaignId: string; chatId: string; configurationId: string;
  text: string; status: "local_only" | "analysis_requested"; createdAtMs: number; attachmentCount: number;
  analysis: ChatAnalysis | null;
}
export interface ChatAnalysis {
  status: "pending" | "starting" | "running" | "cancelling" | "completed" | "cancelled" | "failed";
  model: string;
  text: string;
  detail: string;
}
export interface ChatCaptureEvent { target: DraftTarget; attachment: Attachment }
export const chatCapture = (target: DraftTarget) => invoke<Attachment>("chat_capture", { target });
export const chatRemoveAttachment = (target: DraftTarget, id: string) => invoke<Workspace>("chat_remove_attachment", { target, id });
export const chatSubmitMessage = (target: DraftTarget, revision: number, text: string, attachmentIds: string[]) =>
  invoke<Workspace>("chat_submit_message", { input: { target, revision, text, attachmentIds } });
export const chatSend = (target: DraftTarget, revision: number, text: string, attachmentIds: string[], model: string) =>
  invoke<Workspace>("chat_send", { source: { kind: "draft", message: { target, revision, text, attachmentIds } }, model });
export const chatSendSaved = (campaignId: string, chatId: string, messageId: string, model: string) =>
  invoke<Workspace>("chat_send", { source: { kind: "saved", message: { campaignId, chatId, messageId } }, model });
export const chatAnalysisStatus = (campaignId: string, chatId: string, messageId: string) =>
  invoke<ChatAnalysis>("chat_analysis_status", { campaignId, chatId, messageId });
export const chatCancelAnalysis = (campaignId: string, chatId: string, messageId: string) =>
  invoke<void>("chat_cancel_analysis", { campaignId, chatId, messageId });
export const chatMessageAttachments = (campaignId: string, chatId: string, messageId: string) =>
  invoke<Attachment[]>("chat_message_attachments", { campaignId, chatId, messageId });
