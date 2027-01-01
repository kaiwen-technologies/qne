import { count, monday, moveMonth, today, uncount, weeksOf } from "./days.js";
import { BEFORE, byDay, EVENT, isNever, LONGEST, plan, REPEATS, timesOf, wrong } from "./events.js";
import { readEvents, writeEvents } from "./ics.js";
import { ask, confirmed, el, problem, turns } from "./parts.js";
import { Reminders } from "./reminders.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./events.js").Happening} Happening */
/** @typedef {import("./events.js").Repeat} Repeat */
/** @typedef {import("./events.js").Time} Time */

const LARGEST_FILE = 5 * 1024 * 1024;
/** Letters that are written at once. Qne takes 64 * 1024 in one call. */
const AT_ONCE = 50_000;
/** How many events of a day are named in the month. */
const NAMED = 3;

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
let now = today();
/** The day that is chosen. */
let day = now;
let month = day.slice(0, 7);
let loaded = false;

const t = () => TEXTS[language];
const inTurn = turns();

const heading = el("h1", { tabIndex: -1, className: "grow" });
const addButton = el("button", {
  type: "button",
  className: "primary",
  onclick: once(() => edit()),
});
const alert = el("p", { role: "alert" });
const said = el("p", { role: "status", className: "muted" });
const monthName = el("h2", { className: "grow", "aria-live": "polite" });
const before = el("button", { type: "button", className: "quiet", onclick: () => turn(-1) });
const present = el("button", { type: "button", className: "quiet", onclick: () => go(now) });
const after = el("button", { type: "button", className: "quiet", onclick: () => turn(1) });
const calendar = el("table");
const dayName = el("h2", { tabIndex: -1, className: "grow" });
const view = el(
  "select",
  { onchange: () => showDay() },
  el("option", { value: "day" }),
  el("option", { value: "week" }),
);
const viewName = el("span", { className: "label" });
const list = el("div", { className: "list" });
const files = el("input", {
  type: "file",
  hidden: true,
  accept: ".ics,text/calendar",
  onchange: () => {
    const [file] = files.files ?? [];
    files.value = "";
    if (file) read(file);
  },
});
const reading = el("button", { type: "button", className: "quiet", onclick: () => files.click() });
const writing = el("button", { type: "button", className: "quiet", onclick: once(exportAll) });
const page = el(
  "div",
  { hidden: true },
  el(
    "div",
    { className: "columns" },
    el("section", {}, el("div", { className: "row" }, monthName, before, present, after), calendar),
    el(
      "section",
      {},
      el("div", { className: "row" }, dayName, el("label", {}, viewName, view)),
      list,
    ),
  ),
  el("div", { className: "row files" }, reading, files, writing),
);
document.body.append(
  el("main", {}, el("div", { className: "row" }, heading, addButton), alert, said, page),
);

const events = () =>
  [...stored].flatMap(([key, value]) =>
    key.startsWith(EVENT) ? [/** @type {Happening} */ (value)] : [],
  );
/** @param {string} date
 * @param {Intl.DateTimeFormatOptions} how */
const say = (date, how) =>
  new Intl.DateTimeFormat(language, { timeZone: "UTC", ...how }).format(new Date(date));
/** @param {string} date */
const dated = (date) => say(date, { dateStyle: "medium" });
/** @param {string} time */
const clock = (time) => say(`1970-01-01T${time}Z`, { timeStyle: "short" });

/** When it is.
 * @param {Time} time */
function when({ event, start, end }) {
  const { time, until } = event;
  const { between, wholeDay } = t();
  if (start === end) {
    if (!time) return wholeDay;
    return until && until !== time ? between(clock(time), clock(until)) : clock(time);
  }
  return between(
    [dated(start), time && clock(time)].filter(Boolean).join(" "),
    [dated(end), until && clock(until)].filter(Boolean).join(" "),
  );
}

const reminders = new Reminders(
  stored,
  () =>
    plan(events(), ({ event, start }) =>
      [event.title, dated(start), event.time && clock(event.time)].filter(Boolean).join(", "),
    ),
  () => {
    alert.textContent = t().reminderFailed;
  },
);

/** The second click of a double click may be on what came there after the first.
 * @param {() => void} act
 * @returns {(event: MouseEvent) => void} */
function once(act) {
  return (event) => {
    if (event.detail <= 1) act();
  };
}
/** @param {string} text
 * @param {string} of Is said to those who only hear it.
 * @param {() => void} act
 * @param {string} [className] */
const button = (text, of, act, className = "") =>
  el(
    "button",
    {
      type: "button",
      className: `quiet ${className}`,
      ariaLabel: `${text}: ${of}`,
      onclick: once(act),
    },
    text,
  );

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {HTMLElement} [place] Where a problem is shown.
 */
