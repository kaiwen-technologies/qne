import { capture } from "./capture.js";
import { today } from "./days.js";
import { askText, el, lengthen, problem, turns } from "./parts.js";
import {
  canComeBefore,
  complete,
  DONE,
  doneKey,
  group,
  LENGTHS,
  MOST_STEPS,
  makeTask,
  moment,
  REPEATS,
  TASK,
  TELL,
  together,
  waiting,
} from "./tasks.js";
import { finder, notice } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./tasks.js").Step} Step */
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
/** The one that was written last. It is drawn wherever it is, so that nobody writes it again.
 * @type {string | undefined} */
let latest;
/** @type {Record<string, unknown> | undefined} What brings back the state before the last change. */
let before;
let day = today();
let failed = false;
/** What is written beside a task and not added yet, by its id.
 * @type {Map<string, string>} */
const steps = new Map();
/** @type {Set<string>} The tasks of which the steps are shown. */
const unfolded = new Set();
/** Puts the texts of the fields into the present language. */
let translate = () => {};
let translateRow = () => {};
/** The tasks that wait for another one, and for which. */
let waits = waiting(tasks, []);

const t = () => TEXTS[language];

const heading = el("h1");
const adding = el("div", { className: "row fields" });
const search = el("input", { type: "search", hidden: true, oninput: searchFor });
const found = el("p", { role: "status", className: "muted" });
const said = el("p", { role: "status", className: "grow" });
const undo = el("button", { type: "button", hidden: true, onclick: takeBack });
const alert = el("p", { role: "alert" });
const list = el("div");
const further = lengthen(list, show, "li[data-id]");
const doneTitle = el("summary");
const doneList = el("ul");
const notAll = el("p", { className: "muted" });
const done = el("details", {}, doneTitle, doneList, notAll);
/** Whether it was open before the search, which opens it. */
let wasOpen = false;
document.body.append(
  el(
    "main",
    {},
    heading,
    adding,
    alert,
    el("div", { className: "row said" }, said, undo),
    el("div", { className: "search" }, search, found),
    list,
    el("div", { className: "row" }, further.button),
    done,
  ),
);

/** Changes the lists as the storage was changed. `undefined` removes something.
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

const inTurn = turns();

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => { changes: Record<string, unknown>, message: string, undoable?: boolean, tell?: boolean } | undefined} make
 *   Looks at the state when it is its turn. Nothing, if there is no longer anything to change.
 */
