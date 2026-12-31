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
 * @typedef {object} Folder
 * @property {string} id
 * @property {string} name
 * @property {string} [inside] The id of the folder it is in. One that is gone counts as none.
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

/** The folder and those it is in, from the inside out.
 * @param {Map<string, Folder>} folders
 * @param {string | undefined} id */
export function outward(folders, id = "") {
  /** @type {Set<Folder>} */
  const all = new Set();
  // It ends even if two are in each other.
  for (let one = folders.get(id); one && !all.has(one); one = folders.get(one.inside ?? "")) {
    all.add(one);
  }
  return [...all];
}

/** Whether a folder is the other one or somewhere in it.
 * @param {Map<string, Folder>} folders
 * @param {string | undefined} id
 * @param {string} outer */
export const isWithin = (folders, id, outer) =>
  outward(folders, id).some((one) => one.id === outer);

/** The others of this name by the place they are in, which is empty for the top. Two of one name in
 * one place could not be told apart.
 * @param {Map<string, Folder>} folders
 * @param {Folder} one */
export function namesakes(folders, { id, name }) {
  const same = [...folders.values()].filter((o) => o.id !== id && fold(o.name) === fold(name));
  return new Map(same.map((other) => [placeOf(folders, other), other]));
}

/** @param {Map<string, Folder>} folders
 * @param {Folder} one */
export const placeOf = (folders, { inside = "" }) => (folders.has(inside) ? inside : "");

/** Takes a folder away. Those in it go to the top, with another name if theirs is there already.
 * @param {Map<string, Folder>} folders
 * @param {string} id
 * @returns {Folder[]} The ones that changed. */
export function withoutFolder(folders, id) {
  const children = [...folders.values()].filter((one) => one.inside === id && one.id !== id);
  folders.delete(id);
  return children.map(({ inside: _, ...child }) => {
    const { name } = child;
    folders.set(child.id, child);
    for (let n = 2; namesakes(folders, child).has(""); n += 1) child.name = `${name} (${n})`;
    return child;
  });
}

/** Every folder with its whole name, each one after the one it is in.
 * @param {Map<string, Folder>} folders
 * @param {string} language
 * @returns {[id: string, name: string][]} */
export function inOrder(folders, language) {
  const { compare } = new Intl.Collator(language, { numeric: true });
  const all = [...folders.keys()].map((id) => outward(folders, id).reverse());
  all.sort((a, b) => {
    const at = a.findIndex((one, index) => one !== b[index]);
    const [one, other] = [a[at], b[at]];
    if (!one || !other) return a.length - b.length;
    // "Week 1" and "Week 01" are the same here, but what is in them stays apart.
    return compare(one.name, other.name) || (one.id < other.id ? -1 : 1);
  });
  return all.map((path) => [path.at(-1)?.id ?? "", path.map(({ name }) => name).join(" / ")]);
}

/** Those of the list or of the trash: pinned first, then the last changed.
 * @param {Iterable<Note>} notes
 * @param {{ query?: string, trash?: boolean, folder?: string, folders?: Map<string, Folder> }} [what]
 *   `folder` is an id, `NOWHERE`, or empty for all. Folders inside it count as well. */
export function find(notes, { query = "", trash = false, folder = "", folders } = {}) {
  const matches = finder(query);
  const known = folders ?? new Map();
  const wanted = new Set([...known.keys()].filter((id) => isWithin(known, id, folder)));
  /** @param {string} [id] */
  const isThere = (id = "") => (folder === NOWHERE ? !known.has(id) : !folder || wanted.has(id));
  const found = [...notes].filter(
    (note) =>
      Boolean(note.deleted) === trash &&
      isThere(note.folder) &&
      matches(note, () => [note.title, note.text, ...note.tags.map((tag) => `#${tag}`)]),
  );
  return found.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.changed - a.changed);
}

/** The lines of a list to tick, `- [ ] Milk` or `- [x] Milk`. `at` is where the mark is.
 * @param {string} text
 * @returns {{ at: number, done: boolean, title: string }[]} */
export function boxesIn(text) {
  const lines = text.matchAll(/^([ \t]*[-*] \[)([ xX])\][ \t]+(\S.*)$/gm);
  return [...lines].map(({ index, 1: before = "", 2: mark, 3: title = "" }) => ({
    at: index + before.length,
    done: mark !== " ",
    title: title.trim(),
  }));
}

const BOX = "- [ ] ";

/** Where the line of the cursor begins.
 * @param {string} text
 * @param {number} at */
const lineAt = (text, at) => (at ? text.lastIndexOf("\n", at - 1) + 1 : 0);

/** What the key Enter does in a line of such a list: the next line gets a box as well, and one with
 * nothing beside its box ends the list.
 * @param {string} text
 * @param {number} at Where the cursor is.
 * @returns {{ from: number, to: number, put: string } | undefined} */
export function nextBox(text, at) {
  const from = lineAt(text, at);
  const [, begin = "", rest = ""] =
    /^([ \t]*[-*] \[[ xX]\](?:[ \t]+|$))(.*)$/.exec(text.slice(from).split("\n", 1)[0] ?? "") ?? [];
  if (!begin || at < from + begin.length) return;
  if (!rest.trim()) return { from, to: from + begin.length + rest.length, put: "" };
  return { from: at, to: at, put: `\n${begin.replace(/\[.\][ \t]*$/, "[ ] ")}` };
}

/** Where to put a box so that the line of the cursor has one, or the next line if it does.
 * @param {string} text
 * @param {number} at
 * @returns {{ from: number, to: number, put: string, cursor?: number }} */
export function addBox(text, at) {
  const from = lineAt(text, at);
  const [line = ""] = text.slice(from).split("\n", 1);
  if (/^[ \t]*[-*] \[[ xX]\]/.test(line)) {
    const end = from + line.length;
    return { from: end, to: end, put: `\n${BOX}` };
  }
  const [begin = "", space = ""] = /^([ \t]*)(?:[-*] )?/.exec(line) ?? [];
  const put = space + BOX;
  // The cursor stays at its place in the words.
  const cursor = Math.max(from + put.length, at + put.length - begin.length);
  return { from, to: from + begin.length, put, cursor };
}

const LINK = /\[\[([^[\]\n]{1,200})\]\]/g;

/** The names in `[[ ]]`, each once.
 * @param {string} text */
export function linksIn(text) {
  const names = [...text.matchAll(LINK)].map(([, name = ""]) => name.trim());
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

/** The notes in the text of which `name` is linked.
 * @param {string} name
 * @param {Iterable<Note>} notes */
export function linkingTo(name, notes) {
  const sought = fold(name).trim();
  return [...notes].filter((note) => !note.deleted && reading(note).links.has(sought));
}

/** Whether `[[name]]` is a link.
 * @param {string} name */
export const canBeLinked = (name) => linksIn(`[[${name}]]`)[0] === name.trim();

/** The text with its links to `before` leading to `after`.
 * @param {string} text
 * @param {string} before
 * @param {string} after */
export function relink(text, before, after) {
  const sought = fold(before).trim();
  return text.replace(LINK, (link, name) => (fold(name).trim() === sought ? `[[${after}]]` : link));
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
