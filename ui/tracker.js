// The Azure DevOps tab: work items in the first column, and in the second
// either the connection settings or one work item with its "Start" button.
// Starting makes a task out of the item; everything after that is app.js.

import { api } from "./api.js";
import { el, link, notice } from "./dom.js";
import { t } from "./i18n.js";

export const tracker = {
  config: {}, // {organization, project, query, configured, default_query}
  items: null, // null until the list has been loaded once
  loading: false,
  error: "",
  selected: null, // id of the work item shown in the second column
  editing: false, // the settings form is open
};

// Set by app.js: {tasks(), defaultFolder(), render(), openTask(task)}.
let app;
export function connect(hooks) {
  app = hooks;
}

/** The task that was made from this work item, if any. */
function taskOf(item) {
  const from = (source) => source?.kind === "azure" && source.id === item.id && source.organization === tracker.config.organization;
  return app.tasks().find((task) => from(task.source));
}

export async function load() {
  Object.assign(tracker, { loading: true, error: "" });
  app.render();
  try {
    tracker.items = (await api("tracker/items")).items;
  } catch (e) {
    tracker.error = e.message;
  }
  tracker.loading = false;
  app.render();
}

function button(textKey, onClick, className = "") {
  const node = el("button", className, t(textKey));
  node.type = "button";
  node.onclick = onClick;
  return node;
}

/* ---------- first column ---------- */

export function list() {
  if (!tracker.config.configured) return [el("p", "hint", t("trackerSetup"))];
  const bar = el("div", "bar");
  const refresh = button("trackerRefresh", load);
  refresh.disabled = tracker.loading;
  bar.append(
    refresh,
    button("trackerSettings", () => {
      tracker.editing = true;
      app.render();
    }),
  );
  const nodes = [bar];
  if (tracker.error) nodes.push(el("p", "hint error", tracker.error));
  if (tracker.loading) nodes.push(el("p", "hint", t("trackerLoading")));
  else if (tracker.items && !tracker.items.length && !tracker.error) nodes.push(el("p", "hint", t("trackerEmpty")));
  for (const item of tracker.items ?? []) {
    const row = el("button", "row");
    row.type = "button";
    if (item.id === tracker.selected && !tracker.editing) row.setAttribute("aria-current", "true");
    const sub = el("span", "sub");
    if (taskOf(item)) sub.append(el("span", "badge", t("trackerImported")));
    sub.append(el("span", "", `${item.kind} ${item.id} · ${item.state}`));
    row.append(el("span", "title", item.title), sub);
    row.onclick = () => {
      Object.assign(tracker, { selected: item.id, editing: false });
      app.render();
    };
    nodes.push(row);
  }
  return nodes;
}

/* ---------- second column ---------- */

export function panel() {
  if (tracker.editing || !tracker.config.configured) return [settingsForm()];
  const item = tracker.items?.find((x) => x.id === tracker.selected);
  if (item) return preview(item);
  // Nothing picked: show what is being asked of Azure DevOps.
  return [
    el("p", "hint", t("trackerPick")),
    el("h3", "", t("trackerQueryRun")),
    el("pre", "query", tracker.config.query || tracker.config.default_query),
  ];
}

function settingsForm() {
  const form = el("form", "task-form");
  const field = (labelKey, control, hintKey) => {
    const label = el("label", "", t(labelKey));
    label.append(control);
    if (hintKey) label.append(el("small", "", t(hintKey)));
    return label;
  };
  const input = (value, placeholder) => {
    const node = el("input");
    node.type = "text";
    node.required = true;
    node.spellcheck = false;
    node.value = value ?? "";
    node.placeholder = placeholder;
    return node;
  };
  const organization = input(tracker.config.organization, "https://dev.azure.com/name");
  const project = input(tracker.config.project, "");
  const query = el("textarea");
  query.rows = 8;
  query.spellcheck = false;
  query.value = tracker.config.query ?? "";
  const actions = el("div", "actions");
  const save = el("button", "primary", t("save"));
  save.type = "submit";
  actions.append(save);
  if (tracker.config.configured) {
    actions.append(
      button("cancel", () => {
        tracker.editing = false;
        app.render();
      }),
    );
  }
  form.append(
    el("h2", "", t("tabTracker")),
    el("p", "hint", t("trackerLoginHint")),
    field("trackerOrganization", organization),
    field("trackerProject", project),
    field("trackerQuery", query, "trackerQueryHint"),
    actions,
  );
  form.onsubmit = async (e) => {
    e.preventDefault();
    try {
      tracker.config = await api("tracker", { organization: organization.value, project: project.value, query: query.value });
      Object.assign(tracker, { editing: false, items: null, selected: null });
      notice("");
      load();
    } catch (err) {
      notice(err.message);
    }
  };
  return form;
}

function preview(item) {
  const head = el("div", "task-head");
  head.append(el("small", "", [`${item.kind} ${item.id}`, item.state, item.assigned].filter(Boolean).join(" · ")));
  const open = link(item.url, t("trackerOpenIn"));
  if (open) head.append(open);

  const nodes = [
    head,
    el("h2", "", item.title),
    el("div", item.description ? "description" : "description hint", item.description || t("noDescription")),
  ];

  const task = taskOf(item);
  if (task) {
    nodes.push(el("h3", "", t("trackerAlready")), button("trackerOpenTask", () => app.openTask(task), "primary"));
    return nodes;
  }

  const form = el("form", "task-form");
  const folder = el("input");
  folder.type = "text";
  folder.required = true;
  folder.spellcheck = false;
  folder.value = localStorage.getItem("workbench.folder") || app.defaultFolder();
  const label = el("label", "", t("taskFolder"));
  label.append(folder);
  const start = el("button", "primary", t("trackerStart"));
  start.type = "submit";
  const actions = el("div", "actions");
  actions.append(start);
  form.append(label, actions);
  form.onsubmit = async (e) => {
    e.preventDefault();
    start.disabled = true;
    try {
      const created = await api("tracker/import", { id: item.id, folder: folder.value });
      localStorage.setItem("workbench.folder", folder.value);
      notice("");
      app.openTask(created);
    } catch (err) {
      notice(err.message);
      start.disabled = false;
    }
  };
  nodes.push(el("h3", "", t("trackerBegin")), form);
  return nodes;
}
