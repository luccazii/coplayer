<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useI18n } from "../../i18n";
import type { MemoryRecordView } from "../../lib/campaigns";

export interface OpenQuestionSubmission {
  text: string;
  questionIds: string[];
}

interface QuestionStep {
  key: string;
  questionId: string;
  topic: string;
  prompt: string;
}

interface Props {
  questions: MemoryRecordView[];
  busy: boolean;
  canSend?: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{
  submitAnswers: [payload: OpenQuestionSubmission];
  dismiss: [questionId: string];
}>();
const { t } = useI18n();

const currentIndex = ref(0);
const answersByKey = ref<Record<string, string>>({});
const inputEl = ref<HTMLInputElement | null>(null);

function cleanQuestionText(raw: string): string {
  return raw
    .trim()
    .replace(/^(?:pergunta em aberto|dúvida pendente|open question)\s*:\s*/i, "")
    .trim();
}

function splitIntoSteps(question: MemoryRecordView): QuestionStep[] {
  const raw = cleanQuestionText(question.displayValue || question.label);
  const parts = raw
    .split(/(?<=\?)\s+/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0);

  if (parts.length > 1) {
    return parts.map((prompt, index) => ({
      key: `${question.id}:${index}`,
      questionId: question.id,
      topic: question.label,
      prompt,
    }));
  }

  return [
    {
      key: `${question.id}:0`,
      questionId: question.id,
      topic: question.label,
      prompt: raw || question.label,
    },
  ];
}

const steps = computed<QuestionStep[]>(() => props.questions.flatMap(splitIntoSteps));

watch(
  steps,
  (nextSteps) => {
    if (nextSteps.length === 0) {
      currentIndex.value = 0;
      answersByKey.value = {};
      return;
    }

    if (currentIndex.value >= nextSteps.length) {
      currentIndex.value = nextSteps.length - 1;
    }

    const validKeys = new Set(nextSteps.map((step) => step.key));
    const pruned: Record<string, string> = {};
    for (const [key, value] of Object.entries(answersByKey.value)) {
      if (validKeys.has(key)) pruned[key] = value;
    }
    answersByKey.value = pruned;
  },
  { immediate: true },
);

const currentStep = computed(() => steps.value[currentIndex.value] ?? null);
const hasMultiple = computed(() => steps.value.length > 1);
const isFirst = computed(() => currentIndex.value <= 0);
const isLast = computed(() => currentIndex.value >= steps.value.length - 1);

const currentAnswer = computed({
  get() {
    const step = currentStep.value;

    return step ? (answersByKey.value[step.key] ?? "") : "";
  },
  set(value: string) {
    const step = currentStep.value;
    if (!step) return;

    answersByKey.value = { ...answersByKey.value, [step.key]: value };
  },
});

const answeredSteps = computed(() =>
  steps.value
    .map((step) => ({ step, answer: (answersByKey.value[step.key] ?? "").trim() }))
    .filter((entry) => entry.answer.length > 0),
);

const canSubmitAnswers = computed(
  () => !props.busy && props.canSend !== false && answeredSteps.value.length > 0,
);

const sendLabel = computed(() =>
  answeredSteps.value.length > 1
    ? t("overlay.openQuestions.sendMultiple", { count: answeredSteps.value.length })
    : t("overlay.openQuestions.sendSingle"),
);

async function focusInput() {
  await nextTick();
  inputEl.value?.focus();
}

function goPrevious() {
  if (isFirst.value) return;

  currentIndex.value -= 1;
  void focusInput();
}

function goNext() {
  if (isLast.value) return;

  currentIndex.value += 1;
  void focusInput();
}

function submitAll() {
  if (!canSubmitAnswers.value) return;

  const entries = answeredSteps.value;
  const lines = entries.map(({ step, answer }) => `- ${step.prompt} ${answer}`);
  const questionIds = [...new Set(entries.map(({ step }) => step.questionId))];

  answersByKey.value = {};
  currentIndex.value = 0;
  emit("submitAnswers", {
    text: lines.join("\n"),
    questionIds,
  });
}

function onPrimaryAction() {
  if (!isLast.value) {
    goNext();
    return;
  }

  submitAll();
}

function dismissCurrent() {
  const step = currentStep.value;
  if (!step) return;

  emit("dismiss", step.questionId);
}
</script>

<template>
  <section
    v-if="currentStep"
    class="chat-open-questions"
    :aria-label="t('overlay.openQuestions.aria')"
  >
    <header class="open-questions-head">
      <div class="open-questions-meta">
        <span class="open-questions-heading">{{ t("overlay.openQuestions.heading") }}</span>
        <span v-if="hasMultiple" class="step-badge">
          {{ t("overlay.openQuestions.stepCounter", { current: currentIndex + 1, total: steps.length }) }}
        </span>
      </div>
      <button
        type="button"
        class="dismiss-link"
        :disabled="busy"
        @click="dismissCurrent"
      >
        {{ t("common.dismiss") }}
      </button>
    </header>

