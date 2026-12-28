import type { ChatAnalysis } from "./campaigns";

export const analysisLabels: Record<ChatAnalysis["status"], string> = {
  pending: "Preparando",
  starting: "Preparando",
  running: "Em andamento",
  cancelling: "Cancelamento solicitado",
  completed: "Concluída",
  cancelled: "Interrompida",
  failed: "Falhou",
};

export function analysisActive(analysis: ChatAnalysis | null): boolean {
  return !!analysis && ["pending", "starting", "running", "cancelling"].includes(analysis.status);
}

export function analysisThinking(analysis: ChatAnalysis | null): boolean {
  return !!analysis && analysisActive(analysis) && analysis.status !== "cancelling" && !analysis.text.trim();
}
