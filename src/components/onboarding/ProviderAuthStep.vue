<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { prefersReducedMotion, type OnboardingProviderId } from "../../lib/onboarding";
import {
  opencodeGoClearKey,
  opencodeGoRefreshModels,
  opencodeGoSaveKey,
  providerCancelLogin,
  providerLogin,
  providerStart,
  type OpenCodeGoStatus,
  type ProviderStatus,
} from "../../lib/provider";
import OverlayIcons from "../overlay/OverlayIcons.vue";

const AUTO_ADVANCE_DELAY_MS = 600;

interface Props {
  selectedProvider: OnboardingProviderId;
  provider: ProviderStatus | null;
  opencodeGo: OpenCodeGoStatus | null;
  desktop: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  back: [];
  next: [];
  refreshProvider: [];
}>();

const busy = ref(false);
const actionError = ref("");
const copyNotice = ref("");
const apiKeyInput = ref("");
const autoAdvancing = ref(false);
const loginLink = ref<HTMLTextAreaElement | null>(null);

const isOpenCode = computed(() => props.selectedProvider === "opencode");
const isStarting = computed(() => props.provider?.runtime === "starting");
const isFailed = computed(() => props.provider?.runtime === "failed");
const isReady = computed(() => props.provider?.runtime === "ready");
const isLoginPending = computed(() => Boolean(props.provider?.loginPending));
const planLabel = computed(() => props.provider?.plan?.trim() ?? "");
const statusMessage = computed(() => props.provider?.message ?? "Consultando runtime local…");

const openCodeLoading = computed(() => props.opencodeGo?.state === "loading");
const openCodeFailed = computed(() => props.opencodeGo?.state === "failed");
const openCodeMessage = computed(
  () =>
    props.opencodeGo?.message ??
    "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão.",
);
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

const isAuthenticated = computed(() =>
  isOpenCode.value
    ? Boolean(props.opencodeGo?.authenticated)
    : Boolean(props.provider?.authenticated),
);

let wasAuthenticated = isAuthenticated.value;
let advanceTimer: number | null = null;

const canContinue = computed(() => isAuthenticated.value && !busy.value);
const showReconnect = computed(
  () => !isOpenCode.value && isAuthenticated.value && isReady.value && !autoAdvancing.value,
);

function clearAdvanceTimer() {
  if (advanceTimer === null) return;

  window.clearTimeout(advanceTimer);
  advanceTimer = null;
}

watch(isAuthenticated, (authenticated) => {
  if (!authenticated) {
    clearAdvanceTimer();
    autoAdvancing.value = false;
    wasAuthenticated = false;
    return;
  }

  if (wasAuthenticated) return;

  wasAuthenticated = true;

  if (prefersReducedMotion()) {
    emit("next");
    return;
  }

  autoAdvancing.value = true;
  clearAdvanceTimer();
  advanceTimer = window.setTimeout(() => {
    advanceTimer = null;
    autoAdvancing.value = false;
    emit("next");
  }, AUTO_ADVANCE_DELAY_MS);
});

watch(
  () => props.provider?.loginUrl,
  () => {
    copyNotice.value = "";
  },
);

onUnmounted(() => {
  clearAdvanceTimer();
});

async function runProviderAction(action: () => Promise<unknown>) {
  if (busy.value) return;

  busy.value = true;
  actionError.value = "";

  try {
    await action();
    emit("refreshProvider");
  } catch (cause) {
    actionError.value = String(cause);
  } finally {
    busy.value = false;
  }
}

