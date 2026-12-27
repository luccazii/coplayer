<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  opencodeGoClearKey,
  opencodeGoRefreshModels,
  opencodeGoSaveKey,
  providerCancelLogin,
  providerLogin,
  providerSetActive,
  providerStart,
  providerStop,
  type ActiveProviderKind,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../../lib/provider";

interface Props {
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  activeProvider: ActiveProviderKind;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  providerBusy: boolean;
  model: string;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  "update:model": [value: string];
  refreshProvider: [];
}>();

const loginLink = ref<HTMLTextAreaElement | null>(null);
const copyNotice = ref("");
const apiKeyInput = ref("");
const opencodeNotice = ref("");

const isOpenCode = computed(() => props.activeProvider === "opencode_go");
const ready = computed(() => props.provider?.runtime === "ready");
const starting = computed(() => props.provider?.runtime === "starting");
const failed = computed(() => props.provider?.runtime === "failed");

const openCodeLoading = computed(() => props.opencodeGo?.state === "loading");
const openCodeFailed = computed(() => props.opencodeGo?.state === "failed");
const openCodeOnline = computed(() => !!props.opencodeGo?.authenticated);

const pillOnline = computed(() => (isOpenCode.value ? openCodeOnline.value : !!props.provider?.authenticated));
const pillConnecting = computed(() => (isOpenCode.value ? openCodeLoading.value : starting.value));
const pillFailed = computed(() => (isOpenCode.value ? openCodeFailed.value : failed.value));

const connectionLabel = computed(() => {
  if (isOpenCode.value) {
    if (openCodeLoading.value) return "Carregando…";

    if (openCodeFailed.value) return "Falha na conexão";

    if (openCodeOnline.value) return "Conectado";

    return "Não configurado";
  }

  if (starting.value) return "Conectando…";

  if (failed.value) return "Falha na conexão";

  if (props.provider?.authenticated) return "Conectada";

  return "Desconectada";
});

const keySourceLabel = computed(() => {
  const source = props.opencodeGo?.keySource ?? "none";
  if (source === "env") return "Chave via OPENCODE_API_KEY";

  if (source === "keychain") return "Chave salva no Keychain";

  if (source === "file") return "Chave salva neste dispositivo";

  return "Chave não configurada";
});

const canClearSavedKey = computed(() => {
  const source = props.opencodeGo?.keySource;

  return source === "keychain" || source === "file";
});

const providerActive = computed(() =>
  ["starting", "running", "cancelling"].includes(props.provider?.analysis?.status ?? ""),
);

