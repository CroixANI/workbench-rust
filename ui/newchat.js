// The "new chat" screen: nothing to pick first. Type the task, choose the
// assistant and the project under the field, attach work items now or later.

import { api } from "./api.js";
import { $, el, notice } from "./dom.js";
import { t } from "./i18n.js";
import { glyph } from "./icons.js";
import { button } from "./overlay.js";
import { openPalette } from "./palette.js";
import { modelPicker, projectPicker, stagePicker } from "./pickers.js";
import { rememberDraft, resetDraft, show, state, watch } from "./state.js";

const view = $("view-new");
let drawn = false;

function chip(item) {
  const node = el("span", "chip");
  node.append(glyph(item.kind), el("span", "cut", `${item.id} ${item.title}`));
  const remove = el("button", "x", "×");
  remove.type = "button";
  remove.setAttribute("aria-label", t("detach"));
  remove.onclick = () => {
    state.draft.items = state.draft.items.filter((i) => i.id !== item.id);
    draw();
  };
  node.append(remove);
  return node;
}

async function start(input, send) {
  const draft = state.draft;
  const project = state.projects.find((p) => p.id === draft.project);
  if (!project) return notice(t("pickProjectFirst"));
  send.disabled = true;
  try {
    const chat = await api("chats", {
      provider: draft.provider,
      folder: project.path,
      settings: draft.settings,
      text: input.value,
      stage: draft.stage,
      items: draft.items.map((i) => i.id),
    });
    notice("");
    rememberDraft();
    state.chats.set(chat.id, { ...chat, running: true, pending: [] });
    state.nextNumber = chat.number + 1;
    resetDraft();
    drawn = false;
    show({ kind: "chat", id: chat.id });
  } catch (e) {
    notice(e.message);
    send.disabled = false;
  }
}

function draw() {
  const draft = state.draft;
  const input = el("textarea");
  input.placeholder = t("describeTask");
  input.setAttribute("aria-label", t("describeTask"));
  input.value = draft.text;
  input.oninput = () => (draft.text = input.value);

  const send = button(t("send"), "pri", () => start(input, send));
  input.onkeydown = (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      start(input, send);
    }
  };
  const model = modelPicker({
    provider: draft.provider,
    settings: draft.settings,
    set: (provider, settings) => Object.assign(draft, { provider, settings }),
  });
  const stage = stagePicker({ stage: draft.stage, set: (id) => (draft.stage = id) });
  const tools = el("div", "tools");
  tools.append(model, stage, el("span", "grow"), send);
  const card = el("div", "card compose");
  card.append(input, tools);

  const attach = button(t("attachItem"), "dashed", () => openPalette({ attachTo: "draft", done: draw }));
  const under = el("div", "under");
  under.append(projectPicker({ project: draft.project, set: (id) => (draft.project = id) }), ...draft.items.map(chip), attach);

  const box = el("div", "start-box");
  box.append(el("h1", "", t("startTitle")), el("p", "mu", t("startHint", { id: "WB-" + state.nextNumber })), card, under);
  view.replaceChildren(box);
  input.focus();
  drawn = true;
}

watch(() => {
  const here = state.view.kind === "new";
  view.hidden = !here;
  if (here && !drawn) draw();
  if (!here) drawn = false;
});

export const redrawNewChat = () => state.view.kind === "new" && draw();
