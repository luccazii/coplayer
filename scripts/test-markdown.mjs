import assert from "node:assert/strict";
import test from "node:test";
import { parseInline, parseMarkdown, plainTextFromInlines, safeHref } from "../src/lib/markdown.ts";

test("parses GFM table with alignments, inline formatting, and escaped pipes", () => {
  const md = [
    "Claro! Aqui vai uma tabela de exemplo para testar a exibição:",
    "",
    "| Indicador | Valor de exemplo | Situação |",
    "|---|---:|---:|",
    "| Saldo semanal | **+£4.2k** | Positivo |",
    "| `ferro \\| aço` | 1200 | Estável |",
    "| madeira \\| carvão | `a | b` | Alerta |",
  ].join("\n");

  const blocks = parseMarkdown(md);
  assert.equal(blocks.length, 2);
  assert.equal(blocks[0].type, "paragraph");
  assert.equal(blocks[1].type, "table");

  const table = blocks[1];
  assert.deepEqual(table.alignments, [null, "right", "right"]);
  assert.deepEqual(
    table.headers.map((header) => plainTextFromInlines(header)),
    ["Indicador", "Valor de exemplo", "Situação"],
  );
  assert.equal(table.rows.length, 3);
  assert.deepEqual(table.rows[0][1], [{ type: "strong", children: [{ type: "text", text: "+£4.2k" }] }]);
  assert.deepEqual(table.rows[1][0], [{ type: "code", text: "ferro | aço" }]);
  assert.deepEqual(table.rows[2][0], [{ type: "text", text: "madeira | carvão" }]);
  assert.deepEqual(table.rows[2][1], [{ type: "code", text: "a | b" }]);
});

test("parses header-only streaming table and pads short rows", () => {
  const streaming = ["| Recurso | Preço |", "|:---|:---:|"].join("\n");
  const blocks = parseMarkdown(streaming);
  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].type, "table");
  assert.deepEqual(blocks[0].alignments, ["left", "center"]);
  assert.equal(blocks[0].rows.length, 0);

  const uneven = ["| A | B | C |", "|---|---|---|", "| 1 |"].join("\n");
  const unevenBlocks = parseMarkdown(uneven);
  assert.equal(unevenBlocks[0].type, "table");
  assert.equal(unevenBlocks[0].rows[0].length, 3);
  assert.deepEqual(unevenBlocks[0].rows[0][2], []);
});

test("parses headings, lists, nested lists, task lists, blockquotes, hr, and code blocks", () => {
  const md = [
    "## Comparação de caminhos ##",
    "",
    "> **Observação:** saldo atual positivo.",
    "> - Ferro em alta",
    "",
    "1. Expandir minas em Minas Gerais",
    "   - Reduz custo do ferro",
    "2. Construir siderúrgica",
    "",
    "- [x] Confirmar DLCs",
    "- [ ] Verificar déficit de carvão",
    "",
    "---",
    "",
    "```json",
    '{"saldo": 100}',
    "```",
  ].join("\n");

  const blocks = parseMarkdown(md);
  assert.deepEqual(
    blocks.map((b) => b.type),
    ["heading", "blockquote", "list", "list", "hr", "code"],
  );
  assert.equal(blocks[0].type === "heading" && blocks[0].level, 2);
  assert.equal(blocks[0].type === "heading" && plainTextFromInlines(blocks[0].children), "Comparação de caminhos");
  assert.equal(blocks[1].type === "blockquote" && blocks[1].blocks.length, 2);
  assert.equal(blocks[2].type === "list" && blocks[2].ordered, true);
  assert.equal(blocks[2].type === "list" && blocks[2].items[0].children[0]?.type, "list");
  assert.equal(blocks[3].type === "list" && blocks[3].items[0].checked, true);
  assert.equal(blocks[3].type === "list" && blocks[3].items[1].checked, false);
  assert.equal(blocks[5].type === "code" && blocks[5].language, "json");
});

test("handles unclosed code fence safely during streaming", () => {
  const blocks = parseMarkdown("```ts\nconst x = 1;");
  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].type, "code");
  assert.equal(blocks[0].code, "const x = 1;");
});

