// Words and numbers the way people write them.

/** The same for words that differ only in case, accents or the Turkish dotless i.
 * @param {string} text */
export function fold(text) {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replaceAll("ı", "i");
}

/** The same name, however it is written.
 * @param {string} name */
export const same = (name) => fold(name).trim().replace(/\s+/g, " ");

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

/** The largest number that is kept. */
export const MOST = 1_000_000_000;

/**
 * A number as people write it, or null. Both a comma and a point can begin the decimals, but where
 * the language puts it between thousands, as in `1.000` in Turkish, it means that.
 * @param {string} text
 * @param {"en" | "tr"} language */
export function readNumber(text, language) {
  const thousands =
    language === "tr" ? /^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$/ : /^[+-]?\d{1,3}(,\d{3})+(\.\d+)?$/;
  let plain = text.trim();
  if (thousands.test(plain)) plain = plain.replaceAll(language === "tr" ? "." : ",", "");
  plain = plain.replace(",", ".");
  if (!/^[+-]?\d+(\.\d+)?$/.test(plain)) return null;
  const number = Math.round(Number(plain) * 100) / 100;
  return Math.abs(number) <= MOST ? number : null;
}

/** A number for a field. Without a sign between thousands it is read as the same in any language.
 * @param {number} number
 * @param {"en" | "tr"} language */
export const forField = (number, language) =>
  new Intl.NumberFormat(language, { maximumFractionDigits: 2, useGrouping: false }).format(number);

/** Each once, without the `#` that people write.
 * @param {string} text */
export function readTags(text) {
  const tags = text.split(",").map((tag) => tag.trim().replace(/^#+\s*/, ""));
  return [...new Set(tags.filter(Boolean))];
}
