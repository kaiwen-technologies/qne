// Keeps what the user writes, while it is written.

/** Between two writes, because Qne lets a module call it ten times in two seconds. Waiting here
 * instead of there, only the last state waits. */
const PAUSE = 220;
/** Deleted at once. */
const MANY = 500;

/**
 * Writes values one after the other, always their last state. The first change is written at once and
 * the pause ends with `hurry`, because the user can close the module at any time.
 */
export class Saver {
  /** @type {Map<string, unknown>} */
  #waiting = new Map();
  /** What must be stored before a value is, by the key of the value.
   * @type {Map<string, string[]>} */
  #needs = new Map();
  /** What is deleted in the same write as a copy, by the key of the copy.
   * @type {Map<string, string[]>} */
  #replaced = new Map();
  /** Copies that are given up if there is no room, so that what needs them can be stored.
   * @type {Set<string>} */
  #spare = new Set();
  #running = false;
  #hurry = () => {};
  /** Until everything is written. */
  #hurried = false;
  #storage;
  #onState;
  #onDropped;

  /**
   * @param {typeof qne.storage} storage
   * @param {(state: "saving" | "saved" | { error: unknown, key?: string }) => void} onState
   * @param {(copy: string) => void} [onDropped] Told of a copy that was given up: it is too long, or
   *   spare and without room.
   */
  constructor(storage, onState, onDropped = () => {}) {
    this.#storage = storage;
    this.#onState = onState;
    this.#onDropped = onDropped;
  }

  /** @param {string} key
   * @param {{}} value */
  save(key, value) {
    this.#waiting.set(key, value);
    return this.#run();
  }

  /** Writes `copy` first, and `key` not again before the copy is stored. Follow it with `save`.
   * @param {string} key
   * @param {string} copy
   * @param {{}} value Of the copy.
   * @param {string[]} [replaced] Deleted in the same write as the copy, which may need the room.
   * @param {boolean} [spare] Whether the copy is given up if there is no room. */
  copyFirst(key, copy, value, replaced = [], spare = false) {
    if (spare) this.#spare.add(copy);
    this.#needs.set(key, [...(this.#needs.get(key) ?? []), copy]);
    this.#replaced.set(copy, replaced);
    return this.save(copy, value);
  }

  /** What is not stored yet.
   * @param {string} key */
  waiting(key) {
    return this.#waiting.get(key);
  }

  /** Deletes them for good.
   * @param {string[]} keys */
  remove(keys) {
    const all = keys.flatMap((key) => [...(this.#needs.get(key) ?? []), key]);
    for (const key of all.flatMap((key) => [...(this.#replaced.get(key) ?? []), key])) {
      this.#waiting.set(key, undefined);
      this.#needs.delete(key);
      this.#replaced.delete(key);
    }
    return this.#run();
  }

  /** Tries again what failed. */
  retry() {
    return this.#run();
  }

  /** Writes what waits without the rest of the pause. */
  hurry() {
    this.#hurried = this.#running;
    this.#hurry();
  }

  /** The next to write: one value, or many that are to be deleted.
   * @param {Map<string, unknown>} failed */
  #next(failed) {
    const open = [...this.#waiting].filter(
      ([key, value]) =>
        (!failed.has(key) || failed.get(key) !== value) &&
        !this.#needs.get(key)?.some((copy) => this.#waiting.has(copy)),
    );
    const gone = open.filter(([, value]) => value === undefined);
    return gone.length ? gone.slice(0, MANY) : open.slice(0, 1);
  }

  async #run() {
    if (this.#running || !this.#waiting.size) return;
    this.#running = true;
    this.#onState("saving");
    // One that cannot be written must not hold up the others.
    /** @type {Map<string, unknown>} */
    const failed = new Map();
    /** @type {{ error: unknown, key?: string } | undefined} */
    let problem;
    for (let some = this.#next(failed); some.length; some = this.#next(failed)) {
      const replaced = some.flatMap(([key]) => this.#replaced.get(key) ?? []);
      try {
        await this.#storage.write(
          Object.fromEntries(
            /** @type {[string, any][]} */ ([...replaced.map((key) => [key, undefined]), ...some]),
          ),
        );
        for (const [key] of some) {
          this.#replaced.delete(key);
          this.#spare.delete(key);
          if (!this.#needs.get(key)?.some((copy) => this.#waiting.has(copy)))
            this.#needs.delete(key);
        }
        // Unless it changed meanwhile.
        for (const [key, value] of some) {
          if (this.#waiting.get(key) === value) this.#waiting.delete(key);
          failed.delete(key);
        }
      } catch (error) {
        for (const [key, value] of some) {
          // A copy that can never be stored must not hold up its value for ever.
          const isCopy = [...this.#needs.values()].some((copies) => copies.includes(key));
          const { code } = /** @type {{ code?: string }} */ (error ?? {});
          if (isCopy && (code === "too-long" || (code === "full" && this.#spare.has(key)))) {
            this.#waiting.delete(key);
            this.#replaced.delete(key);
            this.#spare.delete(key);
            this.#onDropped(key);
            continue;
          }
          failed.set(key, value);
          // The others come first the next time.
          if (this.#waiting.get(key) === value) {
            this.#waiting.delete(key);
            this.#waiting.set(key, value);
          }
        }
        if (some.some(([key]) => failed.has(key))) problem = { error, key: some[0]?.[0] };
      }
      // Between a copy and what names it, nothing should come.
      const copied = [...this.#needs.values()].some((copies) =>
        copies.includes(some[0]?.[0] ?? ""),
      );
      if (this.#next(failed).length && !this.#hurried && !copied) {
        await new Promise((done) => {
          this.#hurry = () => done(undefined);
          setTimeout(done, PAUSE);
        });
      }
    }
    this.#running = false;
    this.#hurried = false;
    this.#onState(failed.size && problem ? problem : "saved");
  }
}
