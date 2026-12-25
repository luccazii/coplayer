<script setup lang="ts">
import type { MarkdownInline } from "../../lib/markdown";

defineOptions({ name: "MarkdownInlineNodes" });

defineProps<{ nodes: MarkdownInline[] }>();
</script>

<template>
  <template v-for="(node, index) in nodes" :key="index">
    <template v-if="node.type === 'text'">{{ node.text }}</template>
    <br v-else-if="node.type === 'break'" />
    <code v-else-if="node.type === 'code'" class="md-inline-code">{{ node.text }}</code>
    <strong v-else-if="node.type === 'strong'">
      <MarkdownInlineNodes :nodes="node.children" />
    </strong>
    <em v-else-if="node.type === 'em'">
      <MarkdownInlineNodes :nodes="node.children" />
    </em>
    <del v-else-if="node.type === 'del'">
      <MarkdownInlineNodes :nodes="node.children" />
    </del>
    <a
      v-else-if="node.type === 'link'"
      class="md-link"
      :href="node.href"
      :title="node.href"
      target="_blank"
      rel="noopener noreferrer"
    >
      <MarkdownInlineNodes :nodes="node.children" />
    </a>
  </template>
</template>
