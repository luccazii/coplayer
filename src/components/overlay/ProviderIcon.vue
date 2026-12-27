<script setup lang="ts">
import openaiIcon from "../../assets/providers/openai.svg";
import opencodeIcon from "../../assets/providers/opencode.svg";
import type { ActiveProviderKind } from "../../lib/provider";

withDefaults(defineProps<{ provider: ActiveProviderKind; size?: number }>(), { size: 16 });
</script>

<template>
  <img
    class="provider-icon"
    :src="provider === 'opencode_go' ? opencodeIcon : openaiIcon"
    :width="size"
    :height="size"
    :alt="provider === 'opencode_go' ? 'OpenCode' : 'OpenAI'"
    draggable="false"
  />
</template>

<style scoped>
.provider-icon {
  display: block;
  flex-shrink: 0;
  object-fit: contain;
}
</style>
