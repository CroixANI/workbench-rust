// The conversation view. One entry in `renderers` per event type: to show a
// new kind of event, add a function there.

import { $, el } from "./dom.js";
import { t } from "./i18n.js";
import { markdown } from "./markdown.js";
import { requestCard } from "./requests.js";

const log = $("log");
const tools = new Map(); // tool call id -> its <details>
const requests = new Map(); // request id -> its card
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
  request(ev) {
    if (requests.has(ev.request_id)) return;
    const card = requestCard(ev);
    requests.set(ev.request_id, card);
    append(card);
    scrollToEnd();
  },
  request_done(ev) {
    requests.get(ev.request_id)?.remove();
    requests.delete(ev.request_id);
  },
};

export function show(ev) {
  renderers[ev.type]?.(ev);
}

/** Replace the view with a discussion's saved events and waiting requests.
 *  `emptyText` is shown while there is nothing to show. */
export function load(events, pending, emptyText) {
  dropLive();
  tools.clear();
  requests.clear();
  log.replaceChildren();
  if (!events.length && emptyText) log.append(el("p", "empty", emptyText));
  events.forEach(show);
  pending.forEach(show);
  scrollToEnd();
}

/** The turn ended. Text still streaming (a stopped turn) stays as it was. */
export function finishTurn() {
  Object.assign(live, { node: null, text: "" });
}
