import { today } from "./days.js";
import {
  BUDGET,
  CURRENCIES,
  CURRENCY,
  ENTRY,
  entryKey,
  following,
  inOrder,
  percent,
  REGULAR,
  readMoney,
  report,
  shift,
  table,
} from "./finance.js";
import { ask, confirmed, el, lengthen, problem, turns } from "./parts.js";
import { forField, same } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./finance.js").Budget} Budget */
/** @typedef {import("./finance.js").Entry} Entry */
/** @typedef {import("./finance.js").Per} Per */
/** @typedef {import("./finance.js").Regular} Regular */
/** @typedef {import("./finance.js").Written} Written */

let { language } = await qne.ready;
/** Everything that is stored, by its key.
 * @type {Map<string, unknown>} */
const stored = new Map();
let day = today();
/** The month or year that is shown: `2027-01` or `2027`. */
let period = day.slice(0, 7);
let loaded = false;

const t = () => TEXTS[language];
const inTurn = turns();

const heading = el("h1", { tabIndex: -1 });
const alert = el("p", { role: "alert" });
const said = el("p", { role: "status", className: "muted" });
/** Categories that were used before, so that one is written the same each time. */
const known = el("datalist", { id: "known" });
const adding = fields();
const addButton = el("button", { type: "button", className: "primary", onclick: once(add) });
const due = el("section");
const time = el("section");
const timeTitle = el("h2", { className: "grow" });
/** Says which time is shown, when the user goes to another one. */
const timeSaid = el("p", { role: "status", className: "label" });
const entriesTitle = el("h2");
const list = el("ul", { className: "entries" });
const more = lengthen(list, showEntries);
const exporting = el("button", { type: "button", className: "quiet", onclick: once(exportAll) });
const entriesPlace = el(
  "section",
  {},
  el("div", { className: "row" }, entriesTitle, exporting),
  list,
  more.button,
);
const regular = el("section");
const currency = el(
  "select",
  {
    onchange: () => {
      // Drawing again puts the old one back until this one is stored.
      const { value } = currency;
      change(() => ({ [CURRENCY]: value }));
    },
  },
  ...CURRENCIES.map((value) => el("option", { value }, value)),
);
const currencyName = el("span");
const currencyMeaning = el("p", { className: "muted" });
const settings = el("section", {}, el("label", {}, currencyName, currency), currencyMeaning);
const page = el(
  "div",
  { hidden: true },
  el("div", { className: "adding" }, adding.node, addButton),
  due,
  timeSaid,
  time,
  entriesPlace,
  regular,
  settings,
  known,
);
document.body.append(el("main", {}, heading, alert, said, page));

/** @template T
 * @param {string} prefix
 * @returns {T[]} */
const all = (prefix) =>
  [...stored].flatMap(([key, value]) => (key.startsWith(prefix) ? [/** @type {T} */ (value)] : []));
const money = () =>
  /** @type {string} */ (stored.get(CURRENCY) ?? (language === "tr" ? "TRY" : "USD"));
/** @param {number} cents */
const written = (cents) =>
  new Intl.NumberFormat(language, { style: "currency", currency: money() }).format(cents / 100);
/** @param {string} date */
const dated = (date) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeZone: "UTC" }).format(
    new Date(date),
  );
/** @param {Written} one */
const nameOf = ({ text, category, out }) => text || category || t()[out ? "out" : "in"];
/** @param {Written} one */
const signed = ({ out, cents }) => `${out ? "−" : "+"}${written(cents)}`;

/** The second click of a double click may be on what came there after the first.
 * @param {() => void} act
 * @returns {(event: MouseEvent) => void} */
function once(act) {
  return (event) => {
    if (event.detail <= 1) act();
  };
}
/** @param {string} text
 * @param {() => void} act
 * @param {{ className?: string, of?: string }} [how] `of` is said to those who only hear it. */
const button = (text, act, { className = "quiet", of } = {}) =>
  el(
    "button",
    {
      type: "button",
      className,
      ariaLabel: of ? `${text}: ${of}` : null,
      onclick: once(act),
    },
    text,
  );

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {{ place?: HTMLElement, message?: () => string }} [how] Where a problem is shown, and what is
 *   said afterwards.
 */
function change(make, { place = alert, message = () => "" } = {}) {
  return inTurn(async () => {
    const changes = make();
    if (!changes) return false;
    place.textContent = "";
    try {
      await qne.storage.write(changes);
    } catch (error) {
      place.textContent = problem(error, language);
      currency.value = money();
      return false;
    }
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined) stored.delete(key);
      else stored.set(key, value);
    }
    said.textContent = message();
    show();
    return true;
  });
}

