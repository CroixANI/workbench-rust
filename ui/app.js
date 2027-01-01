// Entry point: application state, the task list, the task panel, the composer,
// and routing of live events. Rendering of a conversation lives in transcript.js.
//
// The screen has three columns: tasks | the selected task | one discussion.
// The first two can instead show Azure DevOps work items (tracker.js), where
// "Start" turns a work item into a task.
// A discussion is either an existing session or a draft: a stage prompt waiting
// in the composer for the user to review before anything is sent.

import { api, hasToken, subscribe } from "./api.js";
import { $, el, link, notice } from "./dom.js";
import { lang, languages, localize, pick, setLang, t } from "./i18n.js";
import * as tracker from "./tracker.js";
import * as transcript from "./transcript.js";

const state = {
  projects: [], // {id, name, path}
  tasks: [], // {id, project, title, description, ...}
  sessions: [], // discussions, plus live `running` / `waiting`
  providers: {}, // name -> {name, options: [{id, label, choices}]}
  stages: [], // {id, title: {en, ru}}
  defaultFolder: "",
  view: localStorage.getItem("workbench.view") === "tracker" ? "tracker" : "tasks", // what the first two columns show
  task: null, // {project, id} of the selected task
  current: null, // id of the open discussion
  draft: null, // {stage, provider, settings} of a discussion not started yet
  form: null, // "new" | "edit" while the task form is shown
  running: false, // is the open discussion in the middle of a turn
  info: {}, // session id -> latest {model, auth}
  spent: 0, // estimated cost of the open discussion, in dollars
};

const sameTask = (a, b) => Boolean(a && b) && a.project === b.project && a.id === b.id;
const selectedTask = () => state.tasks.find((task) => sameTask(task, state.task));
const currentSession = () => state.sessions.find((s) => s.id === state.current);
const sessionsOf = (task) => state.sessions.filter((s) => s.project === task.project && s.task === task.id);
const stageTitle = (id) => pick(state.stages.find((s) => s.id === id)?.title) || id || t("discussion");
const capital = (name) => name[0].toUpperCase() + name.slice(1);

function statusDot(sessions) {
  const waiting = sessions.some((s) => s.waiting);
  if (!waiting && !sessions.some((s) => s.running)) return null;
  const dot = el("span", waiting ? "dot waiting" : "dot");
  dot.title = t(waiting ? "waiting" : "working");
  return dot;
}

/* ---------- column 1: tasks, grouped by project ---------- */

function renderTasks() {
  $("tab-tasks").setAttribute("aria-current", state.view === "tasks");
  $("tab-tracker").setAttribute("aria-current", state.view === "tracker");
  $("new-task").hidden = state.view === "tracker";
  if (state.view === "tracker") return $("tasks").replaceChildren(...tracker.list());
  const nodes = [];
  const order = [...new Set(state.tasks.map((task) => task.project))];
  for (const id of order) {
    const project = state.projects.find((p) => p.id === id);
    const heading = el("div", "project", project?.name ?? id);
    heading.title = project?.path ?? "";
    nodes.push(heading);
    for (const task of state.tasks.filter((x) => x.project === id)) {
      const button = el("button", "row");
      button.type = "button";
      if (sameTask(task, state.task)) button.setAttribute("aria-current", "true");
      const sub = el("span", "sub");
      const dot = statusDot(sessionsOf(task));
      if (dot) sub.append(dot);
      sub.append(el("span", "", task.id));
      button.append(el("span", "title", task.title), sub);
      button.onclick = () => selectTask(task);
      nodes.push(button);
    }
  }
  if (!nodes.length) nodes.push(el("p", "hint", t("noTasks")));
  $("tasks").replaceChildren(...nodes);
}

/* ---------- column 2: the selected task ---------- */

