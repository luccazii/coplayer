export type TableAlign = "left" | "center" | "right" | null;

export type MarkdownInline =
  | { type: "text"; text: string }
  | { type: "break" }
  | { type: "code"; text: string }
  | { type: "strong"; children: MarkdownInline[] }
  | { type: "em"; children: MarkdownInline[] }
  | { type: "del"; children: MarkdownInline[] }
  | { type: "link"; href: string; children: MarkdownInline[] };

export interface MarkdownListItem {
  checked: boolean | null;
  inlines: MarkdownInline[];
  children: MarkdownBlock[];
}

export type MarkdownBlock =
  | { type: "heading"; level: 1 | 2 | 3 | 4 | 5 | 6; children: MarkdownInline[] }
  | { type: "paragraph"; children: MarkdownInline[] }
  | { type: "code"; language: string; code: string }
  | { type: "blockquote"; blocks: MarkdownBlock[] }
  | { type: "list"; ordered: boolean; start: number; items: MarkdownListItem[] }
  | {
      type: "table";
      headers: MarkdownInline[][];
      alignments: TableAlign[];
      rows: MarkdownInline[][][];
    }
  | {
      type: "details";
      open: boolean;
      summary: MarkdownInline[];
      blocks: MarkdownBlock[];
    }
  | { type: "hr" };

const MAX_INLINE_DEPTH = 8;
const MAX_BLOCK_DEPTH = 8;

const HEADING_RE = /^[ ]{0,3}(#{1,6})(?:[ \t]+(.*?))?[ \t]*#*?[ \t]*$/;
const FENCE_RE = /^[ ]{0,3}(`{3,}|~{3,})[ \t]*([^\s`~]*).*$/;
const HR_RE = /^[ ]{0,3}(?:(\*[ \t]*){3,}|(-[ \t]*){3,}|(_[ \t]*){3,})$/;
const BLOCKQUOTE_RE = /^[ ]{0,3}> ?(.*)$/;
const LIST_ITEM_RE = /^([ ]*)([-*+]|(\d{1,9})[.)])[ \t]+(.*)$/;
const TASK_PREFIX_RE = /^\[([ xX])\][ \t]+(.*)$/;
const DETAILS_OPEN_RE = /^[ ]{0,3}<details(?:\s([^>]*))?>[ \t]*(.*)$/i;
const STREAMING_DETAILS_OPEN_PREFIX_RE =
  /^[ ]{0,3}<de(?:t(?:a(?:i(?:l(?:s(?:\s[^>]*)?)?)?)?)?)?$/i;
const SUMMARY_BLOCK_RE = /^\s*<summary(?:\s[^>]*)?>([\s\S]*?)<\/summary>[ \t]*\n?/i;
const SUMMARY_PARTIAL_RE = /^\s*<summary(?:\s[^>]*)?>([\s\S]*)$/i;
const SUMMARY_OPEN_PREFIX_RE = /^\s*<s(?:u(?:m(?:m(?:a(?:r(?:y(?:\s[^>]*)?)?)?)?)?)?)?$/i;
const TRAILING_SUMMARY_CLOSE_PREFIX_RE = /<\/(?:s(?:u(?:m(?:m(?:a(?:r(?:y\s*)?)?)?)?)?)?)?$/i;
const TRAILING_DETAILS_CLOSE_PREFIX_RE = /<\/d(?:e(?:t(?:a(?:i(?:l(?:s\s*)?)?)?)?)?)?$/i;
const TRAILING_BARE_CLOSE_LINE_RE = /(?:^|\n)[ \t]*<\/$/;
const INLINE_BR_RE = /^<br\s*\/?>/i;

export function parseMarkdown(source: string): MarkdownBlock[] {
  const normalized = source.replace(/\r\n?/g, "\n");
  if (!normalized.trim()) return [];

  return parseBlocks(normalized.split("\n"), 0);
}

