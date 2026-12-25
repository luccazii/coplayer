import { nextTick, ref, watch } from "vue";
import type { LocalMessage } from "../lib/campaigns";

export function useStreamingScroll(current: () => LocalMessage | null) {
  const body = ref<HTMLElement | null>(null);

  watch([current, () => current()?.analysis?.text], async ([message, text], [previous, oldText]) => {
    if (!message || message !== previous || text === oldText) return;

    const element = body.value;
    if (!element || element.scrollHeight - element.scrollTop - element.clientHeight >= 48) return;

    await nextTick();
    if (element === body.value && message === current()) element.scrollTop = element.scrollHeight;
  });

  return body;
}
