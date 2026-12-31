import { count, today, uncount } from "./days.js";
import {
  DAYS,
  HABIT,
  isDaily,
  MAX,
  MUCH,
  makeHabit,
  monthKey,
  muchKey,
  needed,
  plan,
  REMIND,
  recentWeeks,
  sofar,
  streak,
} from "./habits.js";
import { ask, askText, el, problem, turns } from "./parts.js";
import { forField, MOST, notice, readNumber } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./habits.js").Habit} Habit */
/** @typedef {import("./habits.js").Reminder} Reminder */

const WEEKS = 26;
/** On how many days of a week. For a month or a year the number is written. */
const GOALS = ["7", "6", "5", "4", "3", "2", "1", "month", "year"];

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
/** @type {string | undefined} The habit that is being edited. */
let editing;
let day = today();
/** How many weeks before the last seven days are shown, by habit.
 * @type {Map<string, number>} */
const back = new Map();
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

/** @param {string} id */
const amounts = (id) => [...stored.keys()].filter((key) => key.startsWith(`${MUCH}${id}:`));

/** How much was done on a day.
 * @param {Habit} one
 * @param {string} date
 * @returns {number} */
function amountOn(one, date) {
  const month = /** @type {Record<string, number> | undefined} */ (
    stored.get(muchKey(one.id, date))
  );
  return month?.[date] ?? 0;
}

/** @param {number} number */
const written = (number) =>
  new Intl.NumberFormat(language, { maximumFractionDigits: 2 }).format(number);

/** The days on which it was done.
 * @param {string} id */
const doneDays = (id) =>
  new Set(months(id).flatMap((key) => /** @type {string[]} */ (stored.get(key))));

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {string | (() => string)} [message]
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
    said.textContent = typeof message === "string" ? message : message();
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

/** What to store if `date` is done or not.
 * @param {string} id
 * @param {string} date
 * @param {boolean} done */
function dayOf(id, date, done) {
  const key = monthKey(id, date);
  const days = new Set(/** @type {string[]} */ (stored.get(key) ?? []));
  if (done) days.add(date);
  else days.delete(date);
  return { [key]: days.size ? [...days].sort() : undefined };
}

/** Marks the day as done, or no longer.
 * @param {string} id
 * @param {string} date
 * @param {boolean} done */
const mark = (id, date, done) => change(() => (habit(id) ? dayOf(id, date, done) : undefined));

/** What changes with the amount of a habit.
 * @param {Habit} one As it will be.
 * @param {Habit} [before] */
function withAmount(one, before) {
  if (!one.amount) return {};
  /** @type {Record<string, unknown>} */
  const changes = {};
  // What was marked without an amount counts as the first one, whatever it is later.
  for (const key of before?.amount ? [] : months(one.id)) {
    const days = /** @type {string[]} */ (stored.get(key));
    const all = muchKey(one.id, `${key.slice(-7)}-01`);
    const known = /** @type {Record<string, number>} */ (stored.get(all) ?? {});
    changes[all] = { ...Object.fromEntries(days.map((date) => [date, one.amount])), ...known };
  }
  // Today may be done with the new amount, or no longer.
  const key = muchKey(one.id, today());
  const month = /** @type {Record<string, number> | undefined} */ (changes[key] ?? stored.get(key));
  const now = month?.[today()];
  return { ...changes, ...(now && dayOf(one.id, today(), now >= one.amount)) };
}

/** @param {string} id
 * @param {string} date
 * @param {(before: number) => number} make */
function enter(id, date, make) {
  return change(
    () => {
      const one = habit(id);
      if (!one?.amount) return;
      const before = amountOn(one, date);
      const now = Math.min(MOST, Math.max(0, Math.round(make(before) * 100) / 100));
      if (now === before) return;
      // An earlier day may have been done with a smaller amount.
      const stays = date < today() && now >= before && doneDays(id).has(date);
      const key = muchKey(id, date);
      const { [date]: _, ...others } = /** @type {Record<string, number>} */ (
        stored.get(key) ?? {}
      );
      const all = now ? { ...others, [date]: now } : others;
      return {
        ...dayOf(id, date, now >= one.amount || stays),
        [key]: Object.keys(all).length ? all : undefined,
      };
    },
    () => {
      const one = habit(id);
      return one ? `${one.title}: ${progress(one, date)}` : "";
    },
  );
}

