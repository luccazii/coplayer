// Fallback for WebKit/Safari where HTMLDialogElement.closedBy is not supported yet.
export function bindDialogLightDismiss(dialog: HTMLDialogElement): () => void {
  if ("closedBy" in HTMLDialogElement.prototype) return () => {};

  const isOutside = (event: PointerEvent) => {
    const rect = dialog.getBoundingClientRect();

    return (
      event.clientX < rect.left ||
      event.clientX > rect.right ||
      event.clientY < rect.top ||
      event.clientY > rect.bottom
    );
  };

  let pressedOutside = false;
  const onDown = (event: PointerEvent) => {
    pressedOutside = isOutside(event);
  };

  const onUp = (event: PointerEvent) => {
    if (pressedOutside && isOutside(event)) dialog.close();
    pressedOutside = false;
  };

  dialog.addEventListener("pointerdown", onDown);
  dialog.addEventListener("pointerup", onUp);

  return () => {
    dialog.removeEventListener("pointerdown", onDown);
    dialog.removeEventListener("pointerup", onUp);
  };
}