/** What an entry needs. The sign of the first one stays if the language changes.
 * @param {Record<string, unknown>} entries */
const withCurrency = (entries) =>
  stored.has(CURRENCY) ? entries : { ...entries, [CURRENCY]: money() };

/** The fields for an entry, or for a regular one if `per` is given.
 * @param {Written} [one]
 * @param {Per} [per] */
function fields(one, per) {
  /** The language in which the amount is written: `1.500` is not the same in both. */
  let spoken = language;
  const kind = el("select", {}, el("option", { value: "out" }), el("option", { value: "in" }));
  kind.value = one?.out === false ? "in" : "out";
  const amount = el("input", {
    type: "text",
    className: "amount",
    inputMode: "decimal",
    maxLength: 16,
    value: one ? forField(one.cents / 100, language) : "",
  });
  const category = el("input", { type: "text", maxLength: 60, value: one?.category ?? "" });
  category.setAttribute("list", "known");
  const text = el("input", { type: "text", maxLength: 200, value: one?.text ?? "" });
  const date = el("input", { type: "date", max: "9999-12-31", value: one?.date ?? day });
  const often = el(
    "select",
    {},
    ...["week", "month", "year"].map((value) => el("option", { value })),
  );
  often.value = per ?? "month";
  const problem = el("p", { role: "alert" });
  const names = /** @type {const} */ ([
    ["kind", kind],
    ["amount", amount],
    ["category", category],
    ["text", text],
    [per ? "next" : "date", date],
    .../** @type {["per", HTMLSelectElement][]} */ (per ? [["per", often]] : []),
  ]).map(([name, field]) => ({ name, field, label: el("span") }));
  const translate = () => {
    const texts = t();
    const cents = spoken !== language && readMoney(amount.value, spoken);
    if (cents) amount.value = forField(cents / 100, language);
    spoken = language;
    for (const { name, label } of names) label.textContent = texts[name];
    for (const option of kind.options)
      option.textContent = texts[/** @type {"in"} */ (option.value)];
    for (const option of often.options)
      option.textContent = texts.pers[/** @type {Per} */ (option.value)];
  };
  translate();
  return {
    node: el(
      "div",
      { className: "row fields" },
      ...names.map(({ field, label }) => el("label", {}, label, field)),
      problem,
    ),
    amount,
    text,
    date,
    problem,
    translate,
    per: () => /** @type {Per} */ (often.value),
    state: () => JSON.stringify(names.map(({ field }) => field.value)),
    /** What was written. Nothing if something is wrong, which is said.
     * @returns {Written | undefined} */
    read: () => {
      const cents = readMoney(amount.value, spoken);
      const wrong = !cents ? amount : !date.value ? date : undefined;
      problem.textContent = !cents ? t().needsAmount : wrong ? t().needsDate : "";
      wrong?.focus();
      if (!cents || wrong) return;
      return {
        out: kind.value === "out",
        cents,
        category: category.value.trim(),
        text: text.value.trim(),
        date: date.value,
      };
    },
  };
}

/** @param {Written} made */
const addedText = (made) => t().added(`${nameOf(made)}, ${signed(made)}`, dated(made.date));

let isAdding = false;
async function add() {
  if (isAdding) return;
  const made = adding.read();
  if (!made) return;
  isAdding = true;
  const before = adding.state();
  const entry = { ...made, id: crypto.randomUUID(), created: Date.now() };
  const added = await change(() => withCurrency({ [entryKey(entry)]: entry }), {
    place: adding.problem,
    message: () => addedText(entry),
  });
  isAdding = false;
  // The next one may have been begun meanwhile. The category and the day often stay.
  if (!added || adding.state() !== before) return;
  adding.amount.value = adding.text.value = "";
  adding.amount.focus();
}
for (const field of adding.node.querySelectorAll("input"))
  field.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing && !event.repeat) add();
  });

/** @param {Entry} entry */
async function editEntry(entry) {
  const { editEntry: title, cancel, save: confirm } = t();
  const form = fields(entry);
  const key = entryKey(entry);
  const answer = confirmed({ title, cancel, confirm }, form.node, async () => {
    const made = form.read();
    if (!made) return false;
    const next = { ...entry, ...made };
    // With another day it has another key.
    return change(
      () =>
        stored.has(key)
          ? { ...(entryKey(next) !== key && { [key]: undefined }), [entryKey(next)]: next }
          : undefined,
      { place: form.problem },
    );
  });
  form.amount.focus();
  await answer;
  refind(entry.id, ".edit");
}

