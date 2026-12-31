// helm's opencode TUI plugin (specs/conversation-agents.md §5.1). It runs in the
// TUI's own process, so it sees the pane's HELM_PANE and HELM_SOCKET whatever
// server the TUI talks to: it tells helm which session the pane shows, forwards
// that session's events, and runs helm's commands with the TUI's client.
import net from "node:net";

// The version of the messages exchanged with helm: its connection.rs PROTOCOL.
const PROTOCOL = 2;
const RETRY_MS = [250, 500, 1000, 2000, 5000];
// opencode's shell tool sets it for its commands: a TUI run by one is not the pane's.
const RUN_BY_A_TOOL = "OPENCODE_SESSION_ID";
const HISTORY_PAGE = 200;
// The TUI's input mode while one of its dialogs is open.
const DIALOG_MODE = "modal";
// What helm's feed reads; the rest of the server's traffic stays here.
const FORWARDED = [
  "session.created",
  "session.inbox.enqueued",
  "session.text.",
  "session.tool.input.started",
  "session.tool.called",
  "session.tool.success",
  "session.tool.failed",
  "session.execution.",
  "session.step.ended",
  "session.shell.",
  "session.compaction.started",
  "session.compaction.ended",
  "session.revert.committed",
  "session.renamed",
  "permission.asked",
  "permission.replied",
  "form.created",
  "form.replied",
  "form.cancelled",
];

export default {
  id: "helm",
  setup(ctx) {
    const pane = Number(process.env.HELM_PANE);
    const path = process.env.HELM_SOCKET;
    if (!pane || !path || process.env[RUN_BY_A_TOOL]) return undefined;
    const bridge = new Bridge(ctx, { pane, path });
    return () => bridge.close();
  },
};

function isSupported(ctx) {
  return Boolean(
    ctx.ui?.router?.current &&
      ctx.data?.listen &&
      ctx.data?.session?.family &&
      ctx.data?.session?.root &&
      ctx.data?.session?.status &&
      ctx.data?.session?.form?.reply &&
      ctx.data?.session?.form?.sync &&
      ctx.data?.session?.form?.list &&
      ctx.data?.session?.permission?.sync &&
      ctx.data?.session?.permission?.list &&
      ctx.client?.message?.list &&
      ctx.client?.permission?.reply &&
      ctx.client?.session?.interrupt,
  );
}

// The event's session: a form names it inside.
function sessionOf(details) {
  const data = details.data ?? {};
  return data.sessionID ?? data.form?.sessionID;
}

class Bridge {
  constructor(ctx, { pane, path }) {
    this.ctx = ctx;
    this.path = path;
    this.hello = {
      op: "opencode",
      pane,
      pid: process.pid,
      cwd: process.cwd(),
      version: ctx.app?.version ?? "",
      protocol: PROTOCOL,
    };
    // `undefined` until the route is read; `null` on the home screen.
    this.attached = undefined;
    // `undefined` until the TUI has a model selected.
    this.model = undefined;
    this.dialogOpen = false;
    this.closed = false;
    this.connected = false;
    this.retries = 0;
    // The host's own Solid, which its route is a store of.
    import("solid-js").catch(() => undefined).then((solid) => this.start(solid));
  }

  start(solid) {
    if (this.closed) return;
    this.hello.supported = Boolean(solid?.createRoot && solid.createEffect) && isSupported(this.ctx);
    this.connect();
    if (!this.hello.supported) return;
    this.stopListening = this.ctx.data.listen(({ details }) => this.forward(details));
    solid.createRoot((dispose) => {
      this.stopFollowing = dispose;
      solid.createEffect(() => this.followRoute());
      solid.createEffect(() => this.followModel());
      solid.createEffect(() => this.followDialog());
    });
  }

  close() {
    this.closed = true;
    this.stopFollowing?.();
    this.stopListening?.();
    this.socket?.end();
  }

  connect() {
    const socket = net.createConnection({ path: this.path });
    this.socket = socket;
    let pending = "";
    socket.setEncoding("utf8");
    socket.on("connect", () => {
      this.connected = true;
      this.retries = 0;
      this.send(this.hello);
      if (this.attached !== undefined) this.send({ type: "attach", session: this.attached });
      if (this.model) this.send(this.model);
      if (this.dialogOpen) this.send({ type: "dialog", open: true });
    });
    socket.on("data", (chunk) => {
      pending += chunk;
      let end;
      while ((end = pending.indexOf("\n")) >= 0) {
        const line = pending.slice(0, end);
        pending = pending.slice(end + 1);
        if (line) this.run(JSON.parse(line));
      }
    });
    socket.on("error", () => {});
    socket.on("close", () => {
      this.connected = false;
      if (this.closed) return;
      const delay = RETRY_MS[Math.min(this.retries++, RETRY_MS.length - 1)];
      setTimeout(() => this.connect(), delay);
    });
  }

