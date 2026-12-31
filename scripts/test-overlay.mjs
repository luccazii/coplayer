import assert from "node:assert/strict";
import test from "node:test";
import { setImmediate } from "node:timers/promises";
import { JSDOM } from "jsdom";
import { build } from "vite";

// Compile the real SFCs and IPC adapters. Only the Tauri boundary is replaced.
const [{ output }] = await build({
  logLevel: "error",
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    write: false,
    lib: { entry: "scripts/fixtures/overlay.mjs", name: "Overlay", formats: ["iife"] },
    rollupOptions: {
      external: /^@tauri-apps\/api\//,
      output: { globals: () => "ipc" },
    },
  },
});
const code = output.find((chunk) => chunk.isEntry).code;
const flush = () => setImmediate();
const provider = { runtime: "stopped", models: [], message: "offline" };
const origin = { campaignId: "a", chatId: "chat-a", messageId: "m" };
const running = { status: "running", text: "initial", model: "test" };
const builtin = {
  kind: "builtin", gameId: "victoria3", displayName: "Victoria 3", versionRequired: true,
  dlcPolicy: "confirmable_checklist", versionPlaceholder: "Digite a versão exibida no jogo",
  campaignPlaceholder: "Ex.: Brasil 1836", entityLabel: "País", dateLabel: "Data na partida",
};
const custom = {
  kind: "custom", gameId: null, displayName: "Outro jogo (personalizado)", versionRequired: false,
  dlcPolicy: "optional_list", versionPlaceholder: "Opcional — ex.: 1.4",
  campaignPlaceholder: "Ex.: Campanha principal", entityLabel: "Facção / Personagem", dateLabel: "Turno / Data",
};
function workspace(id = "a", draft = "", analysis = null) {
  const chatId = "chat-" + id;
  const messages = [];
  if (analysis) messages.push({ id: "m", campaignId: id, chatId, analysis, text: "question" });

  return {
    campaigns: [{ id: "a", name: "A", game: builtin }, { id: "b", name: "B", game: builtin }],
    campaignId: id, chatId, attachments: [], messages,
    chats: [{ id: chatId, campaignId: id, title: id, draft, revision: 7, draftGeneration: 3 }],
    configuration: { gameVersion: "1", activeDlcs: [] },
  };
}

async function overlay(t, handlers = {}, listen = async () => () => {}, options = {}) {
  const url = new URL(options.path ?? "/", "http://localhost").href;
  const { window } = new JSDOM('<div id="app"></div>', { runScripts: "outside-only", url });
  const { document } = window;
  const timers = new Map();
  let timerId = 0;
  window.setTimeout = (fn, delay) => {
    timers.set(++timerId, { fn, delay });

    return timerId;
  };
  window.clearTimeout = (id) => timers.delete(id);
  if (options.measure) window.performance.measure = options.measure;
  const intervals = new Map();
  let clockNow = 0;
  if (options.controlClock) {
    window.performance.now = () => clockNow;
    window.setInterval = (fn) => {
      intervals.set(++timerId, fn);

      return timerId;
    };
    window.clearInterval = (id) => intervals.delete(id);
  }
  const frames = new Map();
  let frameId = 0;
  let frameNow = 0;
  window.requestAnimationFrame = (fn) => {
    frames.set(++frameId, fn);

    return frameId;
  };
  window.cancelAnimationFrame = (id) => frames.delete(id);
  if (options.reducedMotion) {
    window.matchMedia = () => ({ matches: true });
  }
  window.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  window.HTMLDialogElement.prototype.close = function () { this.open = false; };
  const calls = [];
  const commands = {
    game_catalog: () => [{ ...builtin, knownDlcs: ["Sphere of Influence"] }, { ...custom, knownDlcs: [] }],
    game_available_versions: () => ({
      versions: [],
      knowledgeBaseChecked: false,
      knowledgeBaseError: null,
    }),
    get_attachment_policy: () => ({ maxAttachments: 4 }),
    campaign_workspace: () => workspace(),
    knowledge_status: () => ({
      enabled: false,
      apiUrl: "",
      tokenConfigured: false,
      tokenSource: "none",
      knownGames: [],
    }),
    platform_status: () => ({ supported: true, permissionGranted: false, captureMode: "window" }),
    updater_status: () => ({
      state: "idle",
      currentVersion: "0.1.0",
      configured: false,
      supported: true,
      preferences: { autoCheck: true, includePrereleases: true },
      available: null,
      message: null,
      checkedAtMs: null,
    }),
    clipboard_read_text: () => "",
    chat_paste_clipboard_image: () => null,
    provider_status: () => provider,
    provider_start: () => provider,
    platform_list_windows: () => [],
    ...handlers,
  };
  window.ipc = {
    isTauri: () => true,
    getCurrentWebviewWindow: () => ({ listen }),
    async invoke(name, args) {
      calls.push(name);

      return commands[name](args);
    },
  };
  const entry = options.appRoot ? "Overlay.mountApp" : "Overlay.mount";
  const mount = window.eval(code + "\n" + entry);
  let stop = mount(options.info);
  function unmount() {
    stop?.();
    stop = undefined;
  }
  t.after(() => { unmount(); window.close(); });
  const get = (selector) => {
    const node = document.querySelector(selector);
    assert.ok(node, selector);

    return node;
  };
  async function click(selector) {
    get(selector).click();
    await flush();
  }
  async function input(selector, value) {
    const field = get(selector);
    field.value = value;
    field.dispatchEvent(new window.Event("input", { bubbles: true }));
    await flush();
  }
  async function create() {
    await click(".campaign-trigger");
    if (document.querySelector(".new-campaign-option")) await click(".new-campaign-option");
    await input("#ov-campaign-name", "New campaign");
    await input("#ov-game-version", "1");
    await click('dialog[open] .confirm-row input');
    await click('dialog[open] .confirm-row:last-of-type input');
    await click('dialog[open] button[type=submit]');
  }
  async function tick() {
    assert.equal(timers.size, 1);
    const [[id, { fn, delay }]] = timers;
    assert.equal(delay, 650);
    timers.delete(id);
    fn();
    await flush();
  }
  async function stepFrame(deltaMs = 16) {
    frameNow += deltaMs;
    const queued = [...frames.entries()];
    frames.clear();
    for (const [, fn] of queued) fn(frameNow);
    await flush();
  }
  async function advanceClock(deltaMs) {
    clockNow += deltaMs;
    for (const fn of intervals.values()) fn();
    await flush();
  }
  await flush();

  if (!options.collapsed) {
    document.querySelector(".tab-left")?.click();
    document.querySelector(".tab-right")?.click();
    await flush();
  }

  return { get, click, input, create, calls, timers, frames, tick, stepFrame, intervals, advanceClock, unmount,
    async remount() { unmount(); stop = mount(options.info); await flush(); } };
}

const composer = ".input-bar textarea";
function keydown(node, init) {
  const view = node.ownerDocument.defaultView;
  const event = new view.KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  node.dispatchEvent(event);

  return event;
}
function contextmenu(node, init) {
  const view = node.ownerDocument.defaultView;
  const event = new view.MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...init });
  node.dispatchEvent(event);

  return event;
}

for (const [path, transparent] of [["/?surface=overlay", true], ["/", false]]) {
  test(`desktop backdrop follows its native surface while IPC is pending at ${path}`, async (t) => {
    const info = Promise.withResolvers();
    const locale = Promise.withResolvers();
    const ui = await overlay(t, {
      get_app_info: () => info.promise,
      app_get_locale: () => locale.promise,
    }, undefined, { appRoot: true, path, collapsed: true });

    const root = ui.get("html");
    assert.equal(root.classList.contains("native-overlay"), transparent);
    assert.ok(ui.calls.includes("get_app_info"));

    info.resolve({ platform: "linux", overlayTransparent: !transparent });
    locale.resolve("pt-BR");
    await flush();

    assert.equal(root.classList.contains("native-overlay"), transparent);
  });
}

test("creation waits for the original chat revision and restores its text on return", async (t) => {
  const save = Promise.withResolvers();
  let payload;
  const ui = await overlay(t, {
    chat_save_draft(args) {
      payload = args;

      return save.promise;
    },
    campaign_create: () => workspace("b"),
    campaign_select: () => workspace("a", payload.draft),
  });
  await ui.input(composer, "keep this");
  await ui.create();
  assert.deepEqual({ ...payload }, { campaignId: "a", chatId: "chat-a", revision: 7, draft: "keep this" });
  assert.ok(!ui.calls.includes("campaign_create"));
  save.resolve(workspace("a", payload.draft));
  await flush();
  assert.equal(ui.get(".campaign-name").textContent, "B");
  await ui.click(".campaign-trigger");
  await ui.click(".campaign-option");
  assert.equal(ui.get(composer).value, "keep this");
});

for (const reason of ["stale revision", "disk failure"]) {
  test("creation preserves the selection and draft after " + reason, async (t) => {
    const ui = await overlay(t, { chat_save_draft() { throw Error(reason); } });
    await ui.input(composer, "local");
    await ui.create();
    assert.ok(!ui.calls.includes("campaign_create"));
    assert.equal(ui.get(composer).value, "local");
    assert.equal(ui.get(".campaign-name").textContent, "A");
    assert.ok(ui.get('[role="alert"]').textContent.includes(reason));
  });
}

test("the first campaign needs no prior draft", async (t) => {
  let created;
  const ui = await overlay(t, {
    campaign_workspace: () => ({ campaigns: [], chats: [], messages: [], attachments: [] }),
    provider_status: () => connected,
    campaign_create({ input }) {
      created = input;

      return workspace();
    },
  });
  await ui.click(".welcome-step .ob-primary-btn");
  await settleTransition(ui);
  await ui.click(".provider-step .ob-primary-btn");
  await settleTransition(ui);
  await ui.click(".auth-step .step-actions .ob-primary-btn");
  await settleTransition(ui);
  await ui.input("#ob-campaign-name", "Brasil 1836");
  await ui.input("#ob-game-version", "1.15.0");
  await ui.click(".game-step .confirm-row input");
  await ui.click(".game-step .confirm-row:last-of-type input");
  await ui.click('.game-step button[type="submit"]');
  await settleTransition(ui);
  assert.equal(ui.get(composer).ownerDocument.activeElement, ui.get(composer));
  await ui.click(".tab-right");
  assert.equal(ui.get(".campaign-name").textContent, "A");
  assert.equal(created.name, "Brasil 1836");
  assert.ok(!ui.calls.includes("chat_save_draft"));
});

test("manual refreshes during a slow poll coalesce into one fresh read and timer", async (t) => {
  const first = Promise.withResolvers();
  let reads = 0;
  const ui = await overlay(t, {
    provider_status() {
      if (++reads === 1) return first.promise;

      return { ...provider, message: "new" };
    },
  });
  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.click("dialog[open] .action-row .primary-btn");
  await ui.click("dialog[open] .action-row .primary-btn");
  assert.equal(reads, 1);
  first.resolve({ ...provider, message: "old" });
  await flush();
  assert.equal(reads, 2);
  assert.equal(ui.get('dialog[open] [role="status"]').textContent, "new");
  await ui.tick();
  assert.equal(reads, 3);
  assert.equal(ui.timers.size, 1);
});

test("provider events update startup and failure indicators through a single refresh timer", async (t) => {
  const listeners = new Map();
  let status = provider;
  const ui = await overlay(t, { provider_status: () => status }, async (name, handler) => {
    listeners.set(name, handler);

    return () => listeners.delete(name);
  });
  await ui.click(".status-links .status-link:last-child");

  status = { ...provider, runtime: "starting", message: "Starting runtime" };
  listeners.get("provider-updated")();
  await flush();
  assert.equal(ui.get(".status-dot.connecting").nextElementSibling.textContent, "Conectando…");
  assert.equal(ui.get("dialog[open] .pill.connecting").textContent.trim(), "Conectando…");
  assert.match(ui.get(".bar-send-btn").title, /em segundo plano/);

  status = { ...provider, runtime: "failed", message: "Runtime unavailable" };
  listeners.get("provider-updated")();
  await flush();
  assert.equal(ui.get(".status-dot.failed").closest("button").title, status.message);
  assert.equal(ui.get("dialog[open] .pill.failed").textContent.trim(), "Falha na conexão");
  assert.equal(ui.timers.size, 1);

  ui.unmount();
  assert.equal(listeners.size, 0);
  assert.equal(ui.timers.size, 0);
});

test("partial registration rolls back immediately and unmount does not repeat cleanup", async (t) => {
  let stops = 0;
  const ui = await overlay(t, {}, async (name) => {
    if (name === "chat-capture-error") throw Error("listen failed");

    return () => stops++;
  });
  assert.equal(stops, 1);
  ui.unmount();
  assert.equal(stops, 1);
});

test("unmount releases a pending subscription once and stops registering", async (t) => {
  const second = Promise.withResolvers();
  let registrations = 0;
  let stops = 0;
  const ui = await overlay(t, {}, async () => {
    if (++registrations === 2) return second.promise;

    return () => stops++;
  });
  ui.unmount();
  assert.equal(stops, 1);
  second.resolve(() => stops++);
  await flush();
  assert.equal(stops, 2);
  assert.equal(registrations, 2);
});

