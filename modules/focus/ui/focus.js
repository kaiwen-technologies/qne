// Times of work and of rest. Nothing here knows about the page.
import { today } from "./days.js";

/**
 * @typedef {"focus" | "short" | "long"} Kind
 *
 * What goes on now. It is kept, and the time comes from the clock, so it also passes while the module
 * is closed.
 * @typedef {object} Now
 * @property {string} id
 * @property {Kind} kind
 * @property {string} what
 * @property {number} minutes How long it was meant to be.
 * @property {number} begun Milliseconds since 1970.
 * @property {number} left Milliseconds that were left at `since`.
 * @property {number | null} since When it began or went on. Null while it is paused.
 *
 * @typedef {{ what: string, begun: number, minutes: number }} Session
 * @typedef {Record<Kind, number>} Lengths In minutes.
 */

export const SESSION = "session:";
export const MINUTE = 60_000;
/** After so many times of work comes the long break. */
const ROUND = 4;
export const LENGTHS = /** @type {Lengths} */ ({ focus: 25, short: 5, long: 15 });
export const LONGEST = 180;

/** @param {Kind} kind
 * @param {number} minutes
 * @param {string} what
 * @returns {Now} */
export function begin(kind, minutes, what, at = Date.now()) {
  const id = crypto.randomUUID();
  return { id, kind, what: what.trim(), minutes, begun: at, left: minutes * MINUTE, since: at };
}

/** Milliseconds until the end. Never more than were left, even if the clock was set back.
 * @param {Now} now */
export function left(now, at = Date.now()) {
  if (now.since === null) return now.left;
  return Math.max(0, now.left - Math.max(0, at - now.since));
}

/** @param {Now} now
 * @returns {Now} */
export const pause = (now, at = Date.now()) => ({ ...now, left: left(now, at), since: null });

/** @param {Now} now
 * @returns {Now} */
export const goOn = (now, at = Date.now()) => ({ ...now, left: left(now, at), since: at });

/** What is kept of it: whole minutes of work, no breaks.
 * @param {Now} now
 * @returns {Record<string, Session>} */
export function kept(now, at = Date.now()) {
  const minutes = Math.floor((now.minutes * MINUTE - left(now, at)) / MINUTE);
  if (now.kind !== "focus" || minutes < 1) return {};
  const key = `${SESSION}${today(new Date(now.begun))}:${now.id}`;
  return { [key]: { what: now.what, begun: now.begun, minutes } };
}

/** The break after so many times of work on this day.
 * @param {number} sessions
 * @returns {Kind} */
export const rest = (sessions) => (sessions > 0 && sessions % ROUND === 0 ? "long" : "short");

/** As `24:59`. It shows 0:00 only when it is over.
 * @param {number} milliseconds */
export function clock(milliseconds) {
  const seconds = Math.ceil(milliseconds / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}
