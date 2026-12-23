// Phone page of helm (specs/remote.md §7): agents list, terminal mirror, chat (specs/conversation.md §8), composer,
// launch and projects sheets, files.
"use strict";

const HISTORY_PAGE = 200;
const LAUNCH_ROUTE = "#/new";
const PROJECTS_ROUTE = "#/projects";
const PANE_ROUTE = /^#\/pane\/(\d+)(?:\/(files|file|grant)\/([^?]*))?(?:\?line=(\d+))?$/;
const CHAT_ROUTE = /^#\/pane\/(\d+)\/chat$/;
const OPEN_CHAT_KEY = "helm.openChat";
const THEME_KEY = "helm.theme";
const FONT_MIN = 3;
const FONT_MAX = 20;
const READING_FONT_MIN = 7;
const RESIZE_DEBOUNCE_MS = 250;
const GRID_PADDING_X = 16;
const GRID_PADDING_BOTTOM = 8;
const LINE_HEIGHT = 1.25;
const PAN_GUARD_MS = 150;
const REPEAT_DELAY_MS = 400;
const REPEAT_EVERY_MS = 60;
const CHOICE_KEY = "helm.launch";
// The terminal view is hidden behind the sheet, so the launch size is estimated; the
// watch that follows claims the real one.
const CELL_WIDTH_EM = 0.6;
const DOCK_ESTIMATE_PX = 160;
const TEXT_PREVIEW_BYTES = 256 * 1024;
const UPLOAD_MAX_BYTES = 50 * 1024 * 1024;
const UPLOAD_DONE_MS = 2000;
const TAP_SLOP_PX = 10;
const TAP_MAX_MS = 300;
const CHAT_HISTORY_PAGE = 50;
const SHOWN_TOOLS = 3;
const PINNED_SLOP_PX = 24;
const JUMP_AFTER_PX = 160;
const HISTORY_EDGE_PX = 40;
const ANSWER_BUSY_MS = 3000;
const COPIED_MS = 1500;
const TOAST_MS = 4000;
const LIGHTBOX_MAX_SCALE = 5;
const VIEWS = ["agents-view", "terminal-view", "files-view", "file-view", "unpaired-view"];
const LINK_LABELS = {
  lost: "Reconnecting…",
  relay: "Relay out of reach",
  mac: "Mac out of reach — helm is closed, asleep or offline",
  busy: "Too many connections to this Mac — close another tab",
};
const UNPAIRED_TEXTS = {
  unpaired: ["This phone isn't paired", "On your Mac, run Open on phone in helm and scan the code."],
  revoked: ["This phone is no longer paired", "Scan the code again: on your Mac, run Open on phone in helm."],
  expired: ["This code no longer works", "On your Mac, run Open on phone in helm and scan the new code."],
};
const FILE_GONE = "This file is not available — the agent has exited, the file is gone or the Mac is out of reach.";

const $ = (id) => document.getElementById(id);
const link = HelmLink.open();
// Its assets loaded, the relay's page drops `<base>`: hash routes resolve against the page's own URL.
document.querySelector("base")?.remove();

const state = {
  agents: [],
  watched: null,
  // How the watched pane shows: "terminal" (its mirror) or "chat" (its conversation).
  view: "terminal",
  writable: false,
  // Full-screen TUI (Claude Code): it scrolls its own view, a swipe goes to it.
  appScrolls: false,
  historyFirst: 0,
  historyDone: false,
  historyLoading: false,
  cols: 0,
  // The font the user reads at: it sets the phone's screen size in cells.
  fontPx: 12,
  // The font on screen: smaller while the Mac holds a wider size.
  displayPx: 12,
  viewportWidth: 0,
  resizeTimer: 0,
  // The mirror follows new output while the user has not scrolled away from the bottom.
  pinned: true,
  // Markup of each painted screen line, so a frame only replaces the lines that changed.
  screenLines: [],
  // The latest frame received while the user selects text: painting it would drop the selection.
  heldFrame: null,
  targets: { entries: [], agents: [] },
  // Every project of the Mac, hidden ones included.
  projects: [],
  // Last entry id and agent name picked on this phone.
  choice: loadChoice(),
  launching: false,
  launchLabel: null,
  // Panes this phone launched, labelled until the agents list names them.
  launchedLabels: new Map(),
  // The panes shown, as the Mac names them: one whose agent exited is no longer listed.
  paneLabels: new Map(),
  // Panes the Mac said have no conversation to show, by id: the reason.
  chatUnavailable: new Map(),
  chat: freshChat(),
  // The file the viewer is loading through the relay, then the one its Share button sends.
  fileLoad: null,
  sharedFile: null,
};

// What the phone holds of the followed conversation.
function freshChat() {
  return {
    // `chat` or `terminal_only`, null until the Mac says.
    available: null,
    commands: [],
    // What `/resume` offers: `{title, meta, command}`.
    sessions: [],
    // What the model and effort menus offer: `{label, description, command}`.
    models: [],
    efforts: [],
    // The session's agent as the chat names it, as its maker does, and what the chat says once it left.
    agent: "Claude",
    product: "Claude Code",
    notRunning: "",
    reconnecting: "",
    // An agent is in the pane's foreground: the Mac types what the phone sends.
    running: false,
    ended: false,
    // Indices of the first and last entries held: the feed is one contiguous range.
    first: null,
    last: null,
    historyLoading: false,
    pinned: true,
    // Where the feed last scrolled itself: only a scroll above it is the user's.
    autoScrollTop: 0,
    prompt: null,
    working: false,
    // The prompt Claude Code suggests for the next turn, null when none.
    suggestion: null,
    // What the session's status line shows, null while unknown.
    status: null,
    // What still runs in the session's background, null while unknown.
    background: null,
    stripOpen: false,
    // The messages Claude Code holds until it is ready, oldest first.
    queued: [],
    // The request whose sheet the user hid: a new prompt shows again.
    sheetHiddenFor: null,
    answering: 0,
    // The questions' answers so far, by question text.
    picked: new Map(),
    freeAnswers: new Map(),
    // The button whose note is being written.
    noting: null,
    thumbGrants: new Map(),
    thumbsAsked: new Set(),
    // Through the relay, each image of the feed as a promised object URL, by file.
    images: new Map(),
    // Tool runs unfolded, by the index of their first row.
    unfolded: new Set(),
  };
}

function loadChoice() {
  try {
    return JSON.parse(localStorage.getItem(CHOICE_KEY)) || {};
  } catch (_) {
    return {};
  }
}

function saveChoice() {
  try {
    localStorage.setItem(CHOICE_KEY, JSON.stringify(state.choice));
  } catch (_) { /* private browsing: the choice is not remembered */ }
}

function showView(shown) {
  for (const id of VIEWS) $(id).hidden = id !== shown;
}

function mirrorIsShown() {
  return !$("terminal-view").hidden && state.view === "terminal";
}

function followsChat(id) {
  return state.watched === id && state.view === "chat";
}

function escapeHtml(text) {
  return text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
}

// Link to the Mac (link.js): the LAN's WebSocket or the relay's channel.

function linked() {
  $("link").hidden = true;
  if (state.watched !== null && state.view === "chat") followChat();
  else if (state.watched !== null && mirrorIsShown()) send({ type: "watch", id: state.watched, ...phoneSize() });
}

function lose(reason) {
  $("link").textContent = LINK_LABELS[reason];
  $("link").hidden = false;
  if (state.launching) launchFailed("The connection to the Mac dropped — try again.");
}

function receiveAgents(agents) {
  state.agents = agents;
  for (const agent of agents) state.launchedLabels.delete(agent.id);
  renderAgents();
  renderPill();
}

function send(message) {
  return link.send(message);
}

function receive(message) {
  switch (message.type) {
    case "theme": applyTheme(message); saveTheme(message); break;
    case "agents": receiveAgents(message.agents); break;
    case "screen": if (message.id === state.watched && mirrorIsShown()) renderScreen(message); break;
    case "history": if (message.id === state.watched) prependHistory(message); break;
    case "ended": if (message.id === state.watched) endWatched(); break;
    case "targets": receiveTargets(message); break;
    case "projects": receiveProjects(message.projects); break;
    case "launched": launched(message.id); break;
    case "pane": state.paneLabels.set(message.id, message); renderPill(); break;
    case "launch_failed": launchFailed(message.message); break;
    case "link": if (message.id === state.watched && !$("terminal-view").hidden) openLink(message); break;
    case "chat_meta": if (followsChat(message.id)) receiveChatMeta(message); break;
    case "chat_entries": if (followsChat(message.id)) placeEntries(message.entries); break;
    case "chat_reset": if (followsChat(message.id)) clearFeed(); break;
    case "sessions": if (followsChat(message.id)) openSessions(message.sessions); break;
    case "show_terminal": if (followsChat(message.id)) showViewOnce("terminal"); break;
    case "session_started": if (message.id === state.watched) meetSession(); break;
    case "chat_prompt": if (followsChat(message.id)) receivePrompt(message); break;
    case "chat_activity": if (followsChat(message.id)) receiveActivity(message); break;
    case "chat_suggestion": if (followsChat(message.id)) receiveSuggestion(message.text); break;
    case "chat_status": if (followsChat(message.id)) receiveStatus(message.status); break;
    case "chat_background": if (followsChat(message.id)) receiveBackground(message); break;
    case "chat_queued": if (followsChat(message.id)) receiveQueued(message.messages); break;
    case "choose_failed": if (followsChat(message.id)) chooseFailed(message.reason); break;
    case "chat_thumb": if (followsChat(message.id)) grantThumb(String(message.link), message.grant); break;
  }
}

// Theme: helm's own, sent on connect and whenever the Mac switches it.

function applyTheme(theme) {
  const root = document.documentElement;
  root.dataset.theme = theme.dark ? "dark" : "light";
  for (const [name, color] of Object.entries(theme.tokens)) root.style.setProperty(`--${name}`, color);
  $("theme-color").content = theme.tokens.sidebar;
}

function saveTheme(theme) {
  try {
    localStorage.setItem(THEME_KEY, JSON.stringify(theme));
  } catch (_) { /* private browsing: the next visit paints with the default */ }
}

// The LAN server inlines helm's theme on <html>; the relay's page paints with the one cached last.
function applyCachedTheme() {
  if (document.documentElement.dataset.theme) return;
  try {
    const theme = JSON.parse(localStorage.getItem(THEME_KEY));
    if (theme) applyTheme(theme);
  } catch (_) { /* nothing cached */ }
}

// Agents list

const STATE_LABELS = { working: "Working", done: "Done", idle: "Idle" };

function icon(name) {
  return `<svg class="icon"><use href="#i-${name}"/></svg>`;
}

// The logo of the agent the chat runs: `i-agent-<its name>`.
function agentMark() {
  const name = state.chat.agent.toLowerCase();
  return `<svg class="agent-mark ${name}" aria-hidden="true"><use href="#i-agent-${name}"/></svg>`;
}

function stateTile(kind) {
  const glyph = kind === "done" ? icon("check") : `<span class="badge ${kind}"></span>`;
  return `<span class="tile ${kind}" role="img" aria-label="${STATE_LABELS[kind]}">${glyph}</span>`;
}

function agentRow(agent) {
  return `<button class="agent ${agent.badge}" type="button" data-id="${agent.id}">
    ${stateTile(agent.badge)}
    <span class="who"><span class="recap">${escapeHtml(agent.recap)}</span>
    <span class="branch">${escapeHtml(agent.branch || agent.tab)}</span></span></button>`;
}

function byProject(items) {
  const groups = new Map();
  for (const item of items) {
    if (!groups.has(item.project)) groups.set(item.project, []);
    groups.get(item.project).push(item);
  }
  return groups;
}