const connected = {
  ...provider, runtime: "ready", authenticated: true, models: [{ id: "test", isDefault: true }],
};
const attachment = { id: "image", name: "image.png", available: true };
const draftTarget = { campaignId: "a", chatId: "chat-a", generation: 3 };

for (const kind of ["draft", "saved", "local"]) {
  test(kind + " retains the original IPC payload", async (t) => {
    const initial = workspace();
    initial.attachments.push(attachment);
    initial.messages.push({ id: "m", campaignId: "a", chatId: "chat-a", text: "saved", analysis: null });
    const requests = [];
    function record(args) {
      requests.push(JSON.parse(JSON.stringify(args)));

      return workspace();
    }
    const ui = await overlay(t, {
      campaign_workspace: () => initial,
      provider_status: () => kind === "local" ? provider : connected,
      chat_send: record,
      chat_submit_message: record,
    });
    await ui.input(composer, "original text");
    const input = { target: draftTarget, revision: 7, text: "original text", attachmentIds: ["image"] };
    if (kind === "saved") {
      await ui.click(".history-btn");
      await ui.click(".inline-link.accent");
      assert.deepEqual(requests, [{ source: { kind, message: origin }, model: "test" }]);
      assert.equal(ui.get(composer).value, "original text");
      return;
    }
    if (kind === "local") {
      await ui.click('[title^="Registrar mensagem"]');
      assert.deepEqual(requests, [{ input }]);
      return;
    }
    await ui.click(".bar-send-btn");
    assert.deepEqual(requests, [{ source: { kind, message: input }, model: "test" }]);
  });
}

test("a late analysis cannot replace a fresh workspace after leaving and returning", async (t) => {
  const slow = Promise.withResolvers();
  const ui = await overlay(t, {
    campaign_workspace: () => workspace("a", "", running),
    campaign_select: ({ campaignId }) => {
      if (campaignId === "b") return workspace("b");

      return workspace("a", "", { ...running, status: "completed", text: "final answer" });
    },
    chat_analysis_status: () => slow.promise,
  });
  await ui.click(".campaign-trigger");
  await ui.click(".campaign-options li:last-child button");
  await ui.click(".campaign-trigger");
  await ui.click(".campaign-option");
  slow.resolve({ ...running, text: "stale" });
  await flush();
  assert.ok(ui.get(".response-card-body").textContent.includes("final answer"));
});

test("the thinking strip counts from send through streaming and expands available details", async (t) => {
  const send = Promise.withResolvers();
  let analysis = { status: "pending", model: "test", text: "" };
  const ui = await overlay(t, {
    provider_status: () => connected,
    chat_send: () => send.promise,
    chat_analysis_status: () => analysis,
  }, undefined, { controlClock: true });

  await ui.input(composer, "What should I build?");
  await ui.click(".bar-send-btn");
  assert.equal(ui.get(".reasoning-label").textContent, "Pensando…");
  assert.equal(ui.get(".reasoning-pulse").children.length, 5);
  assert.equal(ui.get(".reasoning-elapsed").textContent.trim(), "0 s");
  assert.equal(ui.get(".reasoning-disclosure").querySelector("summary"), null);

  await ui.advanceClock(2300);
  send.resolve(workspace("a", "", analysis));
  await flush();
  assert.equal(ui.get(".reasoning-elapsed").textContent.trim(), "2 s");

  analysis = { ...analysis, status: "running", reasoning: "Comparing construction costs" };
  await ui.tick();
  const details = ui.get("details.reasoning-disclosure");
  assert.equal(details.open, false);
  assert.equal(details.querySelector(".reasoning-body").textContent, analysis.reasoning);
  assert.equal(ui.get(".response-card-body").querySelector(".reasoning-preview"), null);
  await ui.click(".reasoning-summary");
  assert.equal(details.open, true);

  await ui.click('[aria-label="Expandir histórico da conversa"]');
  assert.equal(ui.get(".thread-list .reasoning-elapsed").textContent.trim(), "2 s");
  await ui.advanceClock(1200);
  await ui.click('[aria-label="Recolher histórico"]');
  assert.equal(ui.get(".response-card .reasoning-elapsed").textContent.trim(), "3 s");

  analysis = { ...analysis, text: "Build a tool workshop." };
  await ui.tick();
  const strip = ui.get("details.reasoning-disclosure");
  assert.equal(strip.querySelector(".reasoning-label").textContent, "Raciocínio");
  assert.equal(strip.querySelector(".reasoning-pulse"), null);
  assert.equal(strip.querySelector(".reasoning-elapsed"), null);
  assert.equal(ui.intervals.size, 0);
});

test("a rejected saved-message send clears the thinking strip and its clock", async (t) => {
  const send = Promise.withResolvers();
  const initial = workspace();
  initial.messages.push({ id: "m", campaignId: "a", chatId: "chat-a", text: "saved", analysis: null });
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    provider_status: () => connected,
    chat_send: () => send.promise,
  }, undefined, { controlClock: true });

  await ui.click(".history-btn");
  await ui.click(".inline-link.accent");
  assert.equal(ui.get(".thread-pending-send .reasoning-elapsed").textContent.trim(), "0 s");
  await ui.advanceClock(1500);
  assert.equal(ui.get(".reasoning-elapsed").textContent.trim(), "1 s");

  send.reject(Error("provider unavailable"));
  await flush();
  assert.match(ui.get(".thread-banner [role='alert']").textContent, /provider unavailable/);
  assert.equal(ui.get(".thread-drawer").querySelector(".reasoning-disclosure"), null);
  assert.equal(ui.intervals.size, 0);
});

test("unmount during a read prevents any further status request or timer", async (t) => {
  const slow = Promise.withResolvers();
  const ui = await overlay(t, {
    campaign_workspace: () => workspace("a", "", running),
    provider_status: () => slow.promise,
  });
  ui.unmount();
  slow.resolve(provider);
  await flush();
  assert.ok(!ui.calls.includes("chat_analysis_status"));
  assert.equal(ui.timers.size, 0);
});

test("after remount each platform event refreshes exactly once", async (t) => {
  const listeners = new Set();
  const ui = await overlay(t, {}, async (name, handler) => {
    if (name === "platform-updated") listeners.add(handler);

    return () => listeners.delete(handler);
  });
  await ui.remount();
  assert.equal(listeners.size, 1);
  for (const handler of listeners) handler();
  await flush();
  assert.equal(ui.calls.filter((name) => name === "platform_status").length, 3);
  ui.unmount();
  assert.equal(listeners.size, 0);
});

for (const view of [".response-card-body", ".thread-list"]) {
  test(view + " follows streaming only near the end and cancels the displayed message", async (t) => {
    let count = 0;
    const cancellations = [];
    const ui = await overlay(t, {
      campaign_workspace: () => workspace("a", "", running),
      chat_analysis_status: () => ({ ...running, text: "chunk " + ++count }),
      chat_cancel_analysis: (args) => cancellations.push({ ...args }),
    });
    if (view === ".thread-list") await ui.click(".history-btn");
    const body = ui.get(view);
    Object.defineProperties(body, { scrollHeight: { value: 600 }, clientHeight: { value: 200 } });
    body.scrollTop = 90;
    await ui.tick();
    assert.ok(body.textContent.includes("chunk 2"));
    assert.equal(body.scrollTop, 90);
    body.scrollTop = 380;
    await ui.tick();
    assert.equal(body.scrollTop, 600);
    await ui.click(".cancel-chip");
    assert.deepEqual(cancellations, [origin]);
  });
}

test("a provider read started in another chat never polls the new chat", async (t) => {
  const slow = Promise.withResolvers();
  const ui = await overlay(t, {
    provider_status: () => slow.promise,
    campaign_select: () => workspace("b", "", running),
    chat_analysis_status: () => ({ ...running, text: "wrong" }),
  });
  await ui.click(".campaign-trigger");
  await ui.click(".campaign-options li:last-child button");
  slow.resolve(provider);
  await flush();
  assert.ok(!ui.calls.includes("chat_analysis_status"));
  assert.ok(ui.get(".response-card-body").textContent.includes("initial"));
});

test("an older platform response cannot undo a newer capture mode", async (t) => {
  const slow = Promise.withResolvers();
  let refresh;
  let reads = 0;
  const ui = await overlay(t, {
    platform_status() {
      if (++reads === 2) return slow.promise;

      return { supported: true, permissionGranted: true, captureMode: "display" };
    },
  }, async (name, handler) => {
    if (name === "platform-updated") refresh = handler;

    return () => {};
  });
  refresh();
  refresh();
  await flush();
  slow.resolve({ supported: true, permissionGranted: false, captureMode: "window" });
  await flush();
  assert.match(ui.get(".bar-icon-btn").title, /monitor inteiro/);
});

for (const [mode, permission, selected, expected] of [
  ["window", true, { appName: "Fixture" }, true],
  ["window", true, null, false],
  ["window", false, { appName: "Fixture" }, false],
  ["display", true, null, true],
  ["display", false, null, false],
]) {
  test(`capture dispatch in ${mode}, permission=${permission}, target=${!!selected}`, async (t) => {
    const captures = [];
    const ui = await overlay(t, {
      platform_status: () => ({ supported: true, permissionGranted: permission, captureMode: mode, selected }),
      chat_capture({ target }) {
        captures.push({ ...target });

        return attachment;
      },
    });
    await ui.click(".bar-icon-btn");
    if (expected) {
      assert.deepEqual(captures, [draftTarget]);
      assert.ok(ui.get(".capture-chip"));
      return;
    }
    assert.deepEqual(captures, []);
    assert.ok(ui.get("dialog[open]"));
  });
}

test("the attachment limit still blocks capture with a ready display", async (t) => {
  const ui = await overlay(t, {
    game_catalog: () => [{ ...builtin, knownDlcs: ["Sphere of Influence"] }, { ...custom, knownDlcs: [] }],
    get_attachment_policy: () => ({ maxAttachments: 1 }),
    campaign_workspace: () => ({ ...workspace(), attachments: [attachment] }),
    platform_status: () => ({ supported: true, permissionGranted: true, captureMode: "display" }),
  });
  await ui.click(".bar-icon-btn");
  assert.ok(!ui.calls.includes("chat_capture"));
  assert.match(ui.get(".response-card-notice").textContent, /Limite/);
});

async function pressKey(ui, key, element = ui.get(".overlay-stage")) {
  const { KeyboardEvent } = element.ownerDocument.defaultView;
  element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  await flush();
}

function shortcutKey(node, init) {
  const { KeyboardEvent } = node.ownerDocument.defaultView;
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  node.dispatchEvent(event);

  return event;
}

test("panel shortcuts preserve the composer and Escape dismisses the top layer first", async (t) => {
  const ui = await overlay(t, { platform_hide_overlay: () => {} });
  await ui.input(composer, "unsaved");
  await pressKey(ui, "F1");
  await pressKey(ui, "F2");
  await ui.click(".tab-left");
  await ui.click(".tab-right");
  assert.equal(ui.get(composer).value, "unsaved");
  await ui.click(".history-btn");
  await ui.click(".campaign-trigger");
  const menu = ui.get(".campaign-dropdown");
  await pressKey(ui, "Escape");
  assert.equal(menu.isConnected, false);
  const thread = ui.get(".thread-drawer");
  await pressKey(ui, "Escape");
  assert.equal(thread.isConnected, false);
  assert.equal(ui.calls.includes("platform_hide_overlay"), false);
  await pressKey(ui, "Escape");
  assert.equal(ui.calls.filter((name) => name === "platform_hide_overlay").length, 1);
});

test("preview owns Escape and switching campaigns closes the old attachment", async (t) => {
  const initial = workspace();
  initial.attachments.push(attachment);
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    campaign_select: () => workspace("b"),
  });
  await ui.click(".chip-thumb");
  const preview = ui.get(".preview-dialog[open]");
  assert.equal(ui.get(".preview-dialog img").alt, attachment.name);
  await pressKey(ui, "Escape", preview);
  assert.equal(ui.calls.includes("platform_hide_overlay"), false);
  await ui.click(".preview-dialog button");
  assert.equal(preview.open, false);
  await ui.click(".campaign-trigger");
  await ui.click(".campaign-option:not(.selected)");
  assert.equal(preview.querySelector("img"), null);
  assert.equal(ui.get(".campaign-name").textContent, "B");
});

test("creating a chat saves the previous draft before selecting the new chat", async (t) => {
  const requests = [];
  const ui = await overlay(t, {
    chat_save_draft: (args) => {
      requests.push({ ...args });

      return workspace("a", args.draft);
    },
    chat_create: (args) => {
      requests.push({ ...args });

      return workspace("b");
    },
  });
  await ui.input(composer, "draft A");
  await ui.click('[aria-label="Nova conversa"]');
  assert.equal(ui.get(composer).ownerDocument.activeElement, ui.get(composer));
  assert.deepEqual(requests, [
    { campaignId: "a", chatId: "chat-a", revision: 7, draft: "draft A" },
    { campaignId: "a", title: "Nova conversa" },
  ]);
  assert.equal(ui.get(composer).value, "");
});

