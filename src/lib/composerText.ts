export const MAX_COMPOSER_LENGTH = 16000;

export interface ComposerInsertion {
  value: string;
  caret: number;
}

export function insertComposerText(
  current: string,
  selectionStart: number,
  selectionEnd: number,
  incoming: string,
  limit = MAX_COMPOSER_LENGTH,
): ComposerInsertion | null {
  const text = incoming.replace(/\r\n?/g, "\n");
  if (!text) return null;

  const start = Math.max(0, Math.min(selectionStart, current.length));
  const end = Math.max(start, Math.min(selectionEnd, current.length));
  const available = limit - (current.length - (end - start));
  if (available <= 0) return null;

  const inserted = text.slice(0, available);
  const value = current.slice(0, start) + inserted + current.slice(end);

  return { value, caret: start + inserted.length };
}
