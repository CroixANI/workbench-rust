// The conversation view. One entry in `renderers` per event type: to show a
// new kind of event, add a function there.

import { api } from "./api.js";
import { $, el, link, notice } from "./dom.js";
import { t } from "./i18n.js";
import { glyph, kindLabel } from "./icons.js";
import { markdown } from "./markdown.js";
import { button } from "./overlay.js";
import { state } from "./state.js";

const log = $("log");
const tools = new Map(); // tool call id -> its <details>
const live = { node: null, text: "", frame: 0 }; // the assistant message being streamed

const nearBottom = () => log.scrollHeight - log.scrollTop - log.clientHeight < 120;
const scrollToEnd = () => (log.scrollTop = log.scrollHeight);

function append(node) {
  const stick = nearBottom();
  log.querySelector(".empty")?.remove();
  log.append(node);
  if (stick) scrollToEnd();
}

/** The streamed text is replaced by the final message, so drop the draft. */
function dropLive() {
  cancelAnimationFrame(live.frame);
  live.node?.remove();
  Object.assign(live, { node: null, text: "", frame: 0 });
}

/** A short one-line description of a tool call for its collapsed row. */
function summarize(input) {
  if (input == null) return "";
  if (typeof input !== "object") return String(input);
  if (Array.isArray(input.questions)) return input.questions.map((q) => q.question).join(" · ");
  const main = input.command ?? input.file_path ?? input.path ?? input.pattern ?? input.query ?? input.url ?? input.description ?? input.prompt;
  return typeof main === "string" ? main : JSON.stringify(input);
}

const renderers = {
  user(ev) {
    append(el("div", "msg user", ev.text));
    if (!ev.sent) return;
    // What the program added to the message (a stage prompt, attached items) is never hidden.
    const sent = el("details", "sent");
    sent.append(el("summary", "mu sm", t("whatWasSent")), el("pre", "", ev.sent));
    append(sent);
  },
  assistant(ev) {
    dropLive();
    const node = el("div", "msg assistant");
    node.innerHTML = markdown(ev.text);
    append(node);
  },
  delta(ev) {
    if (!live.node) {
      live.node = el("div", "msg assistant");
      append(live.node);
    }
    live.text += ev.text;
    // Chunks arrive faster than the screen refreshes: redraw once per frame.
    live.frame ||= requestAnimationFrame(() => {
      live.frame = 0;
      if (!live.node) return;
      const stick = nearBottom();
      live.node.innerHTML = markdown(live.text);
      if (stick) scrollToEnd();
    });
  },
  tool(ev) {
    dropLive();
    const node = el("details", "tool");
    const summary = el("summary");
    summary.append(el("b", "", ev.name), el("span", "", summarize(ev.input)));
    node.append(summary, el("pre", "", JSON.stringify(ev.input, null, 2)));
    tools.set(ev.id, node);
    append(node);
  },
  tool_result(ev) {
    const node = tools.get(ev.id);
    if (!node) return;
    node.classList.toggle("failed", ev.is_error);
    node.append(el("pre", "", ev.text || t("noOutput")));
  },
  error(ev) {
    dropLive();
    append(el("div", "error", ev.text));
  },
  suggestion(ev) {
    append(suggestion(ev));
  },
};

/** "You mentioned #4120. Attach it?": a guess is offered, never applied by itself. */
function suggestion(ev) {
  const item = ev.item;
  const card = el("div", "card suggest");
  const text = el("div", "grow");
  text.append(el("span", "", t("mentioned", { id: item.id, kind: kindLabel(item.kind), title: item.title, state: item.state }) + " "));
  const open = link(item.url, t("open") + " ↗");
  if (open) text.append(open);
  const attached = () => state.chats.get(ev.chat)?.items?.some((i) => i.id === item.id);
  const attach = button(t(attached() ? "attached" : "attach"), "pri", async () => {
    attach.disabled = true;
    try {
      await api(`chats/${ev.chat}/attach`, { item: item.id });
      attach.textContent = t("attached");
    } catch (e) {
      notice(e.message);
      attach.disabled = false;
    }
  });
  attach.disabled = Boolean(attached());
  card.append(glyph(item.kind), text, attach);
  return card;
}

export function show(ev) {
  renderers[ev.type]?.(ev);
}

/** Replace the view with a chat's saved events. */
export function load(events) {
  dropLive();
  tools.clear();
  log.replaceChildren();
  events.forEach(show);
  scrollToEnd();
}

/** The turn ended. Text still streaming (a stopped turn) stays as it was. */
export function finishTurn() {
  Object.assign(live, { node: null, text: "" });
}
