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
/** Between two writes, because Qne lets a module call it ten times in two seconds. Waiting here
 * instead of there, only the last state waits. */
const PAUSE = 220;
/** Deleted at once. */
const MANY = 500;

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
 * Writes notes one after the other, always their last state. The first change is written at once and
 * the pause ends with `hurry`, because the user can close the module at any time.
 */
export class Saver {
  /** @type {Map<string, Note | undefined>} */
  #waiting = new Map();
  #running = false;
  #hurry = () => {};
  #storage;
  #onState;

  /**
   * @param {typeof qne.storage} storage
   * @param {(state: "saving" | "saved" | { error: unknown, note?: Note }) => void} onState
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

  /** Writes what waits without the rest of the pause. */
  hurry() {
    this.#hurry();
  }

  /** The next to write: one note, or many that are to be deleted.
   * @param {Map<string, Note | undefined>} failed */
  #next(failed) {
    const open = [...this.#waiting].filter(
      ([id, note]) => !failed.has(id) || failed.get(id) !== note,
    );
    const gone = open.filter(([, note]) => !note);
    return gone.length ? gone.slice(0, MANY) : open.slice(0, 1);
  }

  async #run() {
    if (this.#running || !this.#waiting.size) return;
    this.#running = true;
    this.#onState("saving");
    // One that cannot be written must not hold up the others.
    /** @type {Map<string, Note | undefined>} */
    const failed = new Map();
    /** @type {{ error: unknown, note?: Note } | undefined} */
    let problem;
    for (let some = this.#next(failed); some.length; some = this.#next(failed)) {
      try {
        await this.#storage.write(
          Object.fromEntries(some.map(([id, note]) => [PREFIX + id, note])),
        );
        // Unless it changed meanwhile.
        for (const [id, note] of some) {
          if (this.#waiting.get(id) === note) this.#waiting.delete(id);
          failed.delete(id);
        }
      } catch (error) {
        for (const [id, note] of some) {
          failed.set(id, note);
          // The others come first the next time.
          if (this.#waiting.get(id) === note) {
            this.#waiting.delete(id);
            this.#waiting.set(id, note);
          }
        }
        problem = { error, note: some[0]?.[1] };
      }
      if (this.#next(failed).length) {
        await new Promise((done) => {
          this.#hurry = () => done(undefined);
          setTimeout(done, PAUSE);
        });
      }
    }
    this.#running = false;
    this.#onState(failed.size && problem ? problem : "saved");
  }
}