function renderAgents() {
  const list = $("agents");
  if (state.agents.length === 0) {
    list.innerHTML = `<div class="empty">${icon("terminal")}<p class="empty-title">No agent running</p>
      <p>Start Claude Code or Codex in a helm terminal: it shows up here.</p></div>`;
    return;
  }
  let html = "";
  for (const [project, agents] of byProject(state.agents)) {
    html += `<section class="project lane-${agents[0].lane}">
      <h2 class="project-name">${escapeHtml(project)}</h2>${agents.map(agentRow).join("")}</section>`;
  }
  list.innerHTML = html;
}

// Terminal mirror

function openMirror(id) {
  state.watched = id;
  state.view = "terminal";
  // Unknown until the first frame.
  state.writable = null;
  state.cols = 0;
  resetHistory();
  $("screen").innerHTML = "";
  state.screenLines = [];
  state.heldFrame = null;
  $("notice").hidden = true;
  showView("terminal-view");
  showPaneMode();
  renderPill();
  const starting = state.launchedLabels.get(id);
  if (starting) showNotice(`Starting ${starting.tab}…`);
  send({ type: "watch", id, ...phoneSize() });
}

function closeMirror() {
  if (state.watched !== null) send({ type: "unwatch" });
  state.watched = null;
  $("uploads").replaceChildren();
  toggleCommands(false);
  $("slash").hidden = true;
  showView("agents-view");
}

function endWatched() {
  if (state.view === "chat") endChat();
  else endMirror();
}

function endMirror() {
  state.writable = false;
  showNotice("The terminal was closed on the Mac.");
  setDockWritable(false);
}

// The pane view has no header: a floating pill names the agent and opens the agents menu.
function renderPill() {
  if (state.watched === null) return;
  const agent = state.agents.find((a) => a.id === state.watched)
    || state.launchedLabels.get(state.watched)
    || state.paneLabels.get(state.watched);
  const place = agent ? [agent.project, agent.branch || agent.tab] : ["", ""];
  [$("pill-name").textContent, $("pill-branch").textContent] = place;
  $("empty-place").textContent = place.filter(Boolean).join(" · ");
  $("pill-badge").className = `badge ${agent?.badge || "idle"}`;
  if (!$("pane-menu").hidden) renderPaneAgents();
}

function renderPaneAgents() {
  let html = "";
  for (const [project, agents] of byProject(state.agents)) {
    html += `<h2 class="pane-project">${escapeHtml(project)}</h2>${agents.map(paneAgentRow).join("")}`;
  }
  $("pane-agents").innerHTML = html;
}

function paneAgentRow(agent) {
  const current = agent.id === state.watched;
  return `<button class="pane-agent" type="button" data-id="${agent.id}"${current ? ` aria-current="true"` : ""}>
    <span class="badge ${agent.badge}"></span>
    <span class="pane-who"><span class="pane-line"><span class="pane-branch">${escapeHtml(agent.branch || agent.tab)}</span>${lineStats(agent)}</span>
    <span class="pane-recap">${escapeHtml(agent.recap)}</span></span>
    ${current ? icon("check") : ""}</button>`;
}

function lineStats(agent) {
  if (!agent.additions && !agent.deletions) return "";
  return `<span class="pane-stats"><span class="added">+${agent.additions}</span><span class="deleted">−${agent.deletions}</span></span>`;
}

function togglePaneMenu(open) {
  $("pane-menu").hidden = !open;
  $("pill-open").setAttribute("aria-expanded", String(open));
  if (open) {
    renderPaneAgents();
    $("open-chat").checked = opensInChat();
  }
}

function toggleCloseMenu(open) {
  $("close-menu").hidden = !open;
  $("close-agent").setAttribute("aria-expanded", String(open));
  if (open) $("close-detail").textContent = closeDetail();
}

function closeDetail() {
  const agent = state.agents.find((a) => a.id === state.watched);
  return agent?.badge === "working"
    ? "It is still working: closing stops it and closes its pane on the Mac."
    : "Its pane closes on the Mac.";
}

function closeAgent() {
  toggleCloseMenu(false);
  if (!send({ type: "close", id: state.watched })) return showToast("Not connected to the Mac");
  goBack();
  showToast("Agent closed");
}

// In place of the current entry: back still leads to the agents list.
function switchAgent(id) {
  togglePaneMenu(false);
  if (id === state.watched) return;
  history.replaceState(history.state, "", openingRoute(id));
  route();
}

// One class per look of a run, its rule added to app.css: the relay's CSP refuses inline styles.
const runClasses = new Map();
const runSheet = document.querySelector('link[rel="stylesheet"]').sheet;

function runClass(run) {
  const style = `color:${run.fg};background:${run.bg}` +
    (run.bold ? ";font-weight:600" : "") +
    (run.italic ? ";font-style:italic" : "") +
    (run.underline ? ";text-decoration:underline" : "");
  if (!runClasses.has(style)) {
    const name = `run-${runClasses.size}`;
    runSheet.insertRule(`.${name}{${style}}`, runSheet.cssRules.length);
    runClasses.set(style, name);
  }
  return runClasses.get(style);
}

function lineHtml(runs, cursorCol) {
  let html = "";
  let col = 0;
  for (const run of runs) {
    html += `<span class="${runClass(run)}">${escapeHtml(run.t)}</span>`;
    col += [...run.t].length;
  }
  if (cursorCol !== null && cursorCol >= col) {
    html += " ".repeat(cursorCol - col) + `<span class="cursor"> </span>`;
  }
  return `<div>${html}</div>`;
}

function isAtBottom(scroller) {
  return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 24;
}

function selectsScreenText() {
  const selection = document.getSelection();
  return !selection.isCollapsed && $("scroller").contains(selection.anchorNode);
}

// A replaced line drops the selection on it, and a long press that began there.
function paintLines(lines) {
  const screen = $("screen");
  lines.forEach((line, index) => {
    if (state.screenLines[index] === line) return;
    const node = screen.children[index];
    if (node) node.outerHTML = line;
    else screen.insertAdjacentHTML("beforeend", line);
  });
  while (screen.children.length > lines.length) screen.lastElementChild.remove();
  state.screenLines = lines;
}

function renderScreen(frame) {
  if (selectsScreenText()) {
    state.heldFrame = frame;
    return;
  }
  const scroller = $("scroller");
  const stick = isAtBottom(scroller);
  if (frame.cols !== state.cols) {
    state.cols = frame.cols;
    fitDisplay();
  }
  state.appScrolls = frame.app_scrolls;
  scroller.classList.toggle("app-scrolls", frame.app_scrolls);
  scroller.style.setProperty("--term-bg", frame.bg);
  scroller.style.setProperty("--term-fg", frame.fg);
  const cursor = frame.cursor;
  paintLines(frame.lines.map((runs, line) => lineHtml(runs, cursor && cursor[0] === line ? cursor[1] : null)));
  if (state.writable !== frame.writable) {
    state.writable = frame.writable;
    setDockWritable(frame.writable);
    if (frame.writable) $("notice").hidden = true;
    else if (!state.launchedLabels.has(state.watched)) showNotice("The agent has exited — read only.");
  }
  if (stick) {
    scroller.scrollTop = scroller.scrollHeight;
    resetHistory();
  }
}

function resetHistory() {
  state.historyFirst = 0;
  state.historyDone = false;
  state.historyLoading = false;
  $("history").innerHTML = "";
}

function requestHistory() {
  if (state.watched === null || state.historyDone || state.historyLoading) return;
  state.historyLoading = true;
  send({ type: "history", id: state.watched, before: state.historyFirst, count: HISTORY_PAGE });
}

function prependHistory(page) {
  state.historyLoading = false;
  if (page.lines.length === 0) {
    state.historyDone = true;
    return;
  }
  const scroller = $("scroller");
  const before = scroller.scrollHeight;
  $("history").insertAdjacentHTML("afterbegin", page.lines.map((runs) => lineHtml(runs, null)).join(""));
  scroller.scrollTop += scroller.scrollHeight - before;
  state.historyFirst = page.first;
}

function showNotice(text) {
  $("notice").textContent = text;
  $("notice").hidden = false;
}

function setDockWritable(writable) {
  document.querySelector(".dock").classList.toggle("read-only", !writable);
  $("prompt").disabled = !writable;
  $("attach").disabled = !writable;
}

function applyFont(fontPx) {
  state.displayPx = Math.min(FONT_MAX, Math.max(FONT_MIN, fontPx));
  document.documentElement.style.setProperty("--term-font", `${state.displayPx}px`);
}

function charWidthEm() {
  const probe = document.createElement("span");
  probe.style.fontSize = "100px";
  probe.textContent = "0".repeat(100);
  $("screen").appendChild(probe);
  const width = probe.getBoundingClientRect().width / 10000;
  probe.remove();
  return width;
}

// The screen the phone offers at the reading font. Rows ignore the iOS keyboard:
// opening it must not resize the agent.
function phoneSize() {
  const scroller = $("scroller");
  const viewport = window.visualViewport;
  const keyboard = viewport ? Math.max(0, window.innerHeight - viewport.height) : 0;
  const width = scroller.clientWidth - GRID_PADDING_X;
  const height = scroller.clientHeight + keyboard - GRID_PADDING_BOTTOM;
  return {
    cols: Math.floor(width / (state.fontPx * charWidthEm())),
    rows: Math.floor(height / (state.fontPx * LINE_HEIGHT)),
  };
}

function requestResize() {
  clearTimeout(state.resizeTimer);
  state.resizeTimer = setTimeout(() => {
    if (state.watched !== null && mirrorIsShown()) send({ type: "resize", id: state.watched, ...phoneSize() });
  }, RESIZE_DEBOUNCE_MS);
}

// A frame wider than the phone (the Mac took the size back) shows fitted to the width.
function fitDisplay() {
  if (state.cols === 0) return;
  const fitted = ($("scroller").clientWidth - GRID_PADDING_X) / (state.cols * charWidthEm());
  applyFont(Math.min(state.fontPx, fitted));
}

// Zooming keeps the content point under `anchor` (scroller coordinates) in place;
// once it settles, the agent is asked for the screen that fits at the new font.
function zoomTo(fontPx, anchor) {
  const scroller = $("scroller");
  const before = state.displayPx;
  state.fontPx = Math.min(FONT_MAX, Math.max(READING_FONT_MIN, fontPx));
  applyFont(state.fontPx);
  const ratio = state.displayPx / before;
  scroller.scrollLeft = (scroller.scrollLeft + anchor.x) * ratio - anchor.x;
  scroller.scrollTop = (scroller.scrollTop + anchor.y) * ratio - anchor.y;
}

const pinch = { distance: 0, fontPx: 0 };

function touchDistance(touches) {
  return Math.hypot(touches[0].clientX - touches[1].clientX, touches[0].clientY - touches[1].clientY);
}

function touchMidpoint(touches) {
  const rect = $("scroller").getBoundingClientRect();
  return {
    x: (touches[0].clientX + touches[1].clientX) / 2 - rect.left,
    y: (touches[0].clientY + touches[1].clientY) / 2 - rect.top,
  };
}

function startPinch(event) {
  if (event.touches.length !== 2) return;
  pinch.distance = touchDistance(event.touches);
  pinch.fontPx = state.displayPx;
}

function movePinch(event) {
  if (event.touches.length !== 2 || pinch.distance === 0) return;
  event.preventDefault();
  zoomTo(pinch.fontPx * touchDistance(event.touches) / pinch.distance, touchMidpoint(event.touches));
}

function endPinch(event) {
  if (event.touches.length >= 2 || pinch.distance === 0) return;
  pinch.distance = 0;
  requestResize();
}

// A full-screen TUI takes every swipe as the wheel: its screen has nothing to scroll
// locally. Released while moving, that scroll glides on and slows down like a native
// one. Elsewhere, a swipe past the top requests the history above the screen.
const GLIDE_DECAY_PER_MS = 0.998;
const GLIDE_MIN_SPEED = 0.03;
const GLIDE_MAX_PAUSE_MS = 80;
const swipe = { id: null, y: 0, time: 0, pending: 0, speed: 0, cell: null, toApp: false, glide: 0 };

