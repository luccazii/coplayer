<script setup lang="ts">
import { computed } from "vue";
import {
  parseMarkdown,
  plainTextFromInlines,
  type MarkdownBlock,
  type TableAlign,
} from "../../lib/markdown";
import MarkdownInlineNodes from "./MarkdownInlineNodes.vue";

defineOptions({ name: "MarkdownContent" });

const props = withDefaults(
  defineProps<{
    source?: string;
    blocks?: MarkdownBlock[];
    nested?: boolean;
  }>(),
  {
    source: "",
    blocks: undefined,
    nested: false,
  },
);

const renderedBlocks = computed<MarkdownBlock[]>(() =>
  props.blocks !== undefined ? props.blocks : parseMarkdown(props.source),
);

function headingTag(level: 1 | 2 | 3 | 4 | 5 | 6): "h3" | "h4" | "h5" | "h6" {
  if (level <= 2) return "h3";

  if (level === 3) return "h4";

  if (level === 4) return "h5";

  return "h6";
}

function alignAttr(align: TableAlign | undefined): string | undefined {
  return align ?? undefined;
}
</script>

<template>
  <div :class="nested ? 'md-nested' : 'md-content'">
    <template v-for="(block, index) in renderedBlocks" :key="index">
      <component
        :is="headingTag(block.level)"
        v-if="block.type === 'heading'"
        class="md-heading"
        :class="`md-h${block.level}`"
      >
        <MarkdownInlineNodes :nodes="block.children" />
      </component>

      <p v-else-if="block.type === 'paragraph'" class="md-paragraph">
        <MarkdownInlineNodes :nodes="block.children" />
      </p>

      <div v-else-if="block.type === 'code'" class="md-code-block">
        <div v-if="block.language" class="md-code-lang">{{ block.language }}</div>
        <pre tabindex="0"><code>{{ block.code }}</code></pre>
      </div>

      <blockquote v-else-if="block.type === 'blockquote'" class="md-blockquote">
        <MarkdownContent :blocks="block.blocks" nested />
      </blockquote>

      <component
        :is="block.ordered ? 'ol' : 'ul'"
        v-else-if="block.type === 'list'"
        class="md-list"
        :class="{ 'md-list-ordered': block.ordered }"
        :start="block.ordered && block.start !== 1 ? block.start : undefined"
      >
        <li
          v-for="(item, itemIdx) in block.items"
          :key="itemIdx"
          class="md-list-item"
          :class="{ 'md-task-item': item.checked !== null }"
        >
          <span
            v-if="item.checked !== null"
            class="md-task-box"
            :class="{ checked: item.checked }"
            aria-hidden="true"
          >
            {{ item.checked ? "✓" : "" }}
          </span>
          <span class="md-list-body">
            <MarkdownInlineNodes :nodes="item.inlines" />
            <MarkdownContent v-if="item.children.length" :blocks="item.children" nested />
          </span>
        </li>
      </component>

      <div
        v-else-if="block.type === 'table'"
        class="md-table-wrap"
        tabindex="0"
        role="region"
        aria-label="Tabela da resposta"
      >
        <table class="md-table">
          <thead>
            <tr>
              <th
                v-for="(header, colIdx) in block.headers"
                :key="colIdx"
                scope="col"
                :data-align="alignAttr(block.alignments[colIdx])"
              >
                <MarkdownInlineNodes :nodes="header" />
              </th>
            </tr>
          </thead>
          <tbody v-if="block.rows.length">
            <tr v-for="(row, rowIdx) in block.rows" :key="rowIdx">
              <td
                v-for="(cell, colIdx) in row"
                :key="colIdx"
                :data-align="alignAttr(block.alignments[colIdx])"
                :data-label="plainTextFromInlines(block.headers[colIdx] ?? [])"
              >
                <MarkdownInlineNodes :nodes="cell" />
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <details v-else-if="block.type === 'details'" class="md-details" :open="block.open">
        <summary class="md-details-summary">
          <svg
            class="md-details-chevron"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M6.5 9.5L12 15l5.5-5.5" />
          </svg>
          <span class="md-details-label">
            <MarkdownInlineNodes :nodes="block.summary" />
          </span>
        </summary>
        <div v-if="block.blocks.length" class="md-details-body">
          <MarkdownContent :blocks="block.blocks" nested />
        </div>
      </details>

      <hr v-else-if="block.type === 'hr'" class="md-hr" />
    </template>
  </div>
