// The notes, and how they are kept. Nothing here knows about the page.
import { finder } from "./text.js";

/**
 * @typedef {object} Note
 * @property {string} id
 * @property {string} title
 * @property {string} text
 * @property {string[]} tags
 * @property {boolean} pinned
 * @property {number} created Milliseconds since 1970.
 * @property {number} changed
 * @property {number | null} deleted When it was moved to the trash.
 * @property {boolean} [template] Other notes begin as copies of it.
 * @property {number[]} [versions] When its older versions were written, the oldest first.
 * @property {number} [kept] When the last of them was put away.
 *
 * @typedef {Pick<Note, "title" | "text" | "tags">} Version
 */

export const NOTE = "note:";
/** At most this many older versions of a note stay, and fewer of a long one. */
export const VERSIONS = 20;
const ROOM = 200_000;
const HALF_HOUR = 30 * 60_000;

/** @param {string} id
 * @param {number} written */
export const versionKey = (id, written) => `old:${id}:${written}`;

/** Whether the note should be put away before it becomes `text`: every half hour in which somebody
 * writes, and before much of it is gone at once.
 * @param {Note} note
 * @param {string} text */
export function isWorthKeeping(note, text, now = Date.now()) {
  if (!note.title.trim() && !note.text.trim()) return false;
  if (now - Math.max(note.kept ?? 0, note.created) > HALF_HOUR) return true;
  return note.text.length - text.length > Math.max(200, note.text.length / 2);
}

/** The note with its present state among the older versions, and what no longer has room there.
 * @param {Note} note
 * @param {boolean} [trim] Not while one of the old ones is being brought back.
 * @returns {{ note: Note, gone: number[] }} */
export function putAway(note, now = Date.now(), trim = true) {
  const all = [...(note.versions ?? []).filter((at) => at !== note.changed), note.changed];
  const room = Math.max(3, Math.min(VERSIONS, Math.floor(ROOM / (note.text.length + 1))));
  const most = trim ? room : all.length;
  return {
    note: { ...note, versions: all.slice(-most), kept: now },
    gone: all.slice(0, -most),
  };
}

/** @returns {Note} */
export function newNote(now = Date.now()) {
  const id = crypto.randomUUID();
  return {
    id,
    title: "",
    text: "",
    tags: [],
    pinned: false,
    created: now,
    changed: now,
    deleted: null,
  };
}

/** Each once, without the `#` that people write.
 * @param {string} text */
export function readTags(text) {
  const tags = text.split(",").map((tag) => tag.trim().replace(/^#+\s*/, ""));
  return [...new Set(tags.filter(Boolean))];
}

/** What a note is called in the list.
 * @param {Note} note */
export function nameOf({ title, text }) {
  return title.trim() || (text.trim().split("\n", 1)[0] ?? "").slice(0, 120);
}

/** Those of the list or of the trash: pinned first, then the last changed.
 * @param {Iterable<Note>} notes
 * @param {{ query?: string, trash?: boolean }} [what] */
export function find(notes, { query = "", trash = false } = {}) {
  const matches = finder(query);
  const found = [...notes].filter(
    (note) =>
      Boolean(note.deleted) === trash &&
      matches(note, () => [note.title, note.text, ...note.tags.map((tag) => `#${tag}`)]),
  );
  return found.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.changed - a.changed);
}

/** @param {typeof qne.storage} storage */
export async function loadNotes(storage) {
  /** @type {Map<string, Note>} */
  const notes = new Map();
  for await (const [, value] of storage.entries(NOTE)) {
    const note = /** @type {Note} */ (value);
    notes.set(note.id, note);
  }
  return notes;
}
