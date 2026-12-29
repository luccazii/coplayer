import type { MessageKey } from "../i18n";

export const chatCommands: readonly { token: "/new" | "/clear" | "/fork" | "/compare"; labelKey: MessageKey }[] = [
  { token: "/new", labelKey: "commands.new" },
  { token: "/clear", labelKey: "commands.clear" },
  { token: "/fork", labelKey: "commands.fork" },
  { token: "/compare", labelKey: "commands.compare" },
];

export type ChatCommand = typeof chatCommands[number]["token"];
