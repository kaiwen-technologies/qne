// What differs between two texts.

/** @typedef {"both" | "before" | "after"} Side Which of the two texts has it.
 * @typedef {[Side, string]} Piece */

/** More than this many comparisons would take noticeably long. */
const MOST = 4_000_000;

/** The pieces of both texts in order. What is only in the first one comes before its replacement.
 * @param {string} before
 * @param {string} after
 * @returns {Piece[]} */
export function differences(before, after) {
  /** @type {Piece[]} */
  const all = [];
  // Whole lines first, then the words in those that changed.
  let [gone, come] = ["", ""];
  const words = () => {
    for (const piece of betweenWords(gone, come)) add(all, piece);
    [gone, come] = ["", ""];
  };
  const lines = /[^\n]*\n|[^\n]+/g;
  for (const [side, line] of between(before.match(lines) ?? [], after.match(lines) ?? [])) {
    if (side === "before") gone += line;
    else if (side === "after") come += line;
    else {
      words();
      add(all, [side, line]);
    }
  }
  words();
  return all;
}

/** @param {string} before
 * @param {string} after
 * @returns {Piece[]} */
function betweenWords(before, after) {
  const words = /\S+|\s+/g;
  const pieces = between(before.match(words) ?? [], after.match(words) ?? []);
  const letters = (/** @type {string} */ text) => text.replace(/\s/g, "").length;
  const same = pieces.reduce((sum, [side, text]) => sum + (side === "both" ? letters(text) : 0), 0);
  /** @type {Piece[]} */
  const all = [];
  let [gone, come] = ["", ""];
  const changed = () => {
    add(all, ["before", gone]);
    add(all, ["after", come]);
    [gone, come] = ["", ""];
  };
  // A few common words in something else would only make it hard to read.
  const other = same * 3 < Math.min(letters(before), letters(after));
  for (const [index, [side, text]] of pieces.entries()) {
    // Several changed words stay together, with the spaces between them.
    const between = (gone || come) && !text.trim() && pieces[index + 1]?.[0] !== "both";
    if (side === "both" && !other && !(between && index + 1 < pieces.length)) {
      changed();
      add(all, [side, text]);
    } else {
      if (side !== "after") gone += text;
      if (side !== "before") come += text;
    }
  }
  changed();
  return all;
}

/** @param {string[]} before
 * @param {string[]} after
 * @returns {Piece[]} */
function between(before, after) {
  let start = 0;
  while (start < before.length && before[start] === after[start]) start += 1;
  let [a, b] = [before.length, after.length];
  while (a > start && b > start && before[a - 1] === after[b - 1]) [a, b] = [a - 1, b - 1];
  /** @type {(side: Side) => (text: string) => Piece} */
  const on = (side) => (text) => [side, text];
  return [
    ...before.slice(0, start).map(on("both")),
    ...middle(before.slice(start, a), after.slice(start, b)),
    ...before.slice(a).map(on("both")),
  ];
}

/** Keeps as many as possible that are in both, in the same order.
 * @param {string[]} before
 * @param {string[]} after
 * @returns {Piece[]} */
function middle(before, after) {
  /** @type {Piece[]} */
  const pieces = [];
  let [a, b] = [0, 0];
  if (before.length * after.length <= MOST) {
    const width = after.length + 1;
    // How many the rests from there on have in common.
    const common = new Uint16Array((before.length + 1) * width);
    const at = (/** @type {number} */ x, /** @type {number} */ y) => common[x * width + y] ?? 0;
    for (let x = before.length - 1; x >= 0; x -= 1) {
      for (let y = after.length - 1; y >= 0; y -= 1) {
        common[x * width + y] =
          before[x] === after[y] ? at(x + 1, y + 1) + 1 : Math.max(at(x + 1, y), at(x, y + 1));
      }
    }
    while (a < before.length && b < after.length) {
      if (before[a] === after[b]) {
        pieces.push(["both", before[a] ?? ""]);
        [a, b] = [a + 1, b + 1];
      } else if (at(a + 1, b) >= at(a, b + 1)) {
        pieces.push(["before", before[a] ?? ""]);
        a += 1;
      } else {
        pieces.push(["after", after[b] ?? ""]);
        b += 1;
      }
    }
  }
  for (const text of before.slice(a)) pieces.push(["before", text]);
  for (const text of after.slice(b)) pieces.push(["after", text]);
  return pieces;
}

/** @param {Piece[]} all
 * @param {Piece} piece */
function add(all, [side, text]) {
  const last = all.at(-1);
  if (last?.[0] === side) last[1] += text;
  else if (text) all.push([side, text]);
}
