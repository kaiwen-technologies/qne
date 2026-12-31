import { count, today, uncount } from "./days.js";
import {
  DAYS,
  HABIT,
  makeHabit,
  monthKey,
  plan,
  REMIND,
  recentWeeks,
  streak,
  thisWeek,
} from "./habits.js";
import { ask, el, problem, turns } from "./parts.js";
import { notice } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./habits.js").Habit} Habit */
/** @typedef {import("./habits.js").Reminder} Reminder */

const WEEKS = 26;
const GOALS = [7, 6, 5, 4, 3, 2, 1];

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
/** @type {string | undefined} The habit that is being edited. */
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
const list = el("ul", { className: "habits" });
const archivedTitle = el("summary");
const archivedList = el("ul");
const archived = el("details", { hidden: true }, archivedTitle, archivedList);
document.body.append(el("main", {}, heading, adding, alert, said, list, archived));

const habits = () =>
  [...stored]
    .filter(([key]) => key.startsWith(HABIT))
    .map(([, habit]) => /** @type {Habit} */ (habit))
    .sort((a, b) => a.created - b.created);

/** @param {string} id */
const habit = (id) => /** @type {Habit | undefined} */ (stored.get(HABIT + id));

/** @param {string} id */
const months = (id) => [...stored.keys()].filter((key) => key.startsWith(`${DAYS}${id}:`));

/** The days on which it was done.
 * @param {string} id */
const doneDays = (id) =>
  new Set(months(id).flatMap((key) => /** @type {string[]} */ (stored.get(key))));

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {string} [message]
 */
function change(make, message = "") {
  return inTurn(async () => {
    const changes = make();
    if (!changes) return false;
    alert.textContent = "";
    try {
      await qne.storage.write(changes);
    } catch (error) {
      alert.textContent = problem(error, language);
      show();
      return false;
    }
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined) stored.delete(key);
      else stored.set(key, value);
    }
    said.textContent = message;
    show();
    remind();
    return true;
  });
}

/** Stores what is known of the reminders, in parts that fit into one call.
 * @param {[string, Reminder | false | undefined][]} all */
async function keep(all) {
  for (let from = 0; from < all.length; from += 100) {
    const some = all.slice(from, from + 100);
    await qne.storage.write(/** @type {Record<string, any>} */ (Object.fromEntries(some)));
    for (const [key, value] of some) {
      if (value === undefined) stored.delete(key);
      else stored.set(key, value);
    }
  }
}

let reminding = false;
let remindAgain = false;

/** So many calls at once, and after them one each time: what the user does goes before. */
const AT_ONCE = 5;
const PAUSE = 400;

/** Tells Qne what changed in the reminders of the next days. */
async function remind() {
  remindAgain = true;
  if (reminding || !loaded) return;
  reminding = true;
  let calls = 0;
  while (remindAgain) {
    remindAgain = false;
    /** @type {[string, Reminder | undefined][]} */
    const finished = [];
    try {
      const wanted = plan(habits(), doneDays);
      const known = [...stored].filter(([key]) => key.startsWith(REMIND));
      // Those of earlier days are only forgotten: the user may not have seen them yet.
      const [old, present] = [known, known].map((all, index) =>
        all.filter(([key]) => key.slice(-10) < today() === (index === 0)),
      );
      /** @type {[string, Reminder | undefined][]} The next ones first. */
      const work = [];
      for (const [key, value] of present ?? []) {
        const { at = Number.POSITIVE_INFINITY } = /** @type {Partial<Reminder>} */ (value || {});
        if (!wanted.has(key) && at > Date.now()) work.push([key, undefined]);
      }
      for (const [key, one] of [...wanted].sort(([, a], [, b]) => a.at - b.at)) {
        const has = /** @type {Reminder | false | undefined} */ (stored.get(key));
        if (!has || has.at !== one.at || has.title !== one.title) work.push([key, one]);
      }
      // If the module is closed in between, all of these are asked for again.
      await keep([
        ...(old ?? []).map(([key]) => /** @type {[string, undefined]} */ ([key, undefined])),
        ...work.map(([key]) => /** @type {[string, false]} */ ([key, false])),
      ]);
      for (const [key, one] of work) {
        if (++calls > AT_ONCE) await new Promise((done) => setTimeout(done, PAUSE));
        // The user did something meanwhile. It is planned again.
        if (remindAgain) break;
        if (one) await qne.notifications.show({ ...notice(one.title), at: one.at, key });
        else await qne.notifications.cancel(key);
        finished.push([key, one]);
      }
      await keep(finished);
    } catch {
      // It is tried again with the next change and at the next start.
      alert.textContent = t().reminderFailed;
    }
  }
  reminding = false;
}

