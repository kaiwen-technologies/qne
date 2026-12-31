// What a goal is and how far it is. Nothing here knows about the page.
import { around, count, uncount } from "./days.js";

/**
 * @typedef {object} Goal
 * @property {string} id
 * @property {string} title
 * @property {number | null} target Null for one that is only done or not.
 * @property {string} unit
 * @property {Per | null} [per] It begins again with each of these. Only with a target.
 * @property {string | null} until `2027-12-31`
 * @property {number} created Milliseconds since 1970.
 * @property {number | null} done When the user closed it.
 *
 * @typedef {import("./days.js").Per} Per
 * @typedef {{ amount: number, date: string, at: number }} Step
 */

export const GOAL = "goal:";
export const STEP = "step:";

/** What is changed at once, because Qne limits the length of one call. */
export const MANY = 500;

/**
 * @param {{ title: string, target: number | null, unit: string, per?: Per | null, until: string }} written
 * @param {Goal} [before]
 * @returns {Goal} */
export function makeGoal({ title, target, unit, per, until }, before) {
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    target,
    unit: target === null ? "" : unit.trim(),
    per: (target !== null && per) || null,
    until: until || null,
    created: before?.created ?? Date.now(),
    done: before?.done ?? null,
  };
}

/** Counted in hundredths, so that three times 0.1 are 0.3.
 * @param {Iterable<Step>} steps */
export const sum = (steps) =>
  [...steps].reduce((all, { amount }) => all + Math.round(amount * 100), 0) / 100;

/** What was added in the week, month or year of a day. All of it, if the goal does not begin again.
 * @param {Step[]} steps
 * @param {Pick<Goal, "per">} goal
 * @param {string} day */
export function counted(steps, { per }, day) {
  if (!per) return sum(steps);
  const [first = "", next = ""] = around(per, count(day)).map(uncount);
  return sum(steps.filter(({ date }) => date >= first && date < next));
}

/** How many weeks, months or years in a row it was reached. The present one breaks nothing before it
 * is over.
 * @param {Step[]} steps
 * @param {Goal} goal
 * @param {string} day */
export function inARow(steps, goal, day) {
  const { per, target } = goal;
  if (!per || !target) return 0;
  const before = (/** @type {string} */ one) => uncount(around(per, count(one))[0] - 1);
  let length = 0;
  let at = counted(steps, goal, day) >= target ? day : before(day);
  for (; counted(steps, goal, at) >= target; at = before(at)) length++;
  return length;
}

/** In whole percent. 100 only when it is reached.
 * @param {number} reached
 * @param {number} target */
export const percent = (reached, target) =>
  reached >= target ? 100 : Math.max(0, Math.min(99, Math.round((reached / target) * 100)));

/** Days that are left. Less than zero if it is over.
 * @param {string} until
 * @param {string} today */
export const daysLeft = (until, today) => count(until) - count(today);

/** The next to end first, then those without an end.
 * @param {Goal[]} goals */
export const inOrder = (goals) =>
  goals.sort((a, b) => (a.until ?? "9").localeCompare(b.until ?? "9") || a.created - b.created);