function startSwipe(event) {
  if (event.touches.length !== 1) return;
  cancelAnimationFrame(swipe.glide);
  swipe.id = event.touches[0].identifier;
  swipe.y = event.touches[0].clientY;
  swipe.time = event.timeStamp;
  swipe.pending = 0;
  swipe.speed = 0;
  swipe.toApp = false;
}

function scrollApp(dy) {
  const lineHeight = state.displayPx * LINE_HEIGHT;
  swipe.pending += dy;
  const lines = Math.trunc(swipe.pending / lineHeight);
  if (lines === 0) return;
  swipe.pending -= lines * lineHeight;
  send({ type: "scroll", id: state.watched, lines, ...swipe.cell });
}

function glide(event) {
  if (event.touches.length !== 0 || !swipe.toApp) return;
  swipe.toApp = false;
  if (event.timeStamp - swipe.time > GLIDE_MAX_PAUSE_MS) return;
  let last = performance.now();
  const step = (now) => {
    const elapsed = now - last;
    last = now;
    swipe.speed *= GLIDE_DECAY_PER_MS ** elapsed;
    if (Math.abs(swipe.speed) < GLIDE_MIN_SPEED || state.watched === null || !state.writable) return;
    scrollApp(swipe.speed * elapsed);
    swipe.glide = requestAnimationFrame(step);
  };
  swipe.glide = requestAnimationFrame(step);
}

// Grid coordinates: the scrollback sits right above the screen, its lines negative.
function gridCell(touch) {
  const rect = $("screen").getBoundingClientRect();
  return {
    line: Math.floor((touch.clientY - rect.top) / (state.displayPx * LINE_HEIGHT)),
    col: Math.floor((touch.clientX - rect.left - GRID_PADDING_X / 2) / (state.displayPx * charWidthEm())),
  };
}

function screenCell(touch) {
  const cell = gridCell(touch);
  return { line: Math.max(0, cell.line), col: Math.max(0, cell.col) };
}

// A tap on a path the agent printed opens it (specs/remote.md §7.6).

const tap = { x: 0, y: 0, time: 0, live: false };

function startTap(event) {
  tap.live = event.touches.length === 1;
  if (!tap.live) return;
  tap.x = event.touches[0].clientX;
  tap.y = event.touches[0].clientY;
  tap.time = event.timeStamp;
}

function moveTap(event) {
  const touch = event.touches[0];
  if (event.touches.length !== 1 || Math.hypot(touch.clientX - tap.x, touch.clientY - tap.y) > TAP_SLOP_PX) tap.live = false;
}

function endTap(event) {
  const isTap = tap.live && event.touches.length === 0 && event.timeStamp - tap.time <= TAP_MAX_MS;
  tap.live = false;
  if (!isTap || state.watched === null || selectsScreenText()) return;
  const cell = gridCell(event.changedTouches[0]);
  if (cell.col < 0) return;
  send({ type: "open_link", id: state.watched, ...cell });
}

function openLink(link) {
  const at = link.line ? `?line=${link.line}` : "";
  if (link.grant) return navigate(`#/pane/${link.id}/grant/${link.grant}/${encodeURIComponent(link.name)}${at}`);
  if (link.dir) return navigate(worktreeHash("files", link.id, link.path));
  navigate(worktreeHash("file", link.id, link.path) + at);
}

function moveSwipe(event) {
  if (event.touches.length !== 1 || pinch.distance !== 0 || selectsScreenText()) return;
  const touch = event.touches[0];
  if (touch.identifier !== swipe.id) return startSwipe(event);
  const dy = touch.clientY - swipe.y;
  const elapsed = event.timeStamp - swipe.time;
  swipe.y = touch.clientY;
  swipe.time = event.timeStamp;
  if (!state.appScrolls) {
    if (dy > 0 && $("scroller").scrollTop <= 0) requestHistory();
    return;
  }
  event.preventDefault();
  if (dy === 0 || state.watched === null || !state.writable) return;
  if (elapsed > 0) swipe.speed = 0.7 * (dy / elapsed) + 0.3 * swipe.speed;
  swipe.toApp = true;
  swipe.cell = screenCell(touch);
  scrollApp(dy);
}

// Terminal | Chat (specs/conversation.md §8): the pane shows as its mirror or as its conversation.

function opensInChat() {
  try {
    return localStorage.getItem(OPEN_CHAT_KEY) !== "0";
  } catch (_) {
    return true;
  }
}

function setOpensInChat(open) {
  try {
    localStorage.setItem(OPEN_CHAT_KEY, open ? "1" : "0");
  } catch (_) { /* private browsing: the box is not remembered */ }
}

function paneRoute(id, view) {
  return view === "chat" ? `#/pane/${id}/chat` : `#/pane/${id}`;
}

// The phone's Open Claude in Chat box, unless the Mac said the pane has no conversation.
function openingRoute(id) {
  const chat = opensInChat() && !state.chatUnavailable.has(id);
  return paneRoute(id, chat ? "chat" : "terminal");
}

// A tap on a Chat the Mac said unavailable asks again: a fresh session may have its transcript now.
function switchView(view) {
  if (state.watched === null || view === state.view) return;
  showViewOnce(view);
}

// Without remembering it: the chat falling back, or a menu answered in the terminal.
function showViewOnce(view) {
  history.replaceState(history.state, "", paneRoute(state.watched, view));
  route();
}

// A Claude run met in the terminal on screen opens on its chat, as the box says.
function meetSession() {
  state.chatUnavailable.delete(state.watched);
  if (mirrorIsShown() && opensInChat()) showViewOnce("chat");
  else renderViewToggle();
}

function showPaneMode() {
  const chat = state.view === "chat";
  $("terminal-view").classList.toggle("chat-mode", chat);
  $("prompt").placeholder = chat ? chatPlaceholder() : "Reply to the agent…";
  renderSlash();
  renderViewToggle();
}

function renderViewToggle() {
  const chat = state.view === "chat";
  const unavailable = state.chatUnavailable.get(state.watched);
  const toggle = $("view-toggle");
  toggle.setAttribute("aria-label", chat ? "Show terminal" : "Show chat");
  $("view-toggle-icon").setAttribute("href", chat ? "#i-terminal" : "#i-chat");
  toggle.setAttribute("aria-disabled", String(unavailable !== undefined && !chat));
  const line = unavailable === undefined ? "" : `Conversation unavailable — ${unavailable}`;
  $("chat-tier").textContent = line;
  $("chat-tier").hidden = line === "";
}

const toast = { timer: 0 };

function showToast(text) {
  $("toast").textContent = text;
  $("toast").hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => { $("toast").hidden = true; }, TOAST_MS);
}

// Chat: the conversation the Mac reads from the transcript, rendered to HTML there.

// Back from the files, the conversation kept following: the feed is as it was left.
function openChat(id) {
  const resumed = followsChat(id);
  state.view = "chat";
  showView("terminal-view");
  showPaneMode();
  if (resumed) return;
  state.watched = id;
  $("uploads").replaceChildren();
  renderPill();
  followChat();
}

// `chat` replaces a `watch`: the Mac keeps its size.
function followChat() {
  state.chat = freshChat();
  renderStatus();
  renderBackground();
  renderQueued();
  clearFeed();
  renderChatChrome();
  send({ type: "chat", id: state.watched });
}

function chatWritable() {
  const { available, ended, running } = state.chat;
  return !ended && available === "chat" && running;
}

// Why a conversation is read only, empty while it is not.
function chatNotice() {
  const { available, ended, running } = state.chat;
  if (ended) return "The terminal was closed on the Mac.";
  if (available === "chat" && !running) return state.chat.notRunning;
  if (state.chat.reconnecting) return state.chat.reconnecting;
  return "";
}

function renderChatChrome() {
  state.writable = chatWritable();
  setDockWritable(state.writable);
  const notice = chatNotice();
  $("notice").textContent = notice;
  $("notice").hidden = notice === "";
  $("terminal-view").classList.toggle("composer-hidden", !state.writable || state.chat.prompt !== null);
  renderPrompt();
  renderActivity();
  renderQueued();
  renderViewToggle();
  renderFeedStatus();
}

// With nothing to show yet, the mirror takes over; a feed already read stays, read only.
function receiveChatMeta(meta) {
  state.chat.available = meta.state;
  state.chat.running = meta.writable;
  state.chat.agent = meta.agent ?? "Claude";
  state.chat.product = meta.product ?? "Claude Code";
  state.chat.notRunning = meta.not_running ?? "";
  state.chat.reconnecting = meta.reconnecting ?? "";
  state.chat.commands = meta.commands;
  state.chat.models = meta.models;
  state.chat.efforts = meta.efforts;
  if (meta.state === "terminal_only") state.chatUnavailable.set(state.watched, meta.reason);
  else state.chatUnavailable.delete(state.watched);
  if (meta.state === "terminal_only" && state.chat.first === null) return showViewOnce("terminal");
  renderChatChrome();
  renderStatus();
  renderSlash();
}

function endChat() {
  state.chat.ended = true;
  renderChatChrome();
}

function renderFeedStatus() {
  const { first, available, product } = state.chat;
  const loading = available === null;
  $("feed-status").hidden = first !== null || !loading;
  $("feed-empty").hidden = first !== null || loading;
  $("empty-mark").innerHTML = agentMark();
  $("empty-product").textContent = product;
}

// Feed: one node per entry, in index order; an entry sent again replaces its node.

function clearFeed() {
  const chat = state.chat;
  chat.first = null;
  chat.last = null;
  chat.historyLoading = false;
  chat.pinned = true;
  chat.thumbGrants.clear();
  chat.thumbsAsked.clear();
  chat.images.clear();
  revokeObjectUrls("feed");
  chat.unfolded.clear();
  thumbWatcher.disconnect();
  $("feed").replaceChildren();
  $("jump").hidden = true;
  renderFeedStatus();
}

function entryNode(entry) {
  const node = document.createElement("div");
  node.className = "entry";
  node.dataset.index = entry.index;
  node.dataset.kind = entry.kind;
  // Escaped by the Mac (conversation::render): every text in it is inert.
  const parsed = document.createElement("template");
  parsed.innerHTML = entry.html;
  if (link.relay) loadRouteImages(parsed.content);
  node.append(parsed.content);
  return node;
}

// The Mac renders a worktree image as its LAN route: through the relay it loads as a blob instead.
function loadRouteImages(root) {
  for (const image of root.querySelectorAll('img[src^="/file?"]')) {
    const route = image.getAttribute("src");
    image.removeAttribute("src");
    feedImageUrl(...routeTarget(route)).then((url) => {
      if (url) image.src = url;
    });
  }
}

function routeTarget(route) {
  const params = new URLSearchParams(route.slice(route.indexOf("?") + 1));
  const target = params.has("grant") ? { grant: params.get("grant") } : { path: params.get("path") };
  return [Number(params.get("pane")), target];
}

// Each image once per feed: an entry sent again keeps it. `null` when it cannot load.
function feedImageUrl(pane, target) {
  if (!link.relay) return Promise.resolve(link.fileUrl(pane, target));
  const key = JSON.stringify([pane, target]);
  const images = state.chat.images;
  if (!images.has(key)) {
    images.set(key, link.loadFile(pane, target).then((blob) => objectUrl(blob, "feed"), () => null));
  }
  return images.get(key);
}

// Object URLs of loaded files, by the view showing them: revoked when it closes.
const objectUrls = { feed: [], file: [] };

function objectUrl(blob, view) {
  const url = URL.createObjectURL(blob);
  objectUrls[view].push(url);
  return url;
}