/** Marks the day as done, or no longer.
 * @param {string} id
 * @param {string} date
 * @param {boolean} done */
function mark(id, date, done) {
  return change(() => {
    if (!habit(id)) return;
    const key = monthKey(id, date);
    const days = new Set(/** @type {string[]} */ (stored.get(key) ?? []));
    if (done) days.add(date);
    else days.delete(date);
    return { [key]: days.size ? [...days].sort() : undefined };
  });
}

/** @param {Habit} one */
async function remove(one) {
  const texts = t();
  const agreed = await ask({
    title: texts.askTitle,
    meaning: texts.ask(one.title),
    cancel: texts.cancel,
    confirm: texts.remove,
  });
  if (!agreed) return;
  const gone = await change(
    () => Object.fromEntries([HABIT + one.id, ...months(one.id)].map((key) => [key, undefined])),
    texts.removed(one.title),
  );
  if (gone) heading.focus();
}

/** @param {string} id
 * @param {boolean} away */
async function archive(id, away) {
  const one = habit(id);
  if (!one) return;
  const message = away ? t().nowArchived(one.title) : "";
  const moved = await change(() => {
    const now = habit(id);
    return now && { [HABIT + id]: { ...now, archived: away } };
  }, message);
  if (moved) heading.focus();
}

/** The fields of a new habit or of one that is changed.
 * @param {Element} place
 * @param {Habit} [one]
 * @returns {() => void} Puts the texts into the present language. */
function fields(place, one) {
  const title = el("input", {
    type: "text",
    maxLength: 200,
    className: "grow title",
    value: one?.title ?? "",
  });
  const goal = el("select", {}, ...GOALS.map((days) => el("option", { value: String(days) })));
  goal.value = String(one?.goal ?? 7);
  const time = el("input", { type: "time", value: one?.reminder ?? "" });
  const timeName = el("label", { className: "row muted" });
  const timeText = el("span");
  timeName.append(timeText, time);
  const ok = el("button", { type: "button", className: "primary", onclick: save });
  const cancel = el("button", { type: "button", className: "quiet", onclick: close });
  let busy = false;

  async function save() {
    if (busy) return;
    if (!title.value.trim()) {
      alert.textContent = t().needsTitle;
      title.focus();
      return;
    }
    // Half a time is none.
    if (time.validity.badInput) {
      alert.textContent = t().needsTime;
      time.focus();
      return;
    }
    busy = true;
    const written = { title: title.value, goal: Number(goal.value), reminder: time.value };
    const saved = await change(() => {
      const made = makeHabit(written, one && habit(one.id));
      return { [HABIT + made.id]: made };
    });
    busy = false;
    // What could not be stored stays in the fields.
    if (!saved) return;
    if (one) close();
    else {
      // The next one may have been begun meanwhile.
      if (title.value === written.title) title.value = time.value = "";
      title.focus();
    }
  }

  function close() {
    if (!one) return;
    editing = undefined;
    show();
    /** @type {HTMLElement | null} */ (
      list.querySelector(`[data-id="${CSS.escape(one.id)}"] .edit`)
    )?.focus();
  }

  place.replaceChildren(title, goal, timeName, ok, ...(one ? [cancel] : []));
  title.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing) save();
  });
  const translate = () => {
    const texts = t();
    title.ariaLabel = title.placeholder = texts.what;
    goal.ariaLabel = texts.goal;
    for (const option of goal.options) option.textContent = texts.goals(Number(option.value));
    timeText.textContent = texts.reminder;
    ok.textContent = texts[one ? "save" : "add"];
    cancel.textContent = texts.cancel;
  };
  translate();
  return translate;
}

/** A button that names the habit as well, for those who only hear it.
 * @param {string} text
 * @param {Habit} one
 * @param {Record<string, unknown>} properties */
const button = (text, one, properties) =>
  el(
    "button",
    { type: "button", className: "quiet", ariaLabel: `${text}: ${one.title}`, ...properties },
    text,
  );