watch(
  () => props.provider?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

function runProviderAction(action: () => Promise<unknown>) {
  return props.run(async () => {
    await action();
    emit("refreshProvider");
  });
}

function switchProvider(next: ActiveProviderKind) {
  if (props.activeProvider === next) return;

  opencodeNotice.value = "";

  return runProviderAction(() => providerSetActive(next));
}

function saveOpenCodeKey() {
  const trimmed = apiKeyInput.value.trim();
  if (!trimmed) return;

  opencodeNotice.value = "";

  return props.run(async () => {
    await opencodeGoSaveKey(trimmed);
    apiKeyInput.value = "";
    emit("refreshProvider");
    opencodeNotice.value = "Chave do OpenCode Go salva e modelos atualizados.";
  });
}

function refreshOpenCodeModels() {
  opencodeNotice.value = "";

  return runProviderAction(opencodeGoRefreshModels);
}

function clearOpenCodeKey() {
  opencodeNotice.value = "";

  return props.run(async () => {
    await opencodeGoClearKey();
    emit("refreshProvider");
    opencodeNotice.value = "Chave do OpenCode Go removida deste dispositivo.";
  });
}

function selectModel(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;

  emit("update:model", event.target.value);
}

async function copyLoginLink() {
  const url = props.provider?.loginUrl;
  if (!url) return;

  try {
    await navigator.clipboard.writeText(url);
    copyNotice.value = "Link copiado. Cole no navegador deste dispositivo para concluir o login.";
  } catch {
    loginLink.value?.focus();
    loginLink.value?.select();
    copyNotice.value = "Link selecionado. Use Ctrl+C ou ⌘C e cole no navegador.";
  }
}
</script>

<template>
  <section class="settings-card" aria-labelledby="settings-auth-title">
    <div class="card-head">
      <h2 id="settings-auth-title">Provedor de IA</h2>
      <span class="pill" :class="{ online: pillOnline, connecting: pillConnecting, failed: pillFailed }">
        {{ connectionLabel }}
      </span>
    </div>

    <div class="provider-switcher" role="group" aria-label="Selecionar provedor de IA">
      <button
        type="button"
        class="switcher-btn"
        :class="{ active: !isOpenCode }"
        :aria-pressed="!isOpenCode"
        :disabled="busy || providerBusy || !desktop"
        @click="switchProvider('chatgpt')"
      >
        Assinatura ChatGPT
      </button>
      <button
        type="button"
        class="switcher-btn"
        :class="{ active: isOpenCode }"
        :aria-pressed="isOpenCode"
        :disabled="busy || providerBusy || !desktop"
        @click="switchProvider('opencode_go')"
      >
        OpenCode Go
      </button>
    </div>

    <template v-if="!isOpenCode">
      <p class="muted" role="status">{{ provider?.message ?? "Consultando conexão…" }}</p>

      <div v-if="desktop" class="action-row">
        <button
          v-if="!ready"
          type="button"
          class="primary-btn"
          :disabled="busy || starting"
          @click="runProviderAction(providerStart)"
        >
          {{ starting ? "Conectando…" : "Iniciar conexão" }}
        </button>
        <button
          v-if="ready && !provider?.loginPending"
          type="button"
          class="secondary-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          {{ provider?.authenticated ? "Reconectar assinatura" : "Conectar assinatura ChatGPT" }}
        </button>
        <button
          v-if="provider?.loginPending"
          type="button"
          class="secondary-btn"
          :disabled="busy"
          @click="runProviderAction(providerCancelLogin)"
        >
          Cancelar login
        </button>
        <button
          v-if="ready || starting"
          type="button"
          class="ghost-btn"
          :disabled="provider?.busy && !providerActive"
          @click="runProviderAction(providerStop)"
        >
          Encerrar runtime
        </button>
      </div>

      <div v-if="provider?.loginPending && provider.loginUrl" class="login-link-box">
        <label for="ov-login-url">Link de login manual</label>
        <textarea
          id="ov-login-url"
          ref="loginLink"
          :value="provider.loginUrl"
          readonly
          rows="3"
          spellcheck="false"
          @focus="loginLink?.select()"
        ></textarea>
        <button type="button" class="secondary-btn" @click="copyLoginLink">Copiar link</button>
        <p class="muted" role="status">
          {{ copyNotice || "Se o navegador não abrir automaticamente, copie o link e cole no navegador." }}
        </p>
      </div>

      <template v-if="ready && provider?.authenticated">
        <label for="ov-chat-model">Modelo visual</label>
        <select
          id="ov-chat-model"
          :value="model"
          :disabled="busy || provider.busy"
          @change="selectModel"
        >
          <option value="" disabled>Nenhum modelo visual disponível</option>
          <option v-for="option in provider.models" :key="option.id" :value="option.id">
            {{ option.name }}
          </option>
        </select>
      </template>

      <p class="muted">
        Runtime {{ provider?.runtimeVersion ?? "0.180.0" }} · credenciais isoladas · sem troca silenciosa para API paga.
      </p>
    </template>

    <template v-else>
      <p class="muted" role="status">
        {{ opencodeGo?.message ?? "Consultando OpenCode Go…" }}
      </p>

      <div class="key-head">
        <label for="ov-opencode-key">Chave da assinatura OpenCode Go</label>
        <span class="key-source">{{ keySourceLabel }}</span>
      </div>
      <input
        id="ov-opencode-key"
        v-model="apiKeyInput"
        type="password"
        autocomplete="off"
        spellcheck="false"
        placeholder="oc_sk_..."
        :disabled="busy || !desktop"
      />

      <div v-if="desktop" class="action-row">
        <button
          type="button"
          class="primary-btn"
          :disabled="busy || providerBusy || !apiKeyInput.trim()"
          @click="saveOpenCodeKey"
        >
          Salvar e validar
        </button>
        <button
          type="button"
          class="secondary-btn"
          :disabled="busy || providerBusy || !opencodeGo?.keyConfigured"
          @click="refreshOpenCodeModels"
        >
          Atualizar modelos
        </button>
        <button
          v-if="canClearSavedKey"
          type="button"
          class="ghost-btn"
          :disabled="busy || providerBusy"
          @click="clearOpenCodeKey"
        >
          Remover chave
        </button>
      </div>

      <p v-if="opencodeNotice" role="status" class="muted">{{ opencodeNotice }}</p>

      <template v-if="openCodeOnline && opencodeGo?.models.length">
        <label for="ov-opencode-model">Modelo visual</label>
        <select
          id="ov-opencode-model"
          :value="model"
          :disabled="busy || providerBusy"
          @change="selectModel"
        >
          <option value="" disabled>Nenhum modelo visual disponível</option>
          <option v-for="option in opencodeGo.models" :key="option.id" :value="option.id">
            {{ option.name }}
          </option>
        </select>
      </template>

      <p class="muted">
        Conexão HTTPS direta · apenas modelos com visão · sem ativar consumo pago extra automaticamente.
      </p>
    </template>
  </section>
</template>

<style scoped>
.provider-switcher {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  padding: 4px;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(8, 12, 14, 0.65);
}
.switcher-btn {
  padding: 7px 10px;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: #9fb0b8;
  font-size: 12px;
  font-weight: 500;
}
.switcher-btn.active {
  border-color: rgba(56, 189, 248, 0.5);
  background: rgba(45, 168, 255, 0.16);
  color: #f1f5f7;
}
.key-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.key-head label {
  margin-bottom: 0;
}
.key-source {
  font-size: 11px;
  color: #7dd3fc;
}
.settings-card input[type="password"] {
  width: 100%;
  padding: 9px 11px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(8, 12, 14, 0.78);
  color: #f1f5f7;
  font-size: 12px;
}
.login-link-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(56, 189, 248, 0.3);
  background: rgba(45, 168, 255, 0.08);
}
</style>
