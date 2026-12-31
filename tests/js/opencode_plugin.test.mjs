import { test } from "node:test";
import assert from "node:assert/strict";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import fs from "node:fs";
import { registerHooks } from "node:module";
import plugin from "../../src/conversation/opencode/tui.js";

// The host's Solid: an effect runs once, then again when the test navigates.
const SOLID = `export const effects = new Set();
export const createRoot = (run) => run(() => effects.clear());
export const createEffect = (effect) => { effects.add(effect); effect(); };`;
registerHooks({
  resolve: (specifier, context, next) =>
    specifier === "solid-js" ? { url: `data:text/javascript,${encodeURIComponent(SOLID)}`, shortCircuit: true } : next(specifier, context),
});
const { effects } = await import("solid-js");

function navigate(ctx, route) {
  ctx.route = route;
  for (const effect of effects) effect();
}

const PANE = 5;

// helm's control socket: what the plugin sends, line by line, and a way to command it.
async function fakeHelm() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "helm-oc-"));
  const socketPath = path.join(dir, "helm.sock");
  const received = [];
  const log = [];
  const waiters = [];
  let peer;
  const server = net.createServer((socket) => {
    peer = socket;
    let pending = "";
    socket.setEncoding("utf8");
    socket.on("data", (chunk) => {
      pending += chunk;
      let end;
      while ((end = pending.indexOf("\n")) >= 0) {
        received.push(JSON.parse(pending.slice(0, end)));
        log.push(received.at(-1));
        pending = pending.slice(end + 1);
        for (const waiter of waiters.splice(0)) waiter();
      }
    });
  });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  const next = async (matches) => {
    for (;;) {
      const index = received.findIndex(matches);
      if (index >= 0) return received.splice(index, 1)[0];
      await new Promise((resolve) => waiters.push(resolve));
    }
  };
  return {
    socketPath,
    next,
    received,
    log,
    command: (command) => peer.write(JSON.stringify(command) + "\n"),
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

// A TUI's plugin context: a route to move, events to emit, a client that records its calls.
function fakeContext() {
  const calls = [];
  const listeners = [];
  const family = { ses_A: ["ses_A", "ses_A_child"], ses_B: ["ses_B"] };
  // What the server still waits on, known to the TUI once synced.
  const synced = new Set();
  const ctx = {
    status: "running",
    permissions: {},
    forms: {},
    route: { type: "home" },
    app: { version: "2.6.6" },
    calls,
    emit: (details) => listeners.forEach((listener) => listener({ details })),
    ui: { router: { current: () => ctx.route } },
    data: {
      listen: (listener) => {
        listeners.push(listener);
        return () => listeners.splice(listeners.indexOf(listener), 1);
      },
      session: {
        status: () => ctx.status,
        root: (id) => (id === "ses_A_child" ? "ses_A" : id),
        family: (id) => family[id] ?? [id],
        permission: { sync: async (id) => void synced.add(id), list: (id) => (synced.has(id) ? ctx.permissions[id] : undefined) },
        form: {
          reply: async (input) => calls.push(["form.reply", input]),
          sync: async (id) => void synced.add(id),
          list: (id) => (synced.has(id) ? ctx.forms[id] : undefined),
        },
      },
    },
    client: {
      message: {
        list: async (input) => {
          calls.push(["message.list", input]);
          return { data: [{ id: "msg_1", type: "user", text: "hi" }], cursor: { next: "more" } };
        },
      },
      permission: {
        reply: async (input) => {
          calls.push(["permission.reply", input]);
          if (input.requestID === "per_gone") throw new Error("PermissionNotFoundError");
        },
      },
      session: {
        interrupt: async (input) => {
          calls.push(["interrupt", input]);
          if (ctx.offline) throw new Error("Server offline");
        },
      },
    },
  };
  return ctx;
}

async function started(ctx) {
  const helm = await fakeHelm();
  process.env.HELM_PANE = String(PANE);
  process.env.HELM_SOCKET = helm.socketPath;
  const cleanup = plugin.setup(ctx);
  return { helm, cleanup };
}

test("outside helm, or run by an opencode tool, the plugin does nothing", () => {
  delete process.env.HELM_PANE;
  delete process.env.HELM_SOCKET;
  assert.equal(plugin.setup(fakeContext()), undefined);
  process.env.HELM_PANE = String(PANE);
  process.env.HELM_SOCKET = "/nowhere/helm.sock";
  process.env.OPENCODE_SESSION_ID = "ses_outer";
  assert.equal(plugin.setup(fakeContext()), undefined);
  delete process.env.OPENCODE_SESSION_ID;
});

test("it says hello, then the session on screen, a child as its root", async () => {
  const ctx = fakeContext();
  const { helm, cleanup } = await started(ctx);

  const hello = await helm.next((m) => m.op === "opencode");
  assert.deepEqual(hello, {
    op: "opencode",
    pane: PANE,
    pid: process.pid,
    cwd: process.cwd(),
    version: "2.6.6",
    supported: true,
    protocol: 2,
  });
  assert.deepEqual(await helm.next((m) => m.type === "attach"), { type: "attach", session: null });
  navigate(ctx, { type: "session", sessionID: "ses_A_child" });
  assert.deepEqual(await helm.next((m) => m.type === "attach"), { type: "attach", session: "ses_A" });

  cleanup();
  await helm.close();
});

test("it tells the model selected, named once the catalog is loaded, and each change", async () => {
  const ctx = fakeContext();
  let catalog;
  ctx.selected = { providerID: "openai", modelID: "gpt-6.3-astra", variant: "medium" };
  ctx.ui.model = { current: () => ctx.selected };
  ctx.data.location = { model: { list: () => catalog } };
  const { helm, cleanup } = await started(ctx);
  const isModel = (m) => m.type === "model";

  assert.equal((await helm.next(isModel)).name, "gpt-6.3-astra");
  catalog = [{ id: "gpt-6.3-astra", providerID: "openai", name: "GPT-6.3 Astra", limit: { context: 400000 } }];
  navigate(ctx, ctx.route);
  assert.deepEqual(await helm.next(isModel), { type: "model", name: "GPT-6.3 Astra", effort: "medium", window: 400000 });
  ctx.selected = { ...ctx.selected, variant: "high" };
  navigate(ctx, ctx.route);
  assert.equal((await helm.next(isModel)).effort, "high");

  cleanup();
  await helm.close();
});

test("it tells a dialog of the TUI open, then closed", async () => {
  const ctx = fakeContext();
  let mode = "base";
  ctx.keymap = { mode: { current: () => mode } };
  const { helm, cleanup } = await started(ctx);
  const isDialog = (m) => m.type === "dialog";
  await helm.next((m) => m.type === "attach");

  mode = "modal";
  navigate(ctx, ctx.route);
  assert.equal((await helm.next(isDialog)).open, true);
  mode = "base";
  navigate(ctx, ctx.route);
  assert.equal((await helm.next(isDialog)).open, false);

  cleanup();
  await helm.close();
});

test("only the attached session's family reaches helm", async () => {
  const ctx = fakeContext();
  ctx.route = { type: "session", sessionID: "ses_A" };
  const { helm, cleanup } = await started(ctx);
  await helm.next((m) => m.type === "attach");

  ctx.emit({ type: "session.text.delta", data: { sessionID: "ses_B", delta: "other" } });
  ctx.emit({ type: "session.reasoning.delta", data: { sessionID: "ses_A", delta: "thinking" } });
  ctx.emit({ type: "form.created", data: { form: { id: "frm_1", sessionID: "ses_A_child" } } });
  ctx.emit({ type: "session.text.delta", data: { sessionID: "ses_A", delta: "mine" } });

  const first = await helm.next((m) => m.type === "event");
  const second = await helm.next((m) => m.type === "event");
  assert.equal(first.event.type, "form.created");
  assert.equal(second.event.data.delta, "mine");
  assert.equal(helm.received.filter((m) => m.type === "event").length, 0);

  cleanup();
  await helm.close();
});

test("helm's commands run on the TUI's client, on the session they name; a refused reply names its wait", async () => {
  const ctx = fakeContext();
  ctx.route = { type: "session", sessionID: "ses_A" };
  const { helm, cleanup } = await started(ctx);
  await helm.next((m) => m.type === "attach");

  helm.command({ op: "history", session: "ses_A" });
  const history = await helm.next((m) => m.type === "history");
  helm.command({ op: "permission.reply", wait: 3, session: "ses_A", id: "per_1", reply: "reject", message: "no" });
  helm.command({ op: "permission.reply", wait: 4, session: "ses_A", id: "per_gone", reply: "once" });
  const failed = await helm.next((m) => m.type === "failed");
  helm.command({ op: "form.reply", wait: 5, session: "ses_A", id: "frm_1", answer: { q0: "Teal" } });
  navigate(ctx, { type: "session", sessionID: "ses_B" });
  await helm.next((m) => m.type === "attach");
  helm.command({ op: "interrupt", session: "ses_A" });
  while (ctx.calls.length < 5) await new Promise((resolve) => setTimeout(resolve, 5));

  assert.deepEqual(history, { type: "history", session: "ses_A", messages: [{ id: "msg_1", type: "user", text: "hi" }], running: true });
  assert.deepEqual(failed, { type: "failed", op: "permission.reply", wait: 4, error: "PermissionNotFoundError" });
  assert.deepEqual(ctx.calls.slice(1), [
    ["permission.reply", { sessionID: "ses_A", requestID: "per_1", decision: "reject", message: "no" }],
    ["permission.reply", { sessionID: "ses_A", requestID: "per_gone", decision: "once", message: undefined }],
    ["form.reply", { sessionID: "ses_A", formID: "frm_1", answer: { q0: "Teal" } }],
    ["interrupt", { sessionID: "ses_A" }],
  ]);

  cleanup();
  await helm.close();
});

test("a stop the TUI could not run is answered", async () => {
  const ctx = fakeContext();
  ctx.route = { type: "session", sessionID: "ses_A" };
  ctx.offline = true;
  const { helm, cleanup } = await started(ctx);
  await helm.next((m) => m.type === "attach");

  helm.command({ op: "interrupt", session: "ses_A" });

  assert.deepEqual(await helm.next((m) => m.type === "failed"), { type: "failed", op: "interrupt", error: "Server offline" });
  cleanup();
  await helm.close();
});

test("what the session's family already waits on follows its history", async () => {
  const ctx = fakeContext();
  ctx.route = { type: "session", sessionID: "ses_A" };
  ctx.permissions.ses_A_child = [{ id: "per_1", sessionID: "ses_A_child", action: "shell" }];
  ctx.forms.ses_A = [{ id: "frm_1", sessionID: "ses_A" }];
  ctx.permissions.ses_B = [{ id: "per_2", sessionID: "ses_B", action: "shell" }];
  const { helm, cleanup } = await started(ctx);
  await helm.next((m) => m.type === "attach");

  helm.command({ op: "history", session: "ses_A" });
  await helm.next((m) => m.type === "event" && m.event.type === "permission.asked");

  assert.deepEqual(
    helm.log.filter((m) => m.type === "history" || m.type === "event").map((m) => m.event ?? m.type),
    [
      "history",
      { type: "form.created", data: { form: ctx.forms.ses_A[0] } },
      { type: "permission.asked", data: ctx.permissions.ses_A_child[0] },
    ],
  );
  cleanup();
  await helm.close();
});

test("a history the TUI cannot read is sent as unread", async () => {
  const ctx = fakeContext();
  ctx.client.message.list = async () => {
    throw new Error("ECONNRESET");
  };
  ctx.route = { type: "session", sessionID: "ses_A" };
  const { helm, cleanup } = await started(ctx);
  await helm.next((m) => m.type === "attach");

  helm.command({ op: "history", session: "ses_A" });

  assert.deepEqual(await helm.next((m) => m.type === "history"), { type: "history", session: "ses_A", messages: null, running: true });
  cleanup();
  await helm.close();
});

test("a TUI without the plugin API it needs says so", async () => {
  const ctx = fakeContext();
  delete ctx.data.listen;
  const { helm, cleanup } = await started(ctx);

  const hello = await helm.next((m) => m.op === "opencode");

  assert.equal(hello.supported, false);
  cleanup();
  await helm.close();
});