function change(make) {
  return inTurn(async () => {
    const wanted = make();
    if (!wanted) return false;
    const { changes, message, undoable = false, tell: tells = true } = wanted;
    // Those of which the reminder may be another one now.
    const ids = Object.keys(changes).flatMap((key) =>
      tells && key.startsWith(TASK) ? [key.slice(TASK.length)] : [],
    );
    alert.textContent = "";
    try {
      const tell = Object.fromEntries(ids.map((id) => [TELL + id, true]));
      await qne.storage.write({ ...changes, ...tell });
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
    for (const id of ids) inTurn(() => remind(id));
    return true;
  });
}

/** Asks Qne to remind at the time of the task, or no longer to.
 * @param {string} id */
async function remind(id) {
  const task = tasks.get(id);
  const at = task ? moment(task) : null;
  const ahead = at !== null && at > Date.now();
  try {
    if (task && ahead) await qne.notifications.show({ ...notice(task.title), at, key: id });
    else await qne.notifications.cancel(id);
    await qne.storage.remove(TELL + id);
  } catch {
    // It is tried again at the next start.
    if (ahead) alert.textContent = t().reminderFailed;
  }
}

async function takeBack() {
  const changes = before;
  if (changes) await change(() => ({ changes, message: t().undone }));
  heading.focus();
}

/** @param {string} id */
function finish(id) {
  return change(() => {
    const task = tasks.get(id);
    if (!task || task.done) return;
    const { task: after, done } = complete(task, undefined, waits.get(id));
    const still = waiting(
      new Map(tasks).set(id, after),
      done ? [...history.values(), done] : history.values(),
    );
    const free = [...waits].flatMap(([one, first]) =>
      first.id === id && !still.has(one) ? [tasks.get(one)?.title ?? ""] : [],
    );
    const message =
      done && after.date ? t().next(task.title, when(after)) : t().finished(task.title);
    const more = free.length ? t().free(free[0] ?? "", free.length) : "";
    const changes = { [TASK + id]: after, ...(done && { [doneKey(done)]: done }) };
    return {
      changes,
      message: [message, more].filter(Boolean).join(done ? " " : ". "),
      undoable: true,
    };
  });
}

/** Changes the steps of a task.
 * @param {string} id
 * @param {(steps: Step[]) => Step[] | undefined} make Nothing, if there is nothing to change.
 * @param {{ message?: string, undoable?: boolean }} [what] */
function changeSteps(id, make, { message = "", undoable = false } = {}) {
  return change(() => {
    const task = tasks.get(id);
    const steps = task && make(task.steps ?? []);
    if (!steps) return;
    latest = id; // It may no longer fit to what is searched.
    const changes = { [TASK + id]: { ...task, steps } };
    return { changes, message, undoable, tell: false };
  });
}

/** @type {Set<string>} The tasks to which a step is being added. */
const busy = new Set();

/** @param {Task} task
 * @param {HTMLInputElement} field */
async function addStep({ id }, field) {
  const title = field.value.trim();
  if (!title || busy.has(id)) return;
  busy.add(id);
  const written = field.value;
  const added = await changeSteps(id, (all) => [...all, { title, done: false }]);
  busy.delete(id);
  // What could not be stored stays in the field.
  if (!added || steps.get(id) !== written) return;
  steps.delete(id);
  show();
}

/** Where a step is now. Another change may have come since it was drawn, such as a tick.
 * @param {Step[]} now
 * @param {Step} step
 * @param {number} index Where it was. */
function placeOf(now, step, index) {
  if (now.includes(step)) return now.indexOf(step);
  return now[index]?.title === step.title ? index : -1;
}

/** @param {string} id
 * @param {Step} step
 * @param {number} index */
async function renameStep(id, step, index) {
  let value = step.title;
  for (let gone = false, saved = false; !gone && !saved; ) {
    const texts = t();
    const title = await askText({
      title: texts.editStep,
      value,
      maxLength: 200,
      cancel: texts.cancel,
      confirm: texts.save,
    });
    if (!title || title === step.title) return;
    // What could not be stored is asked again, so that nobody has to write it twice.
    value = title;
    gone = true;
    saved = await changeSteps(id, (now) => {
      const at = placeOf(now, step, index);
      gone = at < 0;
      return gone ? undefined : now.with(at, { ...step, ...now[at], title });
    });
  }
}

/** Moves a step before the one above it. The focus goes with it.
 * @param {string} id
 * @param {Step} step
 * @param {number} index */
async function raise(id, step, index) {
  let to = -1;
  const moved = await changeSteps(id, (now) => {
    to = placeOf(now, step, index) - 1;
    const [above, one] = now.slice(Math.max(to, 0), to + 2);
    return to < 0 || !above || !one ? undefined : now.toSpliced(to, 2, one, above);
  });
  if (!moved) return;
  const row = list.querySelector(`[data-id="${CSS.escape(id)}"]`);
  const again = row?.querySelector(`[data-control="${to ? "up" : "edit"} ${to}"]`);
  /** @type {HTMLElement | null | undefined} */ (again)?.focus();
}

/** The steps of a task, folded until the user opens them.
 * @param {Task} task */
function stepsOf(task) {
  const texts = t();
  const all = task.steps ?? [];
  const done = all.filter((step) => step.done).length;
  const name = all.length ? texts.stepsDone(done, all.length) : texts.steps;
  const field = el("input", {
    type: "text",
    maxLength: 200,
    className: "grow",
    ariaLabel: `${texts.newStep}: ${task.title}`,
    placeholder: texts.newStep,
    value: steps.get(task.id) ?? "",
    "data-control": "step",
    oninput: () => steps.set(task.id, field.value),
  });
  field.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing) addStep(task, field);
  });
  const add = el(
    "button",
    {
      type: "button",
      ariaLabel: `${texts.addStep}: ${task.title}`,
      onclick: () => addStep(task, field),
      "data-control": "add",
    },
    texts.addStep,
  );
  return el(
    "details",
    {
      open: unfolded.has(task.id),
      ontoggle: (/** @type {{ currentTarget: HTMLDetailsElement }} */ { currentTarget }) =>
        currentTarget.open ? unfolded.add(task.id) : unfolded.delete(task.id),
    },
    el("summary", { ariaLabel: `${name}: ${task.title}`, "data-control": "steps" }, name),
    el(
      "ul",
      {},
      ...all.map((step, index) =>
        el(
          "li",
          { className: "row" },
          el(
            "label",
            { className: "row grow" },
            el("input", {
              type: "checkbox",
              checked: step.done,
              "data-control": `done ${index}`,
              onchange: (/** @type {{ currentTarget: HTMLInputElement }} */ { currentTarget }) => {
                const done = currentTarget.checked;
                changeSteps(task.id, (now) => {
                  const at = placeOf(now, step, index); // It may have been ticked twice.
                  return at < 0 ? undefined : now.with(at, { title: step.title, done });
                });
              },
            }),
            el("span", { className: "grow" }, step.title),
          ),
          el(
            "button",
            {
              type: "button",
              className: "quiet",
              "data-control": `edit ${index}`,
              ariaLabel: `${texts.edit}: ${step.title}`,
              onclick: () => renameStep(task.id, step, index),
            },
            texts.edit,
          ),
          index > 0 &&
            el(
              "button",
              {
                type: "button",
                className: "quiet",
                "data-control": `up ${index}`,
                ariaLabel: `${texts.up}: ${step.title}`,
                onclick: () => raise(task.id, step, index),
              },
              texts.up,
            ),
          el(
            "button",
            {
              type: "button",
              className: "quiet",
              ariaLabel: `${texts.remove}: ${step.title}`,
              onclick: async (/** @type {MouseEvent} */ { detail }) => {
                // The second click of a double one would hit the next step.
                if (detail > 1) return;
                const message = texts.removed(step.title);
                const removed = await changeSteps(
                  task.id,
                  (now) => (now[index] === step ? now.toSpliced(index, 1) : undefined),
                  {
                    message,
                    undoable: true,
                  },
                );
                // Nor must a key that is held down.
                if (removed) undo.focus();
              },
            },
            texts.remove,
          ),
        ),
      ),
    ),
    all.length < MOST_STEPS && el("div", { className: "row" }, field, add),
  );
}

