// The small choosers under the message field: assistant with its options,
// project, and stage prompt. Each is a button that opens a popover.

import { api } from "./api.js";
import { el, notice } from "./dom.js";
import { pick, t } from "./i18n.js";
import { icon } from "./icons.js";
import { button, closeOverlay, popover } from "./overlay.js";
import { modelLabel, providerOf, state } from "./state.js";

function column(title, entries, chosen, choose) {
  const box = el("div", "col");
  box.append(el("div", "grp", title));
  for (const entry of entries) {
    const row = el("button", "row" + (entry.value === chosen ? " on" : ""));
    row.type = "button";
    row.append(el("span", "cut", entry.label), el("span", "", entry.value === chosen ? "✓" : ""));
    row.disabled = Boolean(entry.disabled);
    row.onclick = () => choose(entry.value);
    box.append(row);
  }
  return box;
}

/**
 * The assistant and its options, one column each; a click applies at once.
 * `target`: {provider, settings, lockProvider, set(provider, settings)}.
 */
export function modelPicker(target) {
  const node = el("button", "btn picker");
  node.type = "button";
  const label = el("span");
  node.append(label, el("span", "caret", "▾"));
  const refresh = () => (label.textContent = modelLabel(target.provider, target.settings, !target.compact));
  const open = () => {
    const card = popover(node, "columns");
    const draw = () => {
      const providers = state.providers.map((p) => ({
        value: p.name,
        label: p.name.charAt(0).toUpperCase() + p.name.slice(1),
        disabled: target.lockProvider && p.name !== target.provider,
      }));
      const pickProvider = (name) => apply(name, name === target.provider ? target.settings : {});
      const columns = [column(t("assistant"), providers, target.provider, pickProvider)];
      for (const option of providerOf(target.provider)?.options || []) {
        const entries = option.choices.map((c) => ({ value: c.value, label: c.label }));
        const chosen = target.settings?.[option.id] ?? "";
        columns.push(column(option.label, entries, chosen, (value) => apply(target.provider, { ...target.settings, [option.id]: value })));
      }
      card.replaceChildren(...columns);
    };
    const apply = async (provider, settings) => {
      try {
        await target.set(provider, settings);
        Object.assign(target, { provider, settings });
        refresh();
        draw();
      } catch (e) {
        notice(e.message);
      }
    };
    draw();
  };
  node.onclick = open;
  refresh();
  return node;
}

/** Which stage's prompt goes with the next message. `target`: {stage, set(stage)}. */
export function stagePicker(target) {
  const node = el("button", "btn picker");
  node.type = "button";
  const label = el("span");
  node.append(label, el("span", "caret", "▾"));
  const title = (id) => pick(state.stages.find((s) => s.id === id)?.title) || t("noStage");
  const refresh = () => (label.textContent = target.stage ? title(target.stage) : t("noStage"));
  node.title = t("stageHint");
  node.onclick = () => {
    const card = popover(node, "menu");
    const entries = [{ value: "", label: t("noStage") }, ...state.stages.map((s) => ({ value: s.id, label: pick(s.title) }))];
    card.append(
      column(t("stage"), entries, target.stage, (value) => {
        target.set(value);
        target.stage = value;
        refresh();
        closeOverlay();
      }),
    );
  };
  refresh();
  return node;
}

/** The project the new chat works in. `target`: {project, set(id)}. */
export function projectPicker(target) {
  const node = el("button", "btn picker project");
  node.type = "button";
  const label = el("strong");
  node.append(icon("folder"), label, el("span", "caret", "▾"));
  const refresh = () => (label.textContent = state.projects.find((p) => p.id === target.project)?.name || t("pickProject"));
  const choose = (id) => {
    target.set(id);
    target.project = id;
    refresh();
    closeOverlay();
  };
  node.onclick = () => {
    const card = popover(node, "projects");
    card.append(el("div", "grp", t("projectsHere")));
    for (const project of state.projects) {
      const row = el("button", "row" + (project.id === target.project ? " on" : ""));
      row.type = "button";
      row.append(el("strong", "", project.name), el("span", "mono mu cut", project.path), el("span", "", project.id === target.project ? "✓" : ""));
      row.onclick = () => choose(project.id);
      card.append(row);
    }
    card.append(addProject(choose));
  };
  refresh();
  return node;
}

function addProject(choose) {
  const form = el("form", "add-project");
  const input = el("input");
  input.type = "text";
  input.placeholder = t("projectFolder");
  input.setAttribute("aria-label", t("projectFolder"));
  const add = button(t("addProject"), "", null);
  add.type = "submit";
  form.append(input, add);
  form.onsubmit = async (e) => {
    e.preventDefault();
    try {
      const project = await api("projects", { folder: input.value.trim() });
      if (!state.projects.some((p) => p.id === project.id)) state.projects.push(project);
      choose(project.id);
    } catch (error) {
      notice(error.message);
    }
  };
  return form;
}
