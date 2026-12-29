import { t, type MessageKey } from "../i18n";
import type { ChatAnalysis } from "./campaigns";

const analysisLabelKeys: Record<ChatAnalysis["status"], MessageKey> = {
  pending: "analysis.status.pending",
  starting: "analysis.status.starting",
  running: "analysis.status.running",
  cancelling: "analysis.status.cancelling",
  completed: "analysis.status.completed",
  cancelled: "analysis.status.cancelled",
  failed: "analysis.status.failed",
};

export function analysisStatusLabel(status: ChatAnalysis["status"]): string {
  return t(analysisLabelKeys[status]);
}

export function analysisActive(analysis: ChatAnalysis | null): boolean {
  return !!analysis && ["pending", "starting", "running", "cancelling"].includes(analysis.status);
}

export function analysisThinking(analysis: ChatAnalysis | null): boolean {
  return !!analysis && analysisActive(analysis) && analysis.status !== "cancelling" && !analysis.text.trim();
}