/** @param {string} id */
function remove(id) {
  return change(() => {
    const task = tasks.get(id);
    if (!task) return;
    const changes = { [TASK + id]: undefined };
    return { changes, message: t().removed(task.title), undoable: true };
  });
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

/** Hours and minutes in the user's words.
 * @param {number} minutes */
function long(minutes) {
  const parts = /** @type {const} */ ([
    ["hour", Math.floor(minutes / 60)],
    ["minute", minutes % 60],
  ]);
  return parts
    .filter(([, number]) => number)
    .map(([unit, number]) =>
      new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "short" }).format(number),
    )
    .join(" ");
}

/** The fields of a new task or of one that is changed.
 * @param {Element} place
 * @param {Task} [task]
 * @returns {() => void} Puts the texts into the present language. */
function fields(place, task) {
  const title = el("input", {
    type: "text",
    maxLength: 500,
    className: "grow title",
    value: task?.title ?? "",
  });
  const date = el("input", { type: "date", max: "9999-12-31", value: task?.date ?? "" });
  const time = el("input", { type: "time", value: task?.time ?? "" });
  const repeat = el(
    "select",
    {},
    el("option", { value: "" }),
    ...REPEATS.map((name) => el("option", { value: name })),
  );
  repeat.value = task?.repeat ?? "";
  const minutes = el(
    "select",
    { className: "minutes" },
    ...["", ...LENGTHS].map((value) => el("option", { value: String(value) })),
  );
  minutes.value = String(task?.minutes ?? "");
  const first = el("select", { className: "first" });
  const choices = (task ? canComeBefore(tasks, task.id) : []).sort(
    (a, b) =>
      a.title.localeCompare(b.title, language) || (a.date ?? "").localeCompare(b.date ?? ""),
  );
  first.replaceChildren(
    ...["", ...choices.map(({ id }) => id)].map((value) => el("option", { value })),
  );
  const chosen = choices.find(({ id }) => id === task?.after?.task)?.id ?? "";
  first.value = chosen;
  const ok = el("button", { type: "button", className: "primary", onclick: save });
  const cancel = el("button", { type: "button", className: "quiet", onclick: close });
  const suggestion = el("button", { type: "button", hidden: true, onclick: take });
  const offer = el("div", { "aria-live": "polite" }, suggestion);
  /** What is written on the button. @type {import("./capture.js").Found | undefined} */
  let offered;
  let busy = false;

  /** What the end of the title of a new task means, while no day is chosen. A duration that is chosen
   * already is kept. */
  function found() {
    if (task || date.value || time.value || repeat.value) return;
    const some = capture(title.value);
    if (!minutes.value) return some;
    return some?.date ? { ...some, minutes: Number(minutes.value) } : undefined;
  }

  function suggest() {
    const some = found();
    offered = some;
    suggestion.hidden = !some;
    if (!some) return;
    const texts = t();
    const about = [
      when(some),
      some.repeat && texts.repeats[some.repeat],
      some.minutes && long(some.minutes),
    ].filter(Boolean);
    suggestion.textContent = texts.take(some.title, about.join(", "));
  }

  function take() {
    // Not looked for again: midnight may have passed.
    const some = offered;
    if (!some) return;
    title.value = some.title;
    date.value = some.date;
    time.value = some.time;
    repeat.value = some.repeat;
    minutes.value = String(some.minutes || "");
    suggest();
    title.focus();
  }

  async function save() {
    if (busy) return;
    if (!title.value.trim() || ((time.value || repeat.value) && !date.value)) {
      const missing = title.value.trim() ? "needsDate" : "needsTitle";
      alert.textContent = t()[missing];
      (missing === "needsDate" ? date : title).focus();
      return;
    }
    busy = true;
    const written = {
      title: title.value,
      date: date.value,
      time: time.value,
      repeat: /** @type {never} */ (repeat.value),
      minutes: Number(minutes.value),
      // One that is not among the choices now can come back with "Undo".
      after: first.value === chosen ? undefined : first.value,
    };
    const saved = await change(() => {
      // It may be done or deleted by now.
      if (
        written.after &&
        !canComeBefore(tasks, task?.id ?? "").some(({ id }) => id === written.after)
      )
        written.after = undefined;
      const made = makeTask(written, task && tasks.get(task.id));
      latest = made.id;
      return { changes: { [TASK + made.id]: made }, message: "" };
    });
    busy = false;
    // What could not be stored stays in the fields.
    if (!saved) return;
    if (task) close();
    else {
      // Goes on with all tasks, because this one may not fit to what was searched.
      if (searched) {
        const made = latest;
        search.value = "";
        searchFor();
        latest = made;
        show();
      }
      // The next one may have been begun meanwhile.
      if (title.value === written.title) {
        for (const field of [title, date, time, repeat, minutes]) field.value = "";
        suggest();
      }
      title.focus();
    }
  }

  function close() {
    if (!task) return;
    editing = undefined;
    show();
    focusOn(task.id);
  }

  place.replaceChildren(
    title,
    date,
    time,
    repeat,
    minutes,
    ...(choices.length ? [first] : []),
    ok,
    ...(task ? [cancel] : [offer]),
  );
  for (const field of [title, date, time, repeat, minutes])
    field.addEventListener("input", suggest);
  // A frame in a sandbox has no forms, so Enter is ours.
  for (const field of [title, date, time]) {
    field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) save();
    });
  }
  const translate = () => {
    const texts = t();
    title.ariaLabel = title.placeholder = texts.what;
    date.ariaLabel = texts.date;
    time.ariaLabel = texts.time;
    repeat.ariaLabel = texts.repeat;
    for (const option of repeat.options)
      option.textContent = texts.repeats[/** @type {"none"} */ (option.value || "none")];
    minutes.ariaLabel = texts.long;
    for (const option of minutes.options)
      option.textContent = option.value ? long(Number(option.value)) : texts.noLength;
    first.ariaLabel = texts.first;
    for (const [index, option] of [...first.options].entries()) {
      const one = choices[index - 1];
      const same = [choices[index - 2], choices[index]].some(
        (other) => other?.title === one?.title,
      );
      const text = one ? texts.after(one.title) : texts.noFirst;
      option.textContent = one?.date && same ? `${text}, ${when(one)}` : text;
    }
    ok.textContent = texts[task ? "save" : "add"];
    cancel.textContent = texts.cancel;
    suggest();
  };
  translate();
  return translate;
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
    translateRow = fields(place, task);
    return place;
  }
  const about = [
    when(task),
    task.repeat && texts.repeats[task.repeat],
    task.minutes && long(task.minutes),
  ]
    .filter(Boolean)
    .join(", ");
  const first = waits.get(task.id);
  return el(
    "li",
    { className: "row task", "data-id": task.id },
    el(
      "label",
      { className: "row grow" },
      el("input", {
        type: "checkbox",
        onchange: (/** @type {{ currentTarget: HTMLInputElement }} */ { currentTarget }) => {
          // Not `disabled`, because that would take the focus away.
          if (currentTarget.ariaDisabled) return;
          currentTarget.ariaDisabled = "true";
          finish(task.id);
        },
      }),
      el(
        "span",
        { className: "grow" },
        task.title,
        about ? el("span", { className: "muted" }, about) : "",
        first ? el("span", { className: "muted" }, texts.after(first.title)) : "",
      ),
    ),
    el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: `${texts.edit}: ${task.title}`,
        onclick: () => {
          const open = inside("input.title");
          if (open) {
            alert.textContent = texts.oneAtATime;
            open.focus();
            return;
          }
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
        onclick: () => remove(task.id),
      },
      texts.remove,
    ),
    stepsOf(task),
  );
}