function parseBlocks(lines: string[], depth: number): MarkdownBlock[] {
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (!line.trim()) {
      i += 1;
      continue;
    }

    // 1. Fenced code block
    const fenceMatch = line.match(FENCE_RE);
    if (fenceMatch) {
      const marker = fenceMatch[1];
      const fenceChar = marker[0];
      const fenceLen = marker.length;
      const language = fenceMatch[2] ?? "";
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length) {
        const closeLine = lines[i];
        const closeRe = new RegExp(`^[ ]{0,3}${fenceChar}{${fenceLen},}[ \\t]*$`);
        if (closeRe.test(closeLine)) {
          i += 1;
          break;
        }
        codeLines.push(closeLine);
        i += 1;
      }
      blocks.push({ type: "code", language, code: codeLines.join("\n") });
      continue;
    }

    // 2. Collapsible <details> block (safe structured disclosure, no raw HTML rendering)
    if (i === lines.length - 1 && STREAMING_DETAILS_OPEN_PREFIX_RE.test(line)) {
      i += 1;
      continue;
    }

    const detailsMatch = line.match(DETAILS_OPEN_RE);
    if (detailsMatch) {
      const parsed = parseDetails(lines, i, detailsMatch, depth);
      blocks.push(parsed.block);
      i = parsed.nextIndex;
      continue;
    }

    // 3. GFM table (check before HR so a delimiter line never splits prematurely)
    if (i + 1 < lines.length && isTableStart(lines[i], lines[i + 1])) {
      const headerCells = splitTableRow(lines[i]);
      const alignments = parseTableDelimiter(lines[i + 1], headerCells.length);
      if (alignments) {
        const rows: MarkdownInline[][][] = [];
        i += 2;
        while (i < lines.length) {
          const rowLine = lines[i];
          if (!rowLine.trim() || !rowLine.includes("|") || isOtherBlockStart(rowLine)) {
            break;
          }
          const rawCells = splitTableRow(rowLine);
          const normalizedCells: MarkdownInline[][] = [];
          for (let col = 0; col < headerCells.length; col += 1) {
            normalizedCells.push(parseInline(rawCells[col] ?? "", 0));
          }
          rows.push(normalizedCells);
          i += 1;
        }
        blocks.push({
          type: "table",
          headers: headerCells.map((cell) => parseInline(cell, 0)),
          alignments,
          rows,
        });
        continue;
      }
    }

    // 3. Heading
    const headingMatch = line.match(HEADING_RE);
    if (headingMatch) {
      const level = headingMatch[1].length as 1 | 2 | 3 | 4 | 5 | 6;
      const rawText = (headingMatch[2] ?? "").replace(/[ \t]+#+[ \t]*$/, "").trim();
      blocks.push({ type: "heading", level, children: parseInline(rawText, 0) });
      i += 1;
      continue;
    }

    // 4. Horizontal rule
    if (HR_RE.test(line)) {
      blocks.push({ type: "hr" });
      i += 1;
      continue;
    }

    // 5. Blockquote
    if (BLOCKQUOTE_RE.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length) {
        const qMatch = lines[i].match(BLOCKQUOTE_RE);
        if (!qMatch) break;
        quoteLines.push(qMatch[1]);
        i += 1;
      }
      const inner =
        depth < MAX_BLOCK_DEPTH
          ? parseBlocks(quoteLines, depth + 1)
          : [{ type: "paragraph" as const, children: parseInline(quoteLines.join("\n"), 0) }];
      blocks.push({ type: "blockquote", blocks: inner });
      continue;
    }

    // 6. Ordered or unordered list
    const listStart = line.match(LIST_ITEM_RE);
    if (listStart) {
      const parsed = parseList(lines, i, depth);
      blocks.push(parsed.block);
      i = parsed.nextIndex;
      continue;
    }

    // 7. Paragraph
    const paragraphLines: string[] = [line];
    i += 1;
    while (i < lines.length) {
      const next = lines[i];
      if (!next.trim()) break;
      if (isOtherBlockStart(next)) break;
      if (i === lines.length - 1 && STREAMING_DETAILS_OPEN_PREFIX_RE.test(next)) break;
      if (i + 1 < lines.length && isTableStart(next, lines[i + 1])) break;
      paragraphLines.push(next);
      i += 1;
    }
    blocks.push({
      type: "paragraph",
      children: parseInline(paragraphLines.join("\n"), 0),
    });
  }

  return blocks;
}

function isOtherBlockStart(line: string): boolean {
  return (
    FENCE_RE.test(line) ||
    DETAILS_OPEN_RE.test(line) ||
    HEADING_RE.test(line) ||
    HR_RE.test(line) ||
    BLOCKQUOTE_RE.test(line) ||
    LIST_ITEM_RE.test(line)
  );
}

