// Keeps what Qne was asked to show in step with what a module wants. Qne shows a notification once,
// so a module plans the next days whenever it is open.
import { today } from "./days.js";
import { notice } from "./text.js";

/** @typedef {{ at: number, title: string }} Reminder */

/** What Qne was asked to show: `remind:<what>:<date>`, a `Reminder`, or `false` while it is not
 * known whether Qne has it. */
export const REMIND = "remind:";

/** So many calls at once, and after them one each time: what the user does goes before. */
const AT_ONCE = 5;
const PAUSE = 400;

export class Reminders {
  #stored;
  #wanted;
  #onFailed;
  #running = false;
  #again = false;

  /**
   * @param {Map<string, unknown>} stored Everything that the module stores, by its key.
   * @param {() => Map<string, Reminder>} wanted By their keys, which end with a date.
   * @param {() => void} onFailed */
  constructor(stored, wanted, onFailed) {
    this.#stored = stored;
    this.#wanted = wanted;
    this.#onFailed = onFailed;
  }

  /** Stores what is known of the reminders, in parts that fit into one call.
   * @param {[string, Reminder | false | undefined][]} all */
  async #keep(all) {
    for (let from = 0; from < all.length; from += 100) {
      const some = all.slice(from, from + 100);
      await qne.storage.write(/** @type {Record<string, any>} */ (Object.fromEntries(some)));
      for (const [key, value] of some) {
        if (value === undefined) this.#stored.delete(key);
        else this.#stored.set(key, value);
      }
    }
  }

  /** Tells Qne what changed in the reminders. */
  async plan() {
    this.#again = true;
    if (this.#running) return;
    this.#running = true;
    let calls = 0;
    while (this.#again) {
      this.#again = false;
      /** @type {[string, Reminder | undefined][]} */
      const finished = [];
      try {
        const wanted = this.#wanted();
        const known = [...this.#stored].filter(([key]) => key.startsWith(REMIND));
        // Those of earlier days are only forgotten: the user may not have seen them yet.
        const [old, present] = [known, known].map((all, index) =>
          all.filter(([key]) => key.slice(-10) < today() === (index === 0)),
        );
        /** @type {[string, Reminder | undefined][]} The next ones first. */
        const work = [];
        for (const [key, value] of present ?? []) {
          const { at = Number.POSITIVE_INFINITY } = /** @type {Partial<Reminder>} */ (value || {});
          if (!wanted.has(key) && at > Date.now()) work.push([key, undefined]);
        }
        for (const [key, one] of [...wanted].sort(([, a], [, b]) => a.at - b.at)) {
          const has = /** @type {Reminder | false | undefined} */ (this.#stored.get(key));
          if (!has || has.at !== one.at || has.title !== one.title) work.push([key, one]);
        }
        // If the module is closed in between, all of these are asked for again.
        await this.#keep([
          ...(old ?? []).map(([key]) => /** @type {[string, undefined]} */ ([key, undefined])),
          ...work.map(([key]) => /** @type {[string, false]} */ ([key, false])),
        ]);
        for (const [key, one] of work) {
          if (++calls > AT_ONCE) await new Promise((done) => setTimeout(done, PAUSE));
          // The user did something meanwhile. It is planned again.
          if (this.#again) break;
          if (one) await qne.notifications.show({ ...notice(one.title), at: one.at, key });
          else await qne.notifications.cancel(key);
          finished.push([key, one]);
        }
        await this.#keep(finished);
      } catch {
        // It is tried again with the next change and at the next start.
        this.#onFailed();
      }
    }
    this.#running = false;
  }
}