test("preserves snake_case identifiers, math asterisks, and escapes while formatting inline markdown", () => {
  assert.deepEqual(parseInline("status local_only_mode e 2 * 3 * 4"), [
    { type: "text", text: "status local_only_mode e 2 * 3 * 4" },
  ]);
  assert.deepEqual(parseInline("***forte*** e ~~antigo~~ e \\*literal\\*"), [
    { type: "strong", children: [{ type: "em", children: [{ type: "text", text: "forte" }] }] },
    { type: "text", text: " e " },
    { type: "del", children: [{ type: "text", text: "antigo" }] },
    { type: "text", text: " e *literal*" },
  ]);
});

test("keeps raw HTML as plain text and blocks unsafe link protocols", () => {
  const xss = parseInline('<script>alert("x")</script> [clique](javascript:alert(1)) [docs](https://example.com/v3)');
  assert.deepEqual(xss, [
    { type: "text", text: '<script>alert("x")</script> ' },
    { type: "text", text: "clique" },
    { type: "text", text: " " },
    { type: "link", href: "https://example.com/v3", children: [{ type: "text", text: "docs" }] },
  ]);
  assert.equal(safeHref("javascript:alert(1)"), null);
  assert.equal(safeHref("data:text/html,<script>"), null);
  assert.equal(safeHref("https://example.com/path?a=1"), "https://example.com/path?a=1");
});

test("parses collapsible details/summary blocks and inline br safely", () => {
  const md = [
    '<details onclick="alert(1)">',
    "<summary>Clique para expandir: **observação de teste**</summary>",
    "",
    "Este é um bloco recolhível.<br>Segunda linha.",
    "",
    "</details>",
    "",
    "<details open>",
    "<summary>Aberto por padrão</summary>",
    "- Item A",
    "</details>",
  ].join("\n");

  const blocks = parseMarkdown(md);
  assert.equal(blocks.length, 2);
  assert.equal(blocks[0].type, "details");
  assert.equal(blocks[0].open, false);
  assert.equal(plainTextFromInlines(blocks[0].summary), "Clique para expandir: observação de teste");
  assert.equal(blocks[0].blocks.length, 1);
  assert.equal(blocks[0].blocks[0].type, "paragraph");
  assert.deepEqual(blocks[0].blocks[0].children, [
    { type: "text", text: "Este é um bloco recolhível." },
    { type: "break" },
    { type: "text", text: "Segunda linha." },
  ]);

  assert.equal(blocks[1].type, "details");
  assert.equal(blocks[1].open, true);
  assert.equal(blocks[1].blocks[0]?.type, "list");
});

test("handles streaming partial details and summary tags without leaking unfinished markup", () => {
  const beforeBracket = parseMarkdown("Priorize 2 minas de ferro.\n\n<det");
  assert.equal(beforeBracket.length, 1);
  assert.equal(beforeBracket[0].type, "paragraph");
  assert.equal(plainTextFromInlines(beforeBracket[0].children), "Priorize 2 minas de ferro.");

  const openingSummary = parseMarkdown("Priorize 2 minas de ferro.\n\n<details>\n<sum");
  assert.equal(openingSummary.length, 2);
  assert.equal(openingSummary[1].type, "details");
  assert.equal(openingSummary[1].open, false);
  assert.equal(plainTextFromInlines(openingSummary[1].summary), "Detalhes");
  assert.equal(openingSummary[1].blocks.length, 0);

  const partialCloseSummary = parseMarkdown(
    "Priorize 2 minas de ferro.\n\n<details>\n<summary>Contexto e contas</summ",
  );
  assert.equal(partialCloseSummary[1].type, "details");
  assert.equal(plainTextFromInlines(partialCloseSummary[1].summary), "Contexto e contas");
  assert.equal(partialCloseSummary[1].blocks.length, 0);

  const partialCloseDetails = parseMarkdown(
    "Priorize 2 minas de ferro.\n\n<details>\n<summary>Contexto e contas</summary>\n\n- Ferro +28%\n</det",
  );
  assert.equal(partialCloseDetails[1].type, "details");
  assert.equal(partialCloseDetails[1].open, false);
  assert.equal(partialCloseDetails[1].blocks.length, 1);
  assert.equal(partialCloseDetails[1].blocks[0].type, "list");
});
