import { count, today, uncount } from "./days.js";
import {
  begin,
  clock,
  goOn,
  kept,
  LENGTHS,
  LONGEST,
  left,
  MINUTE,
  pause,
  rest,
  SESSION,
} from "./focus.js";
import { ask, el, problem, turns } from "./parts.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./focus.js").Kind} Kind */
/** @typedef {import("./focus.js").Now} Now */
/** @typedef {import("./focus.js").Session} Session */

const NOW = "now";
const SETTINGS = "lengths";
/** The one notification that tells of the end. */
const END = "end";
const KINDS = /** @type {const} */ (["focus", "short", "long"]);
/** How long to wait before storing the end is tried again. */
const AGAIN = 30_000;

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
/** @type {Kind} What was chosen to come next. */
let next = "focus";
let day = today();
let loaded = false;
let notBefore = 0;

const t = () => TEXTS[language];
const inTurn = turns();
const running = () => /** @type {Now | undefined} */ (stored.get(NOW));
const lengths = () => ({ ...LENGTHS, .../** @type {object} */ (stored.get(SETTINGS)) });
/** @param {string} date
 * @returns {[string, Session][]} */
const sessions = (date) =>
  [...stored]
    .filter(([key]) => key.startsWith(`${SESSION}${date}:`))
    .map(([key, value]) => /** @type {[string, Session]} */ ([key, value]))
    .sort(([, a], [, b]) => a.begun - b.begun);
/** @param {string} date */
const worked = (date) => sessions(date).reduce((sum, [, { minutes }]) => sum + minutes, 0);

const heading = el("h1", { tabIndex: -1 });
const alert = el("p", { role: "alert" });
const said = el("p", { role: "status" });
const kind = el("p", { className: "kind" });
const time = el("p", { className: "time", role: "timer" });
const what = el("input", { type: "text", maxLength: 80, className: "what" });
const choice = el("div", { className: "row", role: "group" });
const main = el("button", { type: "button", className: "primary", onclick: press });
const stop = el("button", { type: "button", onclick: end });
const lengthsTitle = el("summary");
const fields = KINDS.map((one) => {
  const field = el("input", { type: "number", min: "1", max: String(LONGEST), step: "1" });
  field.addEventListener("change", () => setLength(one, field));
  return { one, field, name: el("span") };
});
const todayTitle = el("h2");
const total = el("p", { className: "total" });
const list = el("ul");
const weekTitle = el("h2");
const week = el("ul", { className: "week" });
const parts = [
  el(
    "section",
    { className: "now" },
    choice,
    kind,
    time,
    what,
    el("div", { className: "row" }, main, stop),
  ),
  el(
    "details",
    {},
    lengthsTitle,
    el(
      "div",
      { className: "row" },
      ...fields.map(({ name, field }) => el("label", {}, name, field)),
    ),
  ),
  el("section", {}, todayTitle, total, list),
  el("section", {}, weekTitle, week),
];
for (const part of parts) part.hidden = true;
document.body.append(el("main", {}, heading, alert, said, ...parts));

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {() => string} [message]
 * @param {boolean} [ended] Whether the time is over.
 */
function change(make, message = () => "", ended = false) {
  return inTurn(async () => {
    const changes = loaded ? make() : undefined;
    if (!changes) return false;
    const text = message();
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
    said.textContent = text;
    show();
    // One that ended by itself is told by Qne, which may still be about to.
    if (NOW in changes && !ended) await tell();
    return true;
  });
}

/** Lets Qne tell when the time is over, also while the module is closed. */
async function tell() {
  const now = running();
  try {
    if (now && now.since !== null) {
      const at = now.since + now.left;
      if (at <= Date.now()) return;
      await qne.notifications.show({ key: END, at, title: t().over[now.kind], body: now.what });
    } else await qne.notifications.cancel(END);
  } catch {
    if (now?.since) alert.textContent = t().notToldLater;
  }
}

async function press() {
  const shown = running();
  const typing = document.activeElement === what;
  const changed = await change(() => {
    const now = running();
    // A second click means the button that was there before.
    if (now !== shown) return;
    if (!now) return { [NOW]: begin(next, lengths()[next], next === "focus" ? what.value : "") };
    if (!left(now)) return;
    return { [NOW]: now.since === null ? goOn(now) : pause(now) };
  });
  // The field is hidden now.
  if (changed && typing) main.focus();
}

async function end() {
  const now = running();
  if (!now) return;
  const keep = kept(now);
  const [one] = Object.values(keep);
  const ended = await change(
    () => (running()?.id === now.id ? { ...keep, [NOW]: undefined } : undefined),
    () => (one ? t().kept(t().time(one.minutes)) : t().stopped),
  );
  // The button that was pressed is gone.
  if (ended) main.focus();
}

/** Nobody pressed anything: the time is over. */
async function finish() {
  const now = running();
  if (!now || now.since === null || left(now) || Date.now() < notBefore) return;
  notBefore = Date.now() + AGAIN;
  const had = document.activeElement === stop;
  let declined = false;
  const done = await change(
    () => {
      const still = running();
      if (still?.id !== now.id || left(still)) {
        declined = true;
        return;
      }
      return { ...kept(now), [NOW]: undefined };
    },
    () => t().over[now.kind],
    true,
  );
  if (declined) notBefore = 0;
  if (!done) return;
  notBefore = 0;
  const on = today(new Date(now.begun));
  next = now.kind === "focus" ? rest(sessions(on).length) : "focus";
  show();
  if (had) main.focus();
}