function taskForm(task) {
  const form = el("form", "task-form");
  const field = (labelKey, control) => {
    const label = el("label", "", t(labelKey));
    label.append(control);
    return label;
  };
  const title = el("input");
  title.type = "text";
  title.required = true;
  title.value = task?.title ?? "";
  const folder = el("input");
  folder.type = "text";
  folder.spellcheck = false;
  folder.value = state.projects.find((p) => p.id === state.task?.project)?.path ?? state.defaultFolder;
  const description = el("textarea");
  description.rows = 10;
  description.value = task?.description ?? "";
  const actions = el("div", "actions");
  const submit = el("button", "primary", t(task ? "save" : "create"));
  submit.type = "submit";
  const cancel = el("button", "", t("cancel"));
  cancel.type = "button";
  cancel.onclick = () => {
    state.form = null;
    renderTaskPanel();
  };
  actions.append(submit, cancel);
  form.append(field("taskTitle", title));
  if (!task) form.append(field("taskFolder", folder)); // a task stays in its project
  form.append(field("taskDescription", description), actions);
  form.onsubmit = async (e) => {
    e.preventDefault();
    try {
      const body = { title: title.value, description: description.value };
      const saved = task ? await api(`tasks/${task.project}/${task.id}`, body) : await api("tasks", { ...body, folder: folder.value });
      upsert(state.tasks, saved, sameTask);
      state.form = null;
      notice("");
      if (task) renderAll();
      else selectTask(saved);
    } catch (err) {
      notice(err.message);
    }
  };
  return form;
}

function renderTaskPanel() {
  const panel = $("task");
  if (state.view === "tracker") return panel.replaceChildren(...tracker.panel());
  const task = selectedTask();
  if (state.form) {
    panel.replaceChildren(taskForm(state.form === "edit" ? task : null));
    panel.querySelector("input").focus();
    return;
  }
  if (!task) {
    panel.replaceChildren(el("p", "hint", t("pickTask")));
    return;
  }
  const head = el("div", "task-head");
  const edit = el("button", "", t("edit"));
  edit.type = "button";
  edit.onclick = () => {
    state.form = "edit";
    renderTaskPanel();
  };
  const project = state.projects.find((p) => p.id === task.project);
  const origin = el("small", "", `${task.id} · ${project?.name ?? task.project}`);
  const source = task.source?.kind === "azure" && link(task.source.url, "Azure DevOps");
  if (source) origin.append(" · ", source);
  head.append(origin, edit);

  const stages = el("div", "stages");
  for (const stage of state.stages) {
    const button = el("button", "", pick(stage.title));
    button.type = "button";
    if (state.draft?.stage === stage.id) button.setAttribute("aria-current", "true");
    button.onclick = () => startDraft(stage.id);
    stages.append(button);
  }

  const list = el("div", "list");
  const sessions = sessionsOf(task);
  for (const s of sessions) {
    const button = el("button", "row");
    button.type = "button";
    if (s.id === state.current) button.setAttribute("aria-current", "true");
    const sub = el("span", "sub");
    const dot = statusDot([s]);
    if (dot) sub.append(dot);
    sub.append(el("span", "badge", s.provider), el("span", "", new Date(s.updated).toLocaleString(lang, { dateStyle: "short", timeStyle: "short" })));
    button.append(el("span", "title", stageTitle(s.stage)), sub);
    button.onclick = () => openSession(s.id);
    list.append(button);
  }
  if (!sessions.length) list.append(el("p", "hint", t("noDiscussions")));

  panel.replaceChildren(
    head,
    el("h2", "", task.title),
    el("div", task.description ? "description" : "description hint", task.description || t("noDescription")),
    el("h3", "", t("startDiscussion")),
    stages,
    el("h3", "", t("discussions")),
    list,
  );
}

/* ---------- column 3: the discussion ---------- */

function select(label, choices, value, onChange) {
  const node = el("select");
  node.setAttribute("aria-label", label);
  node.disabled = state.running;
  for (const choice of choices) {
    const option = el("option", "", choice.label);
    option.value = choice.value;
    node.append(option);
  }
  node.value = value ?? "";
  node.onchange = () => onChange(node.value);
  return node;
}

/** The assistant (only while drafting) and one dropdown per option it offers. */
function renderOptions() {
  const session = currentSession();
  const active = state.draft ?? session;
  const nodes = [];
  if (state.draft) {
    const providers = Object.keys(state.providers).map((name) => ({ value: name, label: capital(name) }));
    nodes.push(
      select(t("assistant"), providers, state.draft.provider, (name) => {
        localStorage.setItem("workbench.provider", name);
        state.draft = { ...state.draft, provider: name, settings: {} };
        renderOptions();
      }),
    );
  }
  for (const option of (active && state.providers[active.provider]?.options) || []) {
    nodes.push(
      select(option.label, option.choices, active.settings?.[option.id], (value) => {
        if (state.draft) state.draft.settings[option.id] = value;
        else api(`sessions/${session.id}/settings`, { [option.id]: value }).then(() => notice(""), (e) => notice(e.message));
      }),
    );
  }
  $("options").replaceChildren(...nodes);
}

