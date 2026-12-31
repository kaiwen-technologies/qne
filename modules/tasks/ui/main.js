import { el, problem } from "./parts.js";
import { complete, DONE, doneKey, group, makeTask, moment, REPEATS, TASK, today } from "./tasks.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./tasks.js").Task} Task */
/** @typedef {import("./tasks.js").Done} Done */

/** How many finished ones are listed. All of them stay stored. */
const SHOWN = 100;

let { language } = await qne.ready;
/** @type {Map<string, Task>} */
const tasks = new Map();
/** @type {Map<string, Done>} */
const history = new Map();
/** @type {string | undefined} The task that is being edited. */
let editing;
/** @type {Record<string, unknown> | undefined} What brings back the state before the last change. */
let before;
let day = today();

const t = () => TEXTS[language];

const heading = el("h1");
const adding = el("div", { className: "row fields" });
const said = el("p", { role: "status", className: "grow" });
const undo = el("button", { type: "button", hidden: true, onclick: takeBack });
const alert = el("p", { role: "alert" });
const list = el("div");
const doneTitle = el("summary");
const doneList = el("ul");
const done = el("details", {}, doneTitle, doneList);
document.body.append(
  el(
    "main",
    {},
    heading,
    adding,
    alert,
    el("div", { className: "row said" }, said, undo),
    list,
    done,
  ),
);

/** Changes the lists and what is stored together. `undefined` removes something.
 * @param {Record<string, unknown>} changes */
function apply(changes) {
  for (const [key, value] of Object.entries(changes)) {
    const [map, id] = key.startsWith(TASK)
      ? [tasks, key.slice(TASK.length)]
      : [history, key.slice(DONE.length)];
    if (value === undefined) map.delete(id);
    else map.set(id, /** @type {never} */ (value));
  }
}

/** @param {Record<string, unknown>} changes */
function current(changes) {
  return Object.fromEntries(
    Object.keys(changes).map((key) => [
      key,
      key.startsWith(TASK)
        ? tasks.get(key.slice(TASK.length))
        : history.get(key.slice(DONE.length)),
    ]),
  );
}

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {Record<string, unknown>} changes
 * @param {string} message
 * @param {boolean} [undoable]
 */
async function change(changes, message, undoable = false) {
  alert.textContent = "";
  try {
    await qne.storage.write(changes);
  } catch (error) {
    alert.textContent = problem(error, language);
    show();
    return false;
  }
  before = undoable ? current(changes) : undefined;
  apply(changes);
  said.textContent = message;
  undo.hidden = !undoable;
  show();
  for (const key of Object.keys(changes)) if (key.startsWith(TASK)) remind(key.slice(TASK.length));
  return true;
}

/** One after the other, so that Qne hears of the last change last. */
let reminding = Promise.resolve();

/** Asks Qne to remind at the time of the task, or no longer to.
 * @param {string} id */
function remind(id) {
  reminding = reminding.then(() => remindNow(id));
  return reminding;
}

/** @param {string} id */
async function remindNow(id) {
  const task = tasks.get(id);
  const at = task ? moment(task) : null;
  try {
    if (task && at && at > Date.now()) {
      await qne.notifications.show({ title: task.title, at, key: id });
    } else await qne.notifications.cancel(id);
  } catch {
    // It can only be missed if there was something to remind of.
    if (at && at > Date.now()) alert.textContent = t().reminderFailed;
    return;
  }
  const now = tasks.get(id);
  if (!now || now !== task || now.reminder === at) return;
  // So that the next start knows whether this was reached.
  const noted = { ...now, reminder: at };
  tasks.set(id, noted);
  await qne.storage.set(TASK + id, noted).catch(() => {});
  show();
}

async function takeBack() {
  if (before) await change(before, t().undone);
  heading.focus();
}

/** @param {Task} task */
function finish(task) {
  const { task: after, done } = complete(task);
  const message = done && after.date ? t().next(task.title, when(after)) : t().finished(task.title);
  change({ [TASK + task.id]: after, ...(done && { [doneKey(done)]: done }) }, message, true);
}

/** Day and time in the user's words.
 * @param {{ date: string | null, time?: string | null }} task */
function when({ date, time }) {
  if (!date) return "";
  const text = new Intl.DateTimeFormat(language, { dateStyle: "medium", timeZone: "UTC" }).format(
    new Date(`${date}T00:00:00Z`),
  );
  return time ? `${text} ${time}` : text;
}

/** The fields of a new task or of one that is changed.
 * @param {Element} place
 * @param {Task} [task] */
