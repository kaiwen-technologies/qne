// What an event is and on which days it is. Nothing here knows about the page.
import { count, inMonth, today, uncount, weekday } from "./days.js";
import { REMIND } from "./reminders.js";

/**
 * @typedef {"daily" | "weekdays" | "weekly" | "monthly" | "yearly"} Repeat
 *
 * @typedef {object} Happening An event, and all the times that it repeats.
 * @property {string} id
 * @property {string} [uid] Its name in the file from which it came.
 * @property {string} title
 * @property {string} date Its first day where the user is, `2027-01-31`.
 * @property {string} end Its last day, often the same.
 * @property {string | null} time `09:30`. Null if it is the whole day.
 * @property {string | null} until The time on the last day. Only with `time`.
 * @property {string} place
 * @property {string} text
 * @property {Repeat | null} repeat
 * @property {string | null} last It does not begin again after this day.
 * @property {string[]} skip Days on which it would begin, but does not.
 * @property {number | null} remind Minutes before it begins. A whole day begins at nine for this.
 * @property {number} created Milliseconds since 1970.
 *
 * @typedef {{ event: Happening, start: string, end: string }} Time One time that it is.
 */

export const EVENT = "event:";
/** @type {Repeat[]} */
export const REPEATS = ["daily", "weekdays", "weekly", "monthly", "yearly"];
/** Minutes before an event. */
export const BEFORE = [0, 5, 10, 15, 30, 60, 120, 1440, 2880, 10_080];
/** What is kept of a text that comes from elsewhere. */
export const LONGEST = { title: 200, place: 200, text: 2000 };

/** For so many days the reminders of what repeats are planned whenever the module is open. */
export const AHEAD = 30;
/** Qne keeps 1,000 for each module. */
const MOST_REMINDERS = 300;
/** So many of them are first for what is only once: nobody reminds of it on another day. */
const MOST_ONCE = 150;
/** Days from the first to the last one of what repeats, so that it is not there many times at once. */
const SPANS = { daily: 1, weekdays: 1, weekly: 7, monthly: 31, yearly: 366 };
const MORNING = "09:00";

/** All days on which it begins, from its first one. Those before `from` may be left out.
 * @param {Pick<Happening, "date" | "repeat">} event
 * @param {string} from
 * @returns {Generator<string, void>} */
export function* begins({ date, repeat }, from) {
  yield date;
  if (!repeat) return;
  const first = count(date);
  if (repeat === "monthly" || repeat === "yearly") {
    const step = repeat === "monthly" ? 1 : 12;
    /** @param {string} one */
    const months = (one) => Number(one.slice(0, 4)) * 12 + Number(one.slice(5, 7));
    const day = Number(date.slice(8));
    for (let n = Math.max(1, Math.floor((months(from) - months(date)) / step)); ; n++) {
      const next = inMonth(date, n * step, day);
      if (next < date) return; // After the year 9999, which begins with a sign.
      yield next;
    }
  }
  const step = repeat === "weekly" ? 7 : 1;
  for (let n = Math.max(1, Math.floor((count(from) - first) / step)); ; n++) {
    const next = uncount(first + n * step);
    if (next < date) return; // After the year 9999, which begins with a sign.
    if (repeat !== "weekdays" || weekday(first + n) < 5) yield next;
  }
}

/** @param {string} date
 * @param {string} end
 * @param {Repeat} repeat */
export const isTooLong = (date, end, repeat) => count(end) - count(date) > SPANS[repeat];

/** Whether all its days are left out, so that nobody could find it.
 * @param {Pick<Happening, "date" | "repeat" | "last" | "skip">} event */
export function isNever(event) {
  for (const start of begins(event, event.date)) {
    if (event.last && start > event.last) return true;
    if (!event.skip.includes(start)) return false;
  }
  return true;
}

/** The times that touch these days.
 * @param {Happening} event
 * @param {string} first
 * @param {string} last
 * @returns {Time[]} */
export function timesOf(event, first, last) {
  const length = count(event.end) - count(event.date);
  const from = uncount(count(first) - length);
  const to = event.last && event.last < last ? event.last : last;
  const found = [];
  for (const start of begins(event, from)) {
    if (start > to) break;
    if (start < from || event.skip.includes(start)) continue;
    found.push({ event, start, end: uncount(count(start) + length) });
  }
  return found;
}

/** What is on each of these days, in the order of the day. What goes on from before comes first, then
 * what is the whole day.
 * @param {Iterable<Happening>} events
 * @param {string} first
 * @param {string} last
 * @returns {Map<string, Time[]>} Without the days on which there is nothing. */
export function byDay(events, first, last) {
  /** @type {Map<string, Time[]>} */
  const days = new Map();
  for (const event of events)
    for (const time of timesOf(event, first, last)) {
      const from = Math.max(count(time.start), count(first));
      const to = Math.min(count(time.end), count(last));
      for (let day = from; day <= to; day++) {
        const date = uncount(day);
        const all = days.get(date);
        if (all) all.push(time);
        else days.set(date, [time]);
      }
    }
  for (const [date, times] of days) {
    /** @param {Time} one */
    const key = ({ event, start }) => (start < date ? "0" : `1${event.time ?? ""}`);
    times.sort((a, b) => key(a).localeCompare(key(b)) || a.event.created - b.event.created);
  }
  return days;
}

/** What is wrong with an event, by the field.
 * @param {Pick<Happening, "title" | "date" | "end" | "time" | "until" | "repeat" | "last">} event
 * @returns {"title" | "date" | "end" | "time" | "until" | "last" | "long" | undefined} */
export function wrong({ title, date, end, time, until, repeat, last }) {
  if (!title) return "title";
  /** @param {string} one Years can be written with six digits. */
  const isDay = (one) => one.length === 10 && one >= "1000";
  if (!isDay(date)) return "date";
  if (!isDay(end) || end < date) return "end";
  if (repeat && isTooLong(date, end, repeat)) return "long";
  if (until && !time) return "time";
  if (time && until && end === date && until < time) return "until";
  // With an end on another day it is not clear how long it is without a time.
  if (time && !until && end !== date) return "until";
  if (repeat && last && (!isDay(last) || last < date)) return "last";
}

/** The reminders of the next days, by their keys.
 * @param {Iterable<Happening>} events
 * @param {(time: Time) => string} titleOf */
export function plan(events, titleOf, now = new Date()) {
  const first = today(now);
  /** @type {[string, { at: number, title: string }][]} */
  const once = [];
  /** @type {typeof once} */
  const repeated = [];
  for (const event of events) {
    const { id, remind, repeat, time } = event;
    if (remind === null) continue;
    // What is only once is planned at any time before, because nobody may open the module again.
    const last = repeat ? uncount(count(first) + AHEAD + Math.ceil(remind / 1440)) : "9999-12-31";
    for (const one of timesOf(event, first, last)) {
      const at = new Date(`${one.start}T${time ?? MORNING}`).getTime() - remind * 60_000;
      if (at > now.getTime())
        (repeat ? repeated : once).push([
          `${REMIND}${id}:${one.start}`,
          { at, title: titleOf(one) },
        ]);
    }
  }
  /** @param {typeof once} all */
  const sorted = (all) => all.sort(([, a], [, b]) => a.at - b.at);
  const sooner = sorted(once).splice(0, MOST_ONCE);
  const rest = sorted([...once, ...repeated]).slice(0, MOST_REMINDERS - sooner.length);
  return new Map([...sooner, ...rest]);
}