function revokeObjectUrls(view) {
  for (const url of objectUrls[view].splice(0)) URL.revokeObjectURL(url);
}

// New entries come after the last one held, a history page before the first.
function placeEntries(entries) {
  const chat = state.chat;
  const feed = $("feed");
  const heightBefore = feed.scrollHeight;
  const earlier = [];
  for (const entry of entries) {
    const node = entryNode(entry);
    const held = feed.querySelector(`:scope > .entry[data-index="${entry.index}"]`);
    if (held) held.replaceWith(node);
    else if (chat.last === null || entry.index > chat.last) feed.append(node);
    else earlier.push(node);
    chat.first = chat.first === null ? entry.index : Math.min(chat.first, entry.index);
    chat.last = chat.last === null ? entry.index : Math.max(chat.last, entry.index);
  }
  if (earlier.length > 0) {
    feed.prepend(...earlier);
    chat.historyLoading = false;
  }
  groupTools();
  watchThumbs(feed);
  renderWaiting();
  if (chat.pinned) scrollFeedToBottom();
  else if (earlier.length > 0) feed.scrollTop += feed.scrollHeight - heightBefore;
  renderFeedStatus();
  if (feed.scrollHeight <= feed.clientHeight) requestChatHistory();
}

// Consecutive tool rows of a turn read as one group: its last rows, the older ones behind a toggle.
function groupTools() {
  const feed = $("feed");
  for (const toggle of feed.querySelectorAll(":scope > .more")) toggle.remove();
  let run = [];
  for (const node of [...feed.children]) {
    if (node.dataset.kind === "tool") {
      run.push(node);
      continue;
    }
    foldRun(run);
    run = [];
  }
  foldRun(run);
}

function foldRun(rows) {
  const older = rows.length - SHOWN_TOOLS;
  if (older <= 0) {
    for (const row of rows) row.classList.remove("old");
    return;
  }
  const key = rows[0].dataset.index;
  const unfolded = state.chat.unfolded.has(key);
  rows.forEach((row, index) => row.classList.toggle("old", index < older && !unfolded));
  const toggle = document.createElement("button");
  toggle.type = "button";
  toggle.className = "more";
  toggle.dataset.run = key;
  toggle.textContent = unfolded ? "Fewer actions" : `${older} more action${older === 1 ? "" : "s"} ›`;
  rows[0].before(toggle);
}

function toggleRun(key) {
  const unfolded = state.chat.unfolded;
  if (unfolded.has(key)) unfolded.delete(key);
  else unfolded.add(key);
  groupTools();
}

function scrollFeedToBottom() {
  const feed = $("feed");
  feed.scrollTop = feed.scrollHeight;
  state.chat.autoScrollTop = feed.scrollTop;
  $("jump").hidden = true;
}

function jumpToLatest() {
  const feed = $("feed");
  feed.scrollTo({ top: feed.scrollHeight, behavior: "smooth" });
}

// A scroll event can land after an image grew the feed: only a scroll up unpins it.
function followFeedScroll() {
  const feed = $("feed");
  const chat = state.chat;
  const fromBottom = feed.scrollHeight - feed.scrollTop - feed.clientHeight;
  if (fromBottom < PINNED_SLOP_PX) chat.pinned = true;
  else if (feed.scrollTop < chat.autoScrollTop - PINNED_SLOP_PX) chat.pinned = false;
  $("jump").hidden = chat.pinned || fromBottom <= JUMP_AFTER_PX;
  if (feed.scrollTop < HISTORY_EDGE_PX) requestChatHistory();
}

function requestChatHistory() {
  const chat = state.chat;
  if (chat.first === null || chat.first === 0 || chat.historyLoading || !followsChat(state.watched)) return;
  chat.historyLoading = true;
  send({ type: "chat_history", id: state.watched, before: chat.first, count: CHAT_HISTORY_PAGE });
}

// Thumbnails outside the worktree load once in view: the Mac mints their grant then.

const thumbWatcher = new IntersectionObserver(askThumbGrants, { root: $("feed"), rootMargin: "200px 0px" });

function watchThumbs(root) {
  for (const thumb of root.querySelectorAll(".thumb[data-link]")) {
    const grant = state.chat.thumbGrants.get(thumb.dataset.link);
    if (grant) showThumb(thumb, grant);
    else thumbWatcher.observe(thumb);
  }
}

function askThumbGrants(seen) {
  for (const { target, isIntersecting } of seen) {
    if (!isIntersecting) continue;
    thumbWatcher.unobserve(target);
    const link = target.dataset.link;
    if (state.chat.thumbsAsked.has(link)) continue;
    state.chat.thumbsAsked.add(link);
    send({ type: "chat_thumb", id: state.watched, link: Number(link) });
  }
}

function grantThumb(link, grant) {
  state.chat.thumbGrants.set(link, grant);
  for (const thumb of $("feed").querySelectorAll(`.thumb[data-link="${link}"]`)) showThumb(thumb, grant);
}

function showThumb(thumb, grant) {
  const image = thumb.querySelector("img");
  if (!image || image.getAttribute("src")) return;
  feedImageUrl(state.watched, { grant }).then((url) => {
    if (url) image.src = url;
  });
}

// Taps in the feed: tool groups, code Copy, images, files (in the worktree a route, elsewhere a grant).

function clickFeed(event) {
  const target = event.target;
  const toggle = target.closest(".more");
  if (toggle) return toggleRun(toggle.dataset.run);
  const copy = target.closest(".copy");
  if (copy) return copyCode(copy);
  const choice = target.closest("[data-send]");
  if (choice && state.writable) return sendText(choice.dataset.send);
  const image = target.closest("[data-image], button.thumb");
  if (image) {
    event.preventDefault();
    return openLightbox(image);
  }
  const outside = target.closest("a[data-link]");
  if (outside) {
    event.preventDefault();
    return openChatLink(outside.dataset.link);
  }
  const inWorktree = target.closest('a[href^="#"]');
  if (inWorktree) {
    event.preventDefault();
    navigate(inWorktree.getAttribute("href"));
  }
}

function openChatLink(link) {
  send({ type: "open_chat_link", id: state.watched, link: Number(link) });
}

// A plain `http://` page has no navigator.clipboard: execCommand still copies a selected field.
function copyCode(button) {
  const code = button.parentElement.querySelector("pre").textContent;
  const buffer = document.createElement("textarea");
  buffer.className = "copy-buffer";
  buffer.readOnly = true;
  buffer.value = code;
  document.body.append(buffer);
  buffer.select();
  buffer.setSelectionRange(0, code.length);
  const copied = document.execCommand("copy");
  buffer.remove();
  button.textContent = copied ? "Copied" : "Not copied";
  setTimeout(() => { button.textContent = "Copy"; }, COPIED_MS);
}

// Lightbox: the thumbnail's own image, full screen; pinch zooms, one finger pans a zoomed image.

const lightbox = { href: null, link: null, scale: 1, x: 0, y: 0, distance: 0, startScale: 1, touchX: 0, touchY: 0 };

function openLightbox(source) {
  const image = source.querySelector("img");
  const src = source.dataset.image || image?.getAttribute("src");
  if (!src) {
    if (source.dataset.link) openChatLink(source.dataset.link);
    return;
  }
  lightbox.href = source.dataset.href || (source.tagName === "A" ? source.getAttribute("href") : null);
  lightbox.link = source.dataset.link || null;
  showLightboxImage(src);
  $("lightbox-name").textContent = source.dataset.name || "Image";
  $("lightbox-open").hidden = !lightbox.href && !lightbox.link;
  zoomLightbox(1, 0, 0);
  $("lightbox").hidden = false;
}

function showLightboxImage(src) {
  if (!link.relay || !src.startsWith("/file?")) {
    $("lightbox-image").src = src;
    return;
  }
  feedImageUrl(...routeTarget(src)).then((url) => {
    if (url && !$("lightbox").hidden) $("lightbox-image").src = url;
  });
}

function closeLightbox() {
  $("lightbox").hidden = true;
  $("lightbox-image").removeAttribute("src");
}

function openLightboxInViewer() {
  const { href, link } = lightbox;
  closeLightbox();
  if (href) navigate(href);
  else if (link) openChatLink(link);
}

function zoomLightbox(scale, x, y) {
  lightbox.scale = scale;
  lightbox.x = scale > 1 ? x : 0;
  lightbox.y = scale > 1 ? y : 0;
  $("lightbox-image").style.transform = `translate(${lightbox.x}px, ${lightbox.y}px) scale(${scale})`;
}

function startLightboxTouch(event) {
  if (event.touches.length === 2) {
    lightbox.distance = touchDistance(event.touches);
    lightbox.startScale = lightbox.scale;
  } else if (event.touches.length === 1) {
    lightbox.touchX = event.touches[0].clientX;
    lightbox.touchY = event.touches[0].clientY;
  }
}

function moveLightboxTouch(event) {
  event.preventDefault();
  if (event.touches.length === 2 && lightbox.distance > 0) {
    const scale = lightbox.startScale * touchDistance(event.touches) / lightbox.distance;
    zoomLightbox(Math.min(LIGHTBOX_MAX_SCALE, Math.max(1, scale)), lightbox.x, lightbox.y);
  } else if (event.touches.length === 1 && lightbox.scale > 1) {
    const touch = event.touches[0];
    zoomLightbox(lightbox.scale, lightbox.x + touch.clientX - lightbox.touchX, lightbox.y + touch.clientY - lightbox.touchY);
    lightbox.touchX = touch.clientX;
    lightbox.touchY = touch.clientY;
  }
}

function endLightboxTouch(event) {
  if (event.touches.length < 2) lightbox.distance = 0;
  if (event.touches.length === 1) {
    lightbox.touchX = event.touches[0].clientX;
    lightbox.touchY = event.touches[0].clientY;
  }
}

// Waiting sheet: what Claude waits on, answered through its hook; the terminal may answer first.

function receivePrompt(message) {
  const chat = state.chat;
  const request = message.prompt?.request ?? null;
  const changed = request !== (chat.prompt?.request ?? null) || message.prompt?.kind !== chat.prompt?.kind;
  chat.prompt = message.prompt;
  if (!changed) return;
  chat.picked = new Map();
  chat.freeAnswers = new Map();
  chat.noting = null;
  stopAnswering();
  renderChatChrome();
}

function receiveActivity(message) {
  state.chat.working = message.working;
  renderActivity();
  renderWaiting();
}

function receiveSuggestion(text) {
  state.chat.suggestion = text;
  if (state.view === "chat") $("prompt").placeholder = chatPlaceholder();
  renderSlash();
}

// The header's badge already says Claude works: the composer only offers Stop.
function renderActivity() {
  $("stop").hidden = !state.chat.working || !state.writable;
  if (state.view === "chat") $("prompt").placeholder = chatPlaceholder();
}

// Queued messages: typed while Claude works, edited back into the composer or cancelled.
function receiveQueued(messages) {
  state.chat.queued = messages;
  renderQueued();
}

function renderQueued() {
  const queued = state.chat.queued;
  $("queued").hidden = queued.length === 0;
  $("queued-edit").hidden = !state.writable;
  $("queued-cancel").hidden = !state.writable;
  $("queued-list").replaceChildren(...queued.map((text) => {
    const item = document.createElement("li");
    const [first, ...more] = text.split("\n");
    item.textContent = first === "" ? "Image" : more.length > 0 ? `${first} …` : first;
    return item;
  }));
}

function editQueued() {
  const prompt = $("prompt");
  prompt.value = [...state.chat.queued, prompt.value].filter((text) => text !== "").join("\n");
  autosize();
  prompt.focus();
  send({ type: "withdraw_queued", id: state.watched });
}

// Background strip: the tasks still running and the prompts Claude Code scheduled.
function receiveBackground(background) {
  state.chat.background = background;
  renderBackground();
  renderWaiting();
}

