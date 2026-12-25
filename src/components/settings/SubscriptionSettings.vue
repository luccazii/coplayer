<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  providerCancelLogin,
  providerLogin,
  providerStart,
  providerStop,
  type ProviderStatus,
} from "../../lib/provider";

interface Props {
  desktop: boolean;
  busy: boolean;
  run: (action: () => Promise<unknown>) => Promise<void>;
  provider: ProviderStatus | null;
  model: string;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  "update:model": [value: string];
  refreshProvider: [];
}>();

const loginLink = ref<HTMLTextAreaElement | null>(null);
const copyNotice = ref("");

const ready = computed(() => props.provider?.runtime === "ready");
const starting = computed(() => props.provider?.runtime === "starting");
const failed = computed(() => props.provider?.runtime === "failed");
const connectionLabel = computed(() => {
  if (starting.value) return "Conectando…";

  if (failed.value) return "Falha na conexão";

  if (props.provider?.authenticated) return "Conectada";

  return "Desconectada";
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
      <h2 id="settings-auth-title">Assinatura ChatGPT</h2>
      <span class="pill" :class="{ online: provider?.authenticated, connecting: starting, failed }">
        {{ connectionLabel }}
      </span>
    </div>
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
      Runtime {{ provider?.runtimeVersion ?? "0.159.3" }} · credenciais isoladas · sem troca silenciosa para API paga.
    </p>
  </section>
</template>

<style scoped>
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
