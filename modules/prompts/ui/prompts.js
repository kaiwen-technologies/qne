// What a prompt is and how its fields are filled. Nothing here knows about the page.
/**
 * @typedef {{ title: string, text: string, tags: string[] }} Words
 * @typedef {Words & { id: string, created: number, changed: number, versions: number[] }} Prompt
 *   `versions` says when its older versions were written, the oldest first.
 */

export const PROMPT = "prompt:";
/** So that one call to Qne has room for a prompt, even if its text is only quotation marks. */
export const LONGEST = { title: 200, tags: 500, text: 15_000 };
/** At most this many older versions of a prompt stay. */
export const VERSIONS = 20;
/** More fields are not offered for one prompt. */
export const MOST_FIELDS = 50;

const FIELD = /\{\{([^{}\n]{1,60})\}\}/g;

/** @param {string} id
 * @param {number} written */
export const versionKey = (id, written) => `old:${id}:${written}`;

/** The same for names that differ only in case or spaces. Not in accents: `acı` is not `açı`.
 * @param {string} name */
const keyOf = (name) =>
  name.normalize("NFC").trim().replace(/\s+/g, " ").toLowerCase().replaceAll("i\u0307", "i");

/** The names between `{{` and `}}`, each once, in their order.
 * @param {string} text */
export function fieldsOf(text) {
  /** @type {Map<string, string>} */
  const names = new Map();
  for (const [, name = ""] of text.matchAll(FIELD)) {
    const key = keyOf(name);
    if (key && !names.has(key)) names.set(key, name.trim());
  }
  return names;
}

/** The text with what was written into the fields. Empty ones stay as they are, and what was written
 * is not looked at for other fields.
 * @param {string} text
 * @param {Map<string, string>} values By the keys of `fieldsOf`. */
export const fill = (text, values) =>
  text.replace(FIELD, (field, name) => values.get(keyOf(name)) || field);

/** What to store when a prompt is written or changed: what it was becomes an older version. That goes
 * first and in a call of its own, because both may not fit into one. If the second call fails, the next
 * change writes the same version again.
 * @param {Prompt | undefined} old
 * @param {Words} words
 * @param {string} id
 * @returns {Record<string, unknown>[]} One after the other. Nothing if nothing is different. */
export function written(old, { title, text, tags }, id, now = Date.now()) {
  if (!old)
    return [{ [PROMPT + id]: { id, title, text, tags, created: now, changed: now, versions: [] } }];
  const before = { title: old.title, text: old.text, tags: old.tags };
  if (JSON.stringify(before) === JSON.stringify({ title, text, tags })) return [];
  const all = [...old.versions, old.changed];
  const gone = all.slice(0, -VERSIONS);
  // The clock can have been set back, and each version needs a key of its own.
  const changed = Math.max(now, old.changed + 1);
  return [
    { [versionKey(id, old.changed)]: before },
    {
      ...Object.fromEntries(gone.map((at) => [versionKey(id, at), undefined])),
      [PROMPT + id]: { ...old, title, text, tags, changed, versions: all.slice(-VERSIONS) },
    },
  ];
}
