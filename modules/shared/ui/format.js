// What the signs in a text mean: `# Title`, `- item`, `**important**` and so on.

/** @typedef {{ kind: "plain" | "code" | "link", text: string }
 *   | { kind: "strong" | "em" | "s", parts: Part[] }} Part
 * @typedef {{ kind: "heading", level: 1 | 2 | 3, parts: Part[] }
 *   | { kind: "item", depth: number, number?: number, parts: Part[],
 *       box?: { index: number, done: boolean, title: string } }
 *   | { kind: "text" | "quote", parts: Part[] }
 *   | { kind: "code", text: string }
 *   | { kind: "line" }} Block `index` is the place among all boxes of the text. */

/** The lines of a list to tick, `- [ ] Milk` or `- [x] Milk`. `at` is where the mark is.
 * @param {string} text
 * @returns {{ at: number, done: boolean, title: string }[]} */
export function boxesIn(text) {
  const lines = text.matchAll(/^([ \t]*[-*] \[)([ xX])\][ \t]+(\S.*)$/gm);
  return [...lines].map(({ index, 1: before = "", 2: mark, 3: title = "" }) => ({
    at: index + before.length,
    done: mark !== " ",
    title: title.trim(),
  }));
}

/** The text after a box was ticked or not.
 * @param {string} text
 * @param {number} index
 * @param {boolean} done */
export function marked(text, index, done) {
  const box = boxesIn(text)[index];
  return box ? text.slice(0, box.at) + (done ? "x" : " ") + text.slice(box.at + 1) : text;
}

/** @param {string} text
 * @returns {Block[]} */
export function blocksOf(text) {
  /** @type {Block[]} */
  const blocks = [];
  /** @type {{ kind: "text" | "quote", lines: string[] } | undefined} */
  let open;
  /** @type {string[] | undefined} */
  let code;
  let boxes = 0;
  const end = () => {
    if (open) blocks.push({ kind: open.kind, parts: partsOf(open.lines.join("\n")) });
    open = undefined;
  };
  const endCode = () => {
    if (code) blocks.push({ kind: "code", text: code.join("\n") });
    code = undefined;
  };
  // All that end a line for `boxesIn`, or the boxes would be counted differently.
  for (const line of text.split(/[\n\r\u2028\u2029]/)) {
    const [box] = boxesIn(line);
    const index = boxes;
    if (box) boxes += 1; // Also in code, because the list below the text counts it.
    if (code ? /^\s*```\s*$/.test(line) : /^\s*```[^`]*$/.test(line)) {
      end();
      if (code) endCode();
      else code = [];
      continue;
    }
    if (code) {
      code.push(line);
      continue;
    }
    const [, signs, name] = /^(#{1,3})[ \t]+(\S.*)$/.exec(line) ?? [];
    const [, before, , digits, item] =
      /^([ \t]*)([-*]|(\d{1,9})[.)])[ \t]+(\S.*)$/.exec(line) ?? [];
    const [, quoted] = /^>[ \t]?(.*)$/.exec(line) ?? [];
    if (signs && name) {
      end();
      const level = /** @type {1 | 2 | 3} */ (signs.length);
      blocks.push({ kind: "heading", level, parts: partsOf(name) });
    } else if (/^[ \t]*(-{3,}|\*{3,})[ \t]*$/.test(line)) {
      end();
      blocks.push({ kind: "line" });
    } else if (item !== undefined) {
      end();
      const depth = Math.min(5, Math.floor((before ?? "").replaceAll("\t", "  ").length / 2));
      blocks.push({
        kind: "item",
        depth,
        ...(digits && { number: Number(digits) }),
        parts: partsOf(box ? box.title : item),
        ...(box && { box: { index, done: box.done, title: box.title } }),
      });
    } else if (!line.trim()) end();
    else {
      const kind = quoted === undefined ? "text" : "quote";
      if (open?.kind !== kind) end();
      open ??= { kind, lines: [] };
      open.lines.push(quoted ?? line);
    }
  }
  end();
  endCode(); // One that was not ended goes on to the end.
  return blocks;
}

// Not in the middle of a word, so that 5*3*2 stays.
const MARKS =
  /(?<!`)(`{1,3})([^`\n]+)\1(?!`)|\[\[(?=[^[\]\n]*[^\s[\]])([^[\]\n]{1,200})\]\]|(?<![\p{L}\p{N}*])(?:\*\*(?=\S)([^*\n]+)(?<=\S)\*\*|\*(?=\S)([^*\n]+)(?<=\S)\*)(?![\p{L}\p{N}*])|~~(?=\S)([^~\n]+)(?<=\S)~~/gu;

/** @param {string} text
 * @returns {Part[]} */
export function partsOf(text) {
  /** @type {Part[]} */
  const parts = [];
  let from = 0;
  for (const { 0: whole, index, ...found } of text.matchAll(MARKS)) {
    if (index > from) parts.push({ kind: "plain", text: text.slice(from, index) });
    from = index + whole.length;
    const [code, link, strong, em, s] = [2, 3, 4, 5, 6].map((at) => found[at]);
    if (code !== undefined) parts.push({ kind: "code", text: code });
    else if (link !== undefined) parts.push({ kind: "link", text: link });
    else if (strong !== undefined) parts.push({ kind: "strong", parts: partsOf(strong) });
    else if (em !== undefined) parts.push({ kind: "em", parts: partsOf(em) });
    else parts.push({ kind: "s", parts: partsOf(s ?? "") });
  }
  if (from < text.length) parts.push({ kind: "plain", text: text.slice(from) });
  return parts;
}

/** What is read out of them, without the signs.
 * @param {Part[]} parts
 * @returns {string} */
export const wordsOf = (parts) =>
  parts.map((part) => ("parts" in part ? wordsOf(part.parts) : part.text)).join("");
