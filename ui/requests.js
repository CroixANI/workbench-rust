// Cards for things the agent is waiting on: tool approvals and question forms.
//
// A question form is built from JSON: each question has a `type`, and each type
// has one entry in `questionFields` that draws it and reads the answer back.
// To support a new kind of question, add an entry there.

import { api } from "./api.js";
import { el, notice } from "./dom.js";
import { t, tOr } from "./i18n.js";

async function answer(ev, card, body) {
  const buttons = card.querySelectorAll("button");
  buttons.forEach((b) => (b.disabled = true));
  try {
    await api(`sessions/${ev.session}/respond`, { request_id: ev.request_id, ...body });
    notice("");
  } catch (e) {
    notice(e.message);
    buttons.forEach((b) => (b.disabled = false));
  }
}

/**
 * type -> { render(question, index) -> element, read(element, question) -> answer text, or "" if unanswered }
 */
export const questionFields = {
  // One or several of the offered options, or a free-text answer instead.
  choice: {
    render(q, index) {
      const box = el("div");
      for (const option of q.options || []) {
        const row = el("label", "option");
        const input = el("input");
        input.type = q.multiSelect ? "checkbox" : "radio";
        input.name = "q" + index;
        input.value = option.label;
        row.append(input, el("span", "", option.label));
        if (option.description) row.append(el("small", "", option.description));
        box.append(row);
      }
      const other = el("input", "other");
      other.type = "text";
      other.placeholder = t("otherAnswer");
      other.setAttribute("aria-label", t("otherAnswer") + ": " + q.question);
      box.append(other);
      return box;
    },
    read(box, q) {
      const picked = [...box.querySelectorAll("input:checked")].map((n) => n.value);
      const other = box.querySelector("input.other").value.trim();
      if (other && q.multiSelect) picked.push(other);
      return other && !q.multiSelect ? other : picked.join(", ");
    },
  },
};

function questionCard(ev) {
  const card = el("form", "card");
  const questions = ev.input?.questions || [];
  const fields = questions.map((q, index) => {
    const field = questionFields[q.type] || questionFields.choice;
    const set = el("fieldset");
    const body = field.render(q, index);
    set.append(el("legend", "", q.header || t("question", { n: index + 1 })), el("p", "q", q.question), body);
    card.append(set);
    return { q, field, body };
  });

  const actions = el("div", "actions");
  const submit = el("button", "primary", t("sendAnswers"));
  submit.type = "submit";
  const skip = el("button", "", t("skipQuestions"));
  skip.type = "button";
  skip.onclick = () => answer(ev, card, { option_id: "deny", message: "The user chose not to answer these questions." });
  actions.append(submit, skip);
  card.append(actions);

  card.onsubmit = (e) => {
    e.preventDefault();
    const answers = {};
    for (const { q, field, body } of fields) {
      const value = field.read(body, q);
      if (!value) return notice(t("pleaseAnswer", { question: q.question }));
      answers[q.question] = value;
    }
    answer(ev, card, { option_id: "allow", answers });
  };
  return card;
}

function permissionCard(ev) {
  const card = el("section", "card");
  const input = typeof ev.input === "string" ? ev.input : JSON.stringify(ev.input, null, 2);
  card.append(el("h2", "", t("allowTool", { tool: ev.tool })), el("pre", "", input));
  const actions = el("div", "actions");
  for (const option of ev.options || []) {
    const button = el("button", String(option.kind).startsWith("allow") ? "primary" : "", tOr("choice." + option.id, option.name));
    button.type = "button";
    button.onclick = () => answer(ev, card, { option_id: option.id });
    actions.append(button);
  }
  card.append(actions);
  return card;
}

/** request kind -> card builder */
const cards = { questions: questionCard, permission: permissionCard };

export function requestCard(ev) {
  return (cards[ev.kind] || permissionCard)(ev);
}
