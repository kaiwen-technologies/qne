// Comparing words the way people do.

/** The same for words that differ only in case, accents or the Turkish dotless i.
 * @param {string} text */
export function fold(text) {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replaceAll("ı", "i");
}

/** The folded texts of what was searched before. An item that changes is a new object.
 * @type {WeakMap<object, string>} */
const known = new WeakMap();

/** Finds the items in whose texts every word of `query` is somewhere.
 * @param {string} query
 * @returns {(item: object, texts: () => string[]) => boolean} */
export function finder(query) {
  const words = fold(query).split(/\s+/).filter(Boolean);
  return (item, texts) => {
    if (!words.length) return true;
    const all = known.get(item) ?? fold(texts().join("\n"));
    known.set(item, all);
    return words.every((word) => all.includes(word));
  };
}

/** The title of a notification is shorter than what people write.
 * @param {string} title */
export function notice(title) {
  const letters = [...title];
  if (letters.length <= 100) return { title };
  return { title: `${letters.slice(0, 99).join("")}…`, body: title };
}
