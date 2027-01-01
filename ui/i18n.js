// Interface texts in English and Russian. Every visible string goes through
// `t`; to add a language, add one more block to `texts`.

const texts = {
  en: {
    app: "Workbench",
    newTask: "New task",
    noTasks: "No tasks yet. Create the first one.",
    pickTask: "Pick a task on the left, or create one.",
    pickDiscussion: "Start a discussion from the task panel, or open an earlier one.",
    draftHint: "This is the prompt for the stage. Read it, change what you like, choose the assistant and send.",
    emptyDiscussion: "Nothing here yet.",
    taskTitle: "Title",
    taskFolder: "Project folder (a repository on this computer)",
    taskDescription: "Task as stated",
    create: "Create task",
    save: "Save",
    cancel: "Cancel",
    edit: "Edit",
    noDescription: "No description yet.",
    startDiscussion: "Start a discussion",
    discussions: "Discussions",
    noDiscussions: "None yet.",
    discussion: "Discussion",
    assistant: "Assistant",
    send: "Send",
    stop: "Stop",
    messagePlaceholder: "Message (Enter to send, Shift+Enter for a new line)",
    pickFirst: "Pick a task and start a discussion first",
    working: "Working",
    waiting: "Waiting for your answer",
    estimated: "est.",
    needToken: "This page needs the link printed in the terminal (it carries an access token).",
    lostConnection: "Lost connection to Workbench. Is it still running in the terminal?",
    allowTool: "Allow {tool}?",
    "choice.allow": "Allow",
    "choice.deny": "Deny",
    sendAnswers: "Send answers",
    skipQuestions: "Skip questions",
    otherAnswer: "Other (type your own answer)",
    pleaseAnswer: "Please answer: {question}",
    question: "Question {n}",
    noOutput: "(no output)",
    language: "Language",
    tabTasks: "Tasks",
    tabTracker: "Azure DevOps",
    trackerSetup: "Azure DevOps is not connected yet. Fill in the form on the right.",
    trackerLoginHint: "Work items are read with the Azure CLI. Run `az login` in a terminal once; Workbench never sees your password.",
    trackerOrganization: "Organization address",
    trackerProject: "Project",
    trackerQuery: "Query (WIQL)",
    trackerQueryHint: "Leave empty for open work items assigned to you.",
    trackerQueryRun: "Query sent to Azure DevOps",
    trackerRefresh: "Refresh",
    trackerSettings: "Settings",
    trackerLoading: "Asking Azure DevOps…",
    trackerEmpty: "The query returned no work items.",
    trackerPick: "Pick a work item on the left.",
    trackerImported: "started",
    trackerOpenIn: "Open in Azure DevOps",
    trackerBegin: "Start work",
    trackerStart: "Start",
    trackerAlready: "Already a task here",
    trackerOpenTask: "Open the task",
  },
  ru: {
    app: "Workbench",
    newTask: "Новая задача",
    noTasks: "Задач пока нет. Создайте первую.",
    pickTask: "Выберите задачу слева или создайте новую.",
    pickDiscussion: "Начните обсуждение на панели задачи или откройте одно из прежних.",
    draftHint: "Это промпт этапа. Прочитайте его, поправьте что нужно, выберите ассистента и отправьте.",
    emptyDiscussion: "Здесь пока пусто.",
    taskTitle: "Название",
    taskFolder: "Папка проекта (репозиторий на этом компьютере)",
    taskDescription: "Исходная постановка",
    create: "Создать задачу",
    save: "Сохранить",
    cancel: "Отмена",
    edit: "Изменить",
    noDescription: "Описания пока нет.",
    startDiscussion: "Начать обсуждение",
    discussions: "Обсуждения",
    noDiscussions: "Пока нет.",
    discussion: "Обсуждение",
    assistant: "Ассистент",
    send: "Отправить",
    stop: "Стоп",
    messagePlaceholder: "Сообщение (Enter — отправить, Shift+Enter — новая строка)",
    pickFirst: "Сначала выберите задачу и начните обсуждение",
    working: "Работает",
    waiting: "Ждёт вашего ответа",
    estimated: "оценка",
    needToken: "Эту страницу нужно открывать по ссылке из терминала: в ней ключ доступа.",
    lostConnection: "Связь с Workbench потеряна. Программа ещё запущена в терминале?",
    allowTool: "Разрешить {tool}?",
    "choice.allow": "Разрешить",
    "choice.deny": "Отклонить",
    sendAnswers: "Отправить ответы",
    skipQuestions: "Пропустить вопросы",
    otherAnswer: "Другое (свой ответ)",
    pleaseAnswer: "Ответьте на вопрос: {question}",
    question: "Вопрос {n}",
    noOutput: "(нет вывода)",
    language: "Язык",
    tabTasks: "Задачи",
    tabTracker: "Azure DevOps",
    trackerSetup: "Azure DevOps ещё не подключён. Заполните форму справа.",
    trackerLoginHint: "Задачи читаются через Azure CLI. Один раз выполните `az login` в терминале; Workbench не видит ваш пароль.",
    trackerOrganization: "Адрес организации",
    trackerProject: "Проект",
    trackerQuery: "Запрос (WIQL)",
    trackerQueryHint: "Оставьте пустым — будут открытые задачи, назначенные на вас.",
    trackerQueryRun: "Запрос, который уходит в Azure DevOps",
    trackerRefresh: "Обновить",
    trackerSettings: "Настройки",
    trackerLoading: "Спрашиваю Azure DevOps…",
    trackerEmpty: "По запросу задач не нашлось.",
    trackerPick: "Выберите задачу слева.",
    trackerImported: "начата",
    trackerOpenIn: "Открыть в Azure DevOps",
    trackerBegin: "Начать работу",
    trackerStart: "Начать",
    trackerAlready: "Уже есть как задача",
    trackerOpenTask: "Открыть задачу",
  },
};

const saved = localStorage.getItem("workbench.lang");
export const lang = saved in texts ? saved : navigator.language.startsWith("ru") ? "ru" : "en";
export const languages = Object.keys(texts);

/** The text for a key, with `{name}` placeholders filled from `vars`. */
export function t(key, vars = {}) {
  const text = texts[lang][key] ?? texts.en[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name) => vars[name] ?? "");
}

/** Like `t`, but returns `fallback` when there is no text for the key. */
export function tOr(key, fallback) {
  return texts[lang][key] ?? texts.en[key] ?? fallback;
}

/** A value that comes with its own translations, like `{en: "...", ru: "..."}`. */
export function pick(value) {
  return typeof value === "string" ? value : (value?.[lang] ?? value?.en ?? "");
}

export function setLang(next) {
  localStorage.setItem("workbench.lang", next);
  location.reload();
}

/** Fill in the static texts of the page: `data-i18n` and `data-i18n-placeholder`. */
export function localize() {
  document.documentElement.lang = lang;
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.dataset.i18n);
  for (const node of document.querySelectorAll("[data-i18n-placeholder]")) node.placeholder = t(node.dataset.i18nPlaceholder);
}