/** @param {Habit} one
 * @param {string} date */
const progress = (one, date) =>
  t().progress(written(amountOn(one, date)), written(one.amount ?? 0), one.unit ?? "");

/** Asks how much it was on a day.
 * @param {Habit} one
 * @param {string} date
 * @param {string} name Of the day. */
async function askAmount(one, date, name) {
  let value = forField(amountOn(one, date), language);
  let title = t().howMuch(one.title, name);
  for (;;) {
    const { cancel, save, needsAmount } = t();
    const text = await askText({ title, value, maxLength: 20, cancel, confirm: save });
    if (text === undefined) return;
    const amount = readNumber(text, language);
    if (amount !== null && amount >= 0) return enter(one.id, date, () => amount);
    value = text;
    title = needsAmount;
  }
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
    () =>
      Object.fromEntries(
        [HABIT + one.id, ...months(one.id), ...amounts(one.id)].map((key) => [key, undefined]),
      ),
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
  back.delete(id);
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
  const goal = el("select", {}, ...GOALS.map((value) => el("option", { value })));
  const { goal: before = 7, per = "week" } = one ?? {};
  goal.value = per === "week" ? String(before) : per;
  const times = el("input", {
    type: "text",
    inputMode: "numeric",
    maxLength: 3,
    className: "times",
    value: per === "week" ? "" : String(before),
  });
  const timesText = el("span");
  const timesName = el("label", { className: "row muted" }, timesText, times);
  /** @returns {"week" | "month" | "year"} */
  const chosen = () => (goal.value === "month" || goal.value === "year" ? goal.value : "week");
  const choose = () => {
    timesName.hidden = chosen() === "week";
  };
  choose();
  goal.addEventListener("input", choose);
  const amount = el("input", {
    type: "text",
    inputMode: "decimal",
    maxLength: 20,
    className: "amount",
    value: one?.amount ? forField(one.amount, language) : "",
  });
  const unit = el("input", {
    type: "text",
    maxLength: 40,
    className: "unit",
    value: one?.unit ?? "",
  });
  const amountText = el("span");
  const amountName = el("label", { className: "row muted" }, amountText, amount);
  const unitText = el("span");
  const unitName = el("label", { className: "row muted" }, unitText, unit);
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
    const every = chosen();
    const days = Number((every === "week" ? goal : times).value.trim());
    if (!(Number.isInteger(days) && days >= 1 && days <= MAX[every])) {
      alert.textContent = t().needsDays(MAX[every]);
      times.focus();
      return;
    }
    const number = amount.value.trim() ? readNumber(amount.value, language) : null;
    if ((amount.value.trim() || unit.value.trim()) && !(number && number > 0)) {
      alert.textContent = t().needsNumber;
      amount.focus();
      return;
    }
    // Half a time is none.
    if (time.validity.badInput) {
      alert.textContent = t().needsTime;
      time.focus();
      return;
    }
    busy = true;
    const fresh = {
      title: title.value,
      goal: days,
      per: every,
      amount: number,
      unit: unit.value,
      reminder: time.value,
    };
    const saved = await change(() => {
      const before = one && habit(one.id);
      const made = makeHabit(fresh, before);
      return { [HABIT + made.id]: made, ...withAmount(made, before) };
    });
    busy = false;
    // What could not be stored stays in the fields.
    if (!saved) return;
    if (one) close();
    else {
      // The next one may have been begun meanwhile.
      if (title.value === fresh.title) title.value = time.value = amount.value = unit.value = "";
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

  place.replaceChildren(
    title,
    goal,
    timesName,
    amountName,
    unitName,
    timeName,
    ok,
    ...(one ? [cancel] : []),
  );
  for (const field of [title, times, amount, unit]) {
    field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) save();
    });
  }
  const translate = () => {
    const texts = t();
    title.ariaLabel = title.placeholder = texts.what;
    goal.ariaLabel = texts.goal;
    for (const option of goal.options) {
      const { value } = option;
      option.textContent =
        value === "month" || value === "year" ? texts.some[value] : texts.goals(Number(value));
    }
    timesText.textContent = texts.days;
    amountText.textContent = texts.amount;
    unitText.textContent = texts.unit;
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
  const ago = back.get(one.id) ?? 0;
  const short = new Intl.DateTimeFormat(language, {
    weekday: "short",
    // Of an earlier week, the weekday alone does not say which day it is.
    ...(ago ? { day: "numeric", month: "short" } : {}),
    timeZone: "UTC",
  });
  const long = new Intl.DateTimeFormat(language, { dateStyle: "full", timeZone: "UTC" });
  const last = Array.from({ length: 7 }, (_, index) => uncount(count(day) - 7 * ago - 6 + index));
  const { amount, unit = "" } = one;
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
        texts.goals(one.goal, one.per),
        ...(one.reminder ? [texts.remindsAt(one.reminder)] : []),
        ...(amount ? [texts.today(progress(one, day))] : []),
        texts.sofar(sofar(done, one, day), needed(one, day), one.per),
        texts.streak(streak(done, one, day), isDaily(one) ? "day" : one.per),
      ].join(", "),
    ),
    el(
      "div",
      { className: "row days", role: "group", "aria-label": one.title },
      ...last.map((date) => {
        const name = long.format(new Date(date));
        const properties = {
          type: "button",
          "aria-current": date === day ? "date" : undefined,
          "data-date": date,
        };
        const text = short.format(new Date(date));
        if (amount) {
          const much = amountOn(one, date);
          return el(
            "button",
            {
              ...properties,
              className: done.has(date) ? "day done" : "day",
              "aria-label": `${name}: ${progress(one, date)}${done.has(date) ? `, ${texts.done}` : ""}`,
              "aria-haspopup": "dialog",
              onclick: () => askAmount(one, date, name),
            },
            much ? `${text}${ago ? ":" : ""} ${written(much)}` : text,
          );
        }
        return el(
          "button",
          {
            ...properties,
            className: "day",
            "aria-pressed": done.has(date),
            "aria-label": name,
            onclick: (/** @type {{ currentTarget: HTMLButtonElement }} */ { currentTarget }) => {
              // Not `disabled`, because that would take the focus away.
              if (currentTarget.ariaDisabled) return;
              currentTarget.ariaDisabled = "true";
              mark(one.id, date, !done.has(date));
            },
          },
          text,
        );
      }),
      // It counts for today, which is not among earlier days.
      Boolean(amount) &&
        !ago &&
        button(texts.oneMore(unit), one, { onclick: () => enter(one.id, day, (now) => now + 1) }),
      button(texts.earlier, one, {
        className: "quiet earlier",
        onclick: () => leaf(one.id, ago + 1),
      }),
      ago > 0 && button(texts.later, one, { onclick: () => leaf(one.id, ago - 1) }),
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

/** Shows seven other days of a habit.
 * @param {string} id
 * @param {number} weeks Before the last seven days. */
function leaf(id, weeks) {
  if (weeks) back.set(id, weeks);
  else back.delete(id);
  show();
  const row = list.querySelector(`[data-id="${CSS.escape(id)}"]`);
  // The button to later days is gone once there are none.
  if (!weeks) /** @type {HTMLElement | null} */ (row?.querySelector(".earlier"))?.focus();
  const [first, last] = [...(row?.querySelectorAll("[data-date]") ?? [])]
    .filter((_, index) => index % 6 === 0)
    .map((button) => new Date(button.getAttribute("data-date") ?? ""));
  if (!first || !last) return;
  const range = new Intl.DateTimeFormat(language, { dateStyle: "long", timeZone: "UTC" });
  said.textContent = `${habit(id)?.title}: ${range.formatRange(first, last)}`;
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
  // The days that are shown are others now.
  back.clear();
  said.textContent = "";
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