</template>

<style scoped>
.md-content,
.md-nested {
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 13.5px;
  line-height: 1.58;
  color: #e8f0f4;
  overflow-wrap: break-word;
  user-select: text;
}
.md-nested {
  gap: 7px;
  margin-top: 6px;
}
.md-blockquote > .md-nested {
  margin-top: 0;
}

.md-paragraph {
  margin: 0;
}

.md-heading {
  margin: 4px 0 0;
  line-height: 1.35;
  letter-spacing: -0.01em;
}
.md-heading:first-child {
  margin-top: 0;
}
.md-h1 {
  font-size: 15.5px;
  font-weight: 650;
  color: #ffffff;
  padding-bottom: 5px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
}
.md-h2 {
  font-size: 14.5px;
  font-weight: 600;
  color: #f3f7f9;
}
.md-h3 {
  font-size: 13.5px;
  font-weight: 600;
  color: #bae6fd;
}
.md-h4,
.md-h5,
.md-h6 {
  font-size: 13px;
  font-weight: 600;
  color: #cbd5dc;
}

.md-content :deep(strong) {
  font-weight: 600;
  color: #ffffff;
}
.md-content :deep(em) {
  font-style: italic;
  color: #dbe7ee;
}
.md-content :deep(del) {
  opacity: 0.7;
  text-decoration-color: rgba(241, 245, 247, 0.55);
}
.md-content :deep(.md-inline-code) {
  font-family: ui-monospace, "SF Mono", Menlo, Monaco, Consolas, monospace;
  font-size: 0.88em;
  padding: 1px 5px;
  border-radius: 5px;
  background: rgba(255, 255, 255, 0.09);
  border: 1px solid rgba(255, 255, 255, 0.08);
  color: #93dcfb;
}
.md-content :deep(.md-link) {
  color: #7dd3fc;
  text-decoration: underline;
  text-underline-offset: 2px;
  text-decoration-color: rgba(125, 211, 252, 0.45);
}
.md-content :deep(.md-link:hover) {
  color: #bae6fd;
  text-decoration-color: #bae6fd;
}

.md-list {
  margin: 0;
  padding-left: 1.35em;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.md-list-item::marker {
  color: #38bdf8;
  font-weight: 600;
}
.md-list-item.md-task-item {
  list-style: none;
  margin-left: -1.35em;
  display: flex;
  align-items: baseline;
  gap: 8px;
}
.md-task-box {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  height: 14px;
  border-radius: 4px;
  border: 1px solid rgba(255, 255, 255, 0.25);
  background: rgba(255, 255, 255, 0.04);
  font-size: 10px;
  font-weight: 700;
  color: #06131c;
  flex-shrink: 0;
  transform: translateY(1px);
}
.md-task-box.checked {
  border-color: #38bdf8;
  background: #38bdf8;
}
.md-list-body {
  min-width: 0;
  flex: 1;
}

.md-blockquote {
  margin: 0;
  padding: 8px 12px;
  border-left: 2.5px solid #38bdf8;
  border-radius: 0 10px 10px 0;
  background: rgba(45, 168, 255, 0.08);
  color: #d5e4ec;
}

.md-code-block {
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.11);
  background: rgba(6, 10, 13, 0.72);
  overflow: hidden;
}
.md-code-lang {
  padding: 4px 11px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  background: rgba(255, 255, 255, 0.04);
  font-family: ui-monospace, "SF Mono", Menlo, Monaco, Consolas, monospace;
  font-size: 10.5px;
  letter-spacing: 0.04em;
  color: #8fa3ad;
  text-transform: lowercase;
}
.md-code-block pre {
  margin: 0;
  padding: 10px 12px;
  overflow-x: auto;
  font-family: ui-monospace, "SF Mono", Menlo, Monaco, Consolas, monospace;
  font-size: 12px;
  line-height: 1.5;
  color: #dbeafe;
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
.md-code-block pre:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: -2px;
}

