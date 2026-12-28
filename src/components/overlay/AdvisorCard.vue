<script setup lang="ts">
interface Reading {
  label: string;
  gameDate: string | null;
  value: number | string;
  unit: string | null;
  stale: boolean;
}

export interface AdvisorContent {
  campaignId: string;
  kind: "plan" | "comparison" | "priorities";
  content: {
    version?: number;
    actions?: { id: string; text: string; priority: number; status: "pending" | "in_progress" | "completed" }[];
    priorities?: string[];
    current?: Reading;
    baseline?: Reading;
    delta?: number;
    percent?: number | null;
    status?: string;
  };
}

defineProps<{ card: AdvisorContent }>();
defineEmits<{ close: [] }>();
const titles = { plan: "Plano de ação", priorities: "Prioridades", comparison: "Comparação" };
const states = { pending: "Pendente", in_progress: "Em andamento", completed: "Concluída" };
const number = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 2, signDisplay: "exceptZero" });
</script>

<template>
  <article class="advisor" aria-live="polite">
    <header>
      <strong>{{ titles[card.kind] }}</strong>
      <small v-if="card.content.version">Versão {{ card.content.version }}</small>
      <button type="button" aria-label="Fechar cartão" @click="$emit('close')">Fechar · Esc</button>
    </header>
    <ol v-if="card.kind === 'plan'">
      <li v-for="action in card.content.actions" :key="action.id">
        <small>P{{ action.priority }} · {{ states[action.status] }}</small>
        {{ action.text }}
      </li>
    </ol>
    <ol v-else-if="card.kind === 'priorities'">
      <li v-for="(item, index) in card.content.priorities" :key="index">{{ item }}</li>
    </ol>
    <template v-else>
      <strong>{{ card.content.current?.label ?? card.content.baseline?.label }}</strong>
      <table>
        <thead><tr><th>Data no jogo</th><th>Valor</th><th>Estado</th></tr></thead>
        <tbody>
          <template v-for="(reading, index) in [card.content.baseline, card.content.current]" :key="index">
            <tr v-if="reading">
              <td>{{ reading.gameDate ?? "Desconhecida" }}</td>
              <td>{{ reading.value }} {{ reading.unit }}</td>
              <td><span v-if="reading.stale">Revisar</span><span v-else>Registrado</span></td>
            </tr>
          </template>
        </tbody>
      </table>
      <p v-if="card.content.delta != null">
        Variação {{ number.format(card.content.delta) }} {{ card.content.current?.unit }}
        <span v-if="card.content.percent != null">({{ number.format(card.content.percent) }}%)</span>
      </p>
      <p v-else-if="card.content.status === 'missing_baseline'">Falta uma leitura anterior compatível.</p>
      <p v-else>Verifique se há duas leituras com datas e unidades compatíveis.</p>
    </template>
  </article>
</template>

<style scoped>
.advisor { background: #081a2bf5; border: 1px solid #278fc2; color: #e2f2ff; border-radius: 16px; padding: 16px 20px; max-height: 46vh; overflow: auto; overflow-wrap: anywhere; box-shadow: 0 10px 32px #0005; }
header { display: flex; align-items: center; gap: 12px; margin-bottom: 10px; }
strong { color: #7dd3fc; }
button { margin-left: auto; color: #bfeaff; border: 1px solid #335f7c; background: #123047; padding: 5px 10px; border-radius: 8px; cursor: pointer; }
ol { padding-left: 22px; margin: 0; }
li, td, th { padding: 7px 0; border-bottom: 1px solid #ffffff19; }
small { color: #8dd5ff; margin-right: 8px; }
table { width: 100%; text-align: left; border-collapse: collapse; }
</style>
