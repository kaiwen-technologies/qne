// The notes, and how they are kept. Nothing here knows about the page.
import { matches } from "./text.js";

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
 */

const PREFIX = "note:";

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
  const found = [...notes].filter(
    (note) =>
      Boolean(note.deleted) === trash &&
      matches(query, [note.title, note.text, ...note.tags.map((tag) => `#${tag}`)]),
  );
  return found.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.changed - a.changed);
}

/** @param {typeof qne.storage} storage */
export async function loadNotes(storage) {
  /** @type {Map<string, Note>} */
  const notes = new Map();
  for await (const [, value] of storage.entries(PREFIX)) {
    const note = /** @type {Note} */ (value);
    notes.set(note.id, note);
  }
  return notes;
}

/**
 * Writes notes one after the other, always their last state, and without a pause, because the user
 * can close the module at any time.
 */
export class Saver {
  /** @type {Map<string, Note | undefined>} */
  #waiting = new Map();
  #running = false;
  #storage;
  #onState;

  /**
   * @param {typeof qne.storage} storage
   * @param {(state: "saving" | "saved" | { error: unknown }) => void} onState
   */
  constructor(storage, onState) {
    this.#storage = storage;
    this.#onState = onState;
  }

  /** @param {Note} note */
  save(note) {
    this.#waiting.set(note.id, note);
    return this.#run();
  }

  /** Deletes them for good.
   * @param {string[]} ids */
  remove(ids) {
    for (const id of ids) this.#waiting.set(id, undefined);
    return this.#run();
  }

  /** Tries again what failed. */
  retry() {
    return this.#run();
  }

  async #run() {
    if (this.#running || !this.#waiting.size) return;
    this.#running = true;
    this.#onState("saving");
    /** @type {unknown} */
    let error;
    while (!error) {
      const next = this.#waiting.entries().next().value;
      if (!next) break;
      const [id, note] = next;
      this.#waiting.delete(id);
      try {
        if (note) await this.#storage.set(PREFIX + id, note);
        else await this.#storage.remove(PREFIX + id);
      } catch (reason) {
        error = reason ?? new Error();
        // Unless it changed meanwhile. It is written with the next change or attempt.
        if (!this.#waiting.has(id)) this.#waiting.set(id, note);
      }
    }
    this.#running = false;
    this.#onState(error ? { error } : "saved");
  }
}