.md-details {
  border-radius: 11px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(255, 255, 255, 0.04);
  overflow: hidden;
}
.md-details-summary {
  list-style: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  cursor: pointer;
  color: #e4f0f6;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.4;
  user-select: none;
  transition: background 140ms ease, color 140ms ease;
}
.md-details-summary::-webkit-details-marker {
  display: none;
}
.md-details-summary:hover {
  background: rgba(255, 255, 255, 0.06);
  color: #ffffff;
}
.md-details-summary:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: -2px;
  border-radius: 10px;
}
.md-details-chevron {
  flex-shrink: 0;
  color: #38bdf8;
  rotate: -90deg;
}
.md-details[open] > .md-details-summary .md-details-chevron {
  rotate: 0deg;
}
@media (prefers-reduced-motion: no-preference) {
  .md-details-chevron {
    transition: rotate 180ms ease;
  }
  @supports (interpolate-size: allow-keywords) {
    .md-details::details-content {
      interpolate-size: allow-keywords;
      overflow: clip;
      contain: layout;
      transition: block-size 220ms ease, content-visibility 220ms ease allow-discrete;
    }
    .md-details:not([open])::details-content {
      block-size: 0;
    }
  }
}
.md-details-label {
  min-width: 0;
  flex: 1;
}
.md-details-body {
  padding: 10px 12px 11px;
  border-top: 1px solid rgba(255, 255, 255, 0.08);
  background: rgba(7, 11, 14, 0.34);
}
.md-details-body > .md-nested {
  margin-top: 0;
}

.md-hr {
  border: 0;
  height: 1px;
  margin: 4px 0;
  background: rgba(255, 255, 255, 0.12);
}

/* Responsive GFM Table (Modern Web Guidance: semantic headers, sticky thead, keyboard-scrollable region, container query) */
.md-table-wrap {
  overflow: auto;
  max-inline-size: 100%;
  max-block-size: min(320px, 42vh);
  container-type: inline-size;
  border-radius: 11px;
  border: 1px solid rgba(255, 255, 255, 0.12);
  background: rgba(7, 11, 14, 0.58);
  scrollbar-width: thin;
  scrollbar-color: rgba(159, 176, 184, 0.45) transparent;
}
.md-table-wrap:focus-visible {
  outline: 2px solid #38bdf8;
  outline-offset: 2px;
}
@supports not (scrollbar-color: auto) {
  .md-table-wrap { scrollbar-width: auto; }
  .md-table-wrap::-webkit-scrollbar { width: 5px; height: 5px; }
  .md-table-wrap::-webkit-scrollbar-thumb {
    background: rgba(159, 176, 184, 0.45);
    border-radius: 5px;
  }
}

.md-table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-size: 12.5px;
  line-height: 1.45;
  text-align: left;
}
.md-table thead {
  position: sticky;
  inset-block-start: 0;
  z-index: 1;
}
.md-table thead th {
  padding: 8px 12px;
  background: rgba(17, 27, 33, 0.98);
  border-bottom: 1px solid rgba(56, 189, 248, 0.3);
  color: #b9d7e6;
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
  white-space: nowrap;
}
.md-table tbody td {
  padding: 8px 12px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  color: #e8f0f4;
  vertical-align: top;
}
.md-table tbody td:first-child {
  font-weight: 500;
  color: #f4f8fa;
}
.md-table tbody tr:last-child td {
  border-bottom: 0;
}
.md-table tbody tr:nth-child(even) td {
  background: rgba(255, 255, 255, 0.025);
}
.md-table tbody tr:hover td {
  background: rgba(56, 189, 248, 0.08);
}

.md-table th[data-align="right"],
.md-table td[data-align="right"] {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.md-table td[data-align="right"] {
  white-space: nowrap;
}
.md-table th[data-align="center"],
.md-table td[data-align="center"] {
  text-align: center;
}
.md-table th[data-align="left"],
.md-table td[data-align="left"] {
  text-align: left;
}

@container (width < 340px) {
  .md-table,
  .md-table thead,
  .md-table tbody,
  .md-table tr,
  .md-table td {
    display: block;
  }
  .md-table thead {
    display: none;
  }
  .md-table tbody tr {
    padding: 8px 10px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.1);
  }
  .md-table tbody tr:last-child {
    border-bottom: 0;
  }
  .md-table tbody td {
    padding: 3px 0;
    border-bottom: 0;
    text-align: left !important;
    white-space: normal !important;
  }
  .md-table tbody td[data-label]:not([data-label=""])::before {
    content: attr(data-label) ": ";
    font-weight: 600;
    color: #93c5db;
  }
}
</style>