    <form class="open-question-card" @submit.prevent="onPrimaryAction">
      <p class="question-prompt">{{ currentStep.prompt }}</p>

      <input
        ref="inputEl"
        v-model="currentAnswer"
        type="text"
        class="question-input"
        :disabled="busy"
        :placeholder="t('overlay.openQuestions.answerPlaceholder')"
        :aria-label="t('overlay.openQuestions.answerAria', { question: currentStep.prompt })"
      />

      <footer class="question-footer">
        <div class="footer-nav">
          <button
            v-if="hasMultiple && !isFirst"
            type="button"
            class="question-btn"
            :disabled="busy"
            @click="goPrevious"
          >
            {{ t("overlay.openQuestions.previous") }}
          </button>
          <button
            v-if="!isLast"
            type="button"
            class="question-btn subtle"
            :disabled="busy"
            @click="goNext"
          >
            {{ t("overlay.openQuestions.skip") }}
          </button>
        </div>

        <div class="footer-submit">
          <button
            v-if="!isLast && canSubmitAnswers"
            type="button"
            class="question-btn"
            :disabled="!canSubmitAnswers"
            @click="submitAll"
          >
            {{ sendLabel }}
          </button>
          <button
            v-if="!isLast"
            type="submit"
            class="question-btn primary"
            :disabled="busy"
          >
            {{ t("overlay.openQuestions.next") }}
          </button>
          <button
            v-else
            type="submit"
            class="question-btn primary"
            :disabled="!canSubmitAnswers"
          >
            {{ sendLabel }}
          </button>
        </div>
      </footer>
    </form>
  </section>
</template>

<style scoped>
.chat-open-questions {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 6px;
}
.open-questions-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.open-questions-meta {
  display: flex;
  align-items: center;
  gap: 8px;
}
.open-questions-heading {
  font-size: 10px;
  letter-spacing: 0.8px;
  text-transform: uppercase;
  color: #fbbf24;
  font-weight: 600;
}
.step-badge {
  padding: 2px 7px;
  border-radius: 999px;
  border: 1px solid rgba(251, 191, 36, 0.35);
  background: rgba(251, 191, 36, 0.14);
  color: #fde68a;
  font-size: 10px;
  font-weight: 600;
}
.dismiss-link {
  padding: 2px 7px;
  border-radius: 6px;
  border: 1px solid transparent;
  background: transparent;
  color: #9bb1bc;
  font-size: 11px;
  cursor: pointer;
}
.dismiss-link:hover:not(:disabled) {
  color: #e2e8f0;
  background: rgba(255, 255, 255, 0.08);
}
.open-question-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 13px;
  border-radius: 12px;
  border: 1px solid rgba(251, 191, 36, 0.32);
  background: rgba(251, 191, 36, 0.08);
}
.question-prompt {
  margin: 0;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.45;
  color: #f8fafc;
}
.question-input {
  width: 100%;
  box-sizing: border-box;
  padding: 8px 11px;
  border-radius: 10px;
  border: 1px solid rgba(251, 191, 36, 0.4);
  background: rgba(12, 18, 24, 0.78);
  color: #f8fafc;
  font-size: 12.5px;
  outline: none;
}
.question-input:focus {
  border-color: rgba(251, 191, 36, 0.8);
  box-shadow: 0 0 0 2px rgba(251, 191, 36, 0.16);
}
.question-input::placeholder {
  color: #7f94a0;
}
.question-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.footer-nav,
.footer-submit {
  display: flex;
  align-items: center;
  gap: 6px;
}
.question-btn {
  padding: 5px 11px;
  border-radius: 8px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  background: rgba(255, 255, 255, 0.07);
  color: #d6e2e8;
  font-size: 11.5px;
  cursor: pointer;
}
.question-btn.subtle {
  border-color: transparent;
  background: transparent;
  color: #9bb1bc;
}
.question-btn.primary {
  border-color: rgba(251, 191, 36, 0.5);
  background: rgba(251, 191, 36, 0.22);
  color: #fef3c7;
  font-weight: 600;
}
.question-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.14);
}
.question-btn.primary:hover:not(:disabled) {
  background: rgba(251, 191, 36, 0.32);
}
.question-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
