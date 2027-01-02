// The page: loads the state, keeps it up to date from live events, and wires
// the few global controls. Each part of the screen lives in its own module
// and redraws itself when the state changes.

import { api, hasToken, subscribe } from "./api.js";
import { $, notice } from "./dom.js";
import { localize, t } from "./i18n.js";
import { closeOverlay, overlayOpen } from "./overlay.js";
import { openPalette } from "./palette.js";
import { openSettings } from "./settings.js";
import { changed, resetDraft, show, state } from "./state.js";
import { onEvent as chatEvent } from "./chatview.js";
import "./sidebar.js";
import "./newchat.js";
import "./itemview.js";

function setTheme(theme) {
  document.body.className = theme;
  localStorage.setItem("workbench.theme", theme);
  $("theme").textContent = t(theme === "dark" ? "lightTheme" : "darkTheme");
}

const savedTheme = localStorage.getItem("workbench.theme");
const systemDark = window.matchMedia("(prefers-color-scheme: dark)").matches;

/** How each live event changes what the interface knows. */
const updates = {
  chat_changed(ev) {
    const known = state.chats.get(ev.chat) || { running: false, pending: [] };
    state.chats.set(ev.chat, { ...known, ...ev.data });
    state.nextNumber = Math.max(state.nextNumber, ev.data.number + 1);
  },
  removed(ev) {
    state.chats.delete(ev.chat);
    if (state.view.kind === "chat" && state.view.id === ev.chat) state.view = { kind: "new" };
  },
  project(ev) {
    if (!state.projects.some((p) => p.id === ev.project.id)) state.projects.push(ev.project);
  },
  status(ev) {
    const chat = state.chats.get(ev.chat);
    if (chat) chat.running = ev.running;
  },
  request(ev) {
    const chat = state.chats.get(ev.chat);
    if (chat && !chat.pending.some((r) => r.request_id === ev.request_id)) chat.pending.push(ev);
  },
  request_done(ev) {
    const chat = state.chats.get(ev.chat);
    if (chat) chat.pending = chat.pending.filter((r) => r.request_id !== ev.request_id);
  },
};

function onEvent(ev) {
  const update = updates[ev.type];
  update?.(ev);
  chatEvent(ev);
  if (update) changed();
}

async function loadState() {
  const data = await api("state");
  state.projects = data.projects;
  state.providers = data.providers;
  state.stages = data.stages;
  state.tracker = data.tracker;
  state.nextNumber = data.next_number;
  state.chatsFolder = data.chats_folder || "";
  state.chats = new Map(data.chats.map((chat) => [chat.id, chat]));
  if (state.view.kind === "chat" && !state.chats.has(state.view.id)) state.view = { kind: "new" };
  if (!state.draft.provider) resetDraft();
  notice("");
  changed();
}

function newChat() {
  closeOverlay();
  show({ kind: "new" });
}

document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openPalette();
  } else if (e.key === "Escape" && overlayOpen()) {
    closeOverlay();
  }
});

localize();
setTheme(savedTheme || (systemDark ? "dark" : "light"));
$("theme").onclick = () => setTheme(document.body.className === "dark" ? "light" : "dark");
$("new-chat").onclick = newChat;
$("open-search").onclick = () => openPalette();
$("open-settings").onclick = openSettings;

if (!hasToken()) {
  notice(t("needToken"));
} else {
  loadState().catch((e) => notice(e.message));
  subscribe({
    onEvent,
    onOpen: () => loadState().catch((e) => notice(e.message)),
    onError: () => notice(t("lostConnection")),
  });
}
