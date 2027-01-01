import { today } from "./days.js";
import {
  counted,
  daysLeft,
  GOAL,
  inARow,
  inOrder,
  MANY,
  makeGoal,
  percent,
  STEP,
} from "./goals.js";
import { ask, el, PART, problem, turns } from "./parts.js";
import { readNumber } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./goals.js").Goal} Goal */
/** @typedef {import("./goals.js").Step} Step */

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
/** What is written beside a goal and not added yet, by its id.
 * @type {Map<string, string>} */
const amounts = new Map();
/** @type {Map<string, number>} The goals of which the steps are shown, and how many of them. */
const unfolded = new Map();
/** @type {Map<string, [string, Step][]>} The steps of each goal, until something changes. */
const sorted = new Map();
/** @type {string | undefined} The goal that is being edited. */
let editing;
let day = today();
let loaded = false;
let translate = () => {};
let translateRow = () => {};

const t = () => TEXTS[language];
const inTurn = turns();

const heading = el("h1", { tabIndex: -1 });
const adding = el("div", { className: "row fields" });
const alert = el("p", { role: "alert" });
const said = el("p", { role: "status", className: "muted" });
const list = el("ul", { className: "goals" });
const finishedTitle = el("summary");
const finishedList = el("ul");
const finished = el("details", { hidden: true }, finishedTitle, finishedList);
document.body.append(el("main", {}, heading, adding, alert, said, list, finished));

const goals = () =>
  [...stored].flatMap(([key, value]) =>
    key.startsWith(GOAL) ? [/** @type {Goal} */ (value)] : [],
  );
/** @param {string} id */
const goal = (id) => /** @type {Goal | undefined} */ (stored.get(GOAL + id));
/** The last one first.
 * @param {string} id
 * @returns {[string, Step][]} */
function steps(id) {
  const all =
    sorted.get(id) ??
    [...stored]
      .filter(([key]) => key.startsWith(`${STEP}${id}:`))
      .map(([key, value]) => /** @type {[string, Step]} */ ([key, value]))
      .sort(([, a], [, b]) => b.at - a.at);
  sorted.set(id, all);
  return all;
}
/** How far a goal is now.
 * @param {string} id */
const reached = (id) =>
  counted(
    steps(id).map(([, step]) => step),
    goal(id) ?? {},
    today(),
  );
/** @param {number} number */
const written = (number) =>
  new Intl.NumberFormat(language, { maximumFractionDigits: 2 }).format(number);
/** @param {string} date */
const dated = (date) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeZone: "UTC" }).format(
    new Date(date),
  );

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {() => string} [message] Looks at the state after the change.
 */
function change(make, message = () => "") {
  return inTurn(async () => {
    const changes = make();
    if (!changes) return false;
    alert.textContent = "";
    try {
      await qne.storage.write(changes);
    } catch (error) {
      alert.textContent = problem(error, language);
      return false;
    }
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined) stored.delete(key);
      else stored.set(key, value);
    }
    sorted.clear();
    said.textContent = message();
    show();
    return true;
  });
}

/** Closes a goal or opens it again.
 * @param {string} id
 * @param {boolean} done */
async function close(id, done) {
  const changed = await change(
    () => {
      const one = goal(id);
      return one && { [GOAL + id]: { ...one, done: done ? Date.now() : null } };
    },
    () => (done ? t().closed(goal(id)?.title ?? "") : ""),
  );
  if (changed) heading.focus();
}

/** @param {Goal} one */
async function remove(one) {
  const texts = t();
  const { askTitle, cancel, remove: confirm } = texts;
  if (!(await ask({ title: askTitle, meaning: texts.ask(one.title), cancel, confirm }))) return;
  // The goal itself comes last, so that the user can go on if it stops in between.
  while (steps(one.id).length) {
    const some = steps(one.id).slice(0, MANY);
    if (!(await change(() => Object.fromEntries(some.map(([key]) => [key, undefined]))))) return;
  }
  const gone = await change(
    () => ({ [GOAL + one.id]: undefined }),
    () => t().removed(one.title),
  );
  if (gone) heading.focus();
}

/** @type {Set<string>} The goals to which something is being added. */
const busy = new Set();

/** @param {string} id
 * @param {HTMLInputElement} field */
async function note(id, field) {
  const amount = readNumber(field.value, language);
  if (!amount) {
    alert.textContent = t().needsAmount;
    field.focus();
    return;
  }
  if (busy.has(id)) return;
  busy.add(id);
  const text = field.value;
  const before = reached(id);
  await change(
    () => {
      if (!goal(id)) return;
      if (amounts.get(id) === text) amounts.delete(id);
      const step = { amount, date: today(), at: Date.now() };
      return { [`${STEP}${id}:${crypto.randomUUID()}`]: step };
    },
    () => {
      const one = goal(id);
      if (!one?.target) return "";
      if (before < one.target && reached(id) >= one.target) return t().reached(one.title);
      return about(one);
    },
  ).then((stored) => {
    // What could not be stored stays in the field.
    if (stored || amounts.has(id)) return;
    amounts.set(id, text);
    show();
  });
  busy.delete(id);
}