  send(message) {
    if (this.connected) this.socket.write(JSON.stringify(message) + "\n");
  }

  // Run again by Solid at each navigation. A child session in view is its root's;
  // a plugin's page keeps the session.
  followRoute() {
    const route = this.ctx.ui.router.current();
    let session = this.attached;
    if (route?.type === "session") session = this.ctx.data.session.root(route.sessionID);
    if (route?.type === "home") session = null;
    if (session === this.attached) return;
    this.attached = session;
    this.send({ type: "attach", session });
  }

  // Run again by Solid when another model or effort is selected, and once the
  // catalog that names it is loaded.
  followModel() {
    const selected = this.ctx.ui.model?.current();
    if (!selected) return;
    const catalog = this.ctx.data.location?.model.list() ?? [];
    const listed = catalog.find((model) => model.id === selected.modelID && model.providerID === selected.providerID);
    const model = {
      type: "model",
      name: listed?.name ?? selected.modelID,
      effort: selected.variant,
      window: listed?.limit?.context || undefined,
    };
    if (["name", "effort", "window"].every((key) => model[key] === this.model?.[key])) return;
    this.model = model;
    this.send(model);
  }

  // Run again by Solid when a dialog of the TUI opens or closes.
  followDialog() {
    const open = this.ctx.keymap?.mode?.current() === DIALOG_MODE;
    if (open === this.dialogOpen) return;
    this.dialogOpen = open;
    this.send({ type: "dialog", open });
  }

  // Every TUI receives every event of its server: only the attached session's
  // family — its subagents' child sessions included — reaches helm.
  forward(details) {
    if (!this.attached || !FORWARDED.some((type) => details.type.startsWith(type))) return;
    const family = this.ctx.data.session.family(this.attached);
    const data = details.data ?? {};
    const inFamily = family.includes(sessionOf(details)) || family.includes(data.parentID);
    if (inFamily) this.send({ type: "event", event: details });
  }

  // A command that fails is answered, whatever it was: helm tells the user.
  run(command) {
    this.execute(command).catch((error) => {
      this.send({ type: "failed", op: command.op, wait: command.wait, error: String(error?.message ?? error) });
    });
  }

  async execute(command) {
    const { client, data } = this.ctx;
    switch (command.op) {
      case "history": {
        // Unread, the pane's chat still opens: its earlier messages stay in the terminal.
        const messages = await this.history(command.session).catch(() => null);
        const running = data.session.status(command.session) === "running";
        this.send({ type: "history", session: command.session, messages, running });
        return this.sendOpenWaits(command.session);
      }
      case "permission.reply":
        return client.permission.reply({ sessionID: command.session, requestID: command.id, decision: command.reply, message: command.message });
      case "form.reply":
        return data.session.form.reply({ sessionID: command.session, formID: command.id, answer: command.answer });
      // The session helm's chat showed, wherever the TUI went since; none on the home screen.
      case "interrupt":
        return command.session && client.session.interrupt({ sessionID: command.session });
    }
  }

  // What the session's family waited on before helm listened, as its events told it.
  async sendOpenWaits(session) {
    const { family, permission, form } = this.ctx.data.session;
    const sessions = family(session);
    await Promise.all(sessions.flatMap((id) => [permission.sync(id), form.sync(id)]));
    if (this.attached !== session) return;
    for (const id of sessions) {
      for (const asked of permission.list(id) ?? []) this.send({ type: "event", event: { type: "permission.asked", data: asked } });
      for (const created of form.list(id) ?? []) this.send({ type: "event", event: { type: "form.created", data: { form: created } } });
    }
  }

  async history(sessionID) {
    const messages = [];
    let cursor;
    do {
      const page = await this.ctx.client.message.list({ sessionID, order: "asc", limit: HISTORY_PAGE, cursor });
      const data = page?.data ?? [];
      messages.push(...data);
      cursor = data.length === HISTORY_PAGE ? page.cursor?.next : undefined;
    } while (cursor);
    return messages;
  }
}
