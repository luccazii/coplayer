import { computed, onUnmounted, ref, watch, watchPostEffect } from "vue";
import { analysisActive } from "../lib/analysis";
import type { LocalMessage } from "../lib/campaigns";

const MIN_STREAM_CHARS_PER_SEC = 55;
const STREAM_CATCHUP_SECONDS = 0.55;
const MIN_COMPLETE_CHARS_PER_SEC = 90;
const COMPLETE_CATCHUP_SECONDS = 0.35;
const MAX_FRAME_DELTA_SECONDS = 0.1;

function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;

  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function canAnimateFrames(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.requestAnimationFrame === "function" &&
    typeof window.cancelAnimationFrame === "function" &&
    !prefersReducedMotion()
  );
}

function messageKey(message: LocalMessage | null): string {
  if (!message) return "";

  return `${message.campaignId}:${message.chatId}:${message.id}`;
}

function safeSliceEnd(text: string, end: number): number {
  const clamped = Math.min(text.length, Math.max(0, end));
  if (clamped <= 0 || clamped >= text.length) return clamped;

  const prevCode = text.charCodeAt(clamped - 1);
  if (prevCode >= 0xd800 && prevCode <= 0xdbff) return Math.min(text.length, clamped + 1);

  return clamped;
}

export function useAnimatedResponseText(
  current: () => LocalMessage | null,
  rendered: (message: LocalMessage, complete: boolean) => void,
) {
  const initialMessage = current();
  const initialText = initialMessage?.analysis?.text ?? "";

  let trackedKey = messageKey(initialMessage);
  let trackedTarget = initialText;
  let frameId: number | null = null;
  let lastFrameAt: number | null = null;
  let carry = 0;

  const displayedLength = ref(initialText.length);

  function stopAnimation() {
    if (frameId !== null && typeof window !== "undefined") {
      window.cancelAnimationFrame(frameId);
    }

    frameId = null;
    lastFrameAt = null;
    carry = 0;
  }

  function step(timestamp: number) {
    frameId = null;

    const message = current();
    const analysis = message?.analysis ?? null;
    const target = analysis?.text ?? "";

    if (!analysis || messageKey(message) !== trackedKey) {
      stopAnimation();
      displayedLength.value = target.length;
      return;
    }

    if (displayedLength.value >= target.length) {
      stopAnimation();
      return;
    }

    const deltaSeconds =
      lastFrameAt === null
        ? 1 / 60
        : Math.min(MAX_FRAME_DELTA_SECONDS, Math.max(0, (timestamp - lastFrameAt) / 1000));
    lastFrameAt = timestamp;

    const remaining = target.length - displayedLength.value;
    const rate = analysisActive(analysis)
      ? Math.max(MIN_STREAM_CHARS_PER_SEC, remaining / STREAM_CATCHUP_SECONDS)
      : Math.max(MIN_COMPLETE_CHARS_PER_SEC, remaining / COMPLETE_CATCHUP_SECONDS);

    carry += rate * deltaSeconds;
    const advance = Math.floor(carry);

    if (advance > 0) {
      carry -= advance;
      displayedLength.value = safeSliceEnd(target, displayedLength.value + advance);
    }

    if (displayedLength.value < target.length) {
      frameId = window.requestAnimationFrame(step);
    } else {
      stopAnimation();
    }
  }

  function startAnimation() {
    if (frameId !== null) return;

    lastFrameAt = null;
    frameId = window.requestAnimationFrame(step);
  }

  watch(
    () => {
      const message = current();
      const analysis = message?.analysis ?? null;

      return {
        key: messageKey(message),
        text: analysis?.text ?? "",
        status: analysis?.status ?? null,
      };
    },
    ({ key, text, status }) => {
      if (key !== trackedKey) {
        stopAnimation();
        trackedKey = key;
        trackedTarget = text;
        displayedLength.value = text.length;
        return;
      }

      const stoppedEarly = status === "cancelled" || status === "failed";
      if (stoppedEarly || !canAnimateFrames()) {
        stopAnimation();
        trackedTarget = text;
        displayedLength.value = text.length;
        return;
      }

      if (text === trackedTarget) return;

      const extended = text.length > trackedTarget.length && text.startsWith(trackedTarget);
      trackedTarget = text;

      if (extended && displayedLength.value < text.length) {
        startAnimation();
        return;
      }

      stopAnimation();
      displayedLength.value = text.length;
    },
  );

  onUnmounted(stopAnimation);

  const displayedText = computed(() => {
    const text = current()?.analysis?.text ?? "";
    if (displayedLength.value >= text.length) return text;

    return text.slice(0, displayedLength.value);
  });

  const animating = computed(() => {
    const text = current()?.analysis?.text ?? "";

    return displayedLength.value < text.length;
  });

  watchPostEffect(() => {
    const message = current();
    if (!message?.analysis || !/[\p{L}\p{N}]/u.test(displayedText.value)) return;

    rendered(message, message.analysis.status === "completed" && !animating.value);
  });

  return { displayedText, animating };
}
