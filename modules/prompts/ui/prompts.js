// What a prompt is and how its fields are filled. Nothing here knows about the page.
import { same } from "./text.js";

/**
 * @typedef {{ title: string, text: string, tags: string[] }} Words
 * @typedef {Words & { id: string, created: number, changed: number, versions: number[] }} Prompt
 *   `versions` says when its older versions were written, the oldest first.
 */

export const PROMPT = "prompt:";
export const LONGEST = { title: 200, tags: 500, text: 20_000 };
/** At most this many older versions of a prompt stay. */
export const VERSIONS = 20;
/** More fields are not offered for one prompt. */
export const MOST_FIELDS = 50;

const FIELD = /\{\{([^{}\n]{1,60})\}\}/g;

/** @param {string} id
 * @param {number} written */
export const versionKey = (id, written) => `old:${id}:${written}`;

/** The names between `{{` and `}}`, each once, in their order.
 * @param {string} text */
export function fieldsOf(text) {
  /** @type {Map<string, string>} */
  const names = new Map();
  for (const [, name = ""] of text.matchAll(FIELD)) {
    const key = same(name);
    if (key && !names.has(key)) names.set(key, name.trim());
  }
  return names;
}

/** The text with what was written into the fields. Empty ones stay as they are, and what was written
 * is not looked at for other fields.
 * @param {string} text
 * @param {Map<string, string>} values By the keys of `fieldsOf`. */
export const fill = (text, values) =>
  text.replace(FIELD, (field, name) => values.get(same(name)) || field);

/** What to store when a prompt is written or changed: what it was becomes an older version.
 * @param {Prompt | undefined} old
 * @param {Words} words
 * @param {string} id
 * @returns {Record<string, unknown>} Nothing if nothing is different. */
export function written(old, { title, text, tags }, id, now = Date.now()) {
  if (!old)
    return { [PROMPT + id]: { id, title, text, tags, created: now, changed: now, versions: [] } };
  const before = { title: old.title, text: old.text, tags: old.tags };
  if (JSON.stringify(before) === JSON.stringify({ title, text, tags })) return {};
  const all = [...old.versions, old.changed];
  const gone = all.slice(0, -VERSIONS);
  // The clock can have been set back, and each version needs a key of its own.
  const changed = Math.max(now, old.changed + 1);
  return {
    ...Object.fromEntries(gone.map((at) => [versionKey(id, at), undefined])),
    [versionKey(id, old.changed)]: before,
    [PROMPT + id]: { ...old, title, text, tags, changed, versions: all.slice(-VERSIONS) },
  };
}
