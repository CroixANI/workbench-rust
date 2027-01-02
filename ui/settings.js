// Settings: the Azure DevOps connection and the interface language.

import { api } from "./api.js";
import { el } from "./dom.js";
import { lang, languages, setLang, t } from "./i18n.js";
import { button, closeOverlay, dialog } from "./overlay.js";
import { state } from "./state.js";

function field(label, value, placeholder) {
  const box = el("label", "field");
  const input = el("input");
  input.type = "text";
  input.value = value || "";
  input.placeholder = placeholder || "";
  box.append(el("span", "sm mu", label), input);
  return { box, input };
}

export function openSettings() {
  const card = dialog("settings");
  const form = el("form");
  const organization = field(t("trackerOrganization"), state.tracker.organization, "https://dev.azure.com/name");
  const project = field(t("trackerProject"), state.tracker.project, "");
  const problem = el("p", "error sm");

  const language = el("label", "field");
  const select = el("select");
  for (const code of languages) {
    const option = el("option", "", code === "ru" ? "Русский" : "English");
    option.value = code;
    option.selected = code === lang;
    select.append(option);
  }
  language.append(el("span", "sm mu", t("language")), select);

  const save = button(t("save"), "pri", null);
  save.type = "submit";
  const actions = el("div", "actions");
  actions.append(button(t("cancel"), "", closeOverlay), save);
  form.append(el("h2", "", t("settings")), el("h3", "", "Azure DevOps"), el("p", "mu sm", t("trackerLoginHint")));
  form.append(organization.box, project.box, problem, el("h3", "", t("interface")), language, actions);
  form.onsubmit = async (e) => {
    e.preventDefault();
    try {
      const wanted = { organization: organization.input.value, project: project.input.value };
      const untouched = !wanted.organization.trim() && !wanted.project.trim() && !state.tracker.configured;
      if (!untouched) state.tracker = await api("tracker", wanted);
      if (select.value !== lang) return setLang(select.value);
      closeOverlay();
    } catch (error) {
      problem.textContent = error.message;
    }
  };
  card.append(form);
  organization.input.focus();
}
