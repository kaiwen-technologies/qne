// Comparing words the way people do.

/** The same for words that differ only in case, accents or the Turkish dotless i.
 * @param {string} text */
export function fold(text) {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replaceAll("ı", "i");
}

/** Whether every word of `query` is somewhere in `texts`.
 * @param {string} query
 * @param {string[]} texts */
export function matches(query, texts) {
  const all = fold(texts.join("\n"));
  return fold(query)
    .split(/\s+/)
    .every((word) => all.includes(word));
}