/** @param {Goal} one */
function about(one) {
  const { id, target, unit, per, done } = one;
  if (target === null) return "";
  const texts = t();
  // Of one that is finished, the present week says nothing.
  if (per && done) return texts.each(written(target), unit, per);
  const now = reached(id);
  const progress = texts.progress(written(now), written(target), unit, percent(now, target));
  if (!per) return progress;
  const row = inARow(
    steps(id).map(([, step]) => step),
    one,
    today(),
  );
  return [`${texts.present[per]} ${progress}`, row > 0 && texts.inARow(row, per)]
    .filter(Boolean)
    .join(", ");
}

/** The fields of a new goal or of one that is changed.
 * @param {Element} place
 * @param {Goal} [one]
 * @returns {() => void} Puts the texts into the present language. */
function fields(place, one) {
  const title = el("input", {
    type: "text",
    maxLength: 200,
    className: "title",
    value: one?.title ?? "",
  });
  const target = el("input", {
    type: "text",
    inputMode: "decimal",
    maxLength: 16,
    value: one?.target ? String(one.target).replace(".", language === "tr" ? "," : ".") : "",
  });
  const unit = el("input", { type: "text", maxLength: 40, value: one?.unit ?? "" });
  const per = el(
    "select",
    {},
    ...["", "week", "month", "year"].map((value) => el("option", { value })),
  );
  per.value = one?.per ?? "";
  const until = el("input", { type: "date", max: "9999-12-31", value: one?.until ?? "" });
  const names = /** @type {const} */ (["what", "target", "unit", "per", "until"]).map(
    (text, index) => {
      const field = [title, target, unit, per, until][index] ?? title;
      return { text, field, name: el("span") };
    },
  );
  const ok = el("button", { type: "button", className: "primary", onclick: once(save) });
  const cancel = el("button", { type: "button", className: "quiet", onclick: leave });
  const values = () => names.map(({ field }) => field.value);
  let saving = false;

  /** @param {"needsTitle" | "needsNumber" | "needsTarget" | "needsDate"} why
   * @param {HTMLElement} field */
  function refuse(why, field) {
    alert.textContent = t()[why];
    field.focus();
  }

  async function save() {
    if (saving) return;
    const number = target.value.trim() ? readNumber(target.value, language) : null;
    if (!title.value.trim()) return refuse("needsTitle", title);
    if (target.value.trim() && !(number && number > 0)) return refuse("needsNumber", target);
    if (per.value && !number) return refuse("needsTarget", target);
    if (until.validity.badInput) return refuse("needsDate", until);
    saving = true;
    // What is typed from now on is not in it.
    const before = JSON.stringify(values());
    const texts = {
      title: title.value,
      target: number,
      unit: unit.value,
      per: /** @type {never} */ (per.value || null),
      until: until.value,
    };
    const saved = await change(() => {
      const made = makeGoal(texts, one && goal(one.id));
      return { [GOAL + made.id]: made };
    });
    saving = false;
    // What could not be stored stays in the fields.
    if (!saved) return;
    if (one) return JSON.stringify(values()) === before ? leave() : undefined;
    // The next one may have been begun meanwhile.
    if (title.value === texts.title) for (const { field } of names) field.value = "";
    title.focus();
  }

  function leave() {
    if (!one) return;
    editing = undefined;
    alert.textContent = "";
    show();
    /** @type {HTMLElement | null} */ (
      list.querySelector(`[data-id="${CSS.escape(one.id)}"] .edit`)
    )?.focus();
  }

  place.replaceChildren(
    ...names.map(({ field, name }) =>
      el("label", { className: field === title ? "wide" : "" }, name, field),
    ),
    ok,
    ...(one ? [cancel] : []),
  );
  for (const field of [title, target, unit, until]) {
    field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) save();
    });
  }
  const translate = () => {
    const texts = t();
    for (const { text, name } of names) name.textContent = texts[text];
    for (const option of per.options)
      option.textContent = texts.pers[/** @type {"never"} */ (option.value || "never")];
    ok.textContent = texts[one ? "save" : "add"];
    cancel.textContent = texts.cancel;
  };
  translate();
  return translate;
}

/** The second click of a double click may be on what came there after the first.
 * @param {() => void} act
 * @returns {(event: MouseEvent) => void} */
const once = (act) => (event) => {
  if (event.detail <= 1) act();
};

/** A button that names the goal as well, for those who only hear it.
 * @param {string} text
 * @param {string} name
 * @param {() => void} onclick */
const button = (text, name, onclick, className = "quiet") =>
  el(
    "button",
    { type: "button", className, ariaLabel: `${text}: ${name}`, onclick: once(onclick) },
    text,
  );