/** Where the focus is in the list, to find it in the next one. */
function focused() {
  const active = /** @type {HTMLElement | null} */ (document.activeElement);
  const item = active?.closest("li[data-id]");
  if (!active || !item || !list.contains(item)) return;
  const controls = "button, input, select";
  const control = active.getAttribute("data-control");
  const index = [...item.querySelectorAll(controls)].indexOf(active);
  const text = active instanceof HTMLInputElement && active.type === "text" ? active : undefined;
  const [start, end] = [text?.selectionStart ?? null, text?.selectionEnd ?? null];
  return () => {
    if (active.isConnected) {
      active.focus();
      text?.setSelectionRange(start, end);
      return;
    }
    const id = CSS.escape(item.getAttribute("data-id") ?? "");
    const row = list.querySelector(`[data-id="${id}"]`);
    const again = control
      ? row?.querySelector(`[data-control="${control}"]`)
      : row?.querySelectorAll(controls)[index];
    // It may be done or deleted.
    const next = again ?? (undo.hidden ? heading : undo);
    /** @type {HTMLElement} */ (next).focus();
  };
}

/** How long the tasks of a group take, for its heading.
 * @param {Task[]} some */
function sum(some) {
  const minutes = together(some);
  if (!minutes) return "";
  const text = t().together(
    long(minutes),
    some.every((task) => task.minutes),
  );
  return el("span", { className: "muted" }, ` ${text}`);
}