function parseDetails(
  lines: string[],
  startIndex: number,
  openMatch: RegExpMatchArray,
  depth: number,
): { block: Extract<MarkdownBlock, { type: "details" }>; nextIndex: number } {
  const attrs = openMatch[1] ?? "";
  const open = /\bopen\b/i.test(attrs);
  const innerLines: string[] = [];
  let nesting = 1;
  let i = startIndex;

  const consumeChunk = (chunk: string): boolean => {
    const tagRe = /<(\/)?details(?:\s[^>]*)?>/gi;
    const cursor = 0;
    let match: RegExpExecArray | null;
    while ((match = tagRe.exec(chunk)) !== null) {
      const isClose = match[1] === "/";
      if (isClose) {
        nesting -= 1;
        if (nesting === 0) {
          const before = chunk.slice(cursor, match.index);
          if (before.trim() || innerLines.length) innerLines.push(before);

          return true;
        }
      } else {
        nesting += 1;
      }
    }
    if (chunk || innerLines.length) innerLines.push(chunk);

    return false;
  };

  const firstRemainder = openMatch[2] ?? "";
  let closed = firstRemainder ? consumeChunk(firstRemainder) : false;
  i += 1;

  while (!closed && i < lines.length) {
    closed = consumeChunk(lines[i]);
    i += 1;
  }

  const { summaryText, bodyText } = extractDetailsSummaryAndBody(innerLines.join("\n"), closed);
  const trimmedBody = bodyText.trim();
  const blocks =
    trimmedBody && depth < MAX_BLOCK_DEPTH
      ? parseBlocks(trimmedBody.split("\n"), depth + 1)
      : trimmedBody
        ? [{ type: "paragraph" as const, children: parseInline(trimmedBody, 0) }]
        : [];

  return {
    block: {
      type: "details",
      open,
      summary: parseInline(summaryText, 0),
      blocks,
    },
    nextIndex: i,
  };
}

function extractDetailsSummaryAndBody(
  rawInner: string,
  closed: boolean,
): { summaryText: string; bodyText: string } {
  let bodyText = rawInner.trim();
  if (!closed) {
    bodyText = bodyText
      .replace(TRAILING_DETAILS_CLOSE_PREFIX_RE, "")
      .replace(TRAILING_BARE_CLOSE_LINE_RE, "")
      .trimEnd();
  }

  const summaryMatch = bodyText.match(SUMMARY_BLOCK_RE);
  if (summaryMatch) {
    const summaryText = summaryMatch[1].replace(/\s+/g, " ").trim() || "Detalhes";

    return { summaryText, bodyText: bodyText.slice(summaryMatch[0].length) };
  }

  if (!closed) {
    const partialMatch = bodyText.match(SUMMARY_PARTIAL_RE);
    if (partialMatch) {
      const cleaned = partialMatch[1]
        .replace(TRAILING_SUMMARY_CLOSE_PREFIX_RE, "")
        .replace(/\s+/g, " ")
        .trim();

      return { summaryText: cleaned || "Detalhes", bodyText: "" };
    }

    if (SUMMARY_OPEN_PREFIX_RE.test(bodyText)) {
      return { summaryText: "Detalhes", bodyText: "" };
    }
  }

  return { summaryText: "Detalhes", bodyText };
}