/** @param {Goal} one */
function row(one) {
  const texts = t();
  if (editing === one.id) {
    const place = el("li", { className: "row fields", "data-id": one.id });
    translateRow = fields(place, one);
    return place;
  }
  const until = one.until && texts.left(daysLeft(one.until, day), dated(one.until));
  const all = steps(one.id);
  const bar = el("i");
  bar.style.width = `${one.target === null ? 0 : percent(reached(one.id), one.target)}%`;
  const taken = el("ul");
  // Drawing all of them, also those that nobody looks at, makes every click slow.
  const draw = () => {
    const shown = unfolded.get(one.id) ?? 0;
    taken.replaceChildren(
      ...all.slice(0, shown).map(([key, step]) => {
        const what = `${written(step.amount)}, ${dated(step.date)}`;
        return el(
          "li",
          { className: "row" },
          el("span", { className: "grow" }, what),
          button(texts.takeBack, `${one.title}, ${what}`, () =>
            change(() => ({ [key]: undefined })),
          ),
        );
      }),
    );
    if (all.length <= shown) return;
    const more = button(texts.more, one.title, () => {
      unfolded.set(one.id, shown + PART);
      show(); // The focus goes to the first new one, which is where the button was.
    });
    taken.append(el("li", {}, more));
  };
  if (unfolded.has(one.id)) draw();
  const amount = el("input", {
    type: "text",
    inputMode: "decimal",
    maxLength: 16,
    className: "amount",
    ariaLabel: `${texts.amount}: ${one.title}`,
    placeholder: texts.amount,
    value: amounts.get(one.id) ?? "",
    oninput: () => amounts.set(one.id, amount.value),
  });
  amount.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing) note(one.id, amount);
  });
  const counted = one.target !== null && [
    el("div", { className: "bar", "aria-hidden": "true" }, bar),
    el(
      "div",
      { className: "row" },
      amount,
      button(texts.note, one.title, () => note(one.id, amount), ""),
    ),
    all.length > 0 &&
      el(
        "details",
        {
          open: unfolded.has(one.id),
          ontoggle: (/** @type {{ currentTarget: HTMLDetailsElement }} */ { currentTarget }) => {
            if (!currentTarget.open) unfolded.delete(one.id);
            else if (!unfolded.has(one.id)) {
              unfolded.set(one.id, PART);
              draw();
            }
          },
        },
        el("summary", {}, texts.steps(all.length)),
        taken,
      ),
  ];
  return el(
    "li",
    { className: "goal", "data-id": one.id },
    el(
      "div",
      { className: "row" },
      el("h2", { className: "grow" }, one.title),
      button(texts.edit, one.title, () => edit(one.id), "quiet edit"),
      button(texts.close, one.title, () => close(one.id, true)),
    ),
    el("p", { className: "muted" }, [about(one), until].filter(Boolean).join(", ")),
    ...(counted || []),
  );
}

/** @param {string} id */
function edit(id) {
  /** @type {HTMLElement | null} */
  const open = list.querySelector("input.title");
  if (open) {
    alert.textContent = t().oneAtATime;
    open.focus();
    return;
  }
  editing = id;
  show();
  /** @type {HTMLElement | null} */ (list.querySelector("input.title"))?.focus();
}

/** Finds the focus of the list again in the next one. */
function focused() {
  const active = /** @type {HTMLElement | null} */ (document.activeElement);
  const item = active?.closest("li[data-id]");
  const place = [list, finishedList].find((some) => some.contains(active));
  if (!active || !item || !place) return;
  const controls = "button, input, summary";
  const index = [...item.querySelectorAll(controls)].indexOf(active);
  return () => {
    if (active.isConnected) return active.focus();
    const id = CSS.escape(item.getAttribute("data-id") ?? "");
    const again = place.querySelector(`[data-id="${id}"]`)?.querySelectorAll(controls)[index];
    /** @type {HTMLElement} */ (again ?? heading).focus();
  };
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  if (!loaded) return;
  const refocus = focused();
  // What is being written stays.
  const open = editing ? list.querySelector(".fields") : null;
  const all = goals();
  const active = inOrder(all.filter((one) => !one.done));
  list.replaceChildren(
    ...active.map((one) =>
      open?.getAttribute("data-id") === one.id ? /** @type {Node} */ (open) : row(one),
    ),
  );
  if (!active.length) list.append(el("li", { className: "muted" }, texts.empty));
  const past = all.filter((one) => one.done).sort((a, b) => Number(b.done) - Number(a.done));
  finished.hidden = !past.length;
  finishedTitle.textContent = `${texts.finished} (${past.length})`;
  finishedList.replaceChildren(
    ...past.map((one) =>
      el(
        "li",
        { className: "row", "data-id": one.id },
        el(
          "span",
          { className: "grow" },
          one.title,
          el("span", { className: "muted" }, about(one)),
        ),
        button(texts.reopen, one.title, () => close(one.id, false)),
        button(texts.remove, one.title, () => remove(one)),
      ),
    ),
  );
  refocus?.();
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

show();
try {
  for await (const [key, value] of qne.storage.entries()) stored.set(key, value);
  loaded = true;
  translate = fields(adding);
  show();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
