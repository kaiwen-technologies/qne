// Days as `2027-01-31`, where the user is.

/** @param {number} number */
export const two = (number) => String(number).padStart(2, "0");

/** The day where the user is. */
export function today(now = new Date()) {
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

// Days are counted in UTC, where each has 24 hours.
const DAY = 86_400_000;

/** Days since 1970, which began with a Thursday.
 * @param {string} date */
export const count = (date) => Date.parse(`${date}T00:00:00Z`) / DAY;

/** @param {number} days */
export const uncount = (days) => new Date(days * DAY).toISOString().slice(0, 10);

/** Monday is 0.
 * @param {number} days As `count` gives them. */
export const weekday = (days) => (((days + 3) % 7) + 7) % 7;

/** The first day of the week.
 * @param {number} day */
export const monday = (day) => day - weekday(day);

/** @typedef {"week" | "month" | "year"} Per */

/** The week, month or year of a day: its first day, and the first one after it.
 * @param {Per} per
 * @param {number} day
 * @returns {[number, number]} */
export function around(per, day) {
  if (per === "week") return [monday(day), monday(day) + 7];
  const [year = 0, month = 0] = uncount(day).split("-").map(Number);
  // Months are counted from 0 here, so `month` is the next one.
  return per === "month"
    ? [Date.UTC(year, month - 1) / DAY, Date.UTC(year, month) / DAY]
    : [Date.UTC(year, 0) / DAY, Date.UTC(year + 1, 0) / DAY];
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

/** `day` in the month that is `months` after that of `date`, or its last day.
 * @param {string} date
 * @param {number} months
 * @param {number} day */
export function inMonth(date, months, day) {
  const [year = 0, month = 1] = date.split("-").map(Number);
  const last = new Date(Date.UTC(year, month + months, 0)).getUTCDate();
  return new Date(Date.UTC(year, month - 1 + months, Math.min(day, last)))
    .toISOString()
    .slice(0, 10);
}