const money = (usd) => `≈ $${usd.toFixed(usd < 1 ? 3 : 2)} ${t("estimated")}`;

function renderChat() {
  const session = currentSession();
  const active = state.draft ?? session;
  const task = selectedTask();
  const info = state.info[state.current];
  $("title").textContent = active && task ? `${stageTitle(active.stage)} · ${task.title}` : t("app");
  $("meta").textContent = session
    ? [session.provider, info?.model, info?.auth, state.spent > 0 && money(state.spent), session.cwd].filter(Boolean).join(" · ")
    : "";
  $("input").disabled = !active;
  $("input").placeholder = t(active ? "messagePlaceholder" : "pickFirst");
  $("send").disabled = !active || state.running;
  $("stop").hidden = !state.running;
  renderOptions();
}

function renderAll() {
  renderTasks();
  // Forms are not redrawn under the user's hands; the tracker redraws its own panel.
  if (!state.form && state.view !== "tracker") renderTaskPanel();
  renderChat();
}

/* ---------- navigation ---------- */

function remember() {
  const parts = state.task ? [state.task.project, state.task.id, state.current].filter(Boolean) : [];
  history.replaceState(null, "", location.search + "#" + parts.join("/"));
}

function setInput(text) {
  input.value = text;
  fitInput();
}

function setView(view) {
  state.view = view;
  state.form = null;
  localStorage.setItem("workbench.view", view);
  renderTasks();
  renderTaskPanel();
  if (view === "tracker" && tracker.tracker.config.configured && !tracker.tracker.items && !tracker.tracker.loading) tracker.load();
}

/** Show a task. Opens its most recent discussion, if it has one. */
function selectTask(task) {
  if (state.view !== "tasks") setView("tasks");
  Object.assign(state, { task: { project: task.project, id: task.id }, current: null, draft: null, form: null, running: false, spent: 0 });
  const latest = sessionsOf(task)[0];
  if (latest) return openSession(latest.id);
  transcript.load([], [], t("pickDiscussion"));
  setInput("");
  remember();
  renderAll();
}

async function openSession(id) {
  try {
    const data = await api("sessions/" + id);
    if (state.view !== "tasks") setView("tasks");
    Object.assign(state, {
      task: { project: data.meta.project, id: data.meta.task },
      current: id,
      draft: null,
      form: null,
      running: data.running,
      spent: data.events.reduce((sum, ev) => sum + (ev.type === "usage" ? ev.cost_usd : 0), 0),
    });
    transcript.load(data.events, data.pending, t("emptyDiscussion"));
    setInput("");
    notice("");
    remember();
    renderAll();
    input.focus();
  } catch (e) {
    notice(e.message);
  }
}

/** Put a stage's prompt in the composer. Nothing is sent until the user sends it. */
async function startDraft(stage) {
  const task = selectedTask();
  try {
    const { text } = await api(`tasks/${task.project}/${task.id}/prompt/${stage}`);
    const lastUsed = localStorage.getItem("workbench.provider");
    const provider = lastUsed in state.providers ? lastUsed : Object.keys(state.providers)[0];
    Object.assign(state, { current: null, draft: { stage, provider, settings: {} }, running: false, spent: 0 });
    transcript.load([], [], t("draftHint"));
    setInput(text);
    notice("");
    remember();
    renderAll();
    input.focus();
    input.setSelectionRange(0, 0);
    input.scrollTop = 0;
  } catch (e) {
    notice(e.message);
  }
}

/* ---------- live events ---------- */

function upsert(list, item, same) {
  const index = list.findIndex((x) => same(x, item));
  if (index >= 0) list[index] = { ...list[index], ...item };
  else list.unshift(item);
}
const sameId = (a, b) => a.id === b.id;
const patchSession = (id, patch) => upsert(state.sessions, { id, ...patch }, sameId);

