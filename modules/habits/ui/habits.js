// What a habit is, and how it goes. Nothing here knows about the page.
import { count, uncount, weekday } from "./days.js";

/**
 * @typedef {object} Habit
 * @property {string} id
 * @property {string} title
 * @property {number} goal Days in a week, 1 to 7.
 * @property {number} created Milliseconds since 1970.
 * @property {boolean} archived
 */

export const HABIT = "habit:";
/** One value for each month of a habit: the days on which it was done. */
export const DAYS = "days:";

/** @param {string} id
 * @param {string} date */
export const monthKey = (id, date) => `${DAYS}${id}:${date.slice(0, 7)}`;

/** @param {{ title: string, goal: number }} fields
 * @param {Habit} [before]
 * @returns {Habit} */
export function makeHabit({ title, goal }, before) {
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    goal: Math.min(7, Math.max(1, Math.round(goal) || 7)),
    created: before?.created ?? Date.now(),
    archived: before?.archived ?? false,
  };
}

/** The first day of the week.
 * @param {number} day */
const monday = (day) => day - weekday(day);

/**
 * How long it has gone well. With a goal of seven these are days, otherwise weeks in which the goal
 * was reached. The present day or week counts once it is done, and breaks nothing before it is over.
 * @param {Set<string>} done
 * @param {number} goal
 * @param {string} today
 */
export function streak(done, goal, today) {
  let length = 0;
  if (goal === 7) {
    let day = count(today);
    if (!done.has(today)) day--;
    for (; done.has(uncount(day)); day--) length++;
    return length;
  }
  let week = monday(count(today));
  if (inWeek(done, week) < goal) week -= 7;
  for (; inWeek(done, week) >= goal; week -= 7) length++;
  return length;
}

/** @param {Set<string>} done
 * @param {number} monday */
function inWeek(done, monday) {
  let days = 0;
  for (let day = monday; day < monday + 7; day++) if (done.has(uncount(day))) days++;
  return days;
}

/** How often it was done in the week of `today`.
 * @param {Set<string>} done
 * @param {string} today */
export const thisWeek = (done, today) => inWeek(done, monday(count(today)));

/** Whole weeks from Monday, the last one with `today`.
 * @param {string} today
 * @param {number} weeks */
export function recentWeeks(today, weeks) {
  const first = monday(count(today)) - 7 * (weeks - 1);
  return Array.from({ length: weeks }, (_, week) =>
    Array.from({ length: 7 }, (_, day) => uncount(first + 7 * week + day)),
  );
}
