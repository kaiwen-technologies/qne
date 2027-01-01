// Shows a text as its signs mean it. Nothing in it is read as HTML.

import { blocksOf, wordsOf } from "./format.js";
import { el } from "./parts.js";

/** @typedef {import("./format.js").Block} Block */

/**
 * @typedef {object} Options
 * @property {boolean} [locked] Whether the boxes cannot be ticked.
 * @property {number} [heading] Which heading the largest one is, 2 if nothing is said.
 * @property {(name: string) => Node | string} [link] Draws `[[name]]`. Otherwise it stays as it is.
 */

/** The text as its signs mean it. The boxes have their place among all in `data-index`.
 * @param {string} text
 * @param {Options} [options] */
export function drawPage(text, options = {}) {
  /** @type {HTMLElement[]} */
  const all = [];
  /** @type {{ depth: number, list: HTMLElement }[]} The lists that are open, the innermost last. */
  let lists = [];
  for (const block of blocksOf(text)) {
    if (block.kind !== "item") {
      lists = [];
      all.push(drawBlock(block, options));
      continue;
    }
    while (lists.length > 1 && block.depth < (lists.at(-1)?.depth ?? 0)) lists.pop();
    let last = lists.at(-1);
    if (!last || block.depth > last.depth) {
      const list = el("ul");
      if (last) last.list.lastElementChild?.append(list);
      else all.push(list);
      last = { depth: block.depth, list };
      lists.push(last);
    }
    last.list.append(el("li", {}, drawItem(block, options)));
  }
  return all;
}

/** @param {Extract<Block, { kind: "item" }>} item
 * @param {Options} options */
function drawItem({ box, number, parts }, options) {
  const words = el("div", {}, ...parts.map((part) => drawPart(part, options)));
  if (!box) {
    const mark =
      number === undefined
        ? el("span", { className: "mark", "aria-hidden": "true" }, "•")
        : el("span", { className: "mark" }, `${number}.`);
    return el("div", { className: "item" }, mark, words);
  }
  const field = el("input", {
    type: "checkbox",
    "data-index": box.index,
    checked: box.done,
    disabled: options.locked ?? false,
    ariaLabel: wordsOf(parts),
  });
  // A click on a link in it is no click on the box.
  return words.querySelector("button")
    ? el("div", { className: "item box" }, el("label", {}, field), words)
    : el("label", { className: "item box" }, field, words);
}

/** @param {Exclude<Block, { kind: "item" }>} block
 * @param {Options} options */
function drawBlock(block, options) {
  if (block.kind === "line") return el("hr");
  if (block.kind === "code") return el("pre", { tabIndex: 0 }, block.text);
  const parts = block.parts.map((part) => drawPart(part, options));
  if (block.kind === "heading") {
    const name = `h${(options.heading ?? 2) + block.level - 1}`;
    return el(/** @type {"h2"} */ (name), { className: `title${block.level}` }, ...parts);
  }
  return el(block.kind === "quote" ? "blockquote" : "p", {}, ...parts);
}

/** @param {import("./format.js").Part} part
 * @param {Options} options
 * @returns {Node | string} */
function drawPart(part, options) {
  if ("parts" in part)
    return el(part.kind, {}, ...part.parts.map((inner) => drawPart(inner, options)));
  if (part.kind === "code") return el("code", {}, part.text);
  if (part.kind === "plain") return part.text;
  return options.link?.(part.text) ?? `[[${part.text}]]`;
}