test("slash suggestions filter, complete and execute without a connected provider", async (t) => {
  const requests = [];
  const ui = await overlay(t, {
    campaign_workspace: () => workspace("a", "Saved draft"),
    chat_create: (args) => {
      requests.push({ ...args });

      return workspace("a");
    },
    chat_fork: (args) => {
      requests.push({ ...args });

      return workspace("a", "", { status: "completed", text: "Copied answer" });
    },
  });
  const field = ui.get(composer);
  const document = field.ownerDocument;
  field.focus();
  await ui.input(composer, "/");
  assert.deepEqual([...document.querySelectorAll(".chat-command-option code")].map((node) => node.textContent),
    ["/new", "/clear", "/fork"]);
  await pressKey(ui, "ArrowDown", field);
  assert.equal(ui.get('[role="option"][aria-selected="true"] code').textContent, "/clear");
  await pressKey(ui, "Tab", field);
  assert.equal(field.value, "/clear");
  assert.equal(document.querySelector(".chat-command-menu"), null);
  await pressKey(ui, "Enter", field);
  assert.equal(field.value, "");
  assert.equal(document.activeElement, field);

  await ui.input(composer, "/n");
  await ui.click(".chat-command-option");
  await ui.input(composer, "/f");
  assert.equal(ui.get('[role="option"][aria-selected="true"] code').textContent, "/fork");
  await pressKey(ui, "Enter", field);
  assert.match(document.body.textContent, /Copied answer/);
  assert.deepEqual(requests, [
    { campaignId: "a", title: "Nova conversa" },
    { campaignId: "a", title: "Nova conversa" },
    { campaignId: "a", chatId: "chat-a" },
  ]);
  for (const command of ["chat_send", "chat_submit_message", "chat_save_draft"]) {
    assert.equal(ui.calls.includes(command), false);
  }
});

test("Escape dismisses slash suggestions and ordinary slash text can still be submitted", async (t) => {
  let submitted;
  const ui = await overlay(t, {
    chat_submit_message: ({ input }) => {
      submitted = input.text;

      return workspace();
    },
  });
  const field = ui.get(composer);
  field.focus();
  await ui.input(composer, "/");
  assert.ok(ui.get(".chat-command-menu"));
  await pressKey(ui, "Escape", field);
  assert.equal(ui.calls.includes("platform_hide_overlay"), false);
  assert.equal(field.ownerDocument.querySelector(".chat-command-menu"), null);

  await ui.input(composer, "/fork is a command");
  assert.equal(field.ownerDocument.querySelector(".chat-command-menu"), null);
  await ui.click('[title="Registrar mensagem localmente sem enviar à IA"]');
  assert.equal(submitted, "/fork is a command");
});

async function changeSelection(ui, selector, value) {
  const field = ui.get(selector);
  field.value = value;
  field.dispatchEvent(new field.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();
}

test("settings pass the selected visual model to the next submission", async (t) => {
  let submitted;
  const initial = workspace();
  initial.attachments.push(attachment);
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    provider_status: () => ({ ...connected, models: [...connected.models, { id: "second" }] }),
    chat_send(args) {
      submitted = args.model;

      return workspace();
    },
  });
  await ui.click('[aria-label="Configurações do overlay"]');
  await changeSelection(ui, "#ov-chat-model", "second");
  await ui.click(".dialog-footer .secondary-btn");
  await ui.input(composer, "question");
  await ui.click(".bar-send-btn");
  assert.equal(submitted, "second");
});

test("capture settings preserve window identity and refresh the display warning", async (t) => {
  let mode = "window";
  let selected;
  const ui = await overlay(t, {
    platform_status: () => ({ supported: true, permissionGranted: true, captureMode: mode }),
    platform_list_windows: () => [{ id: 4, pid: 9, title: "Game", width: 960, height: 540 }],
    platform_select_window(args) { selected = args; },
    platform_set_capture_mode(args) { mode = args.mode; },
  });
  await ui.click('[aria-label="Configurações do overlay"]');
  await changeSelection(ui, "#ov-capture-target", "4:9");
  assert.equal(selected.windowId, 4);
  assert.equal(selected.pid, 9);
  await ui.click(".mode-btn:last-child");
  assert.equal(mode, "display");
  assert.match(ui.get(".privacy-warning").textContent, /Monitor inteiro/);
});

test("Linux capture settings expose game windows without offering display capture", async (t) => {
  const window = { id: 4, pid: 9, appName: "victoria3", title: "Victoria 3", width: 960, height: 540 };
  let selected;
  const ui = await overlay(t, {
    platform_status: () => ({ supported: true, permissionGranted: true, captureMode: "window" }),
    platform_list_windows: () => [window],
    platform_select_window(args) { selected = args; },
  }, undefined, { info: { platform: "linux" } });

  await ui.click('[aria-label="Configurações do overlay"]');
  await changeSelection(ui, "#ov-capture-target", "4:9");

  assert.deepEqual({ ...selected }, { windowId: 4, pid: 9 });
  assert.equal(ui.get("#settings-capture-title").closest("section").querySelector(".mode-fieldset"), null);
  assert.match(ui.get(".shortcuts-line").textContent, /Ctrl\+Shift\+9/);
});

test("capture shortcut can be recorded, cancelled, validated, saved and restored", async (t) => {
  const updates = [];
  let rejectNext = false;
  let platform = {
    supported: true,
    permissionGranted: true,
    captureMode: "window",
    panelShortcut: "⌘⇧Espaço",
    captureShortcut: "⌘⇧9",
    captureShortcutCustom: false,
  };
  const ui = await overlay(t, {
    platform_status: () => platform,
    platform_set_capture_shortcut({ shortcut }) {
      updates.push(shortcut);

      if (rejectNext) return Promise.reject("Não foi possível registrar atalho em uso.");

      if (shortcut === null) {
        platform = { ...platform, captureShortcut: "⌘⇧9", captureShortcutCustom: false };

        return "⌘⇧9";
      }

      platform = { ...platform, captureShortcut: "⌘⇧P", captureShortcutCustom: true };

      return "⌘⇧P";
    },
  });
  await ui.click('[aria-label="Configurações do overlay"]');
  assert.equal(ui.get("#ov-capture-shortcut").textContent, "⌘⇧9");
  await ui.click("#ov-capture-shortcut-edit");
  assert.equal(ui.get("#ov-capture-shortcut").textContent, "Pressione…");
  shortcutKey(ui.get(".settings-dialog"), { key: "Escape", code: "Escape" });
  await flush();
  assert.ok(ui.get("#ov-capture-shortcut-edit"));
  assert.deepEqual(updates, []);

  await ui.click("#ov-capture-shortcut-edit");
  shortcutKey(ui.get(".settings-dialog"), { key: "Shift", code: "ShiftLeft", shiftKey: true });
  await flush();
  assert.ok(ui.get("#ov-capture-shortcut-cancel"));
  shortcutKey(ui.get(".settings-dialog"), { key: "P", code: "KeyP", shiftKey: true });
  await flush();
  assert.match(ui.get(".shortcut-editor [role=alert]").textContent, /Ctrl/);
  assert.deepEqual(updates, []);

  shortcutKey(ui.get(".settings-dialog"), {
    key: "P",
    code: "KeyP",
    metaKey: true,
    shiftKey: true,
  });
  await flush();
  await flush();
  assert.deepEqual(updates, ["shift+super+KeyP"]);
  assert.equal(ui.get("#ov-capture-shortcut").textContent, "⌘⇧P");
  assert.ok(ui.get("#ov-capture-shortcut-reset"));

  rejectNext = true;
  await ui.click("#ov-capture-shortcut-edit");
  shortcutKey(ui.get(".settings-dialog"), { key: "K", code: "KeyK", altKey: true });
  await flush();
  await flush();
  assert.match(ui.get(".shortcut-editor [role=alert]").textContent, /em uso/);
  assert.equal(ui.get("#ov-capture-shortcut").textContent, "⌘⇧P");
  rejectNext = false;

  await ui.click("#ov-capture-shortcut-reset");
  await flush();
  assert.deepEqual(updates, ["shift+super+KeyP", "alt+KeyK", null]);
  assert.equal(ui.get("#ov-capture-shortcut").textContent, "⌘⇧9");
  assert.equal(
    ui.get("#ov-capture-shortcut").ownerDocument.querySelector("#ov-capture-shortcut-reset"),
    null,
  );
});

function memoryFixture(campaignId = "a") {
  const provenance = {
    sourceKind: "observation",
    evidenceSource: "current_image",
    evidenceId: "att-1",
    observedAtMs: 1_700_000_000_000,
    observedInGameDate: "1840-05-01",
    configurationId: "cfg-1",
    gameVersion: "1.15.0",
    activeDlcs: [],
    configurationMatchesCurrent: true,
    isStale: false,
    needsReevaluation: false,
    correctedFromValue: null,
    replacesId: null,
  };
  const objective = {
    id: "item-obj",
    targetKind: "item",
    concept: "objective",
    key: "industrialize",
    label: "Industrialização",
    displayValue: "Industrializar o país",
    rawValue: "Industrializar o país",
    valueType: "text",
    unit: null,
    targetMetric: null,
    targetDeadline: null,
    relatedObjectiveKey: null,
    status: "active",
    provenance: { ...provenance, sourceKind: "statement" },
  };
  const debt = {
    id: "obs-debt",
    targetKind: "observation",
    concept: "indicator",
    key: "debt",
    label: "Dívida",
    displayValue: "85% do crédito",
    rawValue: "85% do crédito",
    valueType: "text",
    unit: null,
    targetMetric: null,
    targetDeadline: null,
    relatedObjectiveKey: null,
    status: "current",
    provenance,
  };

  return {
    campaignId,
    memoryRevision: 2,
    summary: {
      country: { ...objective, id: "item-c", concept: "country", key: "country", label: "País", displayValue: "Brasil" },
      inGameDate: null,
      mainObjective: objective,
      objectives: [objective],
      priorities: ["Industrialização", "Exército"],
      priorityRecord: null,
      confirmedTargets: [],
      knownSituation: [debt],
      decisions: [],
      openQuestions: [],
      updatedAtMs: 1_700_000_000_000,
    },
    pendingConfirmations: [
      {
        id: "conf-1",
        chatId: "chat-" + campaignId,
        messageId: "m",
        concept: "goal_target",
        key: "gdp_goal",
        label: "Meta de PIB",
        displayValue: "Dobrar PIB",
        unit: null,
        targetMetric: "PIB",
        targetDeadline: "1860",
        reason: "goal_target_requires_confirmation",
        rationale: "Sugestão de meta verificável",
        evidenceSource: "current_message",
        evidenceId: "m",
        observedAtMs: 1_700_000_000_000,
        gameVersion: "1.15.0",
        createdAtMs: 1_700_000_000_000,
      },
    ],
    historicalRecords: [],
  };
}

test("campaign panel shows compact memory, opens full memory dialog, resolves confirmations and records corrections", async (t) => {
  let resolved;
  let corrected;
  const initial = {
    ...workspace("a", "", { status: "completed", text: "Resumo pronto.", model: "gpt-5", detail: "" }),
    memory: memoryFixture("a"),
  };
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    campaign_resolve_confirmation(args) {
      resolved = args;

      return { ...initial, memory: { ...initial.memory, pendingConfirmations: [] } };
    },
    campaign_correct_memory(args) {
      corrected = args;

      return initial;
    },
  });

  assert.match(ui.get(".memory-compact").textContent, /Industrializar o país/);
  assert.match(ui.get(".memory-compact").textContent, /85% do crédito/);
  assert.match(ui.get(".card-confirmations").textContent, /Meta de PIB/);

  await ui.click(".mini-confirm");
  assert.deepEqual(structuredClone(resolved), { campaignId: "a", confirmationId: "conf-1", confirm: true });

  await ui.click(".memory-link-btn");
  assert.ok(ui.get("dialog.memory-dialog[open]"));
  await ui.click("dialog.memory-dialog .card-actions .secondary-btn");
  await ui.input("dialog.memory-dialog .correct-form input", "20% do crédito");
  await ui.click('dialog.memory-dialog .correct-form button[type="submit"]');
  assert.deepEqual(structuredClone(corrected), {
    input: {
      campaignId: "a",
      targetKind: "observation",
      recordId: "obs-debt",
      newValue: "20% do crédito",
      unit: null,
    },
  });
});