function saveOpenCodeKey() {
  const trimmed = apiKeyInput.value.trim();
  if (!trimmed) return;

  return runProviderAction(async () => {
    await opencodeGoSaveKey(trimmed);
    apiKeyInput.value = "";
  });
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
  <section class="auth-step" aria-labelledby="onboarding-auth-title">
    <header class="step-header">
      <p class="step-kicker">PASSO 3 DE 4</p>
      <h1 id="onboarding-auth-title">
        {{ isOpenCode ? "Conecte sua assinatura OpenCode Go" : "Conecte sua assinatura ChatGPT" }}
      </h1>
      <p v-if="isOpenCode" class="step-lead">
        Informe sua chave pessoal <code>oc_sk_...</code> da assinatura OpenCode Go. Ela fica salva com
        segurança neste dispositivo e usa apenas modelos com visão, sem consumo pago extra.
      </p>
      <p v-else class="step-lead">
        A autenticação acontece no navegador oficial e fica isolada neste dispositivo. Sem troca silenciosa
        para API paga.
      </p>
    </header>

    <p v-if="actionError" role="alert" class="ob-error">{{ actionError }}</p>

    <template v-if="isOpenCode">
      <div v-if="isAuthenticated" class="auth-card connected" role="status">
        <span class="auth-badge-icon success" aria-hidden="true">
          <OverlayIcons name="check" :size="20" />
        </span>
        <div class="auth-card-body">
          <h2>OpenCode Go conectado</h2>
          <p class="auth-plan">{{ openCodeMessage }}</p>
          <p v-if="autoAdvancing" class="auth-detail">Avançando para a escolha do jogo…</p>
          <p v-else class="auth-detail">Chave validada e pronta para uso no Coplayer.</p>
        </div>
        <button
          v-if="canClearSavedKey && !autoAdvancing"
          type="button"
          class="ob-ghost-btn"
          :disabled="busy"
          @click="runProviderAction(opencodeGoClearKey)"
        >
          Remover chave
        </button>
      </div>

      <div v-else-if="openCodeLoading" class="auth-card starting" role="status">
        <span class="ob-spinner" aria-hidden="true"></span>
        <div class="auth-card-body">
          <h2>Validando chave e carregando modelos…</h2>
          <p class="auth-detail">{{ openCodeMessage }}</p>
        </div>
      </div>

      <div v-else class="auth-card opencode-form" :class="{ failed: openCodeFailed }">
        <div class="opencode-head">
          <label for="ob-opencode-key">Chave da assinatura OpenCode Go</label>
          <span class="key-source">{{ keySourceLabel }}</span>
        </div>

        <input
          id="ob-opencode-key"
          v-model="apiKeyInput"
          type="password"
          autocomplete="off"
          spellcheck="false"
          placeholder="oc_sk_..."
          :disabled="busy || !desktop"
        />

        <p class="auth-detail" role="status">{{ openCodeMessage }}</p>

        <div v-if="desktop" class="opencode-actions">
          <button
            type="button"
            class="ob-primary-btn"
            :disabled="busy || !apiKeyInput.trim()"
            @click="saveOpenCodeKey"
          >
            <span>Salvar e validar</span>
            <OverlayIcons name="arrow-right" :size="15" />
          </button>
          <button
            v-if="opencodeGo?.keyConfigured"
            type="button"
            class="ob-secondary-btn compact"
            :disabled="busy"
            @click="runProviderAction(opencodeGoRefreshModels)"
          >
            Atualizar modelos
          </button>
        </div>
      </div>

      <p class="auth-footnote">
        Conexão HTTPS direta · apenas modelos com visão · autenticação obrigatória para avançar.
      </p>
    </template>

    <template v-else>
      <div v-if="isAuthenticated" class="auth-card connected" role="status">
        <span class="auth-badge-icon success" aria-hidden="true">
          <OverlayIcons name="check" :size="20" />
        </span>
        <div class="auth-card-body">
          <h2>Assinatura conectada</h2>
          <p v-if="planLabel" class="auth-plan">Plano detectado: {{ planLabel }}</p>
          <p v-if="autoAdvancing" class="auth-detail">Avançando para a escolha do jogo…</p>
          <p v-else class="auth-detail">Sessão ativa e pronta para uso no Coplayer.</p>
        </div>
        <button
          v-if="showReconnect"
          type="button"
          class="ob-ghost-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          Reconectar
        </button>
      </div>

      <div v-else-if="isStarting" class="auth-card starting" role="status">
        <span class="ob-spinner" aria-hidden="true"></span>
        <div class="auth-card-body">
          <h2>Preparando runtime local…</h2>
          <p class="auth-detail">{{ statusMessage }}</p>
        </div>
      </div>

      <div v-else-if="isLoginPending" class="auth-card pending">
        <div class="pending-head">
          <span class="ob-spinner" aria-hidden="true"></span>
          <div class="auth-card-body">
            <h2>Conclua o login no navegador…</h2>
            <p class="auth-detail">
              Assim que a assinatura for confirmada, o Coplayer avança automaticamente para o próximo passo.
            </p>
          </div>
        </div>

        <div v-if="provider?.loginUrl" class="login-link-box">
          <label for="ob-login-url">Link de login manual</label>
          <textarea
            id="ob-login-url"
            ref="loginLink"
            :value="provider.loginUrl"
            readonly
            rows="2"
            spellcheck="false"
            @focus="loginLink?.select()"
          ></textarea>
          <div class="login-link-actions">
            <button type="button" class="ob-secondary-btn compact" @click="copyLoginLink">
              <OverlayIcons name="copy" :size="14" />
              <span>Copiar link de login</span>
            </button>
            <button
              type="button"
              class="ob-ghost-btn"
              :disabled="busy"
              @click="runProviderAction(providerCancelLogin)"
            >
              Cancelar login
            </button>
          </div>
          <p class="auth-detail" role="status">
            {{ copyNotice || "Se o navegador não abrir automaticamente, copie o link acima e cole no navegador." }}
          </p>
        </div>

        <div v-else class="pending-actions">
          <button
            type="button"
            class="ob-secondary-btn compact"
            :disabled="busy"
            @click="runProviderAction(providerCancelLogin)"
          >
            Cancelar login
          </button>
        </div>
      </div>

      <div v-else-if="isReady" class="auth-card ready">
        <div class="auth-card-body">
          <h2>Runtime local pronto</h2>
          <p class="auth-detail">
            Clique abaixo para abrir o login da sua assinatura ChatGPT no navegador padrão.
          </p>
        </div>
        <button
          v-if="desktop"
          type="button"
          class="ob-primary-btn"
          :disabled="busy || provider?.busy"
          @click="runProviderAction(providerLogin)"
        >
          <span>Conectar assinatura ChatGPT</span>
          <OverlayIcons name="arrow-right" :size="15" />
        </button>
      </div>

      <div v-else class="auth-card stopped" :class="{ failed: isFailed }">
        <div class="auth-card-body">
          <h2>{{ isFailed ? "Falha ao iniciar o runtime" : "Runtime local parado" }}</h2>
          <p class="auth-detail" role="status">{{ statusMessage }}</p>
        </div>
        <button
          v-if="desktop"
          type="button"
          class="ob-primary-btn"
          :disabled="busy"
          @click="runProviderAction(providerStart)"
        >
          <span>Iniciar conexão</span>
        </button>
      </div>

      <p class="auth-footnote">
        Runtime {{ provider?.runtimeVersion ?? "0.180.0" }} · autenticação obrigatória para avançar.
      </p>
    </template>

    <div class="step-actions">
      <button type="button" class="ob-secondary-btn" :disabled="autoAdvancing" @click="emit('back')">
        <OverlayIcons name="arrow-left" :size="14" />
        <span>Voltar</span>
      </button>
      <button
        type="button"
        class="ob-primary-btn"
        :disabled="!canContinue"
        @click="emit('next')"
      >
        <span>Continuar</span>
        <OverlayIcons name="arrow-right" :size="15" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.auth-step {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.step-kicker {
  margin: 0 0 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1.8px;
  color: #38bdf8;
}

h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 650;
  color: #f4f8fa;
}

.step-lead {
  margin: 8px 0 0;
  font-size: 13px;
  line-height: 1.55;
  color: #a9bac3;
}

.ob-error {
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(251, 113, 133, 0.45);
  background: rgba(127, 29, 29, 0.35);
  color: #fecdd3;
  font-size: 12px;
}

.auth-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 18px;
  border-radius: 16px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
}

