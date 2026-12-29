import { invoke } from "@tauri-apps/api/core";

export type StatScope = "local" | "global" | "unknown";

export type ComparisonVerdict = "tradeoff" | "risk_warning" | "equal" | "uncertain";

export type CapStatus =
  | "above_cap"
  | "at_cap"
  | "below_cap"
  | "dropped_below_cap"
  | "recovered_to_cap"
  | "not_applicable";

export type DeltaSeverity = "positive" | "neutral" | "warning" | "critical";

export type ThreatDelivery = "hit" | "damage_over_time" | "unknown";

export interface DependentRequirement {
  name: string;
  requiredLevel?: number | null;
  requiredStr?: number | null;
  requiredDex?: number | null;
  requiredInt?: number | null;
}

export interface CharacterTotalsInput {
  totalsIncludeEquipped: boolean;
  fireRes?: number | null;
  coldRes?: number | null;
  lightningRes?: number | null;
  chaosRes?: number | null;
  fireCap?: number | null;
  coldCap?: number | null;
  lightningCap?: number | null;
  chaosCap?: number | null;
  strength?: number | null;
  dexterity?: number | null;
  intelligence?: number | null;
  level?: number | null;
  activeWeaponSet?: string | null;
  objective?: string | null;
  dependentRequirements?: DependentRequirement[];
}

export interface ThreatInput {
  description: string;
  damageType?: string | null;
  delivery: ThreatDelivery;
  ailment?: string | null;
}

export interface Poe2CompareInput {
  campaignId: string;
  equippedText?: string | null;
  candidateText?: string | null;
  character: CharacterTotalsInput;
  threat?: ThreatInput | null;
  captureStale: boolean;
  unknownBuffs: boolean;
}

export interface ParsedItemSummary {
  name: string;
  itemClass: string | null;
  rarity: string | null;
  itemLevel: number | null;
  socketsTotal: number | null;
  socketsFilled: number | null;
  corrupted: boolean;
  unidentified: boolean;
}

export interface StatDeltaView {
  statKey: string;
  label: string;
  unit: string;
  scope: StatScope;
  before: number;
  after: number;
  delta: number;
  cap: number | null;
  capStatus: CapStatus;
  severity: DeltaSeverity;
}

export interface RequirementAlert {
  sourceName: string;
  attribute: string;
  required: number;
  afterValue: number;
  shortfall: number;
}

export interface SurvivabilityReport {
  hypothesis: string;
  supportingEvidence: string[];
  practicalCheck: string;
}

export interface CraftingRemedy {
  actionName: string;
  kind: string;
  slotEffect: string;
  consumedResource: string;
  riskLevel: string;
  warnings: string[];
  evidenceId: string;
}

export interface EquipmentComparisonReport {
  campaignId: string;
  releaseVersion: string;
  verdict: ComparisonVerdict;
  equipped: ParsedItemSummary | null;
  candidate: ParsedItemSummary | null;
  headlineTradeoff: string;
  deltas: StatDeltaView[];
  requirementAlerts: RequirementAlert[];
  survivability: SurvivabilityReport | null;
  craftingRemedies: CraftingRemedy[];
  conditionalMods: string[];
  unresolvedLines: string[];
  missingInputs: string[];
  chatSummary: string;
}

export const poe2CompareEquipment = (input: Poe2CompareInput) =>
  invoke<EquipmentComparisonReport>("poe2_compare_equipment", { input });

export function formatComparisonChatNotes(report: EquipmentComparisonReport): string {
  const lines: string[] = [];

  if (report.survivability) {
    lines.push(`**Checagem defensiva:** ${report.survivability.hypothesis} ${report.survivability.practicalCheck}`);
  }

  for (const remedy of report.craftingRemedies) {
    const warn = remedy.warnings[0];
    if (warn) {
      lines.push(`**${remedy.actionName}:** ${warn}`);
    }
  }

  if (report.conditionalMods.length) {
    lines.push(`**Fora do cálculo:** ${report.conditionalMods.join(" · ")}`);
  }

  if (report.missingInputs.length) {
    lines.push(`**Dados faltantes:** ${report.missingInputs.join(" ")}`);
  }

  return lines.join("\n\n");
}
