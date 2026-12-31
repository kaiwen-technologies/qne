// Days as `2027-01-31`, where the user is.

/** @param {number} number */
export const two = (number) => String(number).padStart(2, "0");

/** The day where the user is. */
export function today(now = new Date()) {
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

// Days are counted in UTC, where each has 24 hours.
/** Days since 1970, which began with a Thursday.
 * @param {string} date */
export const count = (date) => Date.parse(`${date}T00:00:00Z`) / 86_400_000;

/** @param {number} days */
export const uncount = (days) => new Date(days * 86_400_000).toISOString().slice(0, 10);

/** Monday is 0.
 * @param {number} days As `count` gives them. */
export const weekday = (days) => (((days + 3) % 7) + 7) % 7;
