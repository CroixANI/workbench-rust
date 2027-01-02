// Ctrl+K: one search over chats and Azure DevOps work items. Chats are found
// at once; the tracker is asked after a pause in typing or on Enter, because
// every question to it takes seconds.

import { api } from "./api.js";
import { el, notice } from "./dom.js";
import { t } from "./i18n.js";
import { glyph } from "./icons.js";
import { button, closeOverlay, dialog } from "./overlay.js";
import { projectOf, show, state } from "./state.js";

const PAUSE_MS = 700;
const MOST_CHATS = 6;

/** Where "Attach" puts an item: the chat asked for, else the chat or draft on screen. */
function target(asked) {
  if (asked) return asked;
  if (state.view.kind === "chat") return state.view.id;
  return state.view.kind === "new" ? "draft" : null;
}

function isAttached(where, id) {
  const items = where === "draft" ? state.draft.items : state.chats.get(where)?.items;
  return Boolean(items?.some((i) => i.id === id));
}

function marker(chat) {
  const kind = chat.pending?.length ? "d-wait" : chat.running ? "d-work" : "";
  return el("span", "dot " + kind);
}

function chatRow(chat) {
  const row = el("button", "row");
  row.type = "button";
  row.append(marker(chat), el("span", "mono mu", chat.id), el("span", "grow cut", chat.title));
  row.append(el("span", "mu sm", projectOf(chat.project)?.name || ""));
  row.onclick = () => {
    closeOverlay();
    show({ kind: "chat", id: chat.id });
  };
  return row;
}

function itemRow(item, where, done) {
  const row = el("div", "row item");
  row.append(glyph(item.kind), el("span", "mu sm", String(item.id)), el("span", "grow cut", item.title), el("span", "mu sm", item.state));
  if (where) {
    const attach = button(t(isAttached(where, item.id) ? "attached" : "attach"), "link", async () => {
      attach.disabled = true;
      try {
        if (where === "draft") state.draft.items.push(item);
        else await api(`chats/${where}/attach`, { item: item.id });
        attach.textContent = t("attached");
        done?.();
      } catch (e) {
        notice(e.message);
        attach.disabled = false;
      }
    });
    attach.disabled = isAttached(where, item.id);
    row.append(attach);
  }
  row.append(
    button(t("chats"), "", () => {
      closeOverlay();
      show({ kind: "item", item });
    }),
  );
  return row;
}

function matchingChats(query) {
  const words = query.toLowerCase();
  if (!words) return [];
  const matches = (chat) =>
    chat.title.toLowerCase().includes(words) ||
    chat.id.toLowerCase().includes(words) ||
    chat.items.some((i) => String(i.id) === words.replace("#", ""));
  return [...state.chats.values()].filter(matches).slice(0, MOST_CHATS);
}

/** `options.attachTo`: a chat id or "draft"; `options.done` runs after an item is attached. */
export function openPalette(options = {}) {
  const where = target(options.attachTo);
  const card = dialog("palette");
  const input = el("input");
  input.type = "text";
  input.placeholder = t("searchPlaceholder");
  input.setAttribute("aria-label", t("searchPlaceholder"));
  const head = el("div", "palette-head");
  head.append(input, button(t("close"), "", closeOverlay));
  const results = el("div", "results");
  card.append(head, results);

  let asked = 0;
  let timer = 0;
  let found = { status: "idle", items: [] };

  const trackerPart = () => {
    const nodes = [el("div", "grp", t("trackerItems"))];
    if (!state.tracker.configured) nodes.push(el("p", "mu sm pad", t("trackerNotSet")));
    else if (found.status === "idle") nodes.push(el("p", "mu sm pad", t("searchHint")));
    else if (found.status === "asking") {
      const wait = el("p", "mu sm pad waitline");
      wait.append(el("span", "spin"), el("span", "", t("askingTracker")));
      nodes.push(wait);
    } else if (found.status === "error") nodes.push(el("p", "error sm pad", found.error));
    else if (!found.items.length) nodes.push(el("p", "mu sm pad", t("nothingFound")));
    else nodes.push(...found.items.map((item) => itemRow(item, where, options.done)));
    return nodes;
  };

  const draw = () => {
    const chats = matchingChats(input.value.trim());
    const nodes = chats.length ? [el("div", "grp", t("chats")), ...chats.map(chatRow)] : [];
    results.replaceChildren(...nodes, ...trackerPart());
  };

  const ask = async () => {
    clearTimeout(timer);
    const text = input.value.trim();
    if (text.length < 2 || !state.tracker.configured) return;
    const mine = ++asked;
    found = { status: "asking", items: [] };
    draw();
    try {
      const reply = await api("tracker/search", { text });
      if (mine === asked) found = { status: "done", items: reply.items };
    } catch (e) {
      if (mine === asked) found = { status: "error", items: [], error: e.message };
    }
    if (mine === asked) draw();
  };

  input.oninput = () => {
    clearTimeout(timer);
    asked += 1;
    found = { status: "idle", items: [] };
    draw();
    timer = setTimeout(ask, PAUSE_MS);
  };
  input.onkeydown = (e) => e.key === "Enter" && ask();
  draw();
  input.focus();
}
