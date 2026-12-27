export const chatCommands = [
  { token: "/new", label: "Iniciar nova conversa" },
  { token: "/clear", label: "Iniciar nova conversa" },
  { token: "/fork", label: "Duplicar conversa atual" },
] as const;

export type ChatCommand = typeof chatCommands[number]["token"];