/** @param {Regular} [one] */
async function editRegular(one) {
  const { newRegular, editRegular, cancel, save: confirm } = t();
  const form = fields(one, one?.per ?? "month");
  const id = one?.id ?? crypto.randomUUID();
  const title = one ? editRegular : newRegular;
  const answer = confirmed({ title, cancel, confirm }, form.node, async () => {
    const made = form.read();
    if (!made) return false;
    const next = {
      ...made,
      id,
      created: one?.created ?? Date.now(),
      per: form.per(),
      // The 31st stays, also if the next time is the 28th.
      day:
        one && one.date === made.date && one.per === form.per()
          ? one.day
          : Number(made.date.slice(8)),
    };
    return change(() => withCurrency({ [REGULAR + id]: next }), { place: form.problem });
  });
  form.amount.focus();
  refind((await answer) || one ? id : "", one ? ".edit" : ".new");
}

/** Gives the focus to a button of something that was drawn again.
 * @param {string} id
 * @param {string} selector */
function refind(id, selector) {
  const place = page.querySelector(`[data-id="${CSS.escape(id)}"]`);
  const found = /** @type {HTMLElement | null} */ (
    place?.querySelector(selector) ?? (selector === ".new" ? regular.querySelector(".new") : null)
  );
  (found ?? heading).focus();
}

/** @param {string} key
 * @param {string} meaning */
async function remove(key, meaning) {
  const { removeTitle: title, cancel, remove: confirm } = t();
  if (!(await ask({ title, meaning, cancel, confirm }))) return;
  if (await change(() => ({ [key]: undefined }))) heading.focus();
}

/** Goes on to the next time of a regular one, with an entry for this one or without.
 * @param {Regular} one
 * @param {boolean} isPaid */
async function settle(one, isPaid) {
  const { id, out, cents, category, text, date } = one;
  const entry = { out, cents, category, text, date, id: crypto.randomUUID(), created: Date.now() };
  const done = await change(
    // In one write, and only once for each time.
    () =>
      stored.get(REGULAR + id) === one
        ? withCurrency({
            [REGULAR + id]: { ...one, date: following(one) },
            ...(isPaid && { [entryKey(entry)]: entry }),
          })
        : undefined,
    { message: () => (isPaid ? addedText(entry) : "") },
  );
  const next = due.querySelector(isPaid ? ".add" : ".skip");
  if (done) /** @type {HTMLElement} */ (next ?? heading).focus();
}
// Enter that is held would go on with the next one and the next.
due.addEventListener("keydown", (event) => {
  if (event.repeat) event.preventDefault();
});

/** @param {string} category */
const budgetOf = (category) =>
  /** @type {Budget[]} */ (all(BUDGET)).find((one) => same(one.category) === same(category));
/** Names the row of a category.
 * @param {string} category */
const rowOf = (category) => `category:${same(category)}`;

/** @param {string} category */
async function editBudget(category) {
  const { budgetTitle, budgetMeaning, needsAmount, cancel, save: confirm } = t();
  const before = budgetOf(category);
  const id = before?.id ?? crypto.randomUUID();
  const spoken = language;
  const field = el("input", {
    type: "text",
    inputMode: "decimal",
    maxLength: 16,
    "aria-labelledby": "ask-title",
    "aria-describedby": "budget-meaning",
    value: before ? forField(before.cents / 100, language) : "",
  });
  const wrong = el("p", { role: "alert" });
  const content = el("div", {}, el("p", { id: "budget-meaning" }, budgetMeaning), field, wrong);
  const answer = confirmed(
    { title: budgetTitle(category || t().without), cancel, confirm },
    content,
    async () => {
      const cents = readMoney(field.value, spoken);
      if (field.value.trim() && !cents) {
        wrong.textContent = needsAmount;
        field.focus();
        return false;
      }
      return change(() => withCurrency({ [BUDGET + id]: cents && { id, category, cents } }), {
        place: wrong,
      });
    },
  );
  field.focus();
  field.select();
  await answer;
  refind(rowOf(category), ".budget");
}

