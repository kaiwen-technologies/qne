// What was written on a day, and how it is kept. Nothing here knows about the page.
import { count, two, uncount, weekday } from "./days.js";
import { finder } from "./text.js";

/** @typedef {{ id: string, text: string }} Photo With what it shows, if the user said it. */
/**
 * @typedef {object} Entry
 * @property {string} id
 * @property {string} date The day it belongs to, `2027-01-31`.
 * @property {string} time `09:05`, where the user was.
 * @property {string} text
 * @property {number | null} mood 1 is bad and 5 is great. Nobody has to say.
 * @property {Photo[]} [photos] In their order. The pictures themselves lie beside it.
 * @property {number} created Milliseconds since 1970.
 * @property {number} changed
 */

export const ENTRY = "entry:";
/** They are only read for the day that is open. */
export const PHOTO = "photo:";
/** Of one entry. */
export const MOST_PHOTOS = 10;
/** What new entries begin with. */
export const TEMPLATE = "template";

/** @param {Entry} entry */
export const keyOf = ({ date, id }) => `${ENTRY}${date}:${id}`;

/** Where a photo of an entry is kept.
 * @param {Entry} entry
 * @param {string} photo */
export const photoKey = ({ date, id }, photo) => `${PHOTO}${date}:${id}:${photo}`;

/** What stands for an entry where there is little room.
 * @param {Entry} entry */
export const gist = ({ text, photos = [] }) =>
  text.trim() ||
  photos
    .map((photo) => photo.text.trim())
    .filter(Boolean)
    .join(", ");

/** @param {string} date
 * @param {string} text
 * @returns {Entry} */
export function newEntry(date, text, now = new Date()) {
  return {
    id: crypto.randomUUID(),
    date,
    time: `${two(now.getHours())}:${two(now.getMinutes())}`,
    text,
    mood: null,
    created: now.getTime(),
    changed: now.getTime(),
  };
}

/** @param {Entry} a
 * @param {Entry} b */
const inOrder = (a, b) =>
  a.date.localeCompare(b.date) || a.time.localeCompare(b.time) || a.created - b.created;

/** Those of one day, the first one first.
 * @param {Iterable<Entry>} entries
 * @param {string} date */
export const ofDay = (entries, date) =>
  [...entries].filter((entry) => entry.date === date).sort(inOrder);

/** What was kept on the same day in earlier years, the last year first.
 * @param {Iterable<Entry>} entries
 * @param {string} date */
export const yearsBefore = (entries, date) =>
  [...entries]
    .filter((one) => one.date < date && one.date.slice(4) === date.slice(4))
    .filter((one) => one.text.trim() || one.photos?.length)
    .sort((a, b) => b.date.localeCompare(a.date) || inOrder(a, b));

/** The last ones first.
 * @param {Iterable<Entry>} entries
 * @param {string} query */
export function find(entries, query) {
  const matches = finder(query);
  return [...entries]
    .filter((entry) =>
      matches(entry, () => [entry.text, ...(entry.photos ?? []).map(({ text }) => text)]),
    )
    .sort(inOrder)
    .reverse();
}

/** Whole weeks from Monday, with every day of the month.
 * @param {string} month `2027-01` */
export function weeksOf(month) {
  const first = count(`${month}-01`);
  const start = first - weekday(first);
  const weeks = [];
  for (let day = start; day === start || uncount(day).startsWith(month); day += 7) {
    weeks.push(Array.from({ length: 7 }, (_, n) => uncount(day + n)));
  }
  return weeks;
}

/** @param {string} month
 * @param {number} by */
export function moveMonth(month, by) {
  const [year = 0, number = 0] = month.split("-").map(Number);
  const months = year * 12 + number - 1 + by;
  return `${String(Math.floor(months / 12)).padStart(4, "0")}-${two((months % 12) + 1)}`;
}

/** @param {typeof qne.storage} storage */
export async function load(storage) {
  /** @type {Map<string, Entry>} */
  const entries = new Map();
  for await (const [key, value] of storage.entries(ENTRY)) {
    entries.set(key, /** @type {Entry} */ (value));
  }
  return { entries, template: String((await storage.get(TEMPLATE)) ?? "") };
}