function fields(place, task) {
  const texts = t();
  const title = el("input", {
    type: "text",
    maxLength: 500,
    className: "grow title",
    ariaLabel: texts.what,
    placeholder: texts.what,
    value: task?.title ?? "",
  });
  const date = el("input", { type: "date", ariaLabel: texts.date, value: task?.date ?? "" });
  const time = el("input", { type: "time", ariaLabel: texts.time, value: task?.time ?? "" });
  date.max = "9999-12-31";
  const repeat = el(
    "select",
    { ariaLabel: texts.repeat },
    el("option", { value: "" }, texts.repeats.none),
    ...REPEATS.map((name) => el("option", { value: name }, texts.repeats[name])),
  );
  repeat.value = task?.repeat ?? "";
  let busy = false;

  async function save() {
    if (busy) return;
    if (!title.value.trim() || ((time.value || repeat.value) && !date.value)) {
      const missing = title.value.trim() ? "needsDate" : "needsTitle";
      alert.textContent = texts[missing];
      (missing === "needsDate" ? date : title).focus();
      return;
    }
    busy = true;
    const now = task && tasks.get(task.id);
    const made = makeTask(
      {
        title: title.value,
        date: date.value,
        time: time.value,
        repeat: /** @type {never} */ (repeat.value),
      },
      now,
    );
    if (task) editing = undefined;
    const saved = await change({ [TASK + made.id]: made }, "");
    busy = false;
    if (task) {
      if (!saved) editing = task.id;
      show();
      focusOn(task.id);
    } else if (saved) {
      fields(place);
      place.querySelector("input")?.focus();
    }
  }

  place.replaceChildren(
    title,
    date,
    time,
    repeat,
    el(
      "button",
      { type: "button", className: "primary", onclick: save },
      texts[task ? "save" : "add"],
    ),
  );
  if (task) {
    const close = () => {
      editing = undefined;
      show();
      focusOn(task.id);
    };
    place.append(
      el("button", { type: "button", className: "quiet", onclick: close }, texts.cancel),
    );
  }
  // A frame in a sandbox has no forms, so Enter is ours.
  for (const field of [title, date, time]) {
    field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) save();
    });
  }
}

/** @param {string} selector */
const inside = (selector) => /** @type {HTMLElement | null} */ (list.querySelector(selector));

/** @param {string} id */
const focusOn = (id) => inside(`[data-id="${CSS.escape(id)}"] button`)?.focus();

/** @param {Task} task */
function row(task) {
  const texts = t();
  if (editing === task.id) {
    const place = el("li", { className: "row fields", "data-id": task.id });
    fields(place, task);
    return place;
  }
  const about = [when(task), task.repeat && texts.repeats[task.repeat]].filter(Boolean).join(", ");
  return el(
    "li",
    { className: "row task", "data-id": task.id },
    el(
      "label",
      { className: "row grow" },
      el("input", { type: "checkbox", onchange: () => finish(task) }),
      el(
        "span",
        { className: "grow" },
        task.title,
        about ? el("span", { className: "muted" }, about) : "",
      ),
    ),
    el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: `${texts.edit}: ${task.title}`,
        onclick: () => {
          editing = task.id;
          show();
          inside("input.title")?.focus();
        },
      },
      texts.edit,
    ),
    el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: `${texts.remove}: ${task.title}`,
        onclick: async () => {
          if (await change({ [TASK + task.id]: undefined }, texts.removed(task.title), true))
            undo.focus();
        },
      },
      texts.remove,
    ),
  );
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  undo.textContent = texts.undo;
  // What is being written stays.
  const open = editing ? list.querySelector(".fields") : null;
  const groups = Object.entries(group(tasks.values(), day)).filter(([, some]) => some.length);
  list.replaceChildren(
    ...groups.map(([name, some]) =>
      el(
        "section",
        {},
        el("h2", {}, texts.groups[/** @type {keyof typeof texts.groups} */ (name)]),
        el(
          "ul",
          {},
          ...some.map((task) =>
            open && open.getAttribute("data-id") === task.id
              ? /** @type {Node} */ (open)
              : row(task),
          ),
        ),
      ),
    ),
  );
  if (!groups.length) list.append(el("p", { className: "muted" }, texts.empty));

  const finished = [...[...tasks.values()].filter((task) => task.done), ...history.values()].sort(
    (a, b) => Number(b.done) - Number(a.done),
  );
  done.hidden = !finished.length;
  doneTitle.textContent = `${texts.done} (${finished.length})`;
  const date = new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" });
  doneList.replaceChildren(
    ...finished
      .slice(0, SHOWN)
      .map((item) =>
        el(
          "li",
          { className: "row task" },
          el("span", { className: "grow" }, item.title),
          el("span", { className: "muted" }, date.format(Number(item.done))),
        ),
      ),
  );
}

qne.onContext((context) => {
  ({ language } = context);
  // What was being written would be in two languages, so it is not touched.
  if (!adding.querySelector("input")?.value) fields(adding);
  show();
});
// Another day may have begun.
setInterval(() => {
  if (day === today()) return;
  day = today();
  show();
}, 30_000);

heading.tabIndex = -1;
show();
try {
  /** @type {Record<string, unknown>} */
  const stored = {};
  for await (const [key, value] of qne.storage.entries()) {
    if (key.startsWith(TASK) || key.startsWith(DONE)) stored[key] = value;
  }
  apply(stored);
  fields(adding);
  show();
  // The module may have been closed between storing a task and asking for its reminder.
  for (const task of [...tasks.values()]) {
    const at = moment(task);
    if (at && at > Date.now() && task.reminder !== at) await remind(task.id);
  }
} catch {
  // Writing now could hide what is there.
  list.replaceChildren();
  alert.textContent = t().loadFailed;
}
