<script setup lang="ts">
defineProps<{ name: string; size?: number }>();
const paths: Record<string, string> = {
  panels: "M3 4h18v16H3z M9 4v16",
  context: "M3 4h18v16H3z M15 4v16",
  plus: "M12 5v14 M5 12h14",
  search: "M21 21l-5-5 M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0",
  chat: "M21 11a8 8 0 0 1-8 8H8l-5 3V11a9 9 0 0 1 18 0Z",
  arrow: "M12 19V5 M5 12l7-7 7 7",
  chevron: "m7 10 5 5 5-5",
  close: "m6 6 12 12 M6 18 18 6",
  pin: "m15 3 6 6-3 1-4 4v4l-3 1-6-6 1-3h4l4-4Z M8 16l-5 5",
  image: "M3 3h18v18H3z m0 13 5-5 5 5 3-3 5 5 M16 7h.01",
  expand: "M8 3H3v5 M16 3h5v5 M21 16v5h-5 M3 16v5h5",
  settings: "M4 7h16 M4 17h16 M8 4v6 M16 14v6",
  check: "m5 12 4 4L19 6",
  book: "M12 5v16 M12 5Q6 1 2 4v15q5-3 10 2 5-5 10-2V4q-5-3-10 1",
  target: "M21 12a9 9 0 1 1-9-9 M17 12a5 5 0 1 1-5-5 M12 12l9-9 M16 3h5v5",
  clock: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M12 7v5l3 2",
  more: "M5 12h.01 M12 12h.01 M19 12h.01",
  help: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0 M9 9a3 3 0 1 1 5 2c-2 1-2 1-2 3 M12 17h.01",
  leaf: "M4 20c0-8 4-15 16-16 0 12-7 16-13 13 M4 20 15 9",
  attachment: "m8 13 7-7a3 3 0 0 1 4 4L9 20a5 5 0 0 1-7-7L13 2",
};
</script>
<template><svg :width="size || 20" :height="size || 20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="paths[name] || paths.chat" /></svg></template>
