// The list of chats on the left: the ones that need the user, the ones at
// work, and the settled ones. Right click on a chat: rename, settle, remove.

import { api } from "./api.js";
import { $, el, notice } from "./dom.js";
import { lang, t } from "./i18n.js";
import { glyph, icon } from "./icons.js";
import { button, closeOverlay, dialog, menu } from "./overlay.js";
import { folderOf, projectOf, show, state, watch } from "./state.js";

const list = $("chats");
let settledOpen = false;
let renaming = null;

/** "2 questions" or "Allow Bash?": what the chat is waiting for, or "". */
export function waitingLabel(chat) {
  const first = chat.pending?.[0];
  if (!first) return "";
  if (first.kind !== "questions") return t("allowTool", { tool: first.tool });
  const count = chat.pending.reduce((sum, r) => sum + (r.input?.questions?.length || 1), 0);
  return t(count === 1 ? "oneQuestion" : "nQuestions", { n: count });
}

function ago(ts) {
  const minutes = Math.floor((Date.now() - ts) / 60000);
  if (minutes < 1) return t("now");
  if (minutes < 60) return t("minutes", { n: minutes });
  if (minutes < 24 * 60) return t("hours", { n: Math.floor(minutes / 60) });
  if (minutes < 48 * 60) return t("yesterday");
  return new Date(ts).toLocaleDateString(lang, { day: "numeric", month: "short" });
}

function status(chat) {
  const waiting = waitingLabel(chat);
  if (waiting) {
    const node = el("span", "st wait");
    node.append(el("span", "dot d-wait"), el("span", "", waiting));
    return node;
  }
  if (chat.running) {
    const node = el("span", "st work");
    node.append(el("span", "spin"), el("span", "", t("working")));
    return node;
  }
  return el("span", "st mu", ago(chat.updated));
}

function meta(chat) {
  const line = el("div", "scm");
  const project = el("span", "scf");
  project.append(icon("folder", 12), el("span", "cut", projectOf(chat.project)?.name || chat.project));
  line.append(project);
  const [first, ...rest] = chat.items || [];
  if (first) {
    const tag = el("span", "tg");
    tag.append(glyph(first.kind), el("span", "", String(first.id)));
    line.append(tag);
    if (rest.length) line.append(el("span", "tg", "+" + rest.length));
  }
  return line;
}

function renameField(chat) {
  const input = el("input", "rename");
  input.value = chat.title;
  input.setAttribute("aria-label", t("chatTitle"));
  const finish = async (save) => {
    if (renaming !== chat.id) return;
    renaming = null;
    const title = input.value.trim();
    if (save && title && title !== chat.title) {
      await api(`chats/${chat.id}/rename`, { title }).catch((e) => notice(e.message));
    }
    render();
  };
  input.onkeydown = (e) => {
    if (e.key === "Enter") finish(true);
    if (e.key === "Escape") finish(false);
    e.stopPropagation();
  };
  input.onblur = () => finish(true);
  input.onclick = (e) => e.stopPropagation();
  queueMicrotask(() => input.select());
  return input;
}

function row(chat) {
  const open = state.view.kind === "chat" && state.view.id === chat.id;
  const node = el("div", "sc" + (open ? " on" : ""));
  node.tabIndex = 0;
  node.setAttribute("role", "link");
  const head = el("div", "sch");
  if (renaming === chat.id) {
    head.append(renameField(chat));
  } else {
    head.append(el("span", "sct cut", chat.title), status(chat));
  }
  node.append(head, meta(chat));
  node.onclick = () => show({ kind: "chat", id: chat.id });
  node.onkeydown = (e) => e.key === "Enter" && show({ kind: "chat", id: chat.id });
  node.oncontextmenu = (e) => {
    e.preventDefault();
    chatMenu(chat, e.clientX, e.clientY);
  };
  return node;
}

function chatMenu(chat, x, y) {
  menu(x, y, [
    {
      label: t("rename"),
      run: () => {
        renaming = chat.id;
        render();
      },
    },
    {
      label: t(chat.settled ? "unsettle" : "settle"),
      run: () => api(`chats/${chat.id}/settle`, { settled: !chat.settled }).catch((e) => notice(e.message)),
    },
    { label: t("removeMenu"), danger: true, run: () => confirmRemove(chat) },
  ]);
}

/** Removing deletes files, so it is spelled out and offered last. */
function confirmRemove(chat) {
  const card = dialog("confirm");
  card.append(el("h2", "", t("removeTitle", { id: chat.id, title: chat.title })));
  const what = el("p");
  what.append(t("removeWhat"));
  card.append(what, el("pre", "path", folderOf(chat.id)), el("p", "mu sm", t("removeNote")));
  const actions = el("div", "actions");
  const settle = button(t("settleInstead"), "", async () => {
    closeOverlay();
    await api(`chats/${chat.id}/settle`, { settled: true }).catch((e) => notice(e.message));
  });
  const remove = button(t("removeConfirm"), "bad", async () => {
    closeOverlay();
    await api(`chats/${chat.id}/remove`, {}).catch((e) => notice(e.message));
  });
  const cancel = button(t("cancel"), "", closeOverlay);
  actions.append(cancel, ...(chat.settled ? [] : [settle]), remove);
  card.append(actions);
  cancel.focus();
}

function group(label, className, chats, toggle) {
  const nodes = [];
  if (label) {
    const head = el(toggle ? "button" : "div", "grp");
    head.append(el("span", className, label), el("span", "", String(chats.length)));
    if (toggle) {
      head.type = "button";
      head.append(el("span", "", toggle.open ? "▾" : "▸"));
      head.setAttribute("aria-expanded", String(toggle.open));
      head.onclick = toggle.run;
    }
    nodes.push(head);
  }
  if (!toggle || toggle.open) nodes.push(...chats.map(row));
  return nodes;
}

export function render() {
  const typingATitle = renaming && document.activeElement?.classList.contains("rename");
  if (typingATitle) return;
  const all = [...state.chats.values()].sort((a, b) => b.updated - a.updated);
  const active = all.filter((c) => !c.settled);
  const waiting = active.filter((c) => c.pending?.length);
  const working = active.filter((c) => c.running && !c.pending?.length);
  const idle = active.filter((c) => !c.running && !c.pending?.length);
  const settled = all.filter((c) => c.settled);
  const nodes = group("", "", [...waiting, ...idle]);
  if (working.length) nodes.push(...group(t("working"), "work", working));
  if (settled.length) {
    const toggle = {
      open: settledOpen,
      run: () => {
        settledOpen = !settledOpen;
        render();
      },
    };
    nodes.push(...group(t("settled"), "", settled, toggle));
  }
  if (!all.length) nodes.push(el("p", "mu sm empty-list", t("noChats")));
  list.replaceChildren(...nodes);
}

watch(render);
setInterval(render, 60000);