function renderBackground() {
  const background = state.chat.background;
  const shown = Boolean(background) && background.tasks.length + background.scheduled.length > 0;
  $("bg-strip").hidden = !shown;
  clearInterval(renderBackground.clock);
  if (!shown) return;
  const open = state.chat.stripOpen;
  $("bg-headline").textContent = background.headline;
  $("bg-dot").classList.toggle("still", background.tasks.length === 0);
  $("bg-head").setAttribute("aria-expanded", String(open));
  $("bg-list").hidden = !open;
  if (!open) return;
  renderBackgroundList();
  if (background.tasks.length > 0) renderBackground.clock = setInterval(renderBackgroundList, 1000);
}

function renderBackgroundList() {
  const { tasks, scheduled } = state.chat.background;
  const row = (label, description, actions, trailing) =>
    `<li><span class="tname">${escapeHtml(label)}</span><span class="subj">${escapeHtml(description)}</span>`
    + (actions ? `<span class="count">${escapeHtml(actions)}</span>` : "")
    + `<time>${escapeHtml(trailing)}</time></li>`;
  $("bg-list").innerHTML = tasks
    .map((task) => row(task.label, task.description, task.actions, elapsedLabel(Date.now() - task.started)))
    .concat(scheduled.map((prompt) => row("Scheduled", prompt.prompt, null, prompt.schedule)))
    .join("");
}

// `58s`, `1m 42s`, `1h 03m`, as the Mac labels it.
function elapsedLabel(ms) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const two = (n) => String(n).padStart(2, "0");
  if (hours > 0) return `${hours}h ${two(minutes)}m`;
  if (minutes > 0) return `${minutes}m ${two(seconds % 60)}s`;
  return `${seconds}s`;
}

// Under the last entry once the turn is over with background tasks alive.
function renderWaiting() {
  const feed = $("feed");
  const waiting = state.chat.working ? null : state.chat.background?.waiting;
  let line = feed.querySelector(":scope > .turn");
  if (!waiting) return line?.remove();
  if (!line) {
    line = document.createElement("div");
    line.className = "turn";
  }
  line.innerHTML = `<span class="bg-dot"></span>${escapeHtml(waiting)}`;
  feed.append(line);
  if (state.chat.pinned) scrollFeedToBottom();
}

// Status line: the account's usage limits, model and effort (a tap switches either), context, account.
function receiveStatus(status) {
  state.chat.status = status;
  renderStatus();
}

function renderStatus() {
  const status = state.chat.status;
  $("chat-status").hidden = !status;
  if (!status) {
    for (const kind of Object.keys(CHOICE_MENUS)) toggleChoiceMenu(kind, false);
    return toggleContextMenu(false);
  }
  for (const [kind, menu] of Object.entries(CHOICE_MENUS)) {
    const pill = $(`status-${kind}`);
    const value = status[kind];
    pill.hidden = !value;
    const switches = menu.choices().length > 0;
    pill.disabled = !switches;
    pill.innerHTML = `${menu.icon()}<span>${escapeHtml(value || "")}</span>`
      + (switches ? `<svg class="icon chevron"><use href="#i-chevron"/></svg>` : "");
  }
  const limits = $("status-limits");
  limits.hidden = status.limits.length === 0;
  limits.innerHTML = status.limits
    .map(({ label, reset, high }) => `<span class="${high ? "high" : ""}"><b>${escapeHtml(label)}</b> ${escapeHtml(reset || "")}</span>`)
    .join("");
  const context = $("status-context");
  context.hidden = !status.context_label;
  context.classList.toggle("high", status.context_high);
  context.innerHTML = status.context_percent === null
    ? escapeHtml(status.context_label || "")
    : `${contextRing(status.context_percent)}<span>${status.context_percent}%</span>`;
  context.setAttribute("aria-label", `Context ${status.context_label || ""}`);
  const account = $("status-account");
  account.hidden = !status.account;
  account.textContent = status.account || "";
  renderContextSheet();
}

function contextRing(percent) {
  const length = 2 * Math.PI * 14;
  const used = (Math.min(percent, 100) / 100) * length;
  return `<svg viewBox="0 0 36 36" aria-hidden="true"><circle class="track" cx="18" cy="18" r="14" fill="none" stroke-width="5"/>`
    + `<circle class="used" cx="18" cy="18" r="14" fill="none" stroke-width="5" stroke-dasharray="${used} ${length}" transform="rotate(-90 18 18)"/></svg>`;
}

function renderContextSheet() {
  const status = state.chat.status;
  if (!status) return;
  $("context-sheet").classList.toggle("high", status.context_high);
  $("context-figures").textContent = status.context_percent === null
    ? status.context_label || ""
    : `${status.context_percent}% · ${status.context_label}`;
  $("context-fill").style.width = `${Math.min(status.context_percent ?? 0, 100)}%`;
  $("context-compact").disabled = !state.writable;
}

function toggleContextMenu(open) {
  $("context-menu").hidden = !open;
  $("status-context").setAttribute("aria-expanded", String(open));
  if (open) renderContextSheet();
}

// `/resume` alone: the Mac sends the folder's other sessions to pick from.
function openSessions(sessions) {
  state.chat.sessions = sessions;
  $("sessions-search").value = "";
  renderSessions();
  $("sessions-menu").hidden = false;
}

function closeSessions() {
  $("sessions-menu").hidden = true;
  $("sessions-search").blur();
}

function renderSessions() {
  const query = $("sessions-search").value.trim().toLowerCase();
  const shown = state.chat.sessions.filter((session) =>
    `${session.title} ${session.meta}`.toLowerCase().includes(query));
  if (shown.length === 0) {
    const empty = document.createElement("p");
    empty.className = "sessions-empty";
    empty.textContent = state.chat.sessions.length === 0 ? "No other session in this folder" : "No session matches";
    return $("sessions-list").replaceChildren(empty);
  }
  $("sessions-list").replaceChildren(...shown.map((session) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.command = session.command;
    button.disabled = !state.writable;
    button.innerHTML = `<span><b>${escapeHtml(session.title)}</b><small>${escapeHtml(session.meta)}</small></span>`;
    return button;
  }));
}

// The status line's menus, by the status field their pill shows.
const CHOICE_MENUS = {
  model: {
    icon: agentMark,
    choices: () => state.chat.models,
    // The session's model is the one its label starts with.
    isCurrent: (choice, model) => model.startsWith(choice.label),
  },
  effort: {
    icon: () => icon("gauge"),
    choices: () => state.chat.efforts,
    isCurrent: (choice, effort) => effort === choice.label,
  },
};

function toggleChoiceMenu(kind, open) {
  $(`${kind}-menu`).hidden = !open;
  $(`status-${kind}`).setAttribute("aria-expanded", String(open));
  if (open) renderChoices(kind);
}

function renderChoices(kind) {
  const menu = CHOICE_MENUS[kind];
  const current = state.chat.status?.[kind] || "";
  $(`${kind}-options`).replaceChildren(...menu.choices().map((choice) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.command = choice.command;
    button.disabled = !state.writable;
    const selected = menu.isCurrent(choice, current);
    button.setAttribute("aria-pressed", String(selected));
    button.innerHTML = `<span><b>${escapeHtml(choice.label)}</b><small>${escapeHtml(choice.description)}</small></span>`
      + (selected ? `<svg class="icon"><use href="#i-check"/></svg>` : "");
    return button;
  }));
}

function chatPlaceholder() {
  if (state.chat.working) return "Queue a message…";
  return state.chat.suggestion || `Message ${state.chat.agent}…`;
}

// A dialog helm cannot answer shows the bar alone: Answer in terminal.
function renderPrompt() {
  const prompt = state.chat.prompt;
  const shown = prompt !== null && state.writable;
  $("waiting").hidden = !shown;
  if (!shown) return;
  const inTerminal = prompt.kind === "in_terminal";
  const collapsed = inTerminal || state.chat.sheetHiddenFor === prompt.request;
  $("waiting-sheet").hidden = collapsed;
  $("waiting-bar").hidden = !collapsed;
  $("waiting-title").textContent = `${state.chat.agent} is waiting for you`;
  $("waiting-action").textContent = inTerminal ? "Answer in terminal ›" : "Show";
  // Escaped by the Mac, like the feed's entries.
  $("waiting-head").innerHTML = prompt.head_html;
  $("waiting-summary").textContent = inTerminal
    ? "A dialog only the terminal answers"
    : $("waiting-head").querySelector(".ask")?.textContent || prompt.questions[0]?.text || "";
  $("waiting-questions").replaceChildren(...prompt.questions.map(questionBlock));
  const noting = state.chat.noting;
  $("waiting-options").replaceChildren(...(noting ? noteForm(noting) : prompt.buttons.map(answerButton)));
}

function questionBlock(question) {
  const block = document.createElement("fieldset");
  block.className = "question";
  block.dataset.question = question.text;
  const legend = document.createElement("legend");
  legend.append(textElement("span", question.header), textElement("p", question.text));
  block.append(legend);
  const picked = state.chat.picked.get(question.text) || new Set();
  for (const choice of question.options) {
    const option = document.createElement("button");
    option.type = "button";
    option.className = "option";
    option.dataset.choice = choice.label;
    option.setAttribute("role", question.multi_select ? "checkbox" : "radio");
    option.setAttribute("aria-checked", String(picked.has(choice.label)));
    const label = document.createElement("span");
    label.className = "option-label";
    label.append(choice.label);
    if (choice.description) label.append(textElement("small", choice.description));
    option.append(label);
    block.append(option);
  }
  const free = document.createElement("input");
  free.className = "free-answer";
  free.placeholder = question.multi_select ? "Something else…" : "Or your own answer…";
  free.value = state.chat.freeAnswers.get(question.text) || "";
  block.append(free);
  return block;
}

function answerButton(offered) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "option";
  button.dataset.button = offered.button;
  button.dataset.style = offered.style;
  const label = document.createElement("span");
  label.className = "option-label";
  label.append(offered.label);
  if (offered.style === "broader") label.append(textElement("em", "Broader access"));
  button.append(label);
  return button;
}

// The note goes with the denial (or the plan's change request) to the agent.
function noteForm(offered) {
  const note = document.createElement("textarea");
  note.id = "waiting-note";
  note.className = "note";
  note.rows = 3;
  note.placeholder = offered.button === "change" ? "What should change in the plan?" : `Tell ${state.chat.agent} what to do instead`;
  const send = answerButton({ ...offered, label: offered.button === "change" ? "Send the change" : "Deny and send", style: "primary" });
  send.dataset.send = "";
  const cancel = answerButton({ button: "", label: "Back", style: "minor" });
  cancel.dataset.cancel = "";
  setTimeout(() => note.focus(), 0);
  return [note, send, cancel];
}

function textElement(tag, text) {
  const element = document.createElement(tag);
  element.textContent = text;
  return element;
}

function pickChoice(option) {
  const question = option.closest(".question").dataset.question;
  const picked = state.chat.picked.get(question) || new Set();
  const label = option.dataset.choice;
  if (option.getAttribute("role") === "checkbox") {
    if (picked.has(label)) picked.delete(label);
    else picked.add(label);
  } else {
    picked.clear();
    picked.add(label);
    state.chat.freeAnswers.delete(question);
  }
  state.chat.picked.set(question, picked);
  renderPrompt();
}

function typeFreeAnswer(input) {
  const question = input.closest(".question").dataset.question;
  state.chat.freeAnswers.set(question, input.value);
  const prompt = state.chat.prompt;
  const single = !prompt.questions.find((q) => q.text === question)?.multi_select;
  if (single && input.value.trim() !== "" && state.chat.picked.get(question)?.size) {
    state.chat.picked.delete(question);
    for (const option of input.closest(".question").querySelectorAll(".option")) option.setAttribute("aria-checked", "false");
  }
}