function change(make, place = alert) {
  return inTurn(async () => {
    const changes = make();
    if (!changes) return false;
    alert.textContent = place.textContent = said.textContent = "";
    try {
      await qne.storage.write(changes);
    } catch (error) {
      place.textContent = problem(error, language);
      return false;
    }
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined) stored.delete(key);
      else stored.set(key, value);
    }
    show();
    reminders.plan();
    return true;
  });
}

/** @param {string} date */
function go(date) {
  day = date;
  month = date.slice(0, 7);
  show();
}

/** @param {number} by */
function turn(by) {
  month = moveMonth(month, by);
  showMonth();
}

/* One event */

/** @param {Happening} [one] */
async function edit(one) {
  const { add, editTitle, editAll, save: confirm, cancel, fields, repeats, ...texts } = t();
  const id = one?.id ?? crypto.randomUUID();
  /** @param {number} maxLength
   * @param {string} [value] */
  const line = (maxLength, value = "") => el("input", { type: "text", maxLength, value });
  /** @param {string | null} [value] */
  const date = (value) => el("input", { type: "date", max: "9999-12-31", value: value ?? "" });
  /** @param {string | null} [value] */
  const time = (value) => el("input", { type: "time", value: value ?? "" });
  const form = {
    title: line(LONGEST.title, one?.title),
    date: date(one?.date ?? day),
    time: time(one?.time),
    end: date(one?.end ?? day),
    until: time(one?.until),
    place: line(LONGEST.place, one?.place),
    repeat: el(
      "select",
      {},
      el("option", { value: "" }, repeats.never),
      ...REPEATS.map((value) => el("option", { value }, repeats[value])),
    ),
    last: date(one?.last),
    remind: el(
      "select",
      { "aria-describedby": "remind-meaning" },
      el("option", { value: "" }, texts.noReminder),
      ...BEFORE.map((value) => el("option", { value: String(value) }, texts.remind(value))),
    ),
    text: el("textarea", { rows: 3, maxLength: LONGEST.text, value: one?.text ?? "" }),
  };
  form.repeat.value = one?.repeat ?? "";
  form.remind.value = one?.remind === null || !one ? "" : String(one.remind);
  const last = el("label", { className: "wide" }, fields.last, form.last);
  const showLast = () => {
    last.hidden = !form.repeat.value;
  };
  form.repeat.addEventListener("change", showLast);
  showLast();
  // The last day goes with the first one, so that it is as long as before.
  let from = form.date.value;
  form.date.addEventListener("change", () => {
    const { value } = form.date;
    if (!value) return;
    if (from && form.end.value)
      form.end.value = uncount(count(value) + Math.max(0, count(form.end.value) - count(from)));
    from = value;
  });
  const wrongText = el("p", { role: "alert" });
  const content = el(
    "div",
    { className: "fields" },
    ...Object.entries(form).map(([name, field]) =>
      name === "last"
        ? last
        : el(
            "label",
            { className: ["date", "time", "end", "until"].includes(name) ? "" : "wide" },
            fields[/** @type {keyof typeof form} */ (name)],
            field,
          ),
    ),
    el("p", { id: "remind-meaning", className: "muted wide" }, texts.remindMeaning),
    wrongText,
  );
  const title = one ? (one.repeat ? editAll : editTitle) : add;
  const answer = confirmed({ title, cancel, confirm }, content, async () => {
    const repeat = /** @type {Repeat | null} */ (form.repeat.value || null);
    const made = {
      title: form.title.value.trim(),
      date: form.date.value,
      end: form.end.value,
      time: form.time.value || null,
      until: form.until.value || null,
      place: form.place.value.trim(),
      text: form.text.value.trim(),
      repeat,
      last: (repeat && form.last.value) || null,
      remind: form.remind.value ? Number(form.remind.value) : null,
    };
    const bad =
      wrong(made) ??
      /** @type {const} */ (["time", "until", "last"]).find((name) => form[name].validity.badInput);
    if (bad) {
      wrongText.textContent = t().wrong[bad];
      form[bad === "long" ? "end" : bad].focus();
      return false;
    }
    const isMoved = one?.date !== made.date || one?.repeat !== repeat;
    return change(
      () =>
        // It may have been deleted meanwhile.
        one && !stored.has(EVENT + id)
          ? undefined
          : {
              [EVENT + id]: {
                ...made,
                id,
                ...(one?.uid && { uid: one.uid }),
                skip: one && !isMoved && !isNever({ ...made, skip: one.skip }) ? one.skip : [],
                created: one?.created ?? Date.now(),
              },
            },
      wrongText,
    );
  });
  form.title.focus();
  if (!(await answer)) return one ? refind(id) : addButton.focus();
  const made = /** @type {Happening | undefined} */ (stored.get(EVENT + id));
  const isShown = made && shownDays().some((date) => timesOf(made, date, date).length);
  if (made && !isShown) go(made.date);
  refind(id);
}