/** @param {Kind} one
 * @param {HTMLInputElement} field */
async function setLength(one, field) {
  const minutes = Math.round(Number(field.value));
  if (minutes >= 1 && minutes <= LONGEST)
    await change(() => ({ [SETTINGS]: { ...lengths(), [one]: minutes } }));
  field.value = String(lengths()[one]);
}

/** @param {string} key
 * @param {string} name */
async function remove(key, name) {
  const texts = t();
  const { askTitle, cancel, remove: confirm } = texts;
  if (!(await ask({ title: askTitle, meaning: texts.ask(name), cancel, confirm }))) return;
  if (await change(() => ({ [key]: undefined }))) heading.focus();
}

/** Without this a clock that was set back would give the time that has passed once more. */
let seen = Date.now();
function followClock() {
  const before = seen;
  seen = Date.now();
  if (seen > before - 2000) return;
  change(() => {
    const now = running();
    return now && now.since !== null ? { [NOW]: goOn(pause(now, before), seen) } : undefined;
  });
}

/** Only what moves by itself. */
function showTime() {
  const now = running();
  time.textContent = clock(now ? left(now) : lengths()[next] * MINUTE);
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  if (!loaded) return;
  for (const part of parts) part.hidden = false;
  const now = running();
  showTime();
  const paused = now?.since === null;
  kind.textContent = now
    ? [texts.kinds[now.kind], now.what, paused && texts.paused].filter(Boolean).join(", ")
    : "";
  kind.hidden = !now;
  choice.hidden = Boolean(now);
  choice.ariaLabel = texts.title;
  const chosen = choice.contains(document.activeElement);
  choice.replaceChildren(
    ...KINDS.map((one) =>
      el(
        "button",
        {
          type: "button",
          className: "choice",
          "aria-pressed": one === next,
          onclick: () => {
            next = one;
            said.textContent = "";
            show();
          },
        },
        texts.kinds[one],
      ),
    ),
  );
  if (chosen) /** @type {HTMLElement} */ (choice.querySelector("[aria-pressed=true]")).focus();
  what.hidden = Boolean(now) || next !== "focus";
  what.ariaLabel = what.placeholder = texts.what;
  main.textContent = !now ? texts.start[next] : paused ? texts.goOn : texts.pause;
  stop.textContent = texts.stop;
  stop.hidden = !now;
  lengthsTitle.textContent = texts.lengths;
  for (const { one, field, name } of fields) {
    name.textContent = texts.kinds[one];
    if (field !== document.activeElement) field.value = String(lengths()[one]);
  }

  const hours = new Intl.DateTimeFormat(language, { timeStyle: "short" });
  const all = sessions(day);
  const focused = list.contains(document.activeElement)
    ? document.activeElement?.closest("li")?.getAttribute("data-key")
    : undefined;
  todayTitle.textContent = texts.today;
  total.textContent = all.length ? texts.time(worked(day)) : texts.nothing;
  list.replaceChildren(
    ...all.map(([key, session]) => {
      const name = session.what || texts.noName;
      const at = hours.format(session.begun);
      return el(
        "li",
        { className: "row", "data-key": key },
        el("span", { className: "muted" }, at),
        el("span", { className: "grow" }, name),
        el("span", {}, texts.time(session.minutes)),
        el(
          "button",
          {
            type: "button",
            className: "quiet",
            ariaLabel: texts.removeOne(name, at),
            onclick: () => remove(key, name),
          },
          texts.remove,
        ),
      );
    }),
  );
  if (focused) {
    const again = list.querySelector(`[data-key="${CSS.escape(focused)}"] button`);
    /** @type {HTMLElement} */ (again ?? heading).focus();
  }
  const days = Array.from({ length: 7 }, (_, ago) => uncount(count(day) - ago));
  const most = Math.max(1, ...days.map(worked));
  const names = new Intl.DateTimeFormat(language, { weekday: "long", timeZone: "UTC" });
  weekTitle.textContent = texts.week;
  week.replaceChildren(
    ...days.map((date) => {
      const bar = el("i", { "aria-hidden": "true" });
      bar.style.width = `${(worked(date) / most) * 100}%`;
      return el(
        "li",
        {},
        el("span", {}, names.format(new Date(date))),
        el("span", { className: "bar" }, bar),
        el("span", { className: "amount" }, texts.time(worked(date))),
      );
    }),
  );
}

what.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.isComposing && !running()) press();
});
qne.onContext((context) => {
  ({ language } = context);
  said.textContent = "";
  show();
  // Qne keeps the words that it will say.
  if (loaded && running()) inTurn(tell);
});

show();
try {
  for await (const [key, value] of qne.storage.entries()) stored.set(key, value);
  loaded = true;
  show();
  // It may have been closed before Qne knew of the change.
  if (!running() || left(/** @type {Now} */ (running()))) await inTurn(tell);
  else await finish();
  setInterval(() => {
    followClock();
    if (running()) showTime();
    finish();
    if (day === today()) return;
    day = today();
    show();
  }, 1000);
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