function parseList(
  lines: string[],
  startIndex: number,
  depth: number,
): { block: Extract<MarkdownBlock, { type: "list" }>; nextIndex: number } {
  const firstMatch = lines[startIndex].match(LIST_ITEM_RE)!;
  const baseIndent = firstMatch[1].length;
  const ordered = firstMatch[3] !== undefined;
  const start = ordered ? Math.max(1, Number.parseInt(firstMatch[3], 10) || 1) : 1;
  const items: MarkdownListItem[] = [];

  let i = startIndex;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      // Allow a single blank line between list items if the next non-blank line continues the same list
      let lookahead = i + 1;
      while (lookahead < lines.length && !lines[lookahead].trim()) lookahead += 1;
      const nextMatch = lookahead < lines.length ? lines[lookahead].match(LIST_ITEM_RE) : null;
      if (
        nextMatch &&
        nextMatch[1].length === baseIndent &&
        (nextMatch[3] !== undefined) === ordered
      ) {
        i = lookahead;
        continue;
      }
      break;
    }

    const match = line.match(LIST_ITEM_RE);
    if (!match || match[1].length !== baseIndent || (match[3] !== undefined) !== ordered) {
      break;
    }

    let rawContent = match[4];
    let checked: boolean | null = null;
    if (!ordered) {
      const taskMatch = rawContent.match(TASK_PREFIX_RE);
      if (taskMatch) {
        checked = taskMatch[1].toLowerCase() === "x";
        rawContent = taskMatch[2];
      }
    }

    const itemContinuation: string[] = [rawContent];
    const nestedLines: string[] = [];
    i += 1;

    while (i < lines.length) {
      const subLine = lines[i];
      if (!subLine.trim()) {
        // Check if indented continuation/nested content follows the blank line
        let lookahead = i + 1;
        while (lookahead < lines.length && !lines[lookahead].trim()) lookahead += 1;
        if (lookahead < lines.length) {
          const nextIndent = countLeadingSpaces(lines[lookahead]);
          if (nextIndent > baseIndent) {
            if (nestedLines.length) nestedLines.push("");
            i += 1;
            continue;
          }
        }
        break;
      }

      const subIndent = countLeadingSpaces(subLine);
      const subListMatch = subLine.match(LIST_ITEM_RE);
      if (subListMatch && subIndent <= baseIndent) {
        break;
      }
      if (subIndent > baseIndent) {
        const stripped = subLine.slice(Math.min(subIndent, baseIndent + 2));
        if (!nestedLines.length && !isOtherBlockStart(stripped) && !stripped.includes("|")) {
          itemContinuation.push(subLine.trim());
        } else {
          nestedLines.push(stripped);
        }
        i += 1;
        continue;
      }
      if (isOtherBlockStart(subLine)) {
        break;
      }
      if (nestedLines.length) {
        nestedLines.push(subLine);
      } else {
        itemContinuation.push(subLine.trim());
      }
      i += 1;
    }

    const children =
      nestedLines.length && depth < MAX_BLOCK_DEPTH ? parseBlocks(nestedLines, depth + 1) : [];

    items.push({
      checked,
      inlines: parseInline(itemContinuation.join("\n"), 0),
      children,
    });
  }

  return {
    block: { type: "list", ordered, start, items },
    nextIndex: i,
  };
}

function countLeadingSpaces(line: string): number {
  let count = 0;
  while (count < line.length && line[count] === " ") count += 1;

  return count;
}

function isTableStart(headerLine: string, delimiterLine: string): boolean {
  if (!headerLine.includes("|") || !delimiterLine.includes("-")) return false;

  const headerCells = splitTableRow(headerLine);
  if (!headerCells.length) return false;

  return parseTableDelimiter(delimiterLine, headerCells.length) !== null;
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith("|")) trimmed = trimmed.slice(1);
  if (trimmed.endsWith("|") && !isEscapedAt(trimmed, trimmed.length - 1)) {
    trimmed = trimmed.slice(0, -1);
  }

  const cells: string[] = [];
  let current = "";
  let inCode = false;
  let codeTicks = 0;

  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (ch === "\\" && i + 1 < trimmed.length && trimmed[i + 1] === "|") {
      current += "|";
      i += 1;
      continue;
    }
    if (ch === "`") {
      let ticks = 1;
      while (i + ticks < trimmed.length && trimmed[i + ticks] === "`") ticks += 1;
      if (!inCode) {
        inCode = true;
        codeTicks = ticks;
      } else if (ticks === codeTicks) {
        inCode = false;
        codeTicks = 0;
      }
      current += "`".repeat(ticks);
      i += ticks - 1;
      continue;
    }
    if (ch === "|" && !inCode) {
      cells.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  cells.push(current.trim());

  return cells;
}

function isEscapedAt(text: string, index: number): boolean {
  let backslashes = 0;
  for (let i = index - 1; i >= 0 && text[i] === "\\"; i -= 1) backslashes += 1;

  return backslashes % 2 === 1;
}

function parseTableDelimiter(line: string, expectedCols: number): TableAlign[] | null {
  if (!line.includes("|") && expectedCols < 2) return null;

  const cells = splitTableRow(line);
  if (cells.length !== expectedCols) return null;

  const alignments: TableAlign[] = [];
  for (const rawCell of cells) {
    const cell = rawCell.trim();
    if (!/^:?-{1,}:?$/.test(cell)) return null;

    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    if (left && right) alignments.push("center");
    else if (right) alignments.push("right");
    else if (left) alignments.push("left");
    else alignments.push(null);
  }

  return alignments;
}

