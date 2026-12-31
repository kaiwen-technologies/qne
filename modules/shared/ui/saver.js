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
  /** What is deleted in the same write as a value, by the key of the value.
   * @type {Map<string, string[]>} */
  #replaced = new Map();
  #running = false;
  #hurry = () => {};
  /** Until everything is written. */
  #hurried = false;
  #storage;
  #onState;

  /**
   * @param {typeof qne.storage} storage
   * @param {(state: "saving" | "saved" | { error: unknown, key?: string }) => void} onState
   */
  constructor(storage, onState) {
    this.#storage = storage;
    this.#onState = onState;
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
   * @param {string[]} [replaced] Deleted together with the next write of `key`. */
  copyFirst(key, copy, value, replaced = []) {
    this.#needs.set(key, [...(this.#needs.get(key) ?? []), copy]);
    this.#replaced.set(key, [...(this.#replaced.get(key) ?? []), ...replaced]);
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
    for (const key of keys.flatMap((key) => [...(this.#replaced.get(key) ?? []), key])) {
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
          const left = this.#replaced.get(key)?.filter((old) => !replaced.includes(old));
          if (left?.length) this.#replaced.set(key, left);
          else this.#replaced.delete(key);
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
          if (isCopy && /** @type {{ code?: string }} */ (error)?.code === "too-long") {
            this.#waiting.delete(key);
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
      if (this.#next(failed).length && !this.#hurried) {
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