/** Gives the focus to an event that was drawn again.
 * @param {string} id */
const refind = (id) =>
  /** @type {HTMLElement} */ (
    list.querySelector(`[data-id="${CSS.escape(id)}"] .edit`) ?? dayName
  ).focus();

/** @param {Happening} event */
async function remove({ id, title, repeat }) {
  const { removeTitle, removeOne, removeAll, cancel, remove: confirm } = t();
  const meaning = (repeat ? removeAll : removeOne)(title);
  if (!(await ask({ title: removeTitle, meaning, cancel, confirm }))) return;
  if (await change(() => ({ [EVENT + id]: undefined }))) dayName.focus();
}

/** Leaves out one time of an event that repeats.
 * @param {Time} time */
async function skip({ event, start }) {
  const { id, title } = event;
  // Without any day left nobody could find it again.
  if (isNever({ ...event, skip: [...event.skip, start] }))
    return remove({ ...event, repeat: null });
  const { skipTitle, skipMeaning, cancel, skip: confirm } = t();
  const meaning = skipMeaning(title, dated(start));
  if (!(await ask({ title: skipTitle, meaning, cancel, confirm }))) return;
  const done = await change(() => {
    const event = /** @type {Happening | undefined} */ (stored.get(EVENT + id));
    if (!event) return;
    return { [EVENT + id]: { ...event, skip: [...event.skip, start] } };
  });
  if (done) dayName.focus();
}

/* Files of other calendars */

/** @param {File} file */
async function read(file) {
  const texts = t();
  said.textContent = "";
  alert.textContent = file.size > LARGEST_FILE ? texts.tooLarge : "";
  if (alert.textContent) return;
  const {
    events: found,
    once,
    guessed,
    drifting,
    left,
  } = readEvents(await file.text().catch(() => ""));
  if (!found.length) {
    alert.textContent = texts.noEvents;
    return;
  }
  const known = new Map(events().map((event) => [event.uid ?? event.id, event]));
  const replaced = found.filter(({ uid }) => known.has(uid)).length;
  // Days of a series that were moved in an earlier version of the file, but are not in this one.
  const names = new Set(found.map(({ uid }) => uid));
  const gone = [...known].filter(
    ([uid]) => !names.has(uid) && names.has(uid.replace(/\/\d{4}-\d\d-\d\d$/, "")),
  );
  const meaning = [
    texts.found(found.length - replaced, replaced),
    once && texts.once(once),
    guessed && texts.guessed(guessed),
    drifting && texts.drifting(drifting),
    gone.length > 0 && texts.gone(gone.length),
    left && texts.left(left),
    texts.noReminders,
  ];
  const { importTitle: title, cancel, import: confirm } = texts;
  const answer = { title, meaning: meaning.filter(Boolean).join("\n"), cancel, confirm };
  if (!(await ask(answer))) return reading.focus();
  let number = 0;
  for (let at = 0; at < found.length; ) {
    /** @type {Record<string, Happening>} */
    const some = {};
    const first = at;
    for (let size = 0; at < found.length; at++) {
      const one = /** @type {import("./ics.js").Read} */ (found[at]);
      const old = known.get(one.uid);
      const event = {
        ...one,
        id: old?.id ?? crypto.randomUUID(),
        remind: old?.remind ?? null,
        created: old?.created ?? Date.now(),
      };
      // Written as a text in a text, where a new line or a quotation mark takes more room.
      size += JSON.stringify(JSON.stringify(event)).length + 100;
      if (size > AT_ONCE && at > first) break;
      some[EVENT + event.id] = event;
    }
    if (!(await change(() => some))) break;
    number += at - first;
  }
  if (number === found.length)
    for (let at = 0; at < gone.length; at += 500) {
      const some = gone.slice(at, at + 500).map(([, { id }]) => [EVENT + id, undefined]);
      if (!(await change(() => Object.fromEntries(some)))) break;
    }
  if (number) said.textContent = t().imported(number);
  reading.focus();
}

async function exportAll() {
  const { exportTitle: title, exportMeaning, close: confirm } = t();
  // No right to write to the clipboard is asked for: the user copies it.
  const area = el("textarea", {
    readOnly: true,
    rows: 10,
    "aria-labelledby": "ask-title",
    "aria-describedby": "export-meaning",
    value: writeEvents(events()),
  });
  const content = el("div", {}, el("p", { id: "export-meaning" }, exportMeaning), area);
  const answer = confirmed({ title, confirm }, content);
  area.focus();
  area.select();
  await answer;
  writing.focus();
}

/* The page */

