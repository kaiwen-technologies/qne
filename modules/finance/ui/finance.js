// What came in and went out. Nothing here knows about the page. Money is counted in hundredths, as
// whole numbers, so that sums are exact.
import { count, two, uncount } from "./days.js";
import { readNumber, same } from "./text.js";

/**
 * @typedef {object} Written What the user says about an amount.
 * @property {boolean} out Whether it is an expense.
 * @property {number} cents Above zero.
 * @property {string} category
 * @property {string} text
 * @property {string} date `2027-01-31`. Of a regular one, the next.
 *
 * @typedef {Written & { id: string, created: number }} Entry
 *
 * @typedef {"week" | "month" | "year"} Per
 * @typedef {Entry & { per: Per, day: number }} Regular `day` is that of the month on which it began,
 *   because not every month has it.
 *
 * @typedef {{ id: string, category: string, cents: number }} Budget For each month.
 */

export const ENTRY = "entry:";
export const REGULAR = "regular:";
export const BUDGET = "budget:";
export const CURRENCY = "currency";
export const CURRENCIES = ["TRY", "EUR", "USD", "GBP"];

/** @param {Pick<Entry, "date" | "id">} entry */
export const entryKey = ({ date, id }) => `${ENTRY}${date}:${id}`;
/** What is spent of a budget, in whole percent. 100 only when nothing is left.
 * @param {number} cents
 * @param {number} budget */
export const percent = (cents, budget) => Math.floor((cents * 100) / budget);

/** An amount as people write it, in hundredths.
 * @param {string} text
 * @param {"en" | "tr"} language */
export function readMoney(text, language) {
  const number = readNumber(text, language);
  return number !== null && number > 0 ? Math.round(number * 100) : undefined;
}

/** The day on which a regular one comes after `date`.
 * @param {Pick<Regular, "date" | "per" | "day">} regular */
export function following({ date, per, day }) {
  if (per === "week") return uncount(count(date) + 7);
  const [year = 0, month = 0] = date.split("-").map(Number);
  // Months are counted from 0 here, and day 0 is the last one of the month before.
  const next = per === "month" ? month : month + 11;
  const last = new Date(Date.UTC(year, next + 1, 0));
  return `${last.getUTCFullYear()}-${two(last.getUTCMonth() + 1)}-${two(Math.min(day, last.getUTCDate()))}`;
}

/** Another month or year.
 * @param {string} period `2027-01` or `2027`
 * @param {number} by */
export function shift(period, by) {
  const [year = 0, month] = period.split("-").map(Number);
  if (!month) return String(year + by);
  return new Date(Date.UTC(year, month - 1 + by)).toISOString().slice(0, 7);
}

/** The last one first.
 * @param {Entry[]} entries */
export const inOrder = (entries) =>
  entries.sort((a, b) => b.date.localeCompare(a.date) || b.created - a.created);

/** @param {Pick<Entry, "cents">[]} some */
const sum = (some) => some.reduce((all, { cents }) => all + cents, 0);

/** What entries add up to. The largest category comes first.
 * @param {Entry[]} entries In order, so that a category is named as it was the last time.
 * @param {Pick<Budget, "category" | "cents">[]} [budgets] Also of categories without an entry. */
export function report(entries, budgets = []) {
  const income = entries.filter(({ out }) => !out);
  const expenses = entries.filter(({ out }) => out);
  /** @param {Entry[]} some */
  const byCategory = (some) => {
    /** @type {Map<string, { category: string, cents: number, budget?: number }>} */
    const all = new Map();
    for (const { category, cents } of some) {
      const before = all.get(same(category));
      if (before) before.cents += cents;
      else all.set(same(category), { category, cents });
    }
    return all;
  };
  const spent = byCategory(expenses);
  for (const { category, cents } of budgets) {
    const one = spent.get(same(category)) ?? { category, cents: 0 };
    spent.set(same(category), { ...one, budget: cents });
  }
  /** @param {Map<string, { category: string, cents: number, budget?: number }>} all */
  const sorted = (all) =>
    [...all.values()].sort((a, b) => b.cents - a.cents || a.category.localeCompare(b.category));
  return {
    income: sum(income),
    expenses: sum(expenses),
    left: sum(income) - sum(expenses),
    earned: sorted(byCategory(income)),
    spent: sorted(spent),
  };
}

/** Entries as a table for other programs, the first one first. In Turkish with what Excel expects
 * there. Expenses are below zero.
 * @param {Entry[]} entries In order.
 * @param {string[]} heads Date, category, description and amount.
 * @param {"en" | "tr"} language */
export function table(entries, heads, language) {
  const between = language === "tr" ? ";" : ",";
  /** A text that begins like a formula would be one in Excel.
   * @param {string} text */
  const cell = (text) =>
    `"${(/^[=+\-@\t\r]/.test(text) ? `'${text}` : text).replaceAll('"', '""')}"`;
  const rows = entries.toReversed().map(({ date, out, cents, category, text }) => {
    const amount = `${out ? "-" : ""}${Math.floor(cents / 100)}.${two(cents % 100)}`;
    return [
      date,
      cell(category),
      cell(text),
      language === "tr" ? amount.replace(".", ",") : amount,
    ];
  });
  return [heads.map(cell), ...rows].map((row) => `${row.join(between)}\r\n`).join("");
}