// By question text: the label picked, the labels ticked plus a free one, or the answer typed.
function collectedAnswers() {
  const answers = {};
  for (const question of state.chat.prompt.questions) {
    const free = (state.chat.freeAnswers.get(question.text) || "").trim();
    const picked = [...(state.chat.picked.get(question.text) || [])];
    if (question.multi_select) {
      const labels = free ? [...picked, free] : picked;
      if (labels.length) answers[question.text] = labels;
    } else if (free || picked.length) {
      answers[question.text] = free || picked[0];
    }
  }
  return answers;
}

function answerPrompt(button) {
  const chat = state.chat;
  const { prompt, answering } = chat;
  if (!prompt || answering || !state.writable) return;
  if (button.hasAttribute("data-cancel")) {
    chat.noting = null;
    return renderPrompt();
  }
  const offered = prompt.buttons.find((b) => b.button === button.dataset.button);
  if (!offered) return;
  if (offered.note && !button.hasAttribute("data-send")) {
    chat.noting = offered;
    return renderPrompt();
  }
  const answer = { type: "answer", id: state.watched, request: prompt.request, button: offered.button };
  if (offered.button === "submit") answer.answers = collectedAnswers();
  if (offered.note) answer.message = $("waiting-note").value.trim();
  send(answer);
  $("waiting").classList.add("answering");
  chat.answering = setTimeout(stopAnswering, ANSWER_BUSY_MS);
}

function stopAnswering() {
  clearTimeout(state.chat.answering);
  state.chat.answering = 0;
  $("waiting").classList.remove("answering");
}

function hideSheet(hidden) {
  state.chat.sheetHiddenFor = hidden ? state.chat.prompt?.request ?? null : null;
  renderPrompt();
}

function answerInTerminal() {
  showViewOnce("terminal");
}

function chooseFailed(reason) {
  stopAnswering();
  showToast(reason);
}

// `/` list: the session's slash commands, filtered by the start of a word of their name.

// The `/word` under the caret, at the field's start or after a space, anywhere in the text.
function slashWord(prompt) {
  const text = prompt.value;
  const caret = prompt.selectionEnd;
  const start = text.slice(0, caret).search(/\S*$/);
  if (start === caret) return null;
  const end = caret + text.slice(caret).search(/\s|$/);
  const word = text.slice(start, end);
  return word.startsWith("/") ? { start, end, query: word.slice(1).toLowerCase() } : null;
}

function matchesCommand(name, query) {
  return name.toLowerCase().split(/[^a-z0-9]+/).some((word) => word.startsWith(query))
    || name.toLowerCase().startsWith(query);
}

// One row of chips, the first match outlined.
function commandChip(command, index) {
  const chip = document.createElement("button");
  chip.type = "button";
  chip.setAttribute("role", "option");
  chip.setAttribute("aria-selected", String(index === 0));
  chip.dataset.name = command.name;
  chip.textContent = `/${command.name}`;
  return chip;
}

// Claude Code's suggestion, while the field is empty: Tab in its terminal, a tap here.
function suggestionChip() {
  const chip = document.createElement("button");
  chip.type = "button";
  chip.setAttribute("role", "option");
  chip.setAttribute("aria-selected", "true");
  chip.dataset.suggestion = "";
  chip.textContent = state.chat.suggestion;
  return chip;
}

function offersSuggestion() {
  return state.view === "chat" && state.chat.suggestion !== null && $("prompt").value === "";
}

// The query the chips were last drawn for: moving the caret redraws them only for another word.
let shownSlashQuery = null;

function renderSlash() {
  cancelAnimationFrame(chipsDrag.glide);
  $("slash-chips").scrollLeft = 0;
  if (offersSuggestion()) {
    $("slash-chips").replaceChildren(suggestionChip());
    $("slash-detail").hidden = false;
    $("slash").hidden = false;
    shownSlashQuery = null;
    return;
  }
  const query = state.view === "chat" ? slashWord($("prompt"))?.query ?? null : null;
  shownSlashQuery = query;
  const matches = query === null ? [] : state.chat.commands.filter((command) => matchesCommand(command.name, query));
  $("slash-chips").replaceChildren(...matches.map(commandChip));
  $("slash-detail").hidden = true;
  $("slash").hidden = matches.length === 0;
}

// With the keyboard up, iOS pans the page instead of scrolling the row: the row follows the finger itself.
const chipsDrag = { x: 0, time: 0, speed: 0, glide: 0 };

function startChipsDrag(event) {
  cancelAnimationFrame(chipsDrag.glide);
  chipsDrag.x = event.touches[0].clientX;
  chipsDrag.time = event.timeStamp;
  chipsDrag.speed = 0;
}

function moveChipsDrag(event) {
  if (event.touches.length !== 1) return;
  event.preventDefault();
  const x = event.touches[0].clientX;
  const elapsed = Math.max(1, event.timeStamp - chipsDrag.time);
  chipsDrag.speed = (chipsDrag.x - x) / elapsed;
  $("slash-chips").scrollLeft += chipsDrag.x - x;
  chipsDrag.x = x;
  chipsDrag.time = event.timeStamp;
}

function glideChips(event) {
  if (event.timeStamp - chipsDrag.time > GLIDE_MAX_PAUSE_MS) return;
  let last = performance.now();
  const step = (now) => {
    const elapsed = now - last;
    last = now;
    chipsDrag.speed *= GLIDE_DECAY_PER_MS ** elapsed;
    if (Math.abs(chipsDrag.speed) < GLIDE_MIN_SPEED) return;
    $("slash-chips").scrollLeft += chipsDrag.speed * elapsed;
    chipsDrag.glide = requestAnimationFrame(step);
  };
  chipsDrag.glide = requestAnimationFrame(step);
}

// The `/word` under the caret becomes the command, the caret after its space.
function fillCommand(name) {
  const prompt = $("prompt");
  const word = slashWord(prompt);
  if (!word) return;
  const text = prompt.value;
  const head = `${text.slice(0, word.start)}/${name} `;
  const rest = text.slice(text[word.end] === " " ? word.end + 1 : word.end);
  fillPrompt(head + rest, head.length);
}

function fillPrompt(text, caret = text.length) {
  const prompt = $("prompt");
  prompt.value = text;
  prompt.focus();
  prompt.setSelectionRange(caret, caret);
  autosize();
  renderSlash();
}

// A hardware keyboard's Tab takes the suggestion, as in the terminal.
function takeSuggestionOnTab(event) {
  if (event.key !== "Tab" || event.shiftKey || !offersSuggestion()) return;
  event.preventDefault();
  fillPrompt(state.chat.suggestion);
}

// Launch sheet (specs/remote.md §7.2): an entry and an agent of the Mac's own lists.

function receiveTargets(targets) {
  state.targets = targets;
  $("new-agent").hidden = targets.entries.length === 0 || targets.agents.length === 0;
  if (!$("launch").hidden) renderLaunch();
}

function chosenEntry() {
  const { entries } = state.targets;
  return entries.find((entry) => entry.id === state.choice.entry) || entries[0];
}

function chosenAgent() {
  const { agents } = state.targets;
  return agents.find((agent) => agent.name === state.choice.agent) || agents[0];
}

function entryRow(entry, chosen) {
  const lines = entry.worktree
    ? `<div class="name">${escapeHtml(entry.branch || "Worktree")}</div><div class="sub"><span>Worktree</span></div>`
    : `<div class="name">${escapeHtml(entry.project)}</div>` +
      (entry.branch ? `<div class="sub">${icon("branch")}<span class="branch">${escapeHtml(entry.branch)}</span></div>` : "");
  return `<button class="row choice${entry.worktree ? " nested" : ""}" type="button" role="radio"
    aria-checked="${chosen}" data-entry="${entry.id}"><span class="who">${lines}</span>${chosen ? icon("check") : ""}</button>`;
}

function renderLaunch() {
  const entry = chosenEntry();
  const agent = chosenAgent();
  let html = "";
  for (const entries of byProject(state.targets.entries).values()) {
    html += `<div class="card">${entries.map((e) => entryRow(e, e === entry)).join("")}</div>`;
  }
  $("launch-entries").innerHTML = html;
  $("launch-agents").innerHTML = state.targets.agents
    .map((a) => `<button class="chip" type="button" role="radio" aria-checked="${a === agent}"
      data-agent="${a.id}">${escapeHtml(a.name)}</button>`)
    .join("");
  $("launch-start").disabled = state.launching || !entry || !agent;
  $("launch-start").textContent = state.launching ? "Starting…" : "Start";
}

function openLaunch() {
  $("launch-error").hidden = true;
  renderLaunch();
  $("launch").hidden = false;
}

function closeLaunch() {
  state.launching = false;
  $("launch").hidden = true;
}

function launchSize() {
  return {
    cols: Math.floor((window.innerWidth - GRID_PADDING_X) / (state.fontPx * CELL_WIDTH_EM)),
    rows: Math.floor((window.innerHeight - DOCK_ESTIMATE_PX) / (state.fontPx * LINE_HEIGHT)),
  };
}

function startLaunch() {
  const entry = chosenEntry();
  const agent = chosenAgent();
  if (!entry || !agent || state.launching) return;
  state.choice = { entry: entry.id, agent: agent.name };
  saveChoice();
  state.launching = true;
  state.launchLabel = { project: entry.project, branch: entry.branch, tab: agent.name };
  $("launch-error").hidden = true;
  renderLaunch();
  send({ type: "launch", entry: entry.id, agent: agent.id, ...launchSize() });
}

function launched(id) {
  state.launchedLabels.set(id, state.launchLabel);
  if (location.hash !== LAUNCH_ROUTE) return;
  history.replaceState(history.state, "", `#/pane/${id}`);
  route();
}

function launchFailed(message) {
  state.launching = false;
  renderLaunch();
  $("launch-error").textContent = message;
  $("launch-error").hidden = false;
}

// Projects sheet (specs/remote.md §7.4): the sidebar's eye, shared with the Mac.

function receiveProjects(projects) {
  state.projects = projects;
  $("projects-open").hidden = projects.length === 0;
  if (!$("projects").hidden) renderProjects();
}

function renderProjects() {
  $("project-rows").innerHTML = state.projects
    .map((p) => `<button class="row choice" type="button" role="checkbox" aria-checked="${!p.hidden}"
      data-project="${p.id}"><span class="who"><div class="name">${escapeHtml(p.name)}</div></span>${p.hidden ? "" : icon("check")}</button>`)
    .join("");
}

// Shown at once; the Mac's next `projects` confirms it, or puts it back.
function toggleProject(id) {
  const project = state.projects.find((p) => p.id === id);
  if (!project) return;
  project.hidden = !project.hidden;
  renderProjects();
  send({ type: "set_project_hidden", project: id, hidden: project.hidden });
}

function openProjects() {
  renderProjects();
  $("projects").hidden = false;
}

function closeProjects() {
  $("projects").hidden = true;
}

// Files of an agent's worktree (specs/remote.md §7.3): one folder at a time, newest first.

function worktreeHash(view, pane, path) {
  return `#/pane/${pane}/${view}/${encodeURIComponent(path)}`;
}

// `null` while the Mac is unreachable.
async function fetchWorktree(url, options) {
  try {
    return await fetch(url, { cache: "no-store", ...options });
  } catch (_) {
    return null;
  }
}

