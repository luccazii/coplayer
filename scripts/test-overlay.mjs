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
function workspace(id = "a", draft = "", analysis = null) {
  const chatId = "chat-" + id;
  const messages = [];
  if (analysis) messages.push({ id: "m", campaignId: id, chatId, analysis, text: "question" });

  return {
    campaigns: [{ id: "a", name: "A" }, { id: "b", name: "B" }],
    campaignId: id, chatId, attachments: [], messages,
    chats: [{ id: chatId, campaignId: id, title: id, draft, revision: 7, draftGeneration: 3 }],
    configuration: { gameVersion: "1", activeDlcs: [] },
  };
}

async function overlay(t, handlers = {}, listen = async () => () => {}) {
  const { window } = new JSDOM('<div id="app"></div>', { runScripts: "outside-only" });
  const { document } = window;
  const timers = new Map();
  let timerId = 0;
  window.setTimeout = (fn, delay) => {
    timers.set(++timerId, { fn, delay });

    return timerId;
  };
  window.clearTimeout = (id) => timers.delete(id);
  window.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  window.HTMLDialogElement.prototype.close = function () { this.open = false; };
  const calls = [];
  const commands = {
    get_attachment_policy: () => ({ maxAttachments: 4 }),
    campaign_workspace: () => workspace(),
    platform_status: () => ({ supported: true, permissionGranted: false, captureMode: "window" }),
    provider_status: () => provider,
    provider_start: () => provider,
    platform_list_windows: () => [],
    ...handlers,
  };
  window.ipc = {
    getCurrentWebviewWindow: () => ({ listen }),
    async invoke(name, args) {
      calls.push(name);

      return commands[name](args);
    },
  };
  const mount = window.eval(code + "\nOverlay.mount");
  let stop = mount();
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
    await click('dialog[open] input[type=checkbox]');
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
  await flush();

  return { get, click, input, create, calls, timers, tick, unmount,
    async remount() { unmount(); stop = mount(); await flush(); } };
}

const composer = ".input-bar textarea";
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
  const ui = await overlay(t, {
    campaign_workspace: () => ({ campaigns: [], chats: [], messages: [], attachments: [] }),
    campaign_create: () => workspace(),
  });
  await ui.create();
  assert.equal(ui.get(".campaign-name").textContent, "A");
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
  await ui.click('[aria-label="Nova conversa"]');
  const field = ui.get(".inline-chat-form input");
  assert.equal(field.ownerDocument.activeElement, field);
  await pressKey(ui, "Escape", field);
  assert.equal(field.isConnected, false);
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
  await ui.input(".inline-chat-form input", "New chat");
  await ui.click(".inline-chat-form button[type=submit]");
  assert.deepEqual(requests, [
    { campaignId: "a", chatId: "chat-a", revision: 7, draft: "draft A" },
    { campaignId: "a", title: "New chat" },
  ]);
  assert.equal(ui.get(composer).value, "");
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