test("memory dialog updates version/DLCs and creates a separate campaign for an earlier save", async (t) => {
  let updatedConfig;
  let branched;
  const initial = {
    ...workspace("a"),
    configuration: {
      id: "cfg-1",
      campaignId: "a",
      gameVersion: "1.15.0",
      activeDlcs: [],
      dlcsConfirmed: true,
      noDlcsConfirmed: true,
      source: "player",
      createdAtMs: 1,
    },
    memory: memoryFixture("a"),
  };
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    campaign_update_configuration(args) {
      updatedConfig = args;

      return initial;
    },
    campaign_branch_from_save(args) {
      branched = args;

      return workspace("b");
    },
  });

  assert.equal(ui.get(".config-block .config-muted").textContent, "Sem DLCs · confirmação explícita");
  await ui.click(".memory-link-btn.subtle");
  assert.ok(ui.get("dialog.memory-dialog[open]"));
  await ui.input('dialog.memory-dialog input[placeholder="Digite a versão exibida no jogo"]', "1.16.0");
  await ui.click("dialog.memory-dialog .dlc-list input");
  await ui.click("dialog.memory-dialog .confirm-row input");
  await ui.click('dialog.memory-dialog .config-form button[type="submit"]');
  assert.deepEqual(structuredClone(updatedConfig), {
    input: {
      campaignId: "a",
      gameVersion: "1.16.0",
      activeDlcs: ["Sphere of Influence"],
      dlcsConfirmed: true,
      noDlcsConfirmed: false,
    },
  });

  await ui.input('dialog.memory-dialog input[placeholder="Ex.: Brasil 1836"]', "Brasil — Save 1840");
  await ui.click('dialog.memory-dialog .mem-section:last-of-type button[type="submit"]');
  assert.equal(branched.input.sourceCampaignId, "a");
  assert.equal(branched.input.copyObjectives, true);
  assert.equal(branched.input.campaign.name, "Brasil — Save 1840");
});

test("campaign-memory-updated refreshes only the originating campaign and preserves draft", async (t) => {
  const listeners = new Map();
  let workspaceReads = 0;
  const ui = await overlay(
    t,
    {
      campaign_workspace() {
        workspaceReads += 1;

        return workspace("a");
      },
    },
    async (name, handler) => {
      listeners.set(name, handler);

      return () => listeners.delete(name);
    },
  );

  await ui.input(composer, "rascunho em andamento");
  const before = workspaceReads;

  listeners.get("campaign-memory-updated")({ payload: { campaignId: "b", chatId: "chat-b", messageId: "m1" } });
  await flush();
  assert.equal(workspaceReads, before);

  listeners.get("campaign-memory-updated")({ payload: { campaignId: "a", chatId: "chat-a", messageId: "m2" } });
  await flush();
  assert.equal(workspaceReads, before + 1);
  assert.equal(ui.get(composer).value, "rascunho em andamento");
});

test("custom campaigns clear preset choices and accept unspecified configuration", async (t) => {
  let created;
  const selected = workspace("b");
  selected.campaigns[1].game = { ...custom, displayName: "Horizonte" };
  selected.configuration.gameVersion = "";
  const ui = await overlay(t, {
    campaign_create({ input }) {
      created = input;

      return selected;
    },
  });

  await ui.click(".campaign-trigger");
  await ui.click(".new-campaign-option");
  assert.equal(ui.get("#ov-game-version").required, true);
  assert.equal(ui.get("dialog[open] .dlc-list input").checked, false);
  await ui.click("dialog[open] .dlc-list input");
  await ui.click("dialog[open] .confirm-row input");
  await changeSelection(ui, "#ov-game", "1");
  assert.equal(ui.get("#ov-game-version").required, false);
  assert.equal(ui.get("dialog[open]").querySelector("input[type=checkbox]"), null);
  await ui.input("#ov-game-name", "Horizonte");
  await ui.input("#ov-game-app", "HorizonteApp");
  await ui.input("#ov-campaign-name", "Primeira");
  await ui.click("dialog[open] button[type=submit]");
  assert.deepEqual(structuredClone(created), {
    name: "Primeira",
    game: { kind: "custom", customName: "Horizonte", processHint: "HorizonteApp" },
    activeDlcs: [], gameVersion: "", dlcsConfirmed: false, noDlcsConfirmed: false,
  });
  assert.equal(ui.get(".game-subtitle").textContent.trim(), "Horizonte");
  assert.equal(ui.get(".config-block .config-muted").textContent, "DLCs não informadas");
  await ui.click(".campaign-trigger");
  assert.match(ui.get(".campaign-options").textContent, /Victoria 3.*Horizonte/);
  assert.equal(ui.calls.filter((call) => call === "game_catalog").length, 1);
});

test("custom configuration saves expansion tags without version or confirmation", async (t) => {
  const initial = workspace();
  initial.campaigns[0].game = { ...custom, displayName: "Horizonte" };
  initial.configuration.gameVersion = "";
  initial.memory = memoryFixture("a");
  let update;
  const ui = await overlay(t, {
    campaign_workspace: () => initial,
    campaign_update_configuration({ input }) {
      update = input;

      return initial;
    },
  });

  await ui.click(".memory-link-btn.subtle");
  const form = ui.get(".memory-dialog .config-form");
  assert.match(form.textContent, /Nova versão de Horizonte/);
  assert.equal(form.querySelector("input[type=checkbox]"), null);
  await ui.input(".memory-dialog .dlc-entry input", "Norte");
  await ui.click(".memory-dialog .dlc-entry button");
  await ui.click(".memory-dialog .config-form button[type=submit]");
  assert.deepEqual(structuredClone(update), {
    campaignId: "a", gameVersion: "", activeDlcs: ["Norte"], dlcsConfirmed: false, noDlcsConfirmed: false,
  });
});

test("response card and history display retrieval status and fallback reason", async (t) => {
  const fallback = {
    status: "completed",
    text: "Resposta normal",
    model: "test",
    detail: "Concluída",
    retrievalStatus: "fallback",
    retrievalDetail: "Sem base compatível com esta versão.",
    retrievalSnapshotId: null,
    retrievalEvidenceCount: 0,
  };
  const ui = await overlay(t, {
    campaign_workspace: () => workspace("a", "", fallback),
  });
  assert.match(ui.get(".retrieval-note").textContent, /Sem base compatível com esta versão/);
  await ui.click(".history-btn");
  assert.match(ui.get(".retrieval-meta").textContent, /Sem base compatível com esta versão/);
});

test("knowledge settings save loopback url and test connection", async (t) => {
  const saved = [];
  let status = {
    enabled: false,
    apiUrl: "",
    tokenConfigured: false,
    tokenSource: "none",
    knownGames: [],
  };
  const ui = await overlay(t, {
    knowledge_status: () => status,
    knowledge_save_settings(args) {
      saved.push({ ...args });
      status = { ...status, enabled: args.enabled, apiUrl: args.apiUrl };

      return status;
    },
    knowledge_test_connection: () => ({
      ok: true,
      message: "Conexão validada: 2 jogo(s) com snapshot ativo.",
      games: [
        {
          gameId: "victoria_3",
          displayName: "Victoria 3",
          capabilities: [],
          releases: [{ version: "1.0", build: "", activeSnapshotId: 1, previousSnapshotId: null }],
        },
      ],
    }),
  });
  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.click("#ov-knowledge-enabled");
  await ui.input("#ov-knowledge-url", "http://127.0.0.1:8000");
  await ui.click(".knowledge-card .primary-btn");
  assert.deepEqual(saved, [{ enabled: true, apiUrl: "http://127.0.0.1:8000" }]);
  await ui.click(".knowledge-card .action-row .secondary-btn");
  assert.match(ui.get(".test-message").textContent, /Conexão validada/);
});

test("knowledge settings auto-save custom port url on test and oauth sign-in", async (t) => {
  const saved = [];
  const started = [];
  let status = {
    enabled: true,
    apiUrl: "http://127.0.0.1:8000",
    tokenConfigured: false,
    tokenSource: "none",
    knownGames: [],
  };
  const ui = await overlay(t, {
    knowledge_status: () => status,
    knowledge_save_settings(args) {
      saved.push({ ...args });
      status = { ...status, enabled: args.enabled, apiUrl: args.apiUrl };

      return status;
    },
    knowledge_test_connection: () => ({
      ok: false,
      message: "Entre com sua conta ou configure um token de busca primeiro.",
      games: [],
    }),
    knowledge_start_login(args) {
      started.push({ ...args });
      status = {
        ...status,
        loginPending: true,
        loginUrl: `${args.apiUrl}/oauth/authorize?client_id=coplayer-desktop`,
      };

      return status;
    },
  });

  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.input("#ov-knowledge-url", "http://127.0.0.1:8001");
  assert.match(ui.get(".unsaved-hint").textContent, /Alterações não salvas/);

  // Clicking Test Connection without clicking Save auto-saves the custom port first.
  await ui.click(".knowledge-card .action-row .secondary-btn");
  assert.deepEqual(saved, [{ enabled: true, apiUrl: "http://127.0.0.1:8001" }]);
  assert.match(ui.get(".test-message").textContent, /Entre com sua conta/);

  // Clicking Sign in via browser inside the test failure card passes the custom port.
  await ui.click(".knowledge-card .test-cta .connect-btn");
  assert.deepEqual(started, [{ apiUrl: "http://127.0.0.1:8001" }]);
});

test("clicking the floating icon invokes capture-and-open for the open chat", async (t) => {
  const { window } = new JSDOM('<div id="app"></div>', { runScripts: "outside-only" });
  const calls = [];
  window.ipc = {
    async invoke(name) {
      calls.push(name);
    },
  };
  const stop = window.eval(code + "\nOverlay.mountFloatingIcon")();
  t.after(() => { stop(); window.close(); });
  await flush();

  const button = window.document.querySelector("button");
  assert.ok(button);
  assert.match(button.getAttribute("aria-label"), /Capturar tela/);
  button.click();
  await flush();
  assert.deepEqual(calls, ["platform_open_panel_with_capture"]);
});

test("chat-capture clears a previous capture error and adds the screenshot to the open chat", async (t) => {
  const listeners = new Map();
  const ui = await overlay(t, {}, async (name, handler) => {
    listeners.set(name, handler);

    return () => listeners.delete(name);
  });

  listeners.get("chat-capture-error")({ payload: "Permita Gravação da Tela." });
  await flush();
  assert.equal(ui.get('[role="alert"]').textContent, "Permita Gravação da Tela.");

  listeners.get("chat-capture")({ payload: { target: draftTarget, attachment } });
  await flush();
  assert.equal(ui.get(".capture-chip img").alt, attachment.name);
  assert.match(ui.get(".response-card-notice").textContent, /Captura adicionada ao rascunho/);
});

test("streaming response animates appended characters progressively and snaps on cancel", async (t) => {
  const full = "Construa minas de ferro na província principal para equilibrar o orçamento.";
  let currentAnalysis = { status: "running", text: "", model: "test" };
  let poll = 0;
  const ui = await overlay(t, {
    campaign_workspace: () => workspace("a", "", currentAnalysis),
    chat_analysis_status: () => {
      poll += 1;
      if (poll === 1) currentAnalysis = { status: "running", text: "", model: "test" };
      else if (poll === 2) currentAnalysis = { status: "running", text: full, model: "test" };
      else currentAnalysis = { status: "cancelled", text: full, model: "test" };

      return currentAnalysis;
    },
  });

  await ui.tick();
  assert.ok(ui.frames.size > 0);
  const before = ui.get(".response-card-body").textContent.trim();
  assert.ok(!before.includes(full));

  await ui.stepFrame(16);
  await ui.stepFrame(50);
  const mid = ui.get(".response-card-body").textContent.trim();
  assert.ok(mid.length > 0 && mid.length < full.length);
  assert.ok(full.startsWith(mid));

  await ui.tick();
  assert.equal(ui.frames.size, 0);
  assert.equal(ui.get(".response-card-body").textContent.trim(), full);
});

test("Ctrl+V and Cmd+V paste clipboard text at the caret and respect the draft limit", async (t) => {
  let clipboard = "Pegado ";
  const ui = await overlay(t, { clipboard_read_text: () => clipboard });
  const field = ui.get(composer);
  await ui.input(composer, "antes depois");
  field.setSelectionRange(6, 6);
  const first = keydown(field, { key: "v", ctrlKey: true });
  assert.equal(first.defaultPrevented, true);
  await flush();
  assert.equal(field.value, "antes Pegado depois");
  assert.equal(field.selectionStart, 13);
  assert.equal(field.selectionEnd, 13);

  clipboard = "fim\nlinha";
  field.setSelectionRange(field.value.length, field.value.length);
  keydown(field, { key: "v", metaKey: true });
  await flush();
  assert.equal(field.value, "antes Pegado depoisfim\nlinha");
  assert.equal(
    ui.calls.filter((name) => name === "clipboard_read_text").length,
    2,
  );

  clipboard = "123456";
  await ui.input(composer, "x".repeat(15998));
  field.setSelectionRange(15998, 15998);
  keydown(field, { key: "v", ctrlKey: true });
  await flush();
  assert.equal(field.value.length, 16000);
  assert.ok(field.value.endsWith("12"));
});

test("right-click opens the paste menu and Colar inserts clipboard text", async (t) => {
  const ui = await overlay(t, { clipboard_read_text: () => "colado" });
  const field = ui.get(composer);
  await ui.input(composer, "texto ");
  field.setSelectionRange(6, 6);
  const event = contextmenu(field, { clientX: 1010, clientY: 760, button: 2 });
  assert.equal(event.defaultPrevented, true);
  await flush();
  const menu = ui.get(".composer-context-menu");
  assert.equal(menu.getAttribute("role"), "menu");
  assert.equal(menu.textContent.trim(), "Colar");
  assert.equal(menu.style.left, "888px");
  assert.equal(menu.style.top, "722px");
  await ui.click(".composer-context-menu .context-menu-item");
  await flush();
  assert.equal(field.value, "texto colado");
  assert.equal(field.ownerDocument.querySelector(".composer-context-menu"), null);
});