.auth-card.opencode-form {
  flex-direction: column;
  align-items: stretch;
  gap: 10px;
}

.opencode-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}

.opencode-head label {
  font-size: 12px;
  font-weight: 500;
  color: #dce7ec;
}

.key-source {
  font-size: 11px;
  color: #7dd3fc;
}

.opencode-form input[type="password"] {
  width: 100%;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(6, 10, 13, 0.85);
  color: #f1f5f7;
  font-size: 13px;
}

.opencode-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.auth-card.pending {
  flex-direction: column;
  align-items: stretch;
  border-color: rgba(56, 189, 248, 0.36);
  background: rgba(45, 168, 255, 0.08);
}

.auth-card.connected {
  border-color: rgba(52, 211, 153, 0.48);
  background: rgba(16, 185, 129, 0.1);
}

.auth-card.failed {
  border-color: rgba(251, 113, 133, 0.42);
  background: rgba(127, 29, 29, 0.24);
}

.auth-card-body {
  flex: 1;
  min-width: 0;
}

.auth-card-body h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: #f4f8fa;
}

.auth-plan {
  margin: 4px 0 0;
  font-size: 12px;
  font-weight: 600;
  color: #6ee7b7;
}

.auth-detail {
  margin: 4px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: #a3b4bd;
}

.auth-badge-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: 999px;
  flex-shrink: 0;
}

.auth-badge-icon.success {
  border: 1px solid rgba(52, 211, 153, 0.55);
  background: rgba(16, 185, 129, 0.22);
  color: #6ee7b7;
}

.pending-head {
  display: flex;
  align-items: center;
  gap: 14px;
}

.pending-actions {
  display: flex;
  justify-content: flex-start;
}

.login-link-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid rgba(56, 189, 248, 0.26);
  background: rgba(8, 13, 16, 0.65);
}

.login-link-box label {
  font-size: 11.5px;
  font-weight: 500;
  color: #cde3ee;
}

.login-link-box textarea {
  width: 100%;
  resize: none;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(6, 10, 13, 0.85);
  color: #e6eef2;
  font-size: 11.5px;
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}

.login-link-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.ob-spinner {
  width: 24px;
  height: 24px;
  border-radius: 999px;
  border: 2.5px solid rgba(56, 189, 248, 0.25);
  border-top-color: #38bdf8;
  flex-shrink: 0;
}

.auth-footnote {
  margin: 0;
  font-size: 11.5px;
  color: #8498a3;
}

@media (prefers-reduced-motion: no-preference) {
  .ob-spinner {
    animation: ob-spin 800ms linear infinite;
  }

  .auth-badge-icon.success {
    animation: ob-pop-in 280ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
}

@keyframes ob-spin {
  to {
    transform: rotate(360deg);
  }
}

@keyframes ob-pop-in {
  from {
    opacity: 0;
    transform: scale(0.75);
  }
  to {
    opacity: 1;
    transform: scale(1);
  }
}
</style>