async function exportAll() {
  const { exportTitle: title, exportMeaning, date, category, text, amount, close } = t();
  // No right to write to the clipboard is asked for: the user copies it.
  const area = el("textarea", {
    readOnly: true,
    rows: 10,
    "aria-labelledby": "ask-title",
    "aria-describedby": "export-meaning",
    value: table(shown(), [date, category, text, amount], language),
  });
  const content = el("div", {}, el("p", { id: "export-meaning" }, exportMeaning), area);
  const answer = confirmed({ title, confirm: close }, content);
  area.focus();
  area.select();
  await answer;
  exporting.focus();
}

/** The entries of the period that is shown. */
const shown = () => inOrder(all(`${ENTRY}${period}`));

/** @param {string} next */
function go(next) {
  period = next;
  more.reset();
  show();
  timeSaid.textContent = timeTitle.textContent;
}

function showTime() {
  const texts = t();
  const isMonth = period.length > 4;
  const budgets = /** @type {Budget[]} */ (isMonth ? all(BUDGET) : []);
  const { income, expenses, left, earned, spent } = report(shown(), budgets);
  timeTitle.textContent = new Intl.DateTimeFormat(language, {
    year: "numeric",
    month: isMonth ? "long" : undefined,
    timeZone: "UTC",
  }).format(new Date(period));
  const length = el(
    "select",
    {
      onchange: () => go(length.value === "month" ? `${period}-${monthOf()}` : period.slice(0, 4)),
    },
    el("option", { value: "month" }, texts.month),
    el("option", { value: "year" }, texts.year),
  );
  length.value = isMonth ? "month" : "year";
  const most = Math.max(...[...earned, ...spent].map(({ cents }) => cents), 1);
  /** @param {{ category: string, cents: number, budget?: number }} one
   * @param {boolean} isSpent */
  const row = ({ category, cents, budget }, isSpent) => {
    const name = category || texts.without;
    const bar = el("i");
    bar.style.width = `${Math.min(100, (cents / (budget ?? most)) * 100)}%`;
    return el(
      "li",
      { "data-id": isSpent ? rowOf(category) : undefined },
      el(
        "div",
        { className: "row" },
        el("span", { className: "grow" }, name),
        el(
          "span",
          { className: "money" },
          budget
            ? texts.of(written(cents), written(budget), percent(cents, budget))
            : written(cents),
        ),
        isSpent &&
          isMonth &&
          button(texts.budget, () => editBudget(category), { className: "quiet budget", of: name }),
      ),
      el("div", { className: "bar", "aria-hidden": true }, bar),
      budget !== undefined && cents > budget && el("p", {}, texts.over(written(cents - budget))),
    );
  };
  time.replaceChildren(
    el(
      "div",
      { className: "row" },
      timeTitle,
      button(texts.before, () => go(shift(period, -1))),
      button(texts.present, () => go(day.slice(0, period.length))),
      button(texts.after, () => go(shift(period, 1))),
      el(
        "label",
        { className: "length" },
        el("span", { className: "label" }, texts.period),
        length,
      ),
    ),
    el(
      "dl",
      {},
      ...[
        [texts.income, income],
        [texts.expenses, expenses],
        [texts.left, left],
      ].map(([name, cents]) =>
        el(
          "div",
          {},
          el("dt", { className: "muted" }, String(name)),
          el("dd", {}, written(Number(cents))),
        ),
      ),
    ),
    ...(spent.length
      ? [
          el("h3", {}, texts.spent),
          el("ul", { className: "bars" }, ...spent.map((one) => row(one, true))),
        ]
      : []),
    ...(earned.length
      ? [
          el("h3", {}, texts.earned),
          el("ul", { className: "bars" }, ...earned.map((one) => row(one, false))),
        ]
      : []),
  );
}

/** The month to which a year goes back. */
const monthOf = () => (period === day.slice(0, 4) ? day.slice(5, 7) : "01");

function showEntries() {
  const texts = t();
  const entries = shown();
  entriesTitle.textContent = texts.entries;
  exporting.textContent = texts.export;
  exporting.hidden = !entries.length;
  more.button.textContent = texts.more;
  more.button.hidden = entries.length <= more.limit();
  list.replaceChildren(
    ...entries.slice(0, more.limit()).map((entry) => {
      const about = `${nameOf(entry)}, ${signed(entry)}, ${dated(entry.date)}`;
      return el(
        "li",
        { className: "row", "data-id": entry.id },
        el(
          "div",
          { className: "grow" },
          nameOf(entry),
          el(
            "span",
            { className: "muted" },
            [dated(entry.date), entry.text && entry.category].filter(Boolean).join(", "),
          ),
        ),
        el("span", { className: "money" }, signed(entry)),
        button(texts.edit, () => editEntry(entry), { className: "quiet edit", of: about }),
        button(texts.remove, () => remove(entryKey(entry), texts.removeEntry(about)), {
          of: about,
        }),
      );
    }),
  );
  if (!entries.length) list.append(el("li", { className: "muted" }, texts.noEntries));
}

