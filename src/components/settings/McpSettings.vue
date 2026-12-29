<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import type { PlatformStatus } from "../../lib/platform";
import McpMemory from "./McpMemory.vue";
import { getMcpSettings } from "../../lib/sharing";

type McpClient = "chatgpt" | "claude" | "generic";

const props = defineProps<{ platform?: string; capture: PlatformStatus | null }>();
const { locale, t } = useI18n();

const client = ref<McpClient>("chatgpt");
const settings = ref<Awaited<ReturnType<typeof getMcpSettings>>>();
const prompt = ref("");
const error = ref("");
const feedback = ref("");

const storageKey = computed(() => `coplayer.mcp.setup-prompt.v2:${client.value}:${settings.value?.endpoint}`);
const previousPrompt = computed(() => {
  if (!settings.value) return null;

  return localStorage.getItem(`coplayer.mcp.setup-prompt.v1:${settings.value.endpoint}`);
});

function claudeInstallation(extension: string | null, command: string) {
  if (!extension) {
    return t("mcp.prompt.install.claudeConfig", { command });
  }

  return t("mcp.prompt.install.claudeExtension", { extension: JSON.stringify(extension) });
}

const defaultPrompt = computed(() => {
  if (!settings.value) return "";

  const { catalog, extension, stdio } = settings.value;
  const command = JSON.stringify(stdio);
  const installation: Record<McpClient, string> = {
    chatgpt: t("mcp.prompt.install.chatgpt", { catalog: JSON.stringify(catalog) }),
    claude: claudeInstallation(extension, command),
    generic: t("mcp.prompt.install.generic", { command }),
  };

  return [
    installation[client.value],
    t("mcp.prompt.body.1"),
    t("mcp.prompt.body.2"),
    t("mcp.prompt.body.3"),
    t("mcp.prompt.body.4"),
    t("mcp.prompt.body.5"),
    t("mcp.prompt.body.6"),
    t("mcp.prompt.body.7"),
    t("mcp.prompt.body.8"),
    t("mcp.prompt.body.9"),
  ].join("\n\n");
});

function loadPrompt() {
  prompt.value = localStorage.getItem(storageKey.value) ?? defaultPrompt.value;
  feedback.value = "";
}

onMounted(async () => {
  try {
    settings.value = await getMcpSettings();
    loadPrompt();
  } catch (cause) {
    error.value = String(cause);
  }
});
watch([client, locale], loadPrompt);

function savePrompt() {
  localStorage.setItem(storageKey.value, prompt.value);
  feedback.value = "";
}

function restorePrompt() {
  localStorage.removeItem(storageKey.value);
  loadPrompt();
}

async function copyPrompt(text: string) {
  const copiedClient = client.value;

  try {
    await navigator.clipboard.writeText(text);
    if (client.value === copiedClient) feedback.value = t("mcp.promptCopied");
  } catch {
    if (client.value !== copiedClient) return;

    let shortcut = "⌘C";
    if (props.platform === "windows") shortcut = "Ctrl+C";
    feedback.value = t("mcp.copyFallback", { shortcut });
  }
}
</script>

<template>
  <section class="settings-card">
    <h2>{{ t("mcp.title") }}</h2>
    <p v-if="error" role="alert">{{ t("mcp.initError", { error }) }}</p>
    <template v-else-if="defaultPrompt">
      <p>{{ t("mcp.activeNote") }}</p>
      <McpMemory :capture="capture" />
      <label for="mcp-client">{{ t("mcp.clientLabel") }}</label>
      <select id="mcp-client" v-model="client">
        <option value="chatgpt">{{ t("mcp.client.chatgpt") }}</option>
        <option value="claude">{{ t("mcp.client.claude") }}</option>
        <option value="generic">{{ t("mcp.client.generic") }}</option>
      </select>
      <label for="mcp-prompt">{{ t("mcp.promptLabel") }}</label>
      <textarea id="mcp-prompt" v-model="prompt" rows="9" spellcheck="false" @input="savePrompt"></textarea>
      <div class="action-row">
        <button type="button" class="secondary-btn" :disabled="!prompt.trim()" @click="copyPrompt(prompt)">
          {{ t("mcp.copyPrompt") }}
        </button>
        <button v-if="prompt !== defaultPrompt" type="button" class="secondary-btn" @click="restorePrompt">
          {{ t("mcp.restoreDefault") }}
        </button>
        <button v-if="previousPrompt?.trim()" type="button" class="secondary-btn" @click="copyPrompt(previousPrompt)">
          {{ t("mcp.copyPrevious") }}
        </button>
      </div>
      <span role="status">{{ feedback }}</span>
    </template>
    <p v-else role="status">{{ t("mcp.loading") }}</p>
  </section>
</template>

<style scoped>
textarea { box-sizing: border-box; width: 100%; resize: vertical; margin: 8px 0; padding: 10px; font: inherit; }
[role="status"] { margin-inline-start: 8px; }
</style>
