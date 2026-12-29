<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useI18n, type MessageKey } from "../../i18n";
import { setMcpCapture, type PlatformStatus } from "../../lib/platform";
import { getMcpPreferences, saveMcpPolicy, undoMcpChange, type MemoryChange, type MemoryPolicy } from "../../lib/sharing";

const props = defineProps<{ capture: PlatformStatus | null }>();
const { t, formatDate } = useI18n();
const captureError = ref("");

async function toggleCapture(event: Event) {
  const input = event.currentTarget as HTMLInputElement;
  const enabled = input.checked;
  input.checked = !!props.capture?.mcpCapture;
  captureError.value = "";

  try {
    await setMcpCapture(enabled, props.capture?.selected ?? null);
  } catch (cause) {
    captureError.value = String(cause);
  }
}

const categoryKeys: Record<string, MessageKey> = {
  objective: "mcp.category.objective",
  constraint: "mcp.category.constraint",
  priority: "mcp.category.priority",
  decision: "mcp.category.decision",
  event: "mcp.category.event",
  indicator: "mcp.category.indicator",
  goal_target: "mcp.category.goal_target",
  country: "mcp.category.country",
  preference: "mcp.category.preference",
  plan: "mcp.category.plan",
};
const sourceKeys: Record<string, MessageKey> = {
  player_statement: "mcp.source.player_statement",
  player_clarification: "mcp.source.player_clarification",
  external_context: "mcp.source.external_context",
  recommendation: "mcp.source.recommendation",
  inference: "mcp.source.inference",
};
const policy = ref<MemoryPolicy>();
const history = ref<MemoryChange[]>([]);
const busy = ref(false);
const message = ref("");

function categoryLabel(category: string): string {
  const key = categoryKeys[category];

  return key ? t(key) : category;
}

function sourceLabel(source: string): string {
  const key = sourceKeys[source];

  return key ? t(key) : source;
}

function status(change: MemoryChange) {
  if (change.undone) return t("mcp.history.status.undone");

  if (change.current) return t("mcp.history.status.current");

  if (change.review === "pending") return t("mcp.history.status.pending");

  return change.review === "dismissed"
    ? t("mcp.history.status.dismissed")
    : t("mcp.history.status.previous");
}

async function refresh(change?: MemoryChange) {
  busy.value = true;
  message.value = "";

  try {
    if (change) await undoMcpChange(change);

    const data = await getMcpPreferences();
    if (!policy.value) policy.value = data.policy;

    history.value = data.history;
    if (change) message.value = t("mcp.history.undoneNotice");
  } catch (cause) {
    message.value = String(cause);
  } finally {
    busy.value = false;
  }
}

async function toggle(key: keyof MemoryPolicy, event: Event) {
  if (!policy.value || busy.value) return;

  const input = event.currentTarget as HTMLInputElement;
  const next = { ...policy.value, [key]: input.checked };
  busy.value = true;
  message.value = "";

  try {
    await saveMcpPolicy(next);
    policy.value = next;
  } catch (cause) {
    input.checked = policy.value[key];
    message.value = t("mcp.policy.saveError", { error: String(cause) });
  } finally {
    busy.value = false;
  }
}

onMounted(() => refresh());
</script>

<template>
  <div class="memory-policy">
    <template v-if="capture?.supported">
      <label class="auto-update">
        {{ t("mcp.capture.allowVoice") }}
        <input
          id="mcp-capture" type="checkbox" role="switch" :checked="capture.mcpCapture"
          :disabled="!capture.mcpCapture && (!capture.permissionGranted || capture.captureMode !== 'window' || !capture.selected)"
          @change="toggleCapture"
        />
      </label>
      <p v-if="!capture.permissionGranted">{{ t("mcp.capture.needPermission") }}</p>
      <p v-else-if="capture.captureMode !== 'window' || !capture.selected">{{ t("mcp.capture.needWindow") }}</p>
      <p v-else>
        {{ t("mcp.capture.selectedWindow", { app: capture.selected.appName, title: capture.selected.title }) }}
      </p>
      <p>{{ t("mcp.capture.description") }}</p>
      <p v-if="captureError" role="alert">{{ captureError }}</p>
    </template>
    <template v-if="policy">
      <label class="auto-update">
        {{ t("mcp.policy.autoUpdate") }}
        <input id="mcp-automatic" type="checkbox" role="switch" :checked="policy.automatic" :disabled="busy" @change="toggle('automatic', $event)" />
      </label>
      <p>{{ t("mcp.policy.autoUpdateDesc") }}</p>
      <details>
        <summary>{{ t("mcp.policy.advancedPrivacy") }}</summary>
        <label>
          <input id="mcp-active-only" type="checkbox" :checked="policy.activeOnly" :disabled="busy" @change="toggle('activeOnly', $event)" />
          {{ t("mcp.policy.activeOnly") }}
        </label>
      </details>
    </template>
    <span role="status">{{ message }}</span>
    <details>
      <summary>{{ t("mcp.history.summary") }}</summary>
      <button type="button" class="secondary-btn" :disabled="busy" @click="refresh()">
        {{ t("mcp.history.refresh") }}
      </button>
      <p v-if="!history.length">{{ t("mcp.history.empty") }}</p>
      <article v-for="change in history" :key="change.id">
        <strong>{{ change.label }} · {{ status(change) }}</strong>
        <p>{{ categoryLabel(change.category) }} · {{ sourceLabel(change.source) }} · {{ formatDate(change.at) }}</p>
        <p>{{ change.value }} — {{ change.statement }}</p>
        <button v-if="change.current && !change.undone" type="button" class="secondary-btn" :disabled="busy" @click="refresh(change)">
          {{ t("mcp.history.undo") }}
        </button>
      </article>
    </details>
  </div>
</template>

<style scoped>
.memory-policy { margin-block: 12px; overflow-wrap: anywhere; }
summary { cursor: pointer; padding-block: 8px; }
label input[type="checkbox"] { width: auto; min-height: 0; accent-color: #38bdf8; }
.auto-update { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-weight: 600; }
:is(#mcp-automatic, #mcp-capture) { appearance: none; flex: none; width: 40px; height: 24px; border: 1px solid #8195a8; border-radius: 20px; background: #253447; padding: 3px; cursor: pointer; }
:is(#mcp-automatic, #mcp-capture)::before { content: ""; display: block; width: 16px; height: 16px; border-radius: 50%; background: white; }
:is(#mcp-automatic, #mcp-capture):checked { background: #0369a1; border-color: #38bdf8; }
:is(#mcp-automatic, #mcp-capture):checked::before { transform: translateX(16px); }
:is(#mcp-automatic, #mcp-capture):disabled { opacity: 0.6; }
article { border-top: 1px solid currentColor; padding-block: 10px; margin-top: 10px; }
</style>
