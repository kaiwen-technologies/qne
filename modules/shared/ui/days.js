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