/** @param {Habit} one */
function row(one) {
  const texts = t();
  if (editing === one.id) {
    const place = el("li", { className: "row fields", "data-id": one.id });
    translateRow = fields(place, one);
    return place;
  }
  const done = doneDays(one.id);
  const short = new Intl.DateTimeFormat(language, { weekday: "short", timeZone: "UTC" });
  const long = new Intl.DateTimeFormat(language, { dateStyle: "full", timeZone: "UTC" });
  const last = Array.from({ length: 7 }, (_, ago) => uncount(count(day) - 6 + ago));
  const weeks = recentWeeks(day, WEEKS);
  const all = weeks.flat().filter((date) => done.has(date)).length;
  return el(
    "li",
    { className: "habit", "data-id": one.id },
    el(
      "div",
      { className: "row" },
      el("h2", { className: "grow" }, one.title),
      button(texts.edit, one, {
        className: "quiet edit",
        onclick: () => {
          /** @type {HTMLElement | null} */
          const open = list.querySelector("input.title");
          if (open) {
            alert.textContent = t().oneAtATime;
            open.focus();
            return;
          }
          editing = one.id;
          show();
          /** @type {HTMLElement | null} */ (list.querySelector("input.title"))?.focus();
        },
      }),
      button(texts.archive, one, { onclick: () => archive(one.id, true) }),
    ),
    el(
      "p",
      { className: "muted" },
      [
        texts.goals(one.goal),
        ...(one.reminder ? [texts.remindsAt(one.reminder)] : []),
        texts.week(thisWeek(done, day), one.goal),
        texts.streak(streak(done, one.goal, day), one.goal),
      ].join(", "),
    ),
    el(
      "div",
      { className: "row days", role: "group", "aria-label": one.title },
      ...last.map((date) =>
        el(
          "button",
          {
            type: "button",
            className: "day",
            "aria-pressed": done.has(date),
            "aria-label": long.format(new Date(date)),
            "aria-current": date === day ? "date" : undefined,
            "data-date": date,
            onclick: (/** @type {{ currentTarget: HTMLButtonElement }} */ { currentTarget }) => {
              // Not `disabled`, because that would take the focus away.
              if (currentTarget.ariaDisabled) return;
              currentTarget.ariaDisabled = "true";
              mark(one.id, date, !done.has(date));
            },
          },
          short.format(new Date(date)),
        ),
      ),
    ),
    el(
      "div",
      { className: "picture", role: "img", "aria-label": texts.picture(all, WEEKS) },
      ...weeks
        .flat()
        .map((date) => el("i", { className: date > day ? "ahead" : done.has(date) ? "done" : "" })),
    ),
  );
}

/** Finds the focus of a list again in the next one. */
function focused() {
  const active = /** @type {HTMLElement | null} */ (document.activeElement);
  const item = active?.closest("li[data-id]");
  const all = item?.parentElement;
  if (!active || !item || (all !== list && all !== archivedList)) return;
  const date = active.getAttribute("data-date");
  const index = [...item.querySelectorAll("button, input, select")].indexOf(active);
  return () => {
    if (active.isConnected) return active.focus();
    const id = CSS.escape(item.getAttribute("data-id") ?? "");
    const row = all.querySelector(`[data-id="${id}"]`);
    const again = date
      ? row?.querySelector(`[data-date="${date}"]`)
      : row?.querySelectorAll("button, input, select")[index];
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
  const all = habits();
  const active = all.filter((one) => !one.archived);
  list.replaceChildren(
    ...active.map((one) =>
      open?.getAttribute("data-id") === one.id ? /** @type {Node} */ (open) : row(one),
    ),
  );
  if (!active.length) list.append(el("li", { className: "muted" }, texts.empty));
  const away = all.filter((one) => one.archived);
  archived.hidden = !away.length;
  archivedTitle.textContent = `${texts.archived} (${away.length})`;
  archivedList.replaceChildren(
    ...away.map((one) =>
      el(
        "li",
        { className: "row", "data-id": one.id },
        el("span", { className: "grow" }, one.title),
        button(texts.restore, one, { onclick: () => archive(one.id, false) }),
        button(texts.remove, one, { onclick: () => remove(one) }),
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
  remind();
}, 30_000);

show();
try {
  for await (const [key, value] of qne.storage.entries()) stored.set(key, value);
  loaded = true;
  translate = fields(adding);
  show();
  remind();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
