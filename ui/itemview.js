// One work item and every chat it is attached to.

import { $, el, link } from "./dom.js";
import { lang, t } from "./i18n.js";
import { glyph, kindLabel } from "./icons.js";
import { button } from "./overlay.js";
import { waitingLabel } from "./sidebar.js";
import { modelLabel, projectOf, resetDraft, show, state, watch } from "./state.js";

const view = $("view-item");

function chatRow(chat) {
  const row = el("button", "row chat-row");
  row.type = "button";
  const kind = chat.pending?.length ? "d-wait" : chat.running ? "d-work" : "";
  const text = el("div", "grow");
  const sub = `${modelLabel(chat.provider, chat.settings)} · ${projectOf(chat.project)?.name || chat.project}`;
  text.append(el("strong", "", chat.title), el("div", "mu sm", sub));
  const waiting = waitingLabel(chat);
  const when = new Date(chat.updated).toLocaleDateString(lang, { day: "numeric", month: "short" });
  row.append(el("span", "dot " + kind), el("span", "mono mu", chat.id), text);
  row.append(el("span", waiting ? "wait sm" : "mu sm", waiting || when), el("span", "mono sm", "≈$" + (chat.cost_usd || 0).toFixed(2)));
  row.onclick = () => show({ kind: "chat", id: chat.id });
  return row;
}

function draw(item) {
  const card = el("div", "card item-card");
  const head = el("div", "item-head");
  head.append(glyph(item.kind), el("span", "mu", `${kindLabel(item.kind)} ${item.id}`), el("span", "tag", item.state), el("span", "grow"));
  const open = link(item.url, t("openInTracker") + " ↗");
  if (open) head.append(open);
  card.append(head, el("h1", "", item.title));

  const chats = [...state.chats.values()].filter((c) => c.items.some((i) => i.id === item.id)).sort((a, b) => b.updated - a.updated);
  const bar = el("div", "item-bar");
  const fresh = button(t("newChatWithItem"), "pri", () => {
    resetDraft();
    state.draft.items = [item];
    show({ kind: "new" });
  });
  bar.append(el("strong", "grow", t("chatsWithItem", { n: chats.length })), fresh);

  const list = el("div", "card item-chats");
  if (chats.length) list.append(...chats.map(chatRow));
  else list.append(el("p", "mu pad", t("noChatsWithItem")));
  const box = el("div", "item-box");
  box.append(card, bar, list);
  view.replaceChildren(box);
}

watch(() => {
  const here = state.view.kind === "item";
  view.hidden = !here;
  if (here) draw(state.view.item);
});
