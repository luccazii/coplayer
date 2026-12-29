import { t } from "../i18n";

const MODIFIER_KEYS = new Set([
  "Alt",
  "AltGraph",
  "CapsLock",
  "Control",
  "Fn",
  "FnLock",
  "Meta",
  "OS",
  "Shift",
]);

const MODIFIER_CODES = new Set([
  "AltLeft",
  "AltRight",
  "CapsLock",
  "ControlLeft",
  "ControlRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
  "ShiftLeft",
  "ShiftRight",
]);

export interface ShortcutCapture {
  accelerator: string | null;
  error: string | null;
}

export function isModifierShortcutEvent(event: Pick<KeyboardEvent, "key" | "code">): boolean {
  return MODIFIER_KEYS.has(event.key) || MODIFIER_CODES.has(event.code);
}

export function shortcutAccelerator(
  event: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">,
): ShortcutCapture {
  if (!event.ctrlKey && !event.altKey && !event.metaKey) {
    return {
      accelerator: null,
      error: t("settings.capture.shortcutErrorModifier"),
    };
  }

  if (!event.code) {
    return {
      accelerator: null,
      error: t("settings.capture.shortcutErrorKey"),
    };
  }

  const modifiers: string[] = [];
  if (event.ctrlKey) modifiers.push("control");
  if (event.altKey) modifiers.push("alt");
  if (event.shiftKey) modifiers.push("shift");
  if (event.metaKey) modifiers.push("super");

  return {
    accelerator: [...modifiers, event.code].join("+"),
    error: null,
  };
}