export function parseInline(text: string, depth = 0): MarkdownInline[] {
  if (!text) return [];

  if (depth >= MAX_INLINE_DEPTH) return [{ type: "text", text }];

  const nodes: MarkdownInline[] = [];
  let buffer = "";
  let i = 0;

  const flush = () => {
    if (buffer) {
      nodes.push({ type: "text", text: buffer });
      buffer = "";
    }
  };

  while (i < text.length) {
    const ch = text[i];

    // Newline -> line break
    if (ch === "\n") {
      flush();
      nodes.push({ type: "break" });
      i += 1;
      continue;
    }

    // Safe inline <br> / <br/> break (commonly used by models inside table cells)
    if (ch === "<") {
      const brMatch = text.slice(i).match(INLINE_BR_RE);
      if (brMatch) {
        flush();
        nodes.push({ type: "break" });
        i += brMatch[0].length;
        continue;
      }
    }

    // Backslash escape for ASCII punctuation
    if (ch === "\\" && i + 1 < text.length && /[\\`*_{}[\]()#+\-.!~|<>]/.test(text[i + 1])) {
      buffer += text[i + 1];
      i += 2;
      continue;
    }

    // Inline code span
    if (ch === "`") {
      let tickLen = 1;
      while (i + tickLen < text.length && text[i + tickLen] === "`") tickLen += 1;
      const closeIndex = findClosingBackticks(text, i + tickLen, tickLen);
      if (closeIndex !== -1) {
        flush();
        let code = text.slice(i + tickLen, closeIndex).replace(/\n/g, " ");
        if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && code.trim().length > 0) {
          code = code.slice(1, -1);
        }
        nodes.push({ type: "code", text: code });
        i = closeIndex + tickLen;
        continue;
      }
      buffer += "`".repeat(tickLen);
      i += tickLen;
      continue;
    }

    // Links: [label](url)
    if (ch === "[") {
      const linkMatch = matchLink(text, i);
      if (linkMatch) {
        const href = safeHref(linkMatch.rawUrl);
        flush();
        const children = parseInline(linkMatch.label, depth + 1);
        if (href) {
          nodes.push({ type: "link", href, children });
        } else {
          nodes.push(...children);
        }
        i = linkMatch.nextIndex;
        continue;
      }
    }

    // Strikethrough: ~~text~~
    if (ch === "~" && text[i + 1] === "~") {
      const end = findClosingDelimiter(text, i + 2, "~~", false);
      if (end !== -1) {
        flush();
        nodes.push({ type: "del", children: parseInline(text.slice(i + 2, end), depth + 1) });
        i = end + 2;
        continue;
      }
    }

    // Strong + emphasis: ***text*** or ___text___
    if ((ch === "*" || ch === "_") && text[i + 1] === ch && text[i + 2] === ch) {
      const requireWordBoundary = ch === "_";
      if (!requireWordBoundary || isWordBoundaryBefore(text, i)) {
        const delim = ch.repeat(3);
        const end = findClosingDelimiter(text, i + 3, delim, requireWordBoundary);
        if (end !== -1) {
          flush();
          nodes.push({
            type: "strong",
            children: [{ type: "em", children: parseInline(text.slice(i + 3, end), depth + 1) }],
          });
          i = end + 3;
          continue;
        }
      }
    }

    // Strong: **text** or __text__
    if ((ch === "*" || ch === "_") && text[i + 1] === ch) {
      const requireWordBoundary = ch === "_";
      if (!requireWordBoundary || isWordBoundaryBefore(text, i)) {
        const delim = ch.repeat(2);
        const end = findClosingDelimiter(text, i + 2, delim, requireWordBoundary);
        if (end !== -1) {
          flush();
          nodes.push({
            type: "strong",
            children: parseInline(text.slice(i + 2, end), depth + 1),
          });
          i = end + 2;
          continue;
        }
      }
    }

    // Emphasis: *text* or _text_
    if (ch === "*" || ch === "_") {
      const requireWordBoundary = ch === "_";
      if (!requireWordBoundary || isWordBoundaryBefore(text, i)) {
        const end = findClosingDelimiter(text, i + 1, ch, requireWordBoundary);
        if (end !== -1) {
          flush();
          nodes.push({
            type: "em",
            children: parseInline(text.slice(i + 1, end), depth + 1),
          });
          i = end + 1;
          continue;
        }
      }
    }

    buffer += ch;
    i += 1;
  }

  flush();

  return nodes;
}

