// A manual refresh during a read invalidates it and requests one fresh pass.
export function createOverlayRefresh(read: (isCurrent: () => boolean) => Promise<void>) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let requested = false;
  let stopped = false;

  async function refresh() {
    if (stopped) return;

    if (running) {
      requested = true;
      return;
    }

    clearTimeout(timer);
    running = true;

    do {
      requested = false;
      try {
        await read(() => !stopped && !requested);
      } catch {
        // Polling is best effort. Explicit actions report errors in the dialog.
      }
    } while (requested && !stopped);

    running = false;
    if (!stopped) timer = setTimeout(refresh, 650);
  }

  function stop() {
    stopped = true;
    clearTimeout(timer);
  }

  return { refresh, stop };
}