function formatSize(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

function formatAge(modifiedMs) {
  const minutes = Math.floor((Date.now() - modifiedMs) / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return new Date(modifiedMs).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

function fileRow(pane, dir, entry) {
  const path = dir ? `${dir}/${entry.name}` : entry.name;
  const age = formatAge(entry.modified_ms);
  const detail = entry.dir ? age : `${formatSize(entry.size)} · ${age}`;
  return `<a class="row${entry.dir ? " folder" : ""}" href="${worktreeHash(entry.dir ? "files" : "file", pane, path)}">
    ${icon(entry.dir ? "folder" : "file")}
    <span class="who"><div class="name">${escapeHtml(entry.name)}</div><div class="sub"><span>${detail}</span></div></span>
    ${entry.dir ? icon("chevron") : ""}</a>`;
}

function filesMessage(title, text) {
  return `<div class="empty">${icon("folder")}<p class="empty-title">${title}</p><p>${text}</p></div>`;
}

function filesHtml(pane, dir, listing) {
  if (listing.entries.length === 0) return filesMessage("Empty folder", "Nothing here yet.");
  const rows = listing.entries.map((entry) => fileRow(pane, dir, entry)).join("");
  const more = listing.total > listing.entries.length
    ? `<p class="files-more">Showing the ${listing.entries.length} most recent of ${listing.total}</p>`
    : "";
  return `<div class="card">${rows}</div>${more}`;
}

async function openFiles(pane, dir) {
  const agent = state.agents.find((a) => a.id === pane);
  const shown = location.hash;
  showView("files-view");
  $("files-path").innerHTML = `<span>${escapeHtml([agent && agent.project, dir].filter(Boolean).join("/") || "/")}</span>`;
  $("files").innerHTML = "";
  let listing = null;
  try {
    listing = await link.listFiles(pane, dir);
  } catch (error) {
    if (location.hash === shown && error.status === 401) return showUnpaired();
  }
  if (location.hash !== shown) return;
  $("files").innerHTML = listing
    ? filesHtml(pane, dir, listing)
    : filesMessage("Folder not available", "The agent has exited, the folder is gone or the Mac is out of reach.");
}

function showFileNotice(text) {
  $("file-notice").textContent = text;
  $("file-notice").hidden = false;
}

function closeFile() {
  state.fileLoad?.abort();
  state.sharedFile = null;
  $("file-raw").removeAttribute("href");
  $("file-body").replaceChildren();
  revokeObjectUrls("file");
  $("file-notice").hidden = true;
}

function mediaElement(family, url) {
  const media = document.createElement(family === "image" ? "img" : family);
  media.src = url;
  if (family !== "image") {
    media.controls = true;
    media.playsInline = true;
  }
  return media;
}

// The total of a `Content-Range: bytes 0-n/total`.
function fullSize(response) {
  return Number((response.headers.get("Content-Range") || "").split("/")[1]);
}

// With a line, one row per line: the viewer scrolls to it, highlighted.
function textPreview(content, size, line) {
  const text = document.createElement("pre");
  if (line) {
    text.append(...content.split("\n").map((row, index) => {
      const node = document.createElement("div");
      node.textContent = row || " ";
      if (index === line - 1) node.className = "hit";
      return node;
    }));
  } else text.textContent = content;
  if (size > TEXT_PREVIEW_BYTES) showFileNotice(`Showing the first ${formatSize(TEXT_PREVIEW_BYTES)} of ${formatSize(size)}.`);
  return text;
}

function openFile(pane, path, line) {
  showFile(pane, { path }, path.split("/").pop(), line);
}

// `grant`: the token, then the file's name.
function openGrant(pane, grant, line) {
  const [token, name] = grant.split("/");
  showFile(pane, { grant: token }, decodeURIComponent(name || ""), line);
}

function showFile(pane, target, name, line) {
  showView("file-view");
  $("file-name").textContent = name;
  if (link.relay) showLoadedFile(pane, target, name, line);
  else showRoutedFile(link.fileUrl(pane, target), line);
}

// The head of the file tells its type; an image or a media element then loads it by itself.
async function showRoutedFile(url, line) {
  const shown = location.hash;
  $("file-raw").href = url;
  const response = await fetchWorktree(url, { headers: { Range: `bytes=0-${TEXT_PREVIEW_BYTES - 1}` } });
  if (location.hash !== shown) return;
  if (response && response.status === 401) return showUnpaired();
  if (response && response.status === 416) return showFileNotice("This file is empty.");
  if (!response || !response.ok) return showFileNotice(FILE_GONE);
  const [family] = response.headers.get("Content-Type").split("/");
  if (["image", "video", "audio"].includes(family)) {
    response.body.cancel();
    $("file-body").replaceChildren(mediaElement(family, url));
  } else if (family === "text") {
    const text = textPreview(await response.text(), fullSize(response), line);
    if (location.hash !== shown) return;
    $("file-body").replaceChildren(text);
    text.querySelector(".hit")?.scrollIntoView({ block: "center" });
  } else {
    response.body.cancel();
    showFileNotice("No preview — open it in Safari.");
  }
}

// Through the relay a file loads whole, then shows from a blob: never as a document of the page's origin.
async function showLoadedFile(pane, target, name, line) {
  const shown = location.hash;
  const loading = new AbortController();
  state.fileLoad = loading;
  showFileNotice("Loading…");
  const onProgress = (fraction) => showFileNotice(`Loading… ${Math.floor(fraction * 100)}%`);
  let blob;
  try {
    blob = await link.loadFile(pane, target, { onProgress, signal: loading.signal });
  } catch (error) {
    if (loading.signal.aborted) return;
    if (error.status === 413) return showFileNotice("Too large to open on the phone — 200 MB max.");
    return showFileNotice(FILE_GONE);
  }
  if (loading.signal.aborted) return;
  $("file-notice").hidden = true;
  offerShare(blob, name);
  if (blob.size === 0) return showFileNotice("This file is empty.");
  const preview = await blobPreview(blob, line);
  if (location.hash !== shown) return;
  if (!preview) return showFileNotice("No preview — Share it to open it in another app.");
  $("file-body").replaceChildren(preview);
  preview.querySelector(".hit")?.scrollIntoView({ block: "center" });
}

// HTML in a sandbox without script, SVG as an image: a worktree file never reaches the page's storage.
async function blobPreview(blob, line) {
  const [family] = blob.type.split("/");
  if (["image", "video", "audio"].includes(family)) return mediaElement(family, objectUrl(blob, "file"));
  if (blob.type.startsWith("application/pdf")) {
    const frame = previewFrame();
    frame.src = objectUrl(blob, "file");
    return frame;
  }
  if (blob.type.startsWith("text/html")) {
    const frame = previewFrame();
    frame.setAttribute("sandbox", "");
    frame.srcdoc = await blob.text();
    return frame;
  }
  if (family === "text") return textPreview(await blob.slice(0, TEXT_PREVIEW_BYTES).text(), blob.size, line);
  return null;
}

function previewFrame() {
  const frame = document.createElement("iframe");
  frame.className = "file-frame";
  return frame;
}

// *Open* becomes Share through the relay: the share sheet where there is one, else a download.
function offerShare(blob, name) {
  state.sharedFile = new File([blob], name, { type: blob.type });
  $("file-raw").href = objectUrl(blob, "file");
  $("file-raw").download = name;
}

function shareFile(event) {
  const file = state.sharedFile;
  if (!link.relay || !file || !navigator.canShare?.({ files: [file] })) return;
  event.preventDefault();
  navigator.share({ files: [file] }).catch(() => { /* dismissed */ });
}

// Files sent to the agent (specs/remote.md §7.5): each lands in its prompt as a Finder drop would.

function uploadChip(name) {
  const chip = document.createElement("button");
  chip.type = "button";
  chip.className = "upload";
  chip.innerHTML = `${icon("file")}<span class="upload-name"></span><span class="upload-status"></span>`;
  chip.querySelector(".upload-name").textContent = name;
  $("uploads").append(chip);
  return chip;
}

function setChip(chip, kind, status) {
  chip.dataset.state = kind;
  chip.querySelector(".upload-status").textContent = status;
}

function uploadFailure(status) {
  if (status === 413) return "Too large — 50 MB max";
  if (status === 404) return "The agent has exited";
  if (status === 0) return "Mac out of reach";
  return "Not sent";
}

function sendFile(pane, file) {
  const chip = uploadChip(file.name);
  if (file.size > UPLOAD_MAX_BYTES) return setChip(chip, "failed", uploadFailure(413));
  setChip(chip, "sending", "Sending…");
  const onProgress = (fraction) => chip.style.setProperty("--progress", fraction);
  link.upload(pane, file, { onProgress }).then(() => {
    setChip(chip, "done", "Added to the prompt");
    setTimeout(() => chip.remove(), UPLOAD_DONE_MS);
  }, (error) => {
    if (error.status === 401) return showUnpaired();
    setChip(chip, "failed", uploadFailure(error.status));
  });
}

function sendFiles(files) {
  if (state.watched === null || !state.writable) return;
  for (const file of files) sendFile(state.watched, file);
}

// A pasted image is sent; a text paste stays a text paste.
function pasteFiles(event) {
  const files = [...event.clipboardData.files];
  if (files.length === 0) return;
  event.preventDefault();
  sendFiles(files);
}

// Composer

function autosize() {
  const prompt = $("prompt");
  prompt.style.height = "auto";
  prompt.style.height = `${prompt.scrollHeight}px`;
}

function sendText(text) {
  send({ type: "send", id: state.watched, text });
  if (state.view === "chat") {
    state.chat.pinned = true;
    scrollFeedToBottom();
  } else $("scroller").scrollTop = $("scroller").scrollHeight;
}

// The mirror sends an empty prompt as Enter alone; the chat has nothing to send.
function submitPrompt(event) {
  event.preventDefault();
  if (state.watched === null || !state.writable) return;
  const prompt = $("prompt");
  if (state.view === "chat" && !prompt.value.trim()) return;
  sendText(prompt.value);
  prompt.value = "";
  autosize();
  renderSlash();
}

function toggleCommands(open) {
  $("commands-menu").hidden = !open;
  $("commands-toggle").setAttribute("aria-expanded", String(open));
}

function runCommand(button) {
  toggleCommands(false);
  if (state.watched === null || !state.writable) return;
  sendText(button.dataset.command);
}

function pressKey(button) {
  if (state.watched === null || !state.writable) return;
  send({ type: "key", id: state.watched, key: button.dataset.key });
}

const hold = { timer: 0, repeated: false };

function startRepeat(event) {
  const button = event.target.closest("button[data-repeat]");
  if (!button) return;
  stopRepeat();
  hold.repeated = false;
  hold.timer = setTimeout(function repeat() {
    hold.repeated = true;
    pressKey(button);
    hold.timer = setTimeout(repeat, REPEAT_EVERY_MS);
  }, REPEAT_DELAY_MS);
}

function stopRepeat() {
  clearTimeout(hold.timer);
}

// Layout: the page is pinned to the visual viewport so the dock rides above the iOS
// keyboard.

// iOS skips its reveal pan for a field still transparent as the keyboard rises; that pan raced the viewport shrink.
function focusWithoutPan() {
  const prompt = $("prompt");
  prompt.style.opacity = "0";
  setTimeout(() => { prompt.style.opacity = ""; }, PAN_GUARD_MS);
}

// iOS reports the keyboard leaving only once it is gone: the page grows back with it instead.
function followKeyboardOut() {
  document.documentElement.style.setProperty("--app-height", `${document.documentElement.clientHeight}px`);
}

function fitViewport() {
  const viewport = window.visualViewport;
  const root = document.documentElement.style;
  root.setProperty("--app-height", `${viewport ? viewport.height : window.innerHeight}px`);
  root.setProperty("--app-top", `${viewport ? viewport.offsetTop : 0}px`);
  const width = viewport ? viewport.width : window.innerWidth;
  if (width !== state.viewportWidth) {
    state.viewportWidth = width;
    if (state.watched !== null) requestResize();
  }
}

function showUnpaired(reason = "unpaired") {
  const [title, detail] = UNPAIRED_TEXTS[reason];
  $("unpaired-title").textContent = title;
  $("unpaired-detail").textContent = detail;
  showView("unpaired-view");
}

// Wiring

$("agents").addEventListener("click", (event) => {
  const row = event.target.closest(".agent");
  if (row) navigate(openingRoute(Number(row.dataset.id)));
});
$("back").addEventListener("click", goBack);
$("bg-head").addEventListener("click", () => {
  state.chat.stripOpen = !state.chat.stripOpen;
  renderBackground();
});
$("queued-edit").addEventListener("click", editQueued);
$("queued-cancel").addEventListener("click", () => send({ type: "withdraw_queued", id: state.watched }));
$("files-back").addEventListener("click", goBack);
$("file-back").addEventListener("click", goBack);
$("file-raw").addEventListener("click", shareFile);
$("files").addEventListener("click", (event) => {
  const row = event.target.closest("a.row");
  if (!row) return;
  event.preventDefault();
  navigate(row.getAttribute("href"));
});
$("files-open").addEventListener("click", () => navigate(worktreeHash("files", state.watched, "")));
$("new-agent").addEventListener("click", () => navigate(LAUNCH_ROUTE));
$("projects-open").addEventListener("click", () => navigate(PROJECTS_ROUTE));
$("projects-done").addEventListener("click", goBack);
$("projects").addEventListener("click", (event) => {
  if (event.target === $("projects")) goBack();
});
$("project-rows").addEventListener("click", (event) => {
  const row = event.target.closest(".row");
  if (row) toggleProject(Number(row.dataset.project));
});
$("launch-cancel").addEventListener("click", goBack);
$("launch").addEventListener("click", (event) => {
  if (event.target === $("launch")) goBack();
});
$("launch-entries").addEventListener("click", (event) => {
  const row = event.target.closest(".row");
  if (!row || state.launching) return;
  state.choice = { ...state.choice, entry: Number(row.dataset.entry) };
  renderLaunch();
});
$("launch-agents").addEventListener("click", (event) => {
  const chip = event.target.closest(".chip");
  if (!chip || state.launching) return;
  const agent = state.targets.agents.find((a) => a.id === Number(chip.dataset.agent));
  state.choice = { ...state.choice, agent: agent.name };
  renderLaunch();
});
$("launch-start").addEventListener("click", startLaunch);
$("composer").addEventListener("submit", submitPrompt);
$("prompt").addEventListener("input", () => {
  autosize();
  renderSlash();
});
$("prompt").addEventListener("keydown", takeSuggestionOnTab);
document.addEventListener("selectionchange", () => {
  if (document.activeElement !== $("prompt")) return;
  if ((slashWord($("prompt"))?.query ?? null) !== shownSlashQuery) renderSlash();
});
$("prompt").addEventListener("focus", focusWithoutPan);
$("prompt").addEventListener("blur", followKeyboardOut);
$("open-chat").addEventListener("change", (event) => setOpensInChat(event.target.checked));
$("prompt").addEventListener("paste", pasteFiles);
$("attach").addEventListener("click", () => $("attach-input").click());
$("attach-input").addEventListener("change", () => {
  sendFiles([...$("attach-input").files]);
  $("attach-input").value = "";
});
$("uploads").addEventListener("click", (event) => {
  const failed = event.target.closest('.upload[data-state="failed"]');
  if (failed) failed.remove();
});
$("keys").addEventListener("mousedown", (event) => event.preventDefault());
$("keys").addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button) return;
  if (button.hasAttribute("data-repeat") && hold.repeated) return;
  pressKey(button);
});
$("keys").addEventListener("pointerdown", startRepeat);
$("keys").addEventListener("pointerup", stopRepeat);
$("keys").addEventListener("pointercancel", stopRepeat);
$("commands-toggle").addEventListener("mousedown", (event) => event.preventDefault());
$("commands-toggle").addEventListener("click", () => toggleCommands($("commands-menu").hidden));
$("commands-menu").addEventListener("mousedown", (event) => event.preventDefault());
$("commands-menu").addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (button) runCommand(button);
});
document.addEventListener("click", (event) => {
  if (!event.target.closest(".commands")) toggleCommands(false);
});
$("view-toggle").addEventListener("click", () => switchView(state.view === "chat" ? "terminal" : "chat"));
$("pill-open").addEventListener("click", () => togglePaneMenu(true));
$("close-agent").addEventListener("click", () => toggleCloseMenu(true));
$("close-confirm").addEventListener("click", closeAgent);
$("close-cancel").addEventListener("click", () => toggleCloseMenu(false));
$("close-menu").addEventListener("click", (event) => {
  if (event.target === $("close-menu")) toggleCloseMenu(false);
});
for (const kind of Object.keys(CHOICE_MENUS)) {
  $(`status-${kind}`).addEventListener("click", () => toggleChoiceMenu(kind, true));
  $(`${kind}-menu`).addEventListener("click", (event) => {
    if (event.target === $(`${kind}-menu`)) return toggleChoiceMenu(kind, false);
    const button = event.target.closest("button[data-command]");
    if (!button) return;
    toggleChoiceMenu(kind, false);
    if (state.writable) sendText(button.dataset.command);
  });
}
$("sessions-search").addEventListener("input", renderSessions);
$("sessions-menu").addEventListener("click", (event) => {
  if (event.target === $("sessions-menu")) return closeSessions();
  const button = event.target.closest("button[data-command]");
  if (!button) return;
  closeSessions();
  if (state.writable) sendText(button.dataset.command);
});
$("status-context").addEventListener("click", () => toggleContextMenu(true));
$("context-menu").addEventListener("click", (event) => {
  if (event.target === $("context-menu")) toggleContextMenu(false);
});
$("context-compact").addEventListener("click", () => {
  toggleContextMenu(false);
  if (state.writable) sendText("/compact");
});
$("pane-menu").addEventListener("click", (event) => {
  const row = event.target.closest(".pane-agent");
  if (row) switchAgent(Number(row.dataset.id));
  else if (event.target === $("pane-menu")) togglePaneMenu(false);
});
$("feed").addEventListener("click", clickFeed);
$("feed").addEventListener("scroll", followFeedScroll);
// An image that loads grows the feed: a pinned feed stays at the bottom.
$("feed").addEventListener("load", () => {
  if (state.chat.pinned) scrollFeedToBottom();
}, true);
new ResizeObserver(() => {
  if (state.chat.pinned) scrollFeedToBottom();
}).observe($("feed"));
$("jump").addEventListener("click", jumpToLatest);
$("waiting-options").addEventListener("click", (event) => {
  const option = event.target.closest(".option");
  if (option) answerPrompt(option);
});
$("waiting-questions").addEventListener("click", (event) => {
  const option = event.target.closest(".option");
  if (option) pickChoice(option);
});
$("waiting-questions").addEventListener("input", (event) => {
  if (event.target.matches(".free-answer")) typeFreeAnswer(event.target);
});
$("waiting-hide").addEventListener("click", () => hideSheet(true));
$("waiting-action").addEventListener("click", () => {
  if (state.chat.prompt?.kind === "in_terminal") answerInTerminal();
  else hideSheet(false);
});
$("answer-in-terminal").addEventListener("click", answerInTerminal);
$("stop").addEventListener("click", () => send({ type: "stop", id: state.watched }));
$("slash").addEventListener("mousedown", (event) => event.preventDefault());
$("slash-chips").addEventListener("touchstart", startChipsDrag, { passive: true });
$("slash-chips").addEventListener("touchmove", moveChipsDrag, { passive: false });
$("slash-chips").addEventListener("touchend", glideChips);
$("slash").addEventListener("click", (event) => {
  const chip = event.target.closest("button");
  if (!chip) return;
  if (chip.dataset.suggestion !== undefined) fillPrompt(state.chat.suggestion);
  else fillCommand(chip.dataset.name);
});
$("lightbox-close").addEventListener("click", closeLightbox);
$("lightbox-open").addEventListener("click", openLightboxInViewer);
$("lightbox-stage").addEventListener("touchstart", startLightboxTouch, { passive: true });
$("lightbox-stage").addEventListener("touchmove", moveLightboxTouch, { passive: false });
$("lightbox-stage").addEventListener("touchend", endLightboxTouch);
$("scroller").addEventListener("scroll", () => {
  state.pinned = isAtBottom($("scroller"));
  if ($("scroller").scrollTop < 40) requestHistory();
});
new ResizeObserver(() => {
  if (state.pinned) $("scroller").scrollTop = $("scroller").scrollHeight;
}).observe($("scroller"));
$("scroller").addEventListener("touchstart", (event) => {
  startTap(event);
  startPinch(event);
  startSwipe(event);
}, { passive: true });
$("scroller").addEventListener("touchmove", (event) => {
  moveTap(event);
  movePinch(event);
  moveSwipe(event);
}, { passive: false });
$("scroller").addEventListener("touchend", (event) => {
  endTap(event);
  endPinch(event);
  glide(event);
});
$("scroller").addEventListener("touchcancel", endPinch);
document.addEventListener("gesturestart", (event) => event.preventDefault());
document.addEventListener("selectionchange", () => {
  if (state.heldFrame === null || selectsScreenText()) return;
  const frame = state.heldFrame;
  state.heldFrame = null;
  renderScreen(frame);
});

