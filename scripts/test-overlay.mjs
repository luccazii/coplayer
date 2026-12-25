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
    chat_save_draft(args) { payload = args; return save.promise; },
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
