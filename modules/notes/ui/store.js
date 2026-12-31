// The notes, and how they are kept. Nothing here knows about the page.
import { finder, fold } from "./text.js";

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
 * @property {string} [folder] The id of its folder. One that is gone counts as none.
 * @property {number} [kept] When the last of them was put away.
 *
 * @typedef {Pick<Note, "title" | "text" | "tags">} Version
 * @typedef {{ id: string, name: string }} Folder
 */

export const NOTE = "note:";
export const FOLDER = "folder:";
/** Instead of the id of a folder: the notes that are in none. */
export const NOWHERE = "-";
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
 * @param {{ query?: string, trash?: boolean, folder?: string, folders?: Map<string, Folder> }} [what]
 *   `folder` is an id, `NOWHERE`, or empty for all. */
export function find(notes, { query = "", trash = false, folder = "", folders } = {}) {
  const matches = finder(query);
  const found = [...notes].filter(
    (note) =>
      Boolean(note.deleted) === trash &&
      (!folder || (folders?.has(note.folder ?? "") ? note.folder : NOWHERE) === folder) &&
      matches(note, () => [note.title, note.text, ...note.tags.map((tag) => `#${tag}`)]),
  );
  return found.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.changed - a.changed);
}

/** The names in `[[ ]]`, each once.
 * @param {string} text */
export function linksIn(text) {
  const names = [...text.matchAll(/\[\[([^[\]\n]{1,200})\]\]/g)].map(([, name = ""]) =>
    name.trim(),
  );
  const once = new Map(names.filter(Boolean).map((name) => [fold(name), name]));
  return [...once.values()];
}

/** What is read out of a note only once. One that changes is a new object.
 * @type {WeakMap<Note, { name: string, links: Set<string> }>} */
const read = new WeakMap();

/** @param {Note} note */
function reading(note) {
  const known = read.get(note);
  if (known) return known;
  const links = new Set(linksIn(note.text).map(fold));
  const made = { name: fold(nameOf(note)).trim(), links };
  read.set(note, made);
  return made;
}

/** The notes to which `note` links, and those that link to it. Of several with one name, the first
 * written counts, so that a new one does not take over the links.
 * @param {Note} note
 * @param {Iterable<Note>} notes
 * @returns {{ to: { name: string, note?: Note }[], from: Note[] }} */
export function links(note, notes) {
  const { name, links: named } = reading(note);
  /** @type {Map<string, Note>} */
  const found = new Map();
  let from = [];
  let first = note;
  for (const other of notes) {
    if (other.deleted) continue;
    const one = reading(other);
    if (one.name === name && other.created < first.created) first = other;
    const before = found.get(one.name);
    if (named.has(one.name) && !(before && before.created <= other.created))
      found.set(one.name, other);
    if (name && other.id !== note.id && one.links.has(name)) from.push(other);
  }
  // They lead to another one of this name.
  if (first.id !== note.id) from = [];
  return {
    to: linksIn(note.text).map((link) => ({ name: link, note: found.get(fold(link)) })),
    from: from.sort((a, b) => b.changed - a.changed),
  };
}

/** @param {typeof qne.storage} storage */
export async function loadFolders(storage) {
  /** @type {Map<string, Folder>} */
  const folders = new Map();
  for await (const [, value] of storage.entries(FOLDER)) {
    const folder = /** @type {Folder} */ (value);
    folders.set(folder.id, folder);
  }
  return folders;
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