function showRegular() {
  const texts = t();
  const regulars = /** @type {Regular[]} */ (all(REGULAR)).sort(
    (a, b) => a.date.localeCompare(b.date) || a.created - b.created,
  );
  const open = regulars.filter(({ date }) => date <= day);
  due.hidden = !open.length;
  due.replaceChildren(
    el("h2", {}, texts.due),
    el("p", { className: "muted" }, texts.dueMeaning),
    el(
      "ul",
      { className: "entries" },
      ...open.map((one) => {
        const about = `${nameOf(one)}, ${signed(one)}, ${dated(one.date)}`;
        return el(
          "li",
          { className: "row", "data-id": `due:${one.id}` },
          el(
            "div",
            { className: "grow" },
            nameOf(one),
            el("span", { className: "muted" }, dated(one.date)),
          ),
          el("span", { className: "money" }, signed(one)),
          button(texts.add, () => settle(one, true), { className: "add", of: about }),
          button(texts.skip, () => settle(one, false), { className: "quiet skip", of: about }),
        );
      }),
    ),
  );
  regular.replaceChildren(
    el("h2", {}, texts.regular),
    regulars.length
      ? el(
          "ul",
          { className: "entries" },
          ...regulars.map((one) => {
            const about = `${nameOf(one)}, ${signed(one)}`;
            return el(
              "li",
              { className: "row", "data-id": one.id },
              el(
                "div",
                { className: "grow" },
                nameOf(one),
                el(
                  "span",
                  { className: "muted" },
                  `${texts.pers[one.per]}, ${texts.nextOn(dated(one.date))}`,
                ),
              ),
              el("span", { className: "money" }, signed(one)),
              button(texts.edit, () => editRegular(one), { className: "quiet edit", of: about }),
              button(texts.remove, () => remove(REGULAR + one.id, texts.removeRegular(about)), {
                of: about,
              }),
            );
          }),
        )
      : el("p", { className: "muted" }, texts.noRegular),
    el(
      "div",
      {},
      button(texts.newRegular, () => editRegular(), { className: "new" }),
    ),
  );
}

/** Finds the focus of what is drawn again in the new one. */
function focused() {
  const active = /** @type {HTMLElement | null} */ (document.activeElement);
  const place = [due, time, list, regular].find((one) => one.contains(active));
  if (!active || !place) return;
  const controls = "button, select";
  const id = active.closest("[data-id]")?.getAttribute("data-id");
  const among = () =>
    (id ? place.querySelector(`[data-id="${CSS.escape(id)}"]`) : place)?.querySelectorAll(controls);
  const at = [...(among() ?? [])].indexOf(active);
  return () => {
    if (active.isConnected) return;
    /** @type {HTMLElement} */ (among()?.[at] ?? heading).focus();
  };
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  page.hidden = !loaded;
  if (!loaded) return;
  const refocus = focused();
  adding.translate();
  addButton.textContent = texts.add;
  currencyName.textContent = texts.currency;
  currencyMeaning.textContent = texts.currencyMeaning;
  currency.value = money();
  const categories = new Map();
  for (const { category } of /** @type {(Entry | Budget)[]} */ ([
    ...all(ENTRY),
    ...all(REGULAR),
    ...all(BUDGET),
  ]))
    if (category) categories.set(same(category), category);
  known.replaceChildren(...[...categories.values()].map((value) => el("option", { value })));
  showRegular();
  showTime();
  showEntries();
  refocus?.();
}

qne.onContext((context) => {
  ({ language } = context);
  show();
});
// Another day may have begun.
setInterval(() => {
  const now = today();
  if (day === now) return;
  if (adding.date.value === day) adding.date.value = now;
  if (period === day.slice(0, period.length)) period = now.slice(0, period.length);
  day = now;
  show();
}, 30_000);

show();
try {
  for await (const [key, value] of qne.storage.entries()) stored.set(key, value);
  loaded = true;
  show();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