function findClosingBackticks(text: string, from: number, count: number): number {
  let i = from;
  while (i < text.length) {
    if (text[i] === "`") {
      let run = 1;
      while (i + run < text.length && text[i + run] === "`") run += 1;
      if (run === count) return i;
      i += run;
    } else {
      i += 1;
    }
  }

  return -1;
}

function findClosingDelimiter(
  text: string,
  from: number,
  delim: string,
  requireWordBoundary: boolean,
): number {
  if (from >= text.length || /\s/.test(text[from])) return -1;

  let i = from;
  while (i <= text.length - delim.length) {
    if (text[i] === "\\") {
      i += 2;
      continue;
    }
    if (text[i] === "`") {
      let ticks = 1;
      while (i + ticks < text.length && text[i + ticks] === "`") ticks += 1;
      const close = findClosingBackticks(text, i + ticks, ticks);
      i = close !== -1 ? close + ticks : i + ticks;
      continue;
    }
    if (text.startsWith(delim, i)) {
      const prevChar = i > 0 ? text[i - 1] : "";
      const afterIdx = i + delim.length;
      const validNotWhitespace = prevChar !== "" && !/\s/.test(prevChar);
      const validBoundary = !requireWordBoundary || isWordBoundaryAfter(text, afterIdx);
      const notExtraSame = delim.length === 1 ? text[afterIdx] !== delim : true;
      if (validNotWhitespace && validBoundary && notExtraSame && i > from) {
        return i;
      }
    }
    i += 1;
  }

  return -1;
}

function isWordBoundaryBefore(text: string, index: number): boolean {
  if (index === 0) return true;

  return !/[\p{L}\p{N}]/u.test(text[index - 1]);
}

function isWordBoundaryAfter(text: string, index: number): boolean {
  if (index >= text.length) return true;

  return !/[\p{L}\p{N}]/u.test(text[index]);
}

function matchLink(
  text: string,
  start: number,
): { label: string; rawUrl: string; nextIndex: number } | null {
  let depth = 0;
  let closeBracket = -1;
  for (let i = start; i < text.length; i += 1) {
    if (text[i] === "\\") {
      i += 1;
      continue;
    }
    if (text[i] === "[") depth += 1;
    else if (text[i] === "]") {
      depth -= 1;
      if (depth === 0) {
        closeBracket = i;
        break;
      }
    }
  }
  if (closeBracket === -1 || text[closeBracket + 1] !== "(") return null;

  let parenDepth = 0;
  let closeParen = -1;
  for (let i = closeBracket + 1; i < text.length; i += 1) {
    if (text[i] === "\\") {
      i += 1;
      continue;
    }
    if (text[i] === "(") parenDepth += 1;
    else if (text[i] === ")") {
      parenDepth -= 1;
      if (parenDepth === 0) {
        closeParen = i;
        break;
      }
    } else if (text[i] === "\n") {
      return null;
    }
  }
  if (closeParen === -1) return null;

  const label = text.slice(start + 1, closeBracket);
  const rawUrl = text.slice(closeBracket + 2, closeParen).trim();
  if (!label || !rawUrl) return null;

  return { label, rawUrl, nextIndex: closeParen + 1 };
}

export function safeHref(rawUrl: string): string | null {
  try {
    const cleaned = rawUrl.replace(/^<(.+)>$/, "$1").split(/\s+/)[0] ?? "";
    const parsed = new URL(cleaned);
    if (parsed.protocol === "http:" || parsed.protocol === "https:") {
      return parsed.href;
    }

    return null;
  } catch {
    return null;
  }
}

export function plainTextFromInlines(nodes: MarkdownInline[]): string {
  return nodes
    .map((node) => {
      switch (node.type) {
        case "text":
        case "code":
          return node.text;
        case "break":
          return " ";
        case "strong":
        case "em":
        case "del":
        case "link":
          return plainTextFromInlines(node.children);
      }
    })
    .join("")
    .trim();
}
