import { nextTick, ref, watch } from "vue";
import type { LocalMessage } from "../lib/campaigns";

export function useStreamingScroll(
  current: () => LocalMessage | null,
  displayedText?: () => string,
) {
  const body = ref<HTMLElement | null>(null);
  const textSource = displayedText ?? (() => current()?.analysis?.text ?? "");

  watch([current, textSource], async ([message, text], [previous, oldText]) => {
    if (!message || message.id !== previous?.id || text === oldText) return;

    const element = body.value;
    if (!element || element.scrollHeight - element.scrollTop - element.clientHeight >= 48) return;

    await nextTick();
    if (element === body.value && message.id === current()?.id) {
      element.scrollTop = element.scrollHeight;
    }
  });

  return body;
}
