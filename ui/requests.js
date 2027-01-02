// What the assistant is waiting on, shown where the message field normally is:
// a question to answer (one at a time) or a tool to allow.
//
// A question is drawn by its `type`: each type has one entry in `questionFields`
// that draws it and reads the answer back. To support a new kind of question,
// add an entry there.

import { api } from "./api.js";
import { el, notice } from "./dom.js";
import { t, tOr } from "./i18n.js";
import { button } from "./overlay.js";

async function answer(ev, dock, body) {
  const buttons = dock.querySelectorAll("button");
  buttons.forEach((b) => (b.disabled = true));
  try {
    await api(`chats/${ev.chat}/respond`, { request_id: ev.request_id, ...body });
    notice("");
  } catch (e) {
    notice(e.message);
    buttons.forEach((b) => (b.disabled = false));
  }
}

const stop = (ev) => api(`chats/${ev.chat}/interrupt`, {}).catch((e) => notice(e.message));

/**
 * type -> { render(question) -> element, read(element, question) -> answer text, or "" if unanswered }
 */
export const questionFields = {
  // One or several of the offered options, or a free-text answer instead.
  choice: {
    render(q) {
      const box = el("div", "opts");
      (q.options || []).forEach((option, index) => {
        const row = el("button", "opt");
        row.type = "button";
        row.dataset.value = option.label;
        row.setAttribute("aria-pressed", "false");
        row.append(el("span", "key", String(index + 1)), el("span", "", option.label));
        if (option.description) row.append(el("span", "mu sm", option.description));
        row.onclick = () => {
          if (!q.multiSelect) box.querySelectorAll(".opt.sel").forEach((other) => other !== row && mark(other, false));
          mark(row, !row.classList.contains("sel"));
        };
        box.append(row);
      });
      return box;
    },
    read(box, q, typed) {
      const picked = [...box.querySelectorAll(".opt.sel")].map((n) => n.dataset.value);
      if (typed && q.multiSelect) picked.push(typed);
      return typed && !q.multiSelect ? typed : picked.join(", ");
    },
  },
};

function mark(row, selected) {
  row.classList.toggle("sel", selected);
  row.setAttribute("aria-pressed", String(selected));
  row.firstChild.textContent = selected ? "✓" : String([...row.parentNode.children].indexOf(row) + 1);
}

function questionDock(ev) {
  const dock = el("form", "dock");
  const questions = ev.input?.questions || [];
  const answers = {};
  let at = 0;

  const draw = () => {
    const q = questions[at];
    const field = questionFields[q.type] || questionFields.choice;
    const head = el("div", "dh");
    head.append(el("strong", "grow", q.question), el("span", "mu sm", t(q.multiSelect ? "chooseAny" : "chooseOne")));
    head.append(el("span", "wait sm", t("nOfM", { n: at + 1, m: questions.length })));
    const body = field.render(q);

    const own = el("input", "own");
    own.type = "text";
    own.placeholder = t("ownAnswer");
    own.setAttribute("aria-label", t("ownAnswer"));
    const last = at === questions.length - 1;
    const next = button(t(last ? "sendAnswers" : "next"), "pri", null);
    next.type = "submit";
    const explain = button(t("explainThis"), "link acc", () =>
      answer(ev, dock, { option_id: "deny", message: t("explainRequest", { question: q.question }) }),
    );
    const skip = button(t("skip"), "link", () => answer(ev, dock, { option_id: "deny", message: "The user chose not to answer these questions." }));
    const foot = el("div", "df");
    foot.append(own, explain, skip, button(t("stop"), "link", () => stop(ev)), next);
    dock.replaceChildren(head, body, foot);
    dock.onsubmit = (e) => {
      e.preventDefault();
      const value = field.read(body, q, own.value.trim());
      if (!value) return notice(t("pleaseAnswer"));
      notice("");
      answers[q.question] = value;
      if (!last) {
        at += 1;
        return draw();
      }
      answer(ev, dock, { option_id: "allow", answers });
    };
  };
  if (questions.length) draw();
  return dock;
}

function permissionDock(ev) {
  const dock = el("section", "dock");
  const input = ev.input?.command ?? (typeof ev.input === "string" ? ev.input : JSON.stringify(ev.input, null, 2));
  const head = el("div", "dh");
  head.append(el("strong", "grow", t("allowTool", { tool: ev.tool })));
  const foot = el("div", "df");
  foot.append(el("span", "mu sm grow", t("nothingRuns")));
  for (const option of ev.options || []) {
    const allow = String(option.kind).startsWith("allow");
    foot.append(button(tOr("choice." + option.id, option.name), allow ? "pri" : "", () => answer(ev, dock, { option_id: option.id })));
  }
  dock.append(head, el("pre", "mono", input), foot);
  return dock;
}

/** request kind -> dock builder */
const docks = { questions: questionDock, permission: permissionDock };

export function requestDock(ev) {
  return (docks[ev.kind] || permissionDock)(ev);
}
