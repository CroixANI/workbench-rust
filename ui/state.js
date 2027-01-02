// What the interface knows, in one place, and the way modules hear about changes.
// Modules read `state` freely; they change it only through the functions here.

export const state = {
  projects: [],
  chats: new Map(), // id -> chat, with `running` and `pending` kept up to date
  providers: [],
  stages: [],
  tracker: {},
  nextNumber: 1,
  chatsFolder: "",
  /** What the main area shows: {kind: "new"} | {kind: "chat", id} | {kind: "item", item}. */
  view: { kind: "new" },
  /** The chat being composed on the "new chat" screen. */
  draft: { provider: "", settings: {}, project: "", stage: "", items: [], text: "" },
};

const listeners = [];

/** Run `fn` after every change. */
export function watch(fn) {
  listeners.push(fn);
}

export function changed() {
  for (const fn of listeners) fn();
}

export function show(view) {
  state.view = view;
  changed();
}

export const openChat = () => (state.view.kind === "chat" ? state.chats.get(state.view.id) : null);
export const projectOf = (id) => state.projects.find((p) => p.id === id);
export const providerOf = (name) => state.providers.find((p) => p.name === name);

/** The folder Workbench made for a chat, as a path on this computer. */
export function folderOf(id) {
  const separator = state.chatsFolder.includes("\\") ? "\\" : "/";
  return state.chatsFolder + separator + id;
}

/** "Claude · Opus · High": the assistant and the chosen values of its options. */
export function modelLabel(provider, settings, withProvider = true) {
  const spec = providerOf(provider);
  const name = provider.charAt(0).toUpperCase() + provider.slice(1);
  const chosen = (spec?.options || [])
    .map((option) => option.choices.find((c) => c.value === (settings?.[option.id] ?? "")))
    .filter((choice) => choice && choice.value !== "")
    .map((choice) => choice.label);
  return [...(withProvider ? [name] : []), ...chosen].join(" · ") || name;
}

const remembered = "workbench.draft";

/** The assistant, its options and the project are remembered between chats. */
export function rememberDraft() {
  const { provider, settings, project } = state.draft;
  localStorage.setItem(remembered, JSON.stringify({ provider, settings, project }));
}

export function resetDraft() {
  let last = {};
  try {
    last = JSON.parse(localStorage.getItem(remembered) || "{}");
  } catch {
    last = {};
  }
  const provider = providerOf(last.provider) ? last.provider : state.providers[0]?.name || "";
  const project = projectOf(last.project) ? last.project : state.projects[0]?.id || "";
  const settings = provider === last.provider && last.settings ? last.settings : {};
  state.draft = { provider, settings, project, stage: "", items: [], text: "" };
}