// What an event changes outside the transcript. Returns true when handled fully.
const reducers = {
  session(ev) {
    patchSession(ev.session, { running: false, waiting: false, ...currentFlags(ev.session), ...ev.meta });
    return true;
  },
  project(ev) {
    upsert(state.projects, ev.project, sameId);
    return true;
  },
  task(ev) {
    upsert(state.tasks, ev.task, sameTask);
    return true;
  },
  info(ev) {
    state.info[ev.session] = ev;
    return true;
  },
  usage(ev) {
    if (ev.session === state.current) state.spent += ev.cost_usd;
    return true;
  },
  status(ev) {
    patchSession(ev.session, { running: ev.running });
    if (ev.session === state.current) {
      state.running = ev.running;
      if (!ev.running) transcript.finishTurn();
    }
    return true;
  },
  request(ev) {
    patchSession(ev.session, { waiting: true });
  },
  request_done(ev) {
    patchSession(ev.session, { waiting: false });
  },
};

function currentFlags(id) {
  const known = state.sessions.find((s) => s.id === id);
  return known ? { running: known.running, waiting: known.waiting } : {};
}

function onEvent(ev) {
  const handled = reducers[ev.type]?.(ev);
  if (ev.type in reducers) renderAll();
  if (!handled && ev.session === state.current) transcript.show(ev);
}

/* ---------- wiring ---------- */

const input = $("input");
function fitInput() {
  input.style.height = "auto";
  input.style.height = Math.min(input.scrollHeight + 2, Math.max(220, window.innerHeight * 0.45)) + "px";
}
input.oninput = fitInput;
input.onkeydown = (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    $("composer").requestSubmit();
  }
};

$("composer").onsubmit = async (e) => {
  e.preventDefault();
  const text = input.value.trim();
  if (!text || state.running || !(state.draft || state.current)) return;
  setInput("");
  try {
    if (state.draft) {
      // The discussion is created only now, with the assistant chosen in the draft.
      const meta = await api("sessions", { ...state.draft, ...state.task, task: state.task.id });
      patchSession(meta.id, { running: false, waiting: false, ...meta });
      Object.assign(state, { current: meta.id, draft: null });
      transcript.load([], [], "");
      remember();
      renderAll();
    }
    await api(`sessions/${state.current}/send`, { text });
    notice("");
  } catch (err) {
    notice(err.message);
    setInput(text);
  }
};

$("stop").onclick = () => api(`sessions/${state.current}/interrupt`, {}).catch((e) => notice(e.message));

$("tab-tasks").onclick = () => setView("tasks");
$("tab-tracker").onclick = () => setView("tracker");
tracker.connect({
  tasks: () => state.tasks,
  defaultFolder: () => state.defaultFolder,
  render: () => {
    renderTasks();
    renderTaskPanel();
  },
  openTask: (task) => {
    upsert(state.tasks, task, sameTask);
    selectTask(task);
  },
});

$("new-task").onclick = () => {
  state.form = "new";
  renderTaskPanel();
};

$("lang").replaceChildren(
  ...languages.map((code) => {
    const option = el("option", "", code.toUpperCase());
    option.value = code;
    return option;
  }),
);
$("lang").value = lang;
$("lang").onchange = () => setLang($("lang").value);

async function start() {
  localize();
  if (!hasToken()) return notice(t("needToken"));
  try {
    const data = await api("state");
    Object.assign(state, {
      projects: data.projects,
      tasks: data.tasks,
      sessions: data.sessions,
      stages: data.stages,
      defaultFolder: data.default_cwd,
      providers: Object.fromEntries(data.providers.map((p) => [p.name, p])),
    });
    tracker.tracker.config = data.tracker;
    transcript.load([], [], t("pickDiscussion"));
    const [project, id, session] = location.hash.slice(1).split("/");
    const task = state.tasks.find((x) => sameTask(x, { project, id }));
    if (session && state.sessions.some((s) => s.id === session)) await openSession(session);
    else if (task) selectTask(task);
    else {
      renderAll();
      if (state.view === "tracker") setView("tracker");
    }
    subscribe({ onEvent, onOpen: () => notice(""), onError: () => notice(t("lostConnection")) });
  } catch (e) {
    notice(e.message);
  }
}

start();