let searched = "";
function searchFor() {
  const query = search.value.trim();
  if (query === searched) return;
  if (query && !searched) wasOpen = done.open;
  if (Boolean(query) !== Boolean(searched)) done.open = query ? true : wasOpen;
  searched = query;
  latest = undefined; // It is no longer shown if it does not fit.
  further.reset();
  show();
}

function show() {
  if (failed) return;
  const refocus = focused();
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  undo.textContent = texts.undo;
  // What is being written stays.
  const open = editing ? list.querySelector(".fields") : null;
  waits = waiting(tasks, history.values());
  const matches = finder(searched);
  const fits = new Set(
    [...tasks.values()].filter((task) =>
      matches(task, () => [task.title, ...(task.steps ?? []).map((step) => step.title)]),
    ),
  );
  const kept = [editing, latest]; // Never left out.
  const some = [...tasks.values()].filter((task) => fits.has(task) || kept.includes(task.id));
  const groups = Object.entries(group(some, day, waits));
  let left = further.limit();
  const all = groups.reduce((sum, [, some]) => sum + some.length, 0);
  further.button.textContent = texts.more;
  further.button.hidden = all <= left;
  const shown = groups.flatMap(([name, some]) => {
    const part = some.filter((task) => left-- > 0 || kept.includes(task.id));
    return part.length ? [/** @type {const} */ ([name, part, some])] : [];
  });
  list.replaceChildren(
    ...shown.map(([name, some, whole]) =>
      el(
        "section",
        {},
        el("h2", {}, texts.groups[/** @type {keyof typeof texts.groups} */ (name)], sum(whole)),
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
  if (!all && !searched) list.append(el("p", { className: "muted" }, texts.empty));
  refocus?.();

  const finished = [
    ...[...fits].filter((task) => task.done),
    ...[...history.values()].filter((one) => matches(one, () => [one.title])),
  ].sort((a, b) => Number(b.done) - Number(a.done));
  search.hidden = !searched && !tasks.size && !history.size;
  search.ariaLabel = search.placeholder = texts.search;
  const toDo = [...fits].filter((task) => !task.done).length;
  found.textContent = searched ? texts.found(toDo, finished.length) : "";
  notAll.textContent = finished.length > SHOWN ? texts.notAll(SHOWN, Boolean(searched)) : "";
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
  translate();
  translateRow();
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
  /** @type {string[]} */
  const untold = [];
  for await (const [key, value] of qne.storage.entries()) {
    if (key.startsWith(TASK) || key.startsWith(DONE)) stored[key] = value;
    else if (key.startsWith(TELL)) untold.push(key.slice(TELL.length));
  }
  apply(stored);
  translate = fields(adding);
  show();
  for (const id of untold) inTurn(() => remind(id));
} catch {
  // Writing now could hide what is there.
  failed = true;
  list.replaceChildren();
  alert.textContent = t().loadFailed;
}
