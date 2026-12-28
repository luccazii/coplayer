<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import type { PlatformStatus } from "../../lib/platform";
import McpMemory from "./McpMemory.vue";
import { getMcpSettings } from "../../lib/sharing";

type McpClient = "chatgpt" | "claude" | "generic";

const props = defineProps<{ platform?: string; capture: PlatformStatus | null }>();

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
    return `Configure o MCP local do Coplayer no Claude Desktop. Abra Configurações → Desenvolvedor → Editar configuração e adicione o servidor coplayer em mcpServers no claude_desktop_config.json com esta configuração: ${command}.`;
  }

  return `Configure o MCP local do Coplayer no Claude Desktop. Abra as configurações de extensões do aplicativo, escolha a opção de instalar uma extensão nas configurações avançadas e selecione o arquivo ${JSON.stringify(extension)}.`;
}

const defaultPrompt = computed(() => {
  if (!settings.value) return "";

  const { catalog, extension, stdio } = settings.value;
  const command = JSON.stringify(stdio);
  const installation: Record<McpClient, string> = {
    chatgpt: `Configure o MCP local do Coplayer no Codex do ChatGPT Desktop. Registre o catálogo local em ${JSON.stringify(catalog)} e instale e habilite o plugin coplayer@coplayer-local. Se já houver uma instalação temporária do piloto, atualize-a para este catálogo.`,
    claude: claudeInstallation(extension, command),
    generic: `Configure o MCP local do Coplayer neste cliente compatível com stdio. Registre o servidor coplayer com esta configuração: ${command}.`,
  };

  return [
    installation[client.value],
    "Mantenha o Coplayer aberto e preserve os outros servidores configurados. Verifique a conexão com list_campaigns. Se houver uma campanha ativa, use campaign_context e confirme o nome do jogo.",
    "Quando eu pedir para deixar algo no chat, use list_conversations e confirme o destino se houver nomes repetidos. Consulte get_conversation_history quando necessário. Use append_conversation_message com o ID correto, autoria e tipo. Salvar uma mensagem não solicita uma resposta interna.",
    "Para importar uma imagem que eu fornecer, use list_conversations e import_capture. Se não tiver os bytes originais, use picker para eu escolher o arquivo no Coplayer. Nunca invente dados ou datas. Depois use read_capture para conferir a imagem.",
    "Use get_campaign_timeline para recuperar decisões e get_comparison_context para comparar indicadores compatíveis. Informe lacunas e não deduza causalidade. Leia get_strategy_plan antes de usar update_strategy_plan para ações aprovadas e estilo preferido (conselheiro, professor ou estrategista). Comece pela recomendação, fale até três ações e use show_overlay_content quando eu pedir para ver o plano, prioridades ou uma comparação.",
    "Ao retomar, use get_session_briefing. Com atualização automática ativa, use start_game_session para iniciar ou continuar na campanha ativa. Só encerre a pedido do jogador. Confira as mudanças já salvas, registre apenas as que faltam pelas ferramentas de memória, atualize o briefing e use end_game_session com resumo, resultados e próximas ações. Uma desconexão mantém a sessão aberta.",
    "Durante a partida, consulte memoryPolicy.automatic em campaign_context. Se estiver desativada, não altere a memória. Se estiver ativada, use update_campaign_memory a cada declaração relevante sem esperar um pedido para salvar. Diferencie planos, decisões e resultados. Ignore hipóteses e perguntas. Esclareça conflitos. Só confirme gravações aplicadas. Para imagens, quando permitido, use propose_capture_memory para propor apenas o que a imagem sustenta. Identifique leituras incertas.",
    "Use country e in_game_date em update_campaign_memory para país e data do jogo. Para versão ou DLCs, use propose_campaign_configuration. Informe apenas os campos alterados. Leia a configuração resultante, incluindo todas as DLCs ativas ou a ausência delas. Não deduza ativação pela compra.",
    "Para pendências em campaign_context.pendingConfirmations com canResolveByVoice, explique a mudança e faça uma pergunta por vez. Espere uma resposta explícita antes de usar resolve_campaign_confirmation. Se houver dúvida, pergunte de novo. Se requiresRefresh estiver ativo, ofereça descartar a proposta antiga antes de refazê-la. Exclusões de dados, privacidade e segurança ficam no Coplayer.",
    "Se faltar informação visível e captureGuidance.canCapture estiver ativo, ofereça capturar a janela: ‘Abra o orçamento e diga pronto que eu capturo’. Ao ouvir ‘pronto’ para essa tela, use capture_game_screen uma vez com requested_view_ready. Para um pedido direto use player_request. Se desativado, explique a permissão em MCP local e ofereça captura manual ou descrição por voz. Use read_capture para imagens já salvas e informe a data. Nunca exija imagem para objetivos nem interprete ‘pronto’ como aprovação.",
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
watch(client, loadPrompt);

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
    if (client.value === copiedClient) feedback.value = "Prompt copiado.";
  } catch {
    if (client.value !== copiedClient) return;

    let shortcut = "⌘C";
    if (props.platform === "windows") shortcut = "Ctrl+C";
    feedback.value = `Selecione o texto e copie com ${shortcut}.`;
  }
}
</script>

<template>
  <section class="settings-card">
    <h2>MCP local</h2>
    <p v-if="error" role="alert">Falha ao iniciar o MCP local. {{ error }}</p>
    <template v-else-if="defaultPrompt">
      <p>Ativo enquanto o Coplayer estiver aberto. Estas configurações valem para todos os clientes locais.</p>
      <McpMemory :capture="capture" />
      <label for="mcp-client">Cliente MCP</label>
      <select id="mcp-client" v-model="client">
        <option value="chatgpt">ChatGPT Desktop</option>
        <option value="claude">Claude Desktop</option>
        <option value="generic">Outro cliente (stdio)</option>
      </select>
      <label for="mcp-prompt">Prompt para configurar o agente</label>
      <textarea id="mcp-prompt" v-model="prompt" rows="9" spellcheck="false" @input="savePrompt"></textarea>
      <div class="action-row">
        <button type="button" class="secondary-btn" :disabled="!prompt.trim()" @click="copyPrompt(prompt)">Copiar prompt</button>
        <button v-if="prompt !== defaultPrompt" type="button" class="secondary-btn" @click="restorePrompt">Restaurar padrão</button>
        <button v-if="previousPrompt?.trim()" type="button" class="secondary-btn" @click="copyPrompt(previousPrompt)">Copiar prompt anterior</button>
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