test("native paste events replace the selected text through the composer path", async (t) => {
  const ui = await overlay(t);
  const field = ui.get(composer);
  await ui.input(composer, "abc");
  field.setSelectionRange(1, 2);
  const view = field.ownerDocument.defaultView;
  const event = new view.Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", {
    value: { getData: (type) => (type === "text/plain" ? "X" : "") },
  });
  field.dispatchEvent(event);
  await flush();
  assert.equal(event.defaultPrevented, true);
  assert.equal(field.value, "aXc");
  assert.equal(field.selectionStart, 2);
});

const pastedImage = {
  id: "pasted",
  name: "Imagem colada",
  mime: "image/png",
  bytes: 68,
  width: 12,
  height: 8,
  createdAtMs: 1,
  available: true,
  previewDataUrl: "data:image/png;base64,AA==",
};
function workspaceWithPastedImage() {
  const next = workspace();
  next.attachments.push(pastedImage);

  return next;
}

test("Ctrl+V adds a clipboard image as a draft attachment when there is no text", async (t) => {
  let pastedTarget;
  const ui = await overlay(t, {
    clipboard_read_text: () => "",
    chat_paste_clipboard_image({ target }) {
      pastedTarget = target;

      return workspaceWithPastedImage();
    },
  });
  const field = ui.get(composer);
  keydown(field, { key: "v", ctrlKey: true });
  await flush();
  await flush();
  assert.deepEqual({ ...pastedTarget }, draftTarget);
  assert.equal(ui.get(".capture-chip .chip-label").textContent.trim(), "Captura 1");
  assert.match(ui.get(".response-card-notice").textContent, /Imagem colada adicionada/);
  assert.equal(field.ownerDocument.activeElement, field);
});

test("right-click Colar adds a clipboard image to the draft", async (t) => {
  const ui = await overlay(t, {
    clipboard_read_text: () => "",
    chat_paste_clipboard_image: () => workspaceWithPastedImage(),
  });
  const field = ui.get(composer);
  contextmenu(field, { clientX: 100, clientY: 100, button: 2 });
  await flush();
  await ui.click(".composer-context-menu .context-menu-item");
  await flush();
  await flush();
  assert.equal(ui.get(".capture-chip .chip-label").textContent.trim(), "Captura 1");
  assert.ok(ui.calls.includes("chat_paste_clipboard_image"));
});

test("native paste events with image data add the clipboard image", async (t) => {
  const ui = await overlay(t, {
    chat_paste_clipboard_image: () => workspaceWithPastedImage(),
  });
  const field = ui.get(composer);
  const view = field.ownerDocument.defaultView;
  const event = new view.Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", {
    value: {
      getData: () => "",
      items: [{ kind: "file", type: "image/png" }],
      files: [],
    },
  });
  field.dispatchEvent(event);
  await flush();
  await flush();
  assert.equal(event.defaultPrevented, true);
  assert.equal(ui.get(".capture-chip .chip-label").textContent.trim(), "Captura 1");
});

test("image paste failures remain visible to the player", async (t) => {
  const ui = await overlay(t, {
    clipboard_read_text: () => "",
    chat_paste_clipboard_image() {
      throw Error("São permitidos até 4 anexos; remova um antes de continuar.");
    },
  });
  const field = ui.get(composer);
  keydown(field, { key: "v", ctrlKey: true });
  await flush();
  await flush();
  assert.match(
    ui.get('[role="alert"]').textContent,
    /São permitidos até 4 anexos/,
  );
});

test("Escape closes the paste menu without hiding the overlay", async (t) => {
  const ui = await overlay(t, { platform_hide_overlay: () => undefined });
  const field = ui.get(composer);
  contextmenu(field, { clientX: 100, clientY: 100, button: 2 });
  await flush();
  assert.ok(field.ownerDocument.querySelector(".composer-context-menu"));
  keydown(field, { key: "Escape" });
  await flush();
  assert.equal(field.ownerDocument.querySelector(".composer-context-menu"), null);
  assert.ok(!ui.calls.includes("platform_hide_overlay"));
});

test("reduced motion reveals appended streaming text immediately without animation frames", async (t) => {
  const full = "Priorize ferro e ferramentas antes de expandir a construção.";
  let poll = 0;
  const ui = await overlay(
    t,
    {
      campaign_workspace: () => workspace("a", "", { status: "running", text: "", model: "test" }),
      chat_analysis_status: () => {
        poll += 1;

        return { status: "running", text: poll === 1 ? "" : full, model: "test" };
      },
    },
    async () => () => {},
    { reducedMotion: true },
  );

  await ui.tick();
  assert.equal(ui.frames.size, 0);
  assert.equal(ui.get(".response-card-body").textContent.trim(), full);
});

