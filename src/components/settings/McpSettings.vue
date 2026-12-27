<script setup lang="ts">
import { onMounted, ref } from "vue";
import { getMcpSettings } from "../../lib/sharing";

const props = defineProps<{ platform?: string }>();

const prompt = ref("");
const defaultPrompt = ref("");
let storageKey = "";
const error = ref("");
const feedback = ref("");

onMounted(async () => {
  try {
    const { catalog, extension, endpoint, stdio } = await getMcpSettings();
    const command = JSON.stringify(stdio);
    storageKey = `coplayer.mcp.setup-prompt.v1:${endpoint}`;
    defaultPrompt.value = [
      "Configure o MCP local do Coplayer neste cliente. Mantenha o Coplayer aberto durante a consulta.",
      `No ChatGPT Desktop, registre o catálogo local em ${JSON.stringify(catalog)} e habilite o plugin coplayer@coplayer-local. Se já houver uma instalação temporária do piloto, atualize-a para este catálogo.`,
      extension
        ? `No Claude Desktop, instale a extensão em ${JSON.stringify(extension)}.`
        : `No Claude Desktop, abra Configurações → Desenvolvedor → Editar configuração e adicione o servidor coplayer em mcpServers no claude_desktop_config.json com esta configuração: ${command}.`,
      `Em outros clientes compatíveis com MCP por stdio, registre o servidor coplayer com esta configuração: ${command}.`,
      "Após ler uma captura, use propose_capture_memory para propor apenas o que a imagem sustenta. Identifique leituras incertas para confirmação pelo jogador no Coplayer.",
      "Use o procedimento do cliente atual e preserve os outros servidores configurados. Verifique a conexão com list_campaigns. Se houver uma campanha ativa, use campaign_context e confirme o nome do jogo.",
    ].join("\n\n");
    prompt.value = localStorage.getItem(storageKey) ?? defaultPrompt.value;
  } catch (cause) {
    error.value = String(cause);
  }
});

function savePrompt() {
  localStorage.setItem(storageKey, prompt.value);
  feedback.value = "";
}

function restorePrompt() {
  localStorage.removeItem(storageKey);
  prompt.value = defaultPrompt.value;
  feedback.value = "";
}

async function copyPrompt() {
  try {
    await navigator.clipboard.writeText(prompt.value);
    feedback.value = "Prompt copiado.";
  } catch {
    feedback.value = `Selecione o texto e copie com ${props.platform === "windows" ? "Ctrl+C" : "⌘C"}.`;
  }
}
</script>

<template>
  <section class="settings-card">
    <h2>MCP local</h2>
    <p v-if="error" role="alert">Falha ao iniciar o MCP local. {{ error }}</p>
    <template v-else-if="defaultPrompt">
      <p>Ativo enquanto o Coplayer estiver aberto. Agentes locais podem consultar todas as campanhas, suas memórias e capturas. Ao ler uma captura, o agente pode propor atualizações. Você revisa as pendências na memória da campanha.</p>
      <label for="mcp-prompt">Prompt para configurar o agente</label>
      <textarea id="mcp-prompt" v-model="prompt" rows="9" spellcheck="false" @input="savePrompt"></textarea>
      <div class="action-row">
        <button type="button" class="secondary-btn" :disabled="!prompt.trim()" @click="copyPrompt">Copiar prompt</button>
        <button v-if="prompt !== defaultPrompt" type="button" class="secondary-btn" @click="restorePrompt">Restaurar padrão</button>
      </div>
      <span role="status">{{ feedback }}</span>
    </template>
    <p v-else role="status">Consultando o servidor local…</p>
  </section>
</template>

<style scoped>
textarea { box-sizing: border-box; width: 100%; resize: vertical; margin: 8px 0; padding: 10px; font: inherit; }
[role="status"] { margin-inline-start: 8px; }
</style>