function showMonth() {
  const { events: number } = t();
  const weeks = weeksOf(month);
  const days = byDay(events(), weeks[0]?.[0] ?? day, weeks.at(-1)?.at(-1) ?? day);
  const focused = calendar.contains(document.activeElement)
    ? document.activeElement?.getAttribute("data-date")
    : undefined;
  monthName.textContent = say(`${month}-01`, { month: "long", year: "numeric" });
  calendar.replaceChildren(
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        ...(weeks[0] ?? []).map((date) =>
          el(
            "th",
            { scope: "col", abbr: say(date, { weekday: "long" }) },
            say(date, { weekday: "short" }),
          ),
        ),
      ),
    ),
    el(
      "tbody",
      {},
      ...weeks.map((week) =>
        el(
          "tr",
          {},
          ...week.map((date) => {
            const times = days.get(date) ?? [];
            const name = say(date, { dateStyle: "full" });
            const looks = [
              "day",
              times.length && "busy",
              !date.startsWith(month) && "other",
              date === now && "today",
            ];
            return el(
              "td",
              {},
              el(
                "button",
                {
                  type: "button",
                  className: looks.filter(Boolean).join(" "),
                  "data-date": date,
                  "aria-label": times.length ? `${name}, ${number(times.length)}` : name,
                  "aria-pressed": date === day,
                  "aria-current": date === now ? "date" : undefined,
                  onclick: () => go(date),
                },
                el("span", {}, String(Number(date.slice(8)))),
                ...times
                  .slice(0, times.length > NAMED ? NAMED - 1 : NAMED)
                  .map(({ event }) => el("span", { className: "name" }, event.title)),
                times.length > NAMED &&
                  el("span", { className: "name" }, `+${times.length - NAMED + 1}`),
              ),
            );
          }),
        ),
      ),
    ),
  );
  if (focused) {
    /** @type {HTMLElement | null} */ (calendar.querySelector(`[data-date="${focused}"]`))?.focus();
  }
}

/** The days of the list. */
function shownDays() {
  if (view.value === "day") return [day];
  const first = monday(count(day));
  return Array.from({ length: 7 }, (_, n) => uncount(first + n));
}

/** @param {Time} time */
function row(time) {
  const texts = t();
  const { event, start } = time;
  const { id, title, place, text, repeat } = event;
  const of = `${title}, ${dated(start)}`;
  return el(
    "li",
    { "data-id": id },
    el("h4", {}, title),
    el(
      "p",
      { className: "muted" },
      [when(time), place, repeat && texts.repeats[repeat]].filter(Boolean).join(", "),
    ),
    text && el("p", { className: "text" }, text),
    el(
      "div",
      { className: "row" },
      button(repeat ? texts.editAll : texts.edit, of, () => edit(event), "edit"),
      repeat !== null && button(texts.skip, of, () => skip(time)),
      button(texts.remove, of, () => remove(event)),
    ),
  );
}

function showDay() {
  const texts = t();
  const days = shownDays();
  const all = byDay(events(), days[0] ?? day, days.at(-1) ?? day);
  const active = list.contains(document.activeElement) ? document.activeElement : undefined;
  const at = [...list.querySelectorAll("button")].indexOf(
    /** @type {HTMLButtonElement} */ (active),
  );
  dayName.textContent =
    days.length === 1
      ? say(day, { dateStyle: "full" })
      : texts.between(dated(days[0] ?? day), dated(days.at(-1) ?? day));
  list.replaceChildren(
    ...days.flatMap((date) => {
      const times = all.get(date);
      if (!times) return [];
      return [
        ...(days.length > 1
          ? [el("h3", {}, say(date, { weekday: "long", day: "numeric", month: "long" }))]
          : []),
        el("ul", {}, ...times.map(row)),
      ];
    }),
  );
  if (!all.size) list.append(el("p", { className: "muted" }, texts.nothing));
  if (active) (list.querySelectorAll("button")[at] ?? dayName).focus();
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  addButton.textContent = texts.add;
  page.hidden = addButton.hidden = !loaded;
  if (!loaded) return;
  before.ariaLabel = texts.before;
  after.ariaLabel = texts.after;
  before.textContent = "‹";
  after.textContent = "›";
  present.textContent = texts.present;
  viewName.textContent = texts.view;
  for (const option of view.options)
    option.textContent = texts[/** @type {"day"} */ (option.value)];
  reading.textContent = texts.import;
  writing.textContent = texts.export;
  writing.hidden = !events().length;
  showMonth();
  showDay();
}

qne.onContext((context) => {
  ({ language } = context);
  show();
  if (loaded) reminders.plan();
});
// Another day may have begun.
setInterval(() => {
  const next = today();
  if (now === next) return;
  if (day === now) {
    if (month === now.slice(0, 7)) month = next.slice(0, 7);
    day = next;
  }
  now = next;
  if (!loaded) return;
  show();
  reminders.plan();
}, 30_000);

show();
try {
  for await (const [key, value] of qne.storage.entries()) stored.set(key, value);
  loaded = true;
  show();
  reminders.plan();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