// The sheet is a history entry: Safari's back-swipe snapshot of the list is then taken without it.
// A pane's files keep its mirror watched: back on the terminal, the agent has not redrawn.
function route() {
  const chat = location.hash.match(CHAT_ROUTE);
  const match = location.hash.match(PANE_ROUTE);
  togglePaneMenu(false);
  toggleCloseMenu(false);
  if (location.hash !== LAUNCH_ROUTE) closeLaunch();
  if (location.hash !== PROJECTS_ROUTE) closeProjects();
  closeFile();
  closeLightbox();
  if (chat) openChat(Number(chat[1]));
  else if (!match) closeMirror();
  else if (match[2] === "files") openFiles(Number(match[1]), decodeURIComponent(match[3]));
  else if (match[2] === "file") openFile(Number(match[1]), decodeURIComponent(match[3]), Number(match[4]));
  else if (match[2] === "grant") openGrant(Number(match[1]), match[3], Number(match[4]));
  else openMirror(Number(match[1]));
  if (location.hash === LAUNCH_ROUTE) openLaunch();
  if (location.hash === PROJECTS_ROUTE) openProjects();
}
window.addEventListener("popstate", route);

// Safari reloads an `http://` page on a fragment navigation (EnhancedSecurity process swap): pushState does not.
function navigate(hash) {
  history.pushState(null, "", hash);
  route();
}

function parentRoute(hash) {
  const match = hash.match(PANE_ROUTE);
  if (!match) return "";
  const [, pane, view, encoded] = match;
  if (!view) return "";
  if (view === "grant") return openingRoute(Number(pane));
  const path = decodeURIComponent(encoded);
  if (view === "files" && path === "") return openingRoute(Number(pane));
  return worktreeHash("files", pane, path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
}

// The entry the page was loaded on has no in-app entry before it: back climbs to its parent instead.
const OPENED_ENTRY = { opened: true };
function goBack() {
  if (!history.state?.opened) {
    history.back();
    return;
  }
  history.replaceState(OPENED_ENTRY, "", parentRoute(location.hash) || location.pathname);
  route();
}
if (history.state === null) history.replaceState(OPENED_ENTRY, "");

// Hidden, the phone stops driving: closing the socket gives the Mac its size back.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") link.connect();
  else link.close();
});
if (window.visualViewport) {
  window.visualViewport.addEventListener("resize", fitViewport);
  window.visualViewport.addEventListener("scroll", fitViewport);
}
window.addEventListener("resize", fitViewport);

if (link.relay) {
  $("file-raw").textContent = "Share";
  $("file-raw").removeAttribute("target");
}
link.onopen = linked;
link.onmessage = receive;
link.onclose = lose;
link.onunpaired = showUnpaired;
applyCachedTheme();
fitViewport();
applyFont(state.fontPx);
renderAgents();
route();
link.connect();
