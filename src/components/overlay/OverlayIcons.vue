<script setup lang="ts">
export type IconName =
  | "chat"
  | "plus"
  | "history"
  | "gear"
  | "camera"
  | "send"
  | "chevron"
  | "close"
  | "expand"
  | "collapse"
  | "warning"
  | "check"
  | "image"
  | "arrow-right"
  | "arrow-left"
  | "shield"
  | "gamepad"
  | "sparkles"
  | "copy"
  | "refresh"
  | "compare"
  | "provider-openai"
  | "provider-opencode"
  | "provider-custom";

withDefaults(defineProps<{ name: IconName; size?: number }>(), { size: 16 });
</script>

<template>
  <svg
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <template v-if="name === 'chat'">
      <path d="M5 19l1.3-3.6A7.5 7.5 0 1 1 12 19.5c-1.3 0-2.6-.3-3.7-.9L5 19z" />
    </template>
    <template v-else-if="name === 'plus'">
      <path d="M12 5v14M5 12h14" />
    </template>
    <template v-else-if="name === 'history'">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </template>
    <template v-else-if="name === 'gear'">
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9V9c.2.7.8 1.1 1.5 1.1H21a2 2 0 1 1 0 4h-.1c-.7 0-1.3.4-1.5 1z" />
    </template>
    <template v-else-if="name === 'camera'">
      <path d="M4 8.5A2.5 2.5 0 0 1 6.5 6H8l1.4-2h5.2L16 6h1.5A2.5 2.5 0 0 1 20 8.5v9A2.5 2.5 0 0 1 17.5 20h-11A2.5 2.5 0 0 1 4 17.5v-9z" />
      <circle cx="12" cy="13" r="3.2" />
    </template>
    <template v-else-if="name === 'send'">
      <path d="M12 19V5M6.5 10.5L12 5l5.5 5.5" />
    </template>
    <template v-else-if="name === 'chevron'">
      <path d="M6.5 9.5L12 15l5.5-5.5" />
    </template>
    <template v-else-if="name === 'close'">
      <path d="M6 6l12 12M18 6L6 18" />
    </template>
    <template v-else-if="name === 'expand'">
      <path d="M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7" />
    </template>
    <template v-else-if="name === 'collapse'">
      <path d="M4 14h6v6M10 14l-6 6M20 10h-6V4M14 10l6-6" />
    </template>
    <template v-else-if="name === 'warning'">
      <path d="M12 4L3 19h18L12 4z" />
      <path d="M12 10v4M12 17h.01" />
    </template>
    <template v-else-if="name === 'check'">
      <path d="M5 13l4.5 4.5L19 7" />
    </template>
    <template v-else-if="name === 'image'">
      <rect x="3.5" y="5" width="17" height="14" rx="2.5" />
      <circle cx="9" cy="10" r="1.4" />
      <path d="M20.5 16l-4.5-4.5L9 18.5" />
    </template>
    <template v-else-if="name === 'arrow-right'">
      <path d="M5 12h14M13 6l6 6-6 6" />
    </template>
    <template v-else-if="name === 'arrow-left'">
      <path d="M19 12H5M11 6l-6 6 6 6" />
    </template>
    <template v-else-if="name === 'shield'">
      <path d="M12 3l7 3v5.5c0 4.4-3 7.8-7 9.5-4-1.7-7-5.1-7-9.5V6l7-3z" />
    </template>
    <template v-else-if="name === 'gamepad'">
      <rect x="3" y="7" width="18" height="10" rx="5" />
      <path d="M8 10v4M6 12h4M15.5 11h.01M17.5 13h.01" />
    </template>
    <template v-else-if="name === 'sparkles'">
      <path d="M12 3l1.7 4.3L18 9l-4.3 1.7L12 15l-1.7-4.3L6 9l4.3-1.7L12 3z" />
      <path d="M18.5 15l.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8.8-2z" />
    </template>
    <template v-else-if="name === 'copy'">
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
    </template>
    <template v-else-if="name === 'refresh'">
      <path d="M20 11a8 8 0 0 0-14.3-4.3L4 8.5" />
      <path d="M4 4v4.5h4.5" />
      <path d="M4 13a8 8 0 0 0 14.3 4.3L20 15.5" />
      <path d="M20 20v-4.5h-4.5" />
    </template>
    <template v-else-if="name === 'compare'">
      <path d="M7 7h11l-3-3M17 17H6l3 3" />
    </template>
    <template v-else-if="name === 'provider-openai'">
      <path d="M12 3.2a4.3 4.3 0 0 1 4.1 3l.4 1.1 1.1.3a4.3 4.3 0 0 1 2.2 6.8l-.8.9.2 1.1a4.3 4.3 0 0 1-5.6 4.9l-1.1-.4-1 .5a4.3 4.3 0 0 1-6.1-3.1l-.1-1.1-1-.6a4.3 4.3 0 0 1-.4-7.1l.9-.7v-1.2A4.3 4.3 0 0 1 12 3.2z" />
      <polygon points="12,8.5 15,10.25 15,13.75 12,15.5 9,13.75 9,10.25" />
    </template>
    <template v-else-if="name === 'provider-opencode'">
      <rect x="3" y="4" width="18" height="16" rx="3.5" />
      <path d="M8.5 9.5L6 12l2.5 2.5M15.5 9.5L18 12l-2.5 2.5M13 8.5l-2 7" />
    </template>
    <template v-else-if="name === 'provider-custom'">
      <circle cx="8" cy="14.5" r="3.5" />
      <path d="M10.8 12.2L19 4M16 7l2.2 2.2M13.5 9.5l2 2" />
    </template>
  </svg>
</template>
