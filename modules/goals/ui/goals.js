// What a goal is and how far it is. Nothing here knows about the page.
import { count } from "./days.js";

/**
 * @typedef {object} Goal
 * @property {string} id
 * @property {string} title
 * @property {number | null} target Null for one that is only done or not.
 * @property {string} unit
 * @property {string | null} until `2027-12-31`
 * @property {number} created Milliseconds since 1970.
 * @property {number | null} done When the user closed it.
 *
 * @typedef {{ amount: number, date: string, at: number }} Step
 */

export const GOAL = "goal:";
export const STEP = "step:";
export const MOST = 1_000_000_000;

/** A number as people write it, or null. Turkish has a comma where English has a point.
 * @param {string} text */
export function readNumber(text) {
  const plain = text.trim().replace(",", ".");
  if (!/^[+-]?\d+(\.\d+)?$/.test(plain)) return null;
  const number = Math.round(Number(plain) * 100) / 100;
  return Math.abs(number) <= MOST ? number : null;
}

/**
 * @param {{ title: string, target: number | null, unit: string, until: string }} written
 * @param {Goal} [before]
 * @returns {Goal} */
export function makeGoal({ title, target, unit, until }, before) {
  return {
    id: before?.id ?? crypto.randomUUID(),
    title: title.trim(),
    target,
    unit: target === null ? "" : unit.trim(),
    until: until || null,
    created: before?.created ?? Date.now(),
    done: before?.done ?? null,
  };
}

/** Counted in hundredths, so that three times 0.1 are 0.3.
 * @param {Iterable<Step>} steps */
export const sum = (steps) =>
  [...steps].reduce((all, { amount }) => all + Math.round(amount * 100), 0) / 100;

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
