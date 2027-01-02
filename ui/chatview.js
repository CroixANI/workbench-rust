// One chat: its conversation, the place to type (or to answer what the
// assistant asks), and the details panel with the project, the attached work
// items and the cost.

import { api } from "./api.js";
import { $, el, link, notice } from "./dom.js";
import { t } from "./i18n.js";
import { glyph, icon, kindLabel } from "./icons.js";
import { button } from "./overlay.js";
import { openPalette } from "./palette.js";
import { modelPicker, stagePicker } from "./pickers.js";
import { requestDock } from "./requests.js";
import { folderOf, modelLabel, openChat, projectOf, state, watch } from "./state.js";
import * as transcript from "./transcript.js";

const view = $("view-chat");
const dock = $("dock");
const panel = $("panel");
const toggle = $("toggle-panel");

let shown = null; // id of the chat whose conversation is on screen
let dockKey = ""; // what the dock was last drawn for
let stage = ""; // the stage prompt chosen for the next message
let costs = { turn: 0, session: 0 };

const money = (usd) => "≈$" + usd.toFixed(2);

async function load(id) {
  shown = id;
  dockKey = "";
  stage = "";
  transcript.load([]);
  try {
    const history = await api("chats/" + id);
    if (shown !== id) return;
    const chat = state.chats.get(id);
    if (chat) Object.assign(chat, { running: history.running, pending: history.pending });
    transcript.load(history.events);
    const usage = history.events.filter((e) => e.type === "usage");
    costs = { turn: usage.at(-1)?.cost_usd || 0, session: usage.reduce((sum, e) => sum + (e.cost_usd || 0), 0) };
    notice("");
    draw();
  } catch (e) {
    notice(e.message);
  }
}

/** A live event of the open chat. */
export function onEvent(ev) {
  if (ev.chat !== shown) return;
  if (ev.type === "usage") costs = { turn: ev.cost_usd || 0, session: costs.session + (ev.cost_usd || 0) };
  if (ev.type === "info") Object.assign(state.chats.get(shown) || {}, { auth: ev.auth, model: ev.model });
  if (ev.type === "status" && !ev.running) transcript.finishTurn();
  transcript.show(ev);
  if (ev.type === "usage" || ev.type === "info") drawPanel();
}

function composer(chat) {
  const form = el("form", "card compose");
  const input = el("textarea");
  input.rows = 1;
  input.placeholder = t("messagePlaceholder");
  input.setAttribute("aria-label", t("messagePlaceholder"));
  const grow = () => {
    input.style.height = "auto";
    input.style.height = Math.min(input.scrollHeight, 220) + "px";
  };
  input.oninput = grow;
  const send = button(t("send"), "pri", null);
  send.type = "submit";
  form.onsubmit = async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    send.disabled = true;
    try {
      await api(`chats/${chat.id}/send`, { text, stage });
      notice("");
    } catch (error) {
      notice(error.message);
      send.disabled = false;
    }
  };
  input.onkeydown = (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      form.requestSubmit();
    }
  };
  const model = modelPicker({
    provider: chat.provider,
    settings: chat.settings,
    lockProvider: true,
    compact: true,
    set: (_, settings) => api(`chats/${chat.id}/settings`, settings),
  });
  const tools = el("div", "tools");
  tools.append(model, stagePicker({ stage, set: (id) => (stage = id) }), el("span", "grow"), send);
  form.append(input, tools);
  queueMicrotask(() => input.focus());
  return form;
}

function working(chat) {
  const node = el("div", "card working");
  const stop = button(t("stop"), "", () => api(`chats/${chat.id}/interrupt`, {}).catch((e) => notice(e.message)));
  stop.prepend(el("span", "square bad-dot"));
  node.append(el("span", "square work-dot"), el("span", "mu grow", t("assistantWorking")));
  node.append(el("span", "sm", modelLabel(chat.provider, chat.settings, false)), stop);
  return node;
}

/** The dock is redrawn only when what it shows changes, so typing is never lost. */
function drawDock(chat) {
  const request = chat.pending?.[0];
  const key = chat.id + "|" + (request ? request.request_id : chat.running ? "working" : "idle");
  if (key === dockKey) return;
  dockKey = key;
  if (request) dock.replaceChildren(requestDock(request));
  else if (chat.running) dock.replaceChildren(working(chat));
  else {
    stage = "";
    dock.replaceChildren(composer(chat));
  }
}

function itemRow(chat, item) {
  const row = el("div", "row item");
  const text = el("div", "grow");
  const sub = el("div", "mu sm");
  sub.append(`${kindLabel(item.kind)} ${item.id} · ${item.state} `);
  const open = link(item.url, "↗");
  if (open) {
    open.title = t("openInTracker");
    sub.append(open);
  }
  text.append(el("div", "", item.title), sub);
  const detach = el("button", "x", "×");
  detach.type = "button";
  detach.setAttribute("aria-label", t("detach"));
  detach.onclick = () => api(`chats/${chat.id}/detach`, { item: item.id }).catch((e) => notice(e.message));
  row.append(glyph(item.kind), text, detach);
  return row;
}

function line(left, right, className) {
  const row = el("div", "row " + (className || ""));
  row.append(el("span", "grow cut", left), el("span", "mono mu", right));
  return row;
}

function drawPanel() {
  const chat = openChat();
  if (!chat || panel.hidden) return;
  const place = el("section");
  const project = projectOf(chat.project);
  const where = el("div", "row");
  where.title = project?.path || chat.cwd;
  where.append(icon("folder"), el("span", "grow cut", project?.name || chat.project));
  const folder = el("button", "row");
  folder.type = "button";
  folder.title = folderOf(chat.id);
  folder.append(icon("folder"), el("span", "grow", t("openChatFolder")), el("span", "mono mu", chat.id));
  folder.onclick = () => api(`chats/${chat.id}/reveal`, {}).catch((e) => notice(e.message));
  place.append(where, folder);

  const items = el("section");
  const head = el("div", "grp");
  head.append(el("span", "", t("workItems")), el("span", "", String(chat.items.length)));
  const add = el("button", "row");
  add.type = "button";
  add.append(icon("plus"), el("span", "grow", t("addItem")), el("kbd", "", "Ctrl K"));
  add.onclick = () => openPalette({ attachTo: chat.id });
  items.append(head, ...chat.items.map((item) => itemRow(chat, item)), add);

  const cost = el("section");
  cost.append(line(modelLabel(chat.provider, chat.settings), chat.auth || ""));
  cost.append(line(t("thisTurn"), money(costs.turn), "sm"), line(t("wholeChat"), money(costs.session), "sm"));
  panel.replaceChildren(place, items, cost);
}

function draw() {
  const chat = openChat();
  if (!chat) return;
  $("title").textContent = chat.title;
  document.title = chat.title + " · Workbench";
  toggle.replaceChildren(icon("details"), ...(chat.items.length ? [el("span", "", String(chat.items.length))] : []));
  toggle.setAttribute("aria-label", t("details"));
  drawDock(chat);
  drawPanel();
}

toggle.onclick = () => {
  panel.hidden = !panel.hidden;
  view.classList.toggle("with-panel", !panel.hidden);
  toggle.setAttribute("aria-expanded", String(!panel.hidden));
  toggle.classList.toggle("on", !panel.hidden);
  drawPanel();
};

watch(() => {
  const here = state.view.kind === "chat" && state.chats.has(state.view.id);
  view.hidden = !here;
  if (!here) {
    shown = null;
    return;
  }
  if (shown !== state.view.id) load(state.view.id);
  draw();
});