async function selectMcpClient(ui, client) {
  const selector = ui.get("#mcp-client");
  selector.value = client;
  selector.dispatchEvent(new selector.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();
}

test("MCP settings show and remember a separate setup prompt for each client", async (t) => {
  const root = "/Users/tester/Library/Application Support/dev.coplayer.test/mcp";
  const paths = { catalog: `${root}/catalog`, extension: `${root}/Coplayer.mcpb`, endpoint: `${root}/mcp.sock` };
  const stdio = { command: "/usr/bin/nc", args: ["-U", paths.endpoint] };
  const ui = await overlay(t, { mcp_settings: () => ({ ...paths, stdio }) }, undefined, { info: { platform: "macos" } });
  const settingsButton = '[aria-label="Configurações do overlay"]';
  const legacyPrompt = "Configuração personalizada anterior";
  ui.get(settingsButton).ownerDocument.defaultView.localStorage.setItem(
    `coplayer.mcp.setup-prompt.v1:${paths.endpoint}`, legacyPrompt,
  );
  await ui.click(settingsButton);
  await ui.click(".settings-tabs button:last-child");
  const prompt = ui.get("#mcp-prompt");

  let copied;
  Object.defineProperty(prompt.ownerDocument.defaultView.navigator, "clipboard", {
    value: { writeText: async (text) => { copied = text; } },
  });
  const clientPaths = { chatgpt: paths.catalog, claude: paths.extension, generic: paths.endpoint };

  assert.equal(ui.get("#mcp-client").value, "chatgpt");
  await ui.click(".settings-card .action-row button:last-child");
  assert.equal(copied, legacyPrompt);
  for (const [client, path] of Object.entries(clientPaths)) {
    await selectMcpClient(ui, client);
    assert.deepEqual(Object.values(paths).filter((candidate) => prompt.value.includes(candidate)), [path]);
    for (const tool of ["list_campaigns", "campaign_context", "propose_capture_memory", "update_campaign_memory", "resolve_campaign_confirmation", "propose_campaign_configuration", "in_game_date", "captureGuidance", "capture_game_screen"]) {
      assert.ok(prompt.value.includes(tool));
    }

    await ui.input("#mcp-prompt", `Configuração personalizada ${client}`);
    await ui.click(".settings-card .action-row button:first-child");
    assert.equal(copied, `Configuração personalizada ${client}`);
  }

  await ui.click(".settings-tabs button:first-child");
  await ui.click(".settings-tabs button:last-child");
  for (const client of Object.keys(clientPaths)) {
    await selectMcpClient(ui, client);
    assert.equal(ui.get("#mcp-prompt").value, `Configuração personalizada ${client}`);
  }

  await ui.click(".settings-card .action-row button:nth-child(2)");
  assert.ok(ui.get("#mcp-prompt").value.includes(JSON.stringify(stdio)));
  await selectMcpClient(ui, "claude");
  assert.equal(ui.get("#mcp-prompt").value, "Configuração personalizada claude");
});

test("MCP settings on Windows use the stdio bridge in the Claude and generic prompts", async (t) => {
  const pipe = "\\\\.\\pipe\\coplayer-mcp-0123456789abcdef0123456789abcdef";
  const stdio = { command: "C:\\Users\\Player\\AppData\\Local\\Coplayer\\coplayer.exe", args: ["--mcp-stdio", pipe] };
  const settings = { catalog: "C:\\data\\mcp\\catalog", extension: null, endpoint: pipe, stdio };
  const ui = await overlay(t, { mcp_settings: () => settings }, undefined, { info: { platform: "windows" } });
  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.click(".settings-tabs button:last-child");
  const prompt = ui.get("#mcp-prompt");

  assert.ok(prompt.value.includes(JSON.stringify(settings.catalog)));
  assert.ok(!prompt.value.includes(JSON.stringify(stdio)));

  await selectMcpClient(ui, "claude");
  assert.ok(prompt.value.includes("claude_desktop_config.json"));
  assert.ok(prompt.value.includes(JSON.stringify(stdio)));
  assert.ok(!prompt.value.includes("null"));

  await selectMcpClient(ui, "generic");
  assert.ok(prompt.value.includes(JSON.stringify(stdio)));
  assert.ok(!prompt.value.includes("claude_desktop_config.json"));
});

const emptyWorkspace = () => ({ campaigns: [], chats: [], messages: [], attachments: [] });

async function settleTransition(ui) {
  for (let step = 0; step < 6 && ui.frames.size > 0; step += 1) {
    await ui.stepFrame();
  }
}

async function runTimerWithDelay(ui, expectedDelay) {
  const entry = [...ui.timers.entries()].find(([, timer]) => timer.delay === expectedDelay);
  assert.ok(entry, `expected timer with delay ${expectedDelay}`);
  const [id, { fn }] = entry;
  ui.timers.delete(id);
  fn();
  await flush();
}

test("onboarding gates navigation shortcuts, backdrop dismissal, and provider selection", async (t) => {
  const ui = await overlay(t, {
    campaign_workspace: emptyWorkspace,
    platform_hide_overlay: () => {},
    app_quit: () => {},
  });

  const stage = ui.get(".overlay-stage");
  assert.equal(stage.ownerDocument.querySelector(".bottom-dock"), null);
  assert.equal(stage.ownerDocument.querySelector(".left-panel"), null);
  assert.equal(stage.ownerDocument.querySelector(".right-panel"), null);

  await pressKey(ui, "Escape");
  await pressKey(ui, "F1");
  await pressKey(ui, "F2");
  stage.click();
  await flush();
  assert.ok(!ui.calls.includes("platform_hide_overlay"));

  await ui.click(".welcome-step .ob-primary-btn");
  await settleTransition(ui);
  const cards = [...stage.ownerDocument.querySelectorAll(".provider-card")];
  assert.equal(cards.length, 3);
  assert.match(cards[0].textContent, /OpenAI \/ ChatGPT/);
  assert.match(cards[1].textContent, /OpenCode Go/);
  assert.match(cards[2].textContent, /Custom \(BYOK\)/);
  assert.equal(cards[0].getAttribute("aria-pressed"), "true");
  assert.equal(cards[1].getAttribute("aria-disabled"), "false");
  assert.equal(cards[2].getAttribute("aria-disabled"), "true");
  cards[2].click();
  await flush();
  assert.equal(cards[0].getAttribute("aria-pressed"), "true");
  assert.equal(cards[2].getAttribute("aria-pressed"), "false");
  cards[1].click();
  await flush();
  assert.equal(cards[1].getAttribute("aria-pressed"), "true");

  await ui.click(".onboarding-shell .exit-btn");
  assert.ok(ui.calls.includes("app_quit"));
});

test("onboarding enforces auth gate, supports manual login link, and auto-advances on authentication", async (t) => {
  const listeners = new Map();
  let status = { ...provider, runtime: "stopped", authenticated: false, loginPending: false, loginUrl: null };
  const ui = await overlay(
    t,
    {
      campaign_workspace: emptyWorkspace,
      provider_status: () => status,
      provider_start: () => {
        status = { ...status, runtime: "ready", message: "Runtime pronto" };

        return status;
      },
      provider_login: () => {
        status = {
          ...status,
          loginPending: true,
          loginUrl: "https://auth.openai.example/login",
        };
      },
      provider_cancel_login: () => {
        status = { ...status, loginPending: false, loginUrl: null };
      },
    },
    async (name, handler) => {
      listeners.set(name, handler);

      return () => listeners.delete(name);
    },
  );

  await ui.click(".welcome-step .ob-primary-btn");
  await settleTransition(ui);
  await ui.click(".provider-step .ob-primary-btn");
  await settleTransition(ui);

  const nextBtn = () => ui.get(".auth-step .step-actions .ob-primary-btn");
  assert.equal(nextBtn().disabled, true);

  await ui.click(".auth-card .ob-primary-btn");
  assert.ok(ui.calls.includes("provider_start"));
  assert.equal(nextBtn().disabled, true);

  await ui.click(".auth-card .ob-primary-btn");
  assert.ok(ui.calls.includes("provider_login"));
  assert.equal(ui.get("#ob-login-url").value, "https://auth.openai.example/login");
  assert.equal(nextBtn().disabled, true);

  await ui.click(".login-link-actions .ob-ghost-btn");
  assert.ok(ui.calls.includes("provider_cancel_login"));
  assert.equal(ui.get(".overlay-stage").ownerDocument.querySelector("#ob-login-url"), null);

  status = { ...connected, plan: "Plus" };
  listeners.get("provider-updated")();
  await flush();
  assert.match(ui.get(".auth-card.connected").textContent, /Assinatura conectada/);
  assert.match(ui.get(".auth-card.connected").textContent, /Plus/);

  await runTimerWithDelay(ui, 600);
  await settleTransition(ui);
  assert.ok(ui.get(".game-step"));
});

test("onboarding auto-advances immediately under reduced motion and creates a custom game campaign", async (t) => {
  const listeners = new Map();
  let status = { ...provider, runtime: "ready", authenticated: false };
  let created;
  const createdWorkspace = workspace("b");
  createdWorkspace.campaigns[1].game = { ...custom, displayName: "Stellaris" };
  const ui = await overlay(
    t,
    {
      campaign_workspace: emptyWorkspace,
      provider_status: () => status,
      campaign_create({ input }) {
        created = input;

        return createdWorkspace;
      },
    },
    async (name, handler) => {
      listeners.set(name, handler);

      return () => listeners.delete(name);
    },
    { reducedMotion: true },
  );

  await ui.click(".welcome-step .ob-primary-btn");
  await settleTransition(ui);
  await ui.click(".provider-step .ob-primary-btn");
  await settleTransition(ui);

  status = { ...connected };
  listeners.get("provider-updated")();
  await flush();
  await settleTransition(ui);
  assert.ok(ui.get(".game-step"));

  const gameCards = [...ui.get(".overlay-stage").ownerDocument.querySelectorAll(".game-card")];
  assert.equal(gameCards.length, 2);
  gameCards[1].click();
  await flush();

  await ui.input("#ob-game-name", "Stellaris");
  await ui.input("#ob-game-app", "stellaris");
  await ui.input("#ob-campaign-name", "Império Terrestre");
  await ui.click('.game-step button[type="submit"]');
  await settleTransition(ui);

  assert.deepEqual(structuredClone(created), {
    name: "Império Terrestre",
    game: { kind: "custom", customName: "Stellaris", processHint: "stellaris" },
    gameVersion: "",
    activeDlcs: [],
    dlcsConfirmed: false,
    noDlcsConfirmed: false,
  });
  assert.equal(ui.get(".overlay-stage").ownerDocument.querySelector(".onboarding-shell"), null);
  assert.equal(ui.get(composer).ownerDocument.activeElement, ui.get(composer));
  await ui.click(".tab-right");
  assert.equal(ui.get(".campaign-name").textContent, "B");
});

test("settings dialog switches to OpenCode Go, saves/clears key, selects model, and sends/cancels chat", async (t) => {
  let activeProvider = "chatgpt";
  let keyConfigured = false;
  let keySource = "none";
  let selectedModel = "";
  let models = [];
  let sentModel = null;
  let cancelledId = null;

  const buildChatStatus = () => ({
    activeProvider,
    busy: false,
    chatgpt: {
      ...provider,
      runtime: "stopped",
      authenticated: false,
      models: [],
      busy: false,
    },
    opencodeGo: {
      state: keyConfigured ? "ready" : "unconfigured",
      authenticated: keyConfigured && models.length > 0,
      keyConfigured,
      keySource,
      message: keyConfigured
        ? "Conectado ao OpenCode Go (2 modelo(s) com visão disponíveis)."
        : "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão.",
      models,
      selectedModel,
    },
  });

  const ui = await overlay(t, {
    chat_provider_status: () => buildChatStatus(),
    provider_set_active({ provider: next }) {
      activeProvider = next;

      return buildChatStatus();
    },
    opencode_go_save_key({ apiKey }) {
      assert.equal(apiKey, "oc_sk_live_test_123");
      keyConfigured = true;
      keySource = "keychain";
      models = [
        { id: "kimi-k2.5", name: "Kimi K2.5", isDefault: true },
        { id: "qwen-vl", name: "Qwen VL", isDefault: false },
      ];
      selectedModel = "kimi-k2.5";

      return buildChatStatus();
    },
    opencode_go_set_model({ model }) {
      selectedModel = model;

      return buildChatStatus();
    },
    opencode_go_clear_key() {
      keyConfigured = false;
      keySource = "none";
      models = [];
      selectedModel = "";

      return buildChatStatus();
    },
    chat_send({ model }) {
      sentModel = model;

      return workspace("a", "", { status: "running", provider: "opencode_go", model, text: "Parcial", detail: "Rodando" });
    },
    chat_analysis_status: () => ({ status: "running", provider: "opencode_go", model: selectedModel, text: "Parcial", detail: "Rodando" }),
    chat_cancel_analysis({ messageId }) {
      cancelledId = messageId;
    },
  });

  await ui.click('button[aria-label="Configurações do overlay"]');
  const switcherButtons = [...ui.get(".provider-switcher").querySelectorAll("button")];
  assert.equal(switcherButtons.length, 2);
  switcherButtons[1].click();
  await flush();

  assert.equal(activeProvider, "opencode_go");
  assert.match(ui.get(".right-panel").textContent, /Configurar OpenCode Go/);
  assert.equal(ui.get(".bar-send-btn").getAttribute("aria-label"), "Enviar ao OpenCode Go");

  await ui.input("#ov-opencode-key", "oc_sk_live_test_123");
  const saveButton = [...ui.get(".settings-dialog").querySelectorAll("button")].find(
    (btn) => btn.textContent.trim() === "Salvar e validar",
  );
  assert.ok(saveButton);
  saveButton.click();
  await flush();

  assert.match(ui.get(".settings-dialog").textContent, /Chave salva no Keychain/);
  const select = ui.get("#ov-opencode-model");
  select.value = "qwen-vl";
  select.dispatchEvent(new select.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();

  assert.equal(selectedModel, "qwen-vl");
  assert.match(ui.get(".right-panel").textContent, /Qwen VL/);

  await ui.click('button[aria-label="Fechar configurações"]');
  await ui.input(composer, "Analisar mercado de ferro");
  await ui.click(".bar-send-btn");

  assert.equal(sentModel, "qwen-vl");
  const cancelBtn = [...ui.get(".response-card").querySelectorAll("button")].find(
    (btn) => btn.textContent.trim() === "Cancelar",
  );
  assert.ok(cancelBtn);
  cancelBtn.click();
  await flush();
  assert.equal(cancelledId, "m");

  await ui.click('button[aria-label="Configurações do overlay"]');
  const clearButton = [...ui.get(".settings-dialog").querySelectorAll("button")].find(
    (btn) => btn.textContent.trim() === "Remover chave",
  );
  assert.ok(clearButton);
  clearButton.click();
  await flush();

  assert.equal(keyConfigured, false);
  assert.match(ui.get(".settings-dialog").textContent, /Chave não configurada/);
});

test("onboarding allows choosing OpenCode Go, validating an oc_sk_ key, and auto-advancing to game setup", async (t) => {
  let activeProvider = "chatgpt";
  let keyConfigured = false;
  let models = [];
  const buildStatus = () => ({
    activeProvider,
    busy: false,
    chatgpt: { ...provider, runtime: "stopped", authenticated: false, models: [], busy: false },
    opencodeGo: {
      state: keyConfigured ? "ready" : "unconfigured",
      authenticated: keyConfigured,
      keyConfigured,
      keySource: keyConfigured ? "keychain" : "none",
      message: keyConfigured
        ? "Conectado ao OpenCode Go (1 modelo(s) com visão disponíveis)."
        : "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão.",
      models,
      selectedModel: models[0]?.id ?? "",
    },
  });

  const ui = await overlay(
    t,
    {
      campaign_workspace: emptyWorkspace,
      chat_provider_status: () => buildStatus(),
      provider_set_active({ provider: next }) {
        activeProvider = next;

        return buildStatus();
      },
      opencode_go_save_key({ apiKey }) {
        assert.equal(apiKey, "oc_sk_onboarding_123");
        keyConfigured = true;
        models = [{ id: "kimi-k2.5", name: "Kimi K2.5", isDefault: true }];

        return buildStatus();
      },
    },
    async () => () => {},
    { reducedMotion: true },
  );

  await ui.click(".welcome-step .ob-primary-btn");
  await settleTransition(ui);

  const cards = [...ui.get(".overlay-stage").ownerDocument.querySelectorAll(".provider-card")];
  cards[1].click();
  await flush();
  assert.equal(cards[1].getAttribute("aria-pressed"), "true");

  await ui.click(".provider-step .ob-primary-btn");
  await settleTransition(ui);
  assert.equal(activeProvider, "opencode_go");
  assert.match(ui.get("#onboarding-auth-title").textContent, /OpenCode Go/);
  assert.equal(ui.get(".auth-step .step-actions .ob-primary-btn").disabled, true);

  await ui.input("#ob-opencode-key", "oc_sk_onboarding_123");
  await ui.click(".opencode-actions .ob-primary-btn");
  await settleTransition(ui);

  assert.ok(ui.get(".game-step"));
});

test("model and provider selector next to the chat switches providers, models and refreshes the catalog", async (t) => {
  let activeProvider = "chatgpt";
  let selectedOpenCodeModel = "kimi-k2.5";
  let sentModel = null;
  const providerSwitches = [];
  const modelSelections = [];
  const openCodeModels = [
    { id: "kimi-k2.5", name: "Kimi K2.5", isDefault: true },
    { id: "qwen-vl", name: "Qwen VL", isDefault: false },
  ];
  const chatgpt = {
    ...connected,
    models: [
      { id: "gpt-6.1-terra", name: "GPT-6.1 Terra", isDefault: true },
      { id: "gpt-6.1-sol", name: "GPT-6.1 Sol", isDefault: false },
    ],
  };
  const buildChatStatus = () => ({
    activeProvider,
    busy: false,
    chatgpt,
    opencodeGo: {
      state: "ready",
      authenticated: true,
      keyConfigured: true,
      keySource: "keychain",
      message: "Conectado ao OpenCode Go (2 modelo(s) com visão disponíveis).",
      models: [...openCodeModels],
      selectedModel: selectedOpenCodeModel,
    },
  });

  const ui = await overlay(t, {
    chat_provider_status: () => buildChatStatus(),
    provider_set_active({ provider: next }) {
      activeProvider = next;
      providerSwitches.push(next);

      return buildChatStatus();
    },
    opencode_go_set_model({ model }) {
      selectedOpenCodeModel = model;
      modelSelections.push(model);

      return buildChatStatus();
    },
    opencode_go_refresh_models() {
      if (!openCodeModels.some((item) => item.id === "glm-5")) {
        openCodeModels.push({ id: "glm-5", name: "GLM 5", isDefault: false });
      }

      return buildChatStatus();
    },
    chat_send({ model }) {
      sentModel = model;

      return workspace();
    },
    platform_hide_overlay: () => {},
  });

  const trigger = ui.get(".model-trigger");
  assert.match(trigger.getAttribute("aria-label"), /OpenAI \/ ChatGPT · GPT-6\.1 Terra/);
  assert.equal(trigger.querySelector("img").alt, "OpenAI");

  await ui.click(".model-trigger");
  const menu = ui.get(".model-menu");
  assert.match(menu.textContent, /OpenAI \/ ChatGPT/);
  assert.match(menu.textContent, /OpenCode Go/);
  assert.deepEqual(
    [...menu.querySelectorAll("img.provider-icon")].map((icon) => icon.alt),
    ["OpenAI", "OpenCode"],
  );
  assert.match(menu.textContent, /GPT-6\.1 Sol/);
  assert.match(menu.textContent, /Kimi K2\.5/);

  await pressKey(ui, "Escape");
  assert.equal(ui.get(".overlay-stage").ownerDocument.querySelector(".model-menu"), null);
  assert.equal(ui.calls.includes("platform_hide_overlay"), false);

  await ui.click(".model-trigger");
  const qwenButton = [...ui.get(".model-menu").querySelectorAll(".model-option")]
    .find((button) => button.textContent.trim() === "Qwen VL");
  assert.ok(qwenButton);
  qwenButton.click();
  await flush();

  assert.deepEqual(providerSwitches, ["opencode_go"]);
  assert.deepEqual(modelSelections, ["qwen-vl"]);
  assert.equal(ui.get(".overlay-stage").ownerDocument.querySelector(".model-menu"), null);
  assert.match(ui.get(".model-trigger").getAttribute("aria-label"), /OpenCode Go · Qwen VL/);
  assert.equal(ui.get(".model-trigger img").alt, "OpenCode");
  assert.equal(ui.get(".bar-send-btn").getAttribute("aria-label"), "Enviar ao OpenCode Go");

  await ui.click(".model-trigger");
  const solButton = [...ui.get(".model-menu").querySelectorAll(".model-option")]
    .find((button) => button.textContent.trim() === "GPT-6.1 Sol");
  assert.ok(solButton);
  solButton.click();
  await flush();

  assert.deepEqual(providerSwitches, ["opencode_go", "chatgpt"]);
  assert.match(ui.get(".model-trigger").getAttribute("aria-label"), /OpenAI \/ ChatGPT · GPT-6\.1 Sol/);
  assert.equal(ui.get(".bar-send-btn").getAttribute("aria-label"), "Enviar ao ChatGPT");

  await ui.input(composer, "Pergunta com modelo escolhido");
  await ui.click(".bar-send-btn");
  assert.equal(sentModel, "gpt-6.1-sol");

  await ui.click(".model-trigger");
  await ui.click(".model-refresh");
  assert.ok(ui.calls.includes("opencode_go_refresh_models"));
  assert.match(ui.get(".model-menu").textContent, /GLM 5/);
});

test("model selector configures an unavailable provider and keeps its menu accessible", async (t) => {
  let activeProvider = "chatgpt";
  const buildChatStatus = () => ({
    activeProvider,
    busy: false,
    chatgpt: { ...provider, runtime: "stopped", authenticated: false, models: [], busy: false },
    opencodeGo: {
      state: "unconfigured",
      authenticated: false,
      keyConfigured: false,
      keySource: "none",
      message: "Informe sua chave oc_sk_ do OpenCode Go para carregar os modelos com visão.",
      models: [],
      selectedModel: "",
    },
  });
  const ui = await overlay(t, {
    chat_provider_status: () => buildChatStatus(),
    provider_set_active({ provider: next }) {
      activeProvider = next;

      return buildChatStatus();
    },
  });

  await ui.click(".model-trigger");
  const menu = ui.get(".model-menu");
  assert.match(menu.textContent, /Informe sua chave oc_sk_ do OpenCode Go/);
  const configure = [...menu.querySelectorAll(".provider-config-btn")]
    .find((button) => button.textContent.includes("OpenCode Go"));
  assert.ok(configure);
  configure.click();
  await flush();

  assert.equal(activeProvider, "opencode_go");
  assert.ok(ui.get(".settings-dialog").open);
});

test("MCP automatic updates save immediately and undo targets the displayed campaign", async (t) => {
  const policy = { automatic: false, activeOnly: false };
  const entry = { id: "entry", campaignId: "brazil", label: "Paz", source: "player_statement", current: true, at: 1 };
  let saved;
  let undone;
  const ui = await overlay(t, {
    mcp_settings: () => ({ endpoint: "/test", catalog: "/catalog", stdio: {} }),
    mcp_preferences: () => ({ policy, history: undone ? [] : [entry] }),
    mcp_save_policy: (args) => { saved = args.policy; },
    mcp_undo: (args) => { undone = args; },
  }, undefined, { info: { platform: "macos" } });

  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.click(".settings-tabs button:last-child");
  await ui.click("#mcp-automatic");
  assert.equal(saved.automatic, true);
  assert.equal(saved.activeOnly, false);

  await ui.click(".memory-policy details summary");
  await ui.click("#mcp-active-only");
  assert.equal(saved.activeOnly, true);
  assert.equal(saved.automatic, true);

  await ui.click("#mcp-automatic");
  assert.equal(saved.automatic, false);
  assert.equal(saved.activeOnly, true);

  await ui.click(".memory-policy details:last-child summary");
  await ui.click(".memory-policy article button");
  assert.equal(undone.campaignId, "brazil");
  assert.equal(undone.id, "entry");
});

test("MCP capture switch grants only the displayed window and supports revocation", async (t) => {
  let refresh;
  let enabled = false;
  const requests = [];
  const ui = await overlay(t, {
    mcp_settings: () => ({ endpoint: "socket", stdio: {} }),
    platform_status: () => ({
      supported: true, permissionGranted: true, captureMode: "window", mcpCapture: enabled,
      selected: { id: 42, pid: 17, appName: "Fixture", title: "Budget" },
    }),
    platform_set_mcp_capture(args) {
      requests.push({ ...args });
      enabled = args.enabled;
      refresh();
    },
  }, async (name, handler) => {
    if (name === "platform-updated") refresh = handler;

    return () => {};
  }, { info: { platform: "macos" } });

  await ui.click('[aria-label="Configurações do overlay"]');
  await ui.click(".settings-tabs button:last-child");
  assert.equal(ui.get("#mcp-capture").checked, false);
  await ui.click("#mcp-capture");
  assert.equal(ui.get("#mcp-capture").checked, true);
  await ui.click("#mcp-capture");
  assert.equal(ui.get("#mcp-capture").checked, false);
  assert.deepEqual(requests, [
    { enabled: true, windowId: 42, pid: 17 },
    { enabled: false, windowId: 42, pid: 17 },
  ]);
});

test("external conversation entry refreshes with attribution and leaves unsent text intact", async (t) => {
  const current = workspace();
  let refresh;
  const ui = await overlay(t, { campaign_workspace: () => current }, async (name, handler) => {
    if (name === "campaign-memory-updated") refresh = handler;

    return () => {};
  });
  await ui.input(composer, "Meu rascunho");
  current.messages = [{
    id: "external", campaignId: "a", chatId: "chat-a", text: "Plano de educação",
    externalKind: "summary", externalAuthor: "claude", analysis: null,
  }];
  refresh({ payload: { campaignId: "a" } });
  await flush();
  await ui.click(".history-btn");
  assert.match(ui.get(".thread-list").textContent, /Resumo · Claude via MCP/);
  assert.equal(ui.get(".turn-text").textContent, "Plano de educação");
  assert.equal(ui.get(composer).value, "Meu rascunho");
  assert.ok(!ui.calls.includes("chat_send"));
});

test("advisor cards respect the active campaign, collapsed panels and draft on Escape", async (t) => {
  let display;
  const ui = await overlay(t, {}, async (name, handler) => {
    if (name === "advisor-content") display = handler;

    return () => {};
  }, { collapsed: true });
  const doc = ui.get(composer).ownerDocument;
  assert.equal(doc.querySelector(".left-panel, .right-panel"), null);
  await ui.input(composer, "Rascunho");
  const card = { kind: "plan", content: { version: 2, actions: [
    { id: "one", text: "Investir na educação", priority: 1, status: "completed" },
  ] } };
  display({ payload: { campaignId: "b", ...card } });
  await flush();
  assert.equal(doc.querySelector(".advisor"), null);
  display({ payload: { campaignId: "a", ...card } });
  await flush();
  assert.match(ui.get(".advisor").textContent, /Concluída/);
  await pressKey(ui, "Escape");
  assert.equal(doc.querySelector(".advisor"), null);
  assert.equal(ui.get(composer).value, "Rascunho");
  assert.ok(!ui.calls.includes("platform_hide_overlay"));
});

test("switching locale in settings updates overlay UI, html lang, MCP prompt, and persists via IPC", async (t) => {
  const savedLocales = [];
  let activeLocale = "pt-BR";
  const ui = await overlay(t, {
    app_get_locale: () => activeLocale,
    app_set_locale(args) {
      savedLocales.push({ ...args });
      activeLocale = args.locale;

      return activeLocale;
    },
    mcp_settings: () => ({ endpoint: "socket-i18n", stdio: { command: "nc", args: [] }, catalog: "/tmp/cat", extension: null }),
  }, undefined, { info: { platform: "macos" } });

  await ui.click('[aria-label="Configurações do overlay"]');
  assert.equal(ui.get("#settings-dialog-title").textContent, "Configurações do overlay");

  const select = ui.get("#ov-locale-select");
  select.value = "en";
  select.dispatchEvent(new select.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();

  assert.deepEqual(savedLocales, [{ locale: "en", persist: true }]);
  assert.equal(select.ownerDocument.documentElement.lang, "en");
  assert.equal(ui.get("#settings-dialog-title").textContent, "Overlay settings");

  await ui.click(".settings-tabs button:last-child");
  await flush();
  assert.match(ui.get("#mcp-prompt").value, /Configure Coplayer's local MCP/);

  // Restore pt-BR so subsequent tests or shared state remain clean.
  await ui.click(".settings-tabs button:first-child");
  select.value = "pt-BR";
  select.dispatchEvent(new select.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();
  assert.equal(ui.get("#settings-dialog-title").textContent, "Configurações do overlay");
});

test("switching locale in onboarding top bar updates onboarding steps and persists via IPC", async (t) => {
  const savedLocales = [];
  const ui = await overlay(t, {
    campaign_workspace: () => ({
      campaigns: [],
      campaignId: null,
      chatId: null,
      chats: [],
      configuration: null,
      attachments: [],
      messages: [],
    }),
    app_set_locale(args) {
      savedLocales.push({ ...args });

      return args.locale;
    },
  });

  assert.equal(ui.get("#onboarding-welcome-title").textContent, "Bem-vindo ao Coplayer");

  const select = ui.get(".locale-select");
  select.value = "en";
  select.dispatchEvent(new select.ownerDocument.defaultView.Event("change", { bubbles: true }));
  await flush();

  assert.deepEqual(savedLocales, [{ locale: "en", persist: true }]);
  assert.equal(ui.get("#onboarding-welcome-title").textContent, "Welcome to Coplayer");
  assert.equal(select.ownerDocument.documentElement.lang, "en");
});

test("version combobox supports dropdown selection, filtering, keyboard navigation, escape, and custom entry in CreateCampaignDialog", async (t) => {
  let created;
  const ui = await overlay(t, {
    game_available_versions: () => ({
      versions: [
        { version: "1.16.0", sources: ["knowledge_base", "campaign_history"], build: "1.16.0-rc1" },
        { version: "1.9.8", sources: ["local_catalog"], build: null },
      ],
      knowledgeBaseChecked: true,
      knowledgeBaseError: null,
    }),
    campaign_create({ input }) {
      created = input;

      return workspace("b");
    },
  });

  await ui.click(".campaign-trigger");
  await ui.click(".new-campaign-option");
  await flush();

  const dialog = ui.get("dialog[open]");
  const versionInput = ui.get("#ov-game-version");
  assert.equal(versionInput.getAttribute("role"), "combobox");
  assert.equal(versionInput.getAttribute("aria-expanded"), "false");
  assert.equal(versionInput.value, "A mais recente");

  // Open via click and inspect default latest option + source badges.
  await ui.click("#ov-game-version");
  assert.equal(versionInput.getAttribute("aria-expanded"), "true");
  const options = [...dialog.querySelectorAll('[role="option"]')];
  assert.equal(options.length, 3);
  assert.match(options[0].textContent, /A mais recente/);
  assert.match(options[0].textContent, /Padrão/);
  assert.equal(options[0].getAttribute("aria-selected"), "true");
  assert.match(options[1].textContent, /1\.16\.0/);
  assert.match(options[1].textContent, /Base/);
  assert.match(options[1].textContent, /Recente/);
  assert.match(options[2].textContent, /1\.9\.8/);
  assert.match(options[2].textContent, /Local/);

  // Escape closes dropdown without closing the dialog.
  const esc = keydown(versionInput, { key: "Escape" });
  await flush();
  assert.equal(esc.defaultPrevented, true);
  assert.equal(versionInput.getAttribute("aria-expanded"), "false");
  assert.equal(dialog.open, true);

  // Keyboard ArrowDown twice + Enter selects 1.16.0 without submitting form.
  keydown(versionInput, { key: "ArrowDown" });
  await flush();
  keydown(versionInput, { key: "ArrowDown" });
  await flush();
  assert.equal(versionInput.getAttribute("aria-expanded"), "true");
  const enter = keydown(versionInput, { key: "Enter" });
  await flush();
  assert.equal(enter.defaultPrevented, true);
  assert.equal(versionInput.value, "1.16.0");
  assert.equal(versionInput.getAttribute("aria-expanded"), "false");
  assert.equal(created, undefined);

  // Filtering and custom unlisted version.
  await ui.input("#ov-game-version", "1.17.2-custom");
  const filteredOptions = [...dialog.querySelectorAll('[role="option"]')];
  assert.equal(filteredOptions.length, 1);
  assert.match(filteredOptions[0].textContent, /Usar versão "1\.17\.2-custom"/);
  filteredOptions[0].click();
  await flush();
  assert.equal(versionInput.value, "1.17.2-custom");

  // Re-selecting "A mais recente" submits canonical "latest".
  await ui.click("#ov-game-version");
  dialog.querySelectorAll('[role="option"]')[0].click();
  await flush();
  assert.equal(versionInput.value, "A mais recente");

  await ui.input("#ov-campaign-name", "Brasil 1836");
  await ui.click("dialog[open] .confirm-row input");
  await ui.click("dialog[open] .confirm-row:last-of-type input");
  await ui.click('dialog[open] button[type="submit"]');
  assert.equal(created.gameVersion, "latest");
});

test("version combobox shows all versions with current checked in CampaignMemoryDialog and supports KB offline retry", async (t) => {
  let kbOffline = true;
  let updatedConfig;
  const ui = await overlay(t, {
    game_available_versions() {
      return {
        versions: [
          { version: "1.16.0", sources: ["knowledge_base"], build: null },
          { version: "1", sources: ["campaign_history"], build: null },
        ],
        knowledgeBaseChecked: true,
        knowledgeBaseError: kbOffline ? "offline" : null,
      };
    },
    campaign_update_configuration({ input }) {
      updatedConfig = input;

      return workspace();
    },
  });

  await ui.click(".memory-link-btn.subtle");
  await flush();

  const memInput = ui.get("#mem-game-version");
  assert.equal(memInput.value, "1");
  await ui.click("#mem-game-version");

  // All options shown even though input already has "1", and "1" is marked selected.
  const opts = [...ui.get(".memory-dialog").querySelectorAll('[role="option"]')];
  assert.equal(opts.length, 3);
  assert.equal(opts[0].getAttribute("aria-selected"), "false");
  assert.equal(opts[1].getAttribute("aria-selected"), "false");
  assert.equal(opts[2].getAttribute("aria-selected"), "true");

  // Offline footer note + retry button clears error on retry.
  assert.ok(ui.get(".memory-dialog .popover-footer"));
  kbOffline = false;
  await ui.click(".memory-dialog .footer-retry");
  assert.equal(ui.get(".memory-dialog").querySelector(".popover-footer"), null);

  // Select 1.16.0 and save configuration.
  opts[1].click();
  await flush();
  assert.equal(memInput.value, "1.16.0");
  await ui.click(".memory-dialog .confirm-row input");
  await ui.click(".memory-dialog .confirm-row:last-of-type input");
  await ui.click('.memory-dialog .config-form button[type="submit"]');
  assert.equal(updatedConfig.gameVersion, "1.16.0");
});

test("version combobox degrades cleanly with latest default when IPC fails or returns empty", async (t) => {
  const ui = await overlay(t, {
    game_available_versions() {
      throw new Error("no tauri ipc");
    },
  });

  await ui.click(".campaign-trigger");
  await ui.click(".new-campaign-option");
  await flush();

  const dialog = ui.get("dialog[open]");
  assert.equal(ui.get("#ov-game-version").value, "A mais recente");
  await ui.click("#ov-game-version");
  const opts = [...dialog.querySelectorAll('[role="option"]')];
  assert.equal(opts.length, 1);
  assert.match(opts[0].textContent, /A mais recente/);
  await ui.input("#ov-game-version", "2.0.0");
  assert.equal(ui.get("#ov-game-version").value, "2.0.0");
});

test("always_latest online games like PoE2 omit the version field and always submit latest", async (t) => {
  const poe2 = {
    kind: "builtin",
    gameId: "poe2",
    displayName: "Path of Exile 2",
    versionRequired: false,
    versionPolicy: "always_latest",
    dlcPolicy: "unsupported",
    versionPlaceholder: "",
    campaignPlaceholder: "Ex.: Patrulheira, liga atual",
    entityLabel: "Personagem",
    dateLabel: "Ato / Progresso",
    knownDlcs: [],
  };
  let created;
  const ui = await overlay(t, {
    game_catalog: () => [
      { ...builtin, versionPolicy: "required", knownDlcs: ["Sphere of Influence"] },
      poe2,
      { ...custom, versionPolicy: "optional", knownDlcs: [] },
    ],
    campaign_create({ input }) {
      created = input;

      return workspace("b");
    },
  });

  await ui.click(".campaign-trigger");
  await ui.click(".new-campaign-option");
  await flush();

  assert.ok(ui.get("#ov-game-version"));
  await changeSelection(ui, "#ov-game", "1");
  await flush();
  assert.equal(ui.get("dialog[open]").querySelector("#ov-game-version"), null);

  await ui.input("#ov-campaign-name", "Patrulheira Liga Atual");
  await ui.click('dialog[open] button[type="submit"]');
  assert.equal(created.game.gameId, "poe2");
  assert.equal(created.gameVersion, "latest");
});

test("answer timing excludes thinking and measures the rendered response once", async (t) => {
  const measures = [];
  let analysis = null;
  const ui = await overlay(t, {
    provider_status: () => connected,
    chat_send: () => workspace("a", "", analysis),
    chat_analysis_status: () => analysis,
    campaign_workspace: () => workspace("a", "", analysis),
  }, undefined, {
    reducedMotion: true,
    controlClock: true,
    measure: (name, { start, end }) => measures.push([name, end - start]),
  });

  await ui.input(composer, "Private question");
  analysis = { status: "running", model: "test", text: "", reasoning: "Wait" };
  await ui.click(".bar-send-btn");
  await ui.advanceClock(100);
  assert.deepEqual(measures, []);
  analysis = { ...analysis, text: "Build" };
  await ui.tick();
  await ui.click('[aria-label="Expandir histórico da conversa"]');
  await ui.advanceClock(150);
  analysis = { ...analysis, text: "Build a workshop.", status: "completed" };
  await ui.tick();
  assert.deepEqual(measures, [["coplayer.firstAnswer", 100], ["coplayer.completeAnswer", 250]]);
});

test("chat info requests support inline confirmation edit, open question reply, and PoE2 league prompt", async (t) => {
  let editedConfirmation;
  let resolvedQuestion;
  let savedEconomy;
  let sentPayload;

  const base = workspace("a", "", { status: "completed", text: "Qual é o foco atual?", model: "gpt-5", detail: "" });
  const poe2Campaign = {
    ...base.campaigns[0],
    game: {
      ...base.campaigns[0].game,
      gameId: "poe2",
      displayName: "Path of Exile 2",
      versionRequired: false,
      versionPolicy: "always_latest",
      dlcPolicy: "unsupported",
    },
  };
  const baseMemory = memoryFixture("a");
  baseMemory.summary.openQuestions = [
    {
      id: "oq-1",
      targetKind: "item",
      concept: "open_question",
      key: "focus_goal",
      label: "Foco atual",
      displayValue:
        "Pergunta em aberto: você já alocou Chaos Inoculation? Quanto de Energy Shield você tem?",
      rawValue:
        "Pergunta em aberto: você já alocou Chaos Inoculation? Quanto de Energy Shield você tem?",
      valueType: "text",
      unit: null,
      targetMetric: null,
      targetDeadline: null,
      relatedObjectiveKey: null,
      status: "active",
      provenance: baseMemory.summary.mainObjective.provenance,
    },
  ];
  let currentWorkspace = {
    ...base,
    campaigns: [poe2Campaign],
    memory: baseMemory,
  };

  const ui = await overlay(t, {
    provider_status: () => connected,
    campaign_workspace: () => currentWorkspace,
    campaign_resolve_confirmation(args) {
      editedConfirmation = args;
      currentWorkspace = {
        ...currentWorkspace,
        memory: { ...currentWorkspace.memory, pendingConfirmations: [] },
      };

      return currentWorkspace;
    },
    campaign_resolve_open_question(args) {
      resolvedQuestion = args;
      currentWorkspace = {
        ...currentWorkspace,
        memory: {
          ...currentWorkspace.memory,
          summary: { ...currentWorkspace.memory.summary, openQuestions: [] },
        },
      };

      return currentWorkspace;
    },
    poe2_check_chat_economy_prompt() {
      if (savedEconomy) return null;

      return {
        knownLeagues: ["Standard", "Dawn of the Hunt"],
        currentLeague: null,
        currentMode: null,
        missingLeague: true,
        missingMode: true,
        message: "Informe a liga e o modo (Trade ou SSF).",
      };
    },
    poe2_set_economy_config(args) {
      savedEconomy = args;

      return { campaignId: "a", league: args.input.league, mode: args.input.mode, livePricesEnabled: true };
    },
    chat_send(args) {
      sentPayload = args;

      return currentWorkspace;
    },
  });

  await ui.click(".mini-edit");
  await ui.input(".chat-confirm-input", "PIB 60M até 1848");
  await ui.click('.chat-confirm-edit-form button[type="submit"]');
  assert.deepEqual(structuredClone(editedConfirmation), {
    campaignId: "a",
    confirmationId: "conf-1",
    confirm: true,
    editedValue: "PIB 60M até 1848",
  });

  assert.match(ui.get(".step-badge").textContent, /1 de 2/);
  assert.match(ui.get(".question-prompt").textContent, /Chaos Inoculation/);
  await ui.input(".question-input", "Sim, já aloquei");
  await ui.click('.footer-submit button[type="submit"]');
  assert.match(ui.get(".step-badge").textContent, /2 de 2/);
  assert.match(ui.get(".question-prompt").textContent, /Energy Shield/);
  await ui.input(".question-input", "4200 ES");
  await ui.click('.footer-submit button[type="submit"]');
  assert.match(sentPayload.source.message.text, /Sim, já aloquei/);
  assert.match(sentPayload.source.message.text, /4200 ES/);
  assert.deepEqual(structuredClone(resolvedQuestion), { campaignId: "a", questionId: "oq-1" });

  sentPayload = undefined;
  await ui.input(composer, "Quanto vale o Orbe Divino agora?");
  await ui.click(".bar-send-btn");
  assert.ok(ui.get(".economy-prompt-card"));
  assert.equal(sentPayload, undefined);

  await ui.click(".economy-prompt-actions .action-btn.primary");
  assert.equal(savedEconomy.input.league, "Standard");
  assert.equal(savedEconomy.input.mode, "trade");
  assert.ok(sentPayload);
});

test("sources disclosure distinguishes no results, unavailable, verified sources, and uncited attachments", async (t) => {
  const attachedSource = {
    citationId: "note:12",
    kind: "note",
    label: "Essence Dowsing: Electricity",
    sourceLabel: "RePoE export",
    provenanceId: "prov:atlas:12",
    patch: "1.0.1.2.2",
    limitations: ["partial_export_only"],
    staleDependencies: false,
  };
  const verifiedAnalysis = {
    status: "completed",
    text: "Compare as opções com base no seu objetivo.",
    model: "test",
    detail: "Concluída",
    retrievalStatus: "attached",
    retrievalOutcome: "attached",
    citationStatus: "verified",
    retrievalDetail: "1 evidência(s) da base.",
    retrievalSnapshotId: 12,
    retrievalEvidenceCount: 1,
    retrievalSources: [attachedSource],
    citedSources: [attachedSource],
  };

  const uiVerified = await overlay(t, {
    campaign_workspace: () => workspace("a", "", verifiedAnalysis),
  });
  const cardDetails = uiVerified.get("details.knowledge-sources");
  assert.equal(cardDetails.open, false);
  assert.match(cardDetails.querySelector(".sources-status").textContent, /Resposta com fontes/);
  assert.match(cardDetails.textContent, /RePoE export/);
  assert.match(cardDetails.textContent, /Patch 1\.0\.1\.2\.2/);
  assert.match(cardDetails.textContent, /Exportação parcial/);
  assert.match(cardDetails.textContent, /prov:atlas:12/);
  await uiVerified.click("details.knowledge-sources summary");
  assert.equal(cardDetails.open, true);

  await uiVerified.click(".history-btn");
  assert.match(uiVerified.get(".retrieval-meta .sources-status").textContent, /Resposta com fontes/);

  for (const [outcome, citationStatus, citedSources, expectedText] of [
    ["no_results", "not_applicable", [], "Base consultada, sem resultados"],
    ["unavailable", "not_applicable", [], "Base indisponível"],
    ["attached", "none_cited", [], "Base consultada, sem fontes citadas"],
    ["attached", "unverified", [], "Base consultada, citações não verificadas"],
  ]) {
    const sample = {
      status: "completed",
      text: "Resposta",
      model: "test",
      detail: "Concluída",
      retrievalStatus: outcome === "attached" ? "attached" : "fallback",
      retrievalOutcome: outcome,
      citationStatus,
      retrievalDetail: "",
      retrievalSnapshotId: outcome === "attached" ? 12 : null,
      retrievalEvidenceCount: outcome === "attached" ? 1 : 0,
      retrievalSources: outcome === "attached" ? [attachedSource] : [],
      citedSources,
    };
    const uiCase = await overlay(t, {
      campaign_workspace: () => workspace("a", "", sample),
    });
    const statusText = uiCase.get(".sources-status").textContent.trim();
    assert.equal(statusText, expectedText);
    assert.equal(statusText.includes("Resposta com fontes"), false);
  }
});

test("buffered completion records firstAnswer and completeAnswer together and ignores progress labels", async (t) => {
  const measures = [];
  let analysis = null;
  const ui = await overlay(t, {
    provider_status: () => connected,
    chat_send: () => workspace("a", "", analysis),
    chat_analysis_status: () => analysis,
    campaign_workspace: () => workspace("a", "", analysis),
  }, undefined, {
    reducedMotion: true,
    controlClock: true,
    measure: (name, { start, end }) => measures.push([name, end - start]),
  });

  await ui.input(composer, "Em qual dessas opções devo focar?");
  analysis = {
    status: "starting",
    model: "test",
    text: "",
    detail: "Consultando base de conhecimento…",
    retrievalOutcome: "attached",
    citationStatus: "pending",
    retrievalSources: [],
    citedSources: [],
  };
  await ui.click(".bar-send-btn");
  await ui.advanceClock(220);
  assert.deepEqual(measures, []);

  analysis = {
    ...analysis,
    status: "completed",
    text: "Prefira Electricity para crafting de raio.",
    citationStatus: "none_cited",
  };
  await ui.tick();
  assert.deepEqual(measures, [["coplayer.firstAnswer", 220], ["coplayer.completeAnswer", 220]]);
});
