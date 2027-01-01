import { differences } from "./differences.js";
import { el } from "./parts.js";

/** An older version, with what would go away and what would come back.
 * @param {string[]} now
 * @param {string[]} then The same fields of the older version.
 * @param {{ noDifference: string, showDifferences: string }} texts */
export function compared(now, then, texts) {
  const same = then.every((field, index) => field === now[index]);
  /** @type {import("./differences.js").Piece[]} */
  const pieces = [];
  for (const [index, field] of then.entries()) {
    const present = now[index] ?? "";
    // What comes after the title and the text is only worth a line if it would change.
    if (!(field || present) || (index >= 2 && field === present)) continue;
    if (pieces.length) pieces.push(["both", "\n\n"]);
    pieces.push(...differences(present, field));
  }
  const names = /** @type {const} */ ({ both: "span", before: "del", after: "ins" });
  const shown = el("p", {}, ...pieces.map(([side, piece]) => el(names[side], {}, piece)));
  const marks = el("input", {
    type: "checkbox",
    checked: true,
    onchange: () => shown.classList.toggle("plain", !marks.checked),
  });
  return el(
    "div",
    { className: "compared" },
    same
      ? el("p", { className: "muted" }, texts.noDifference)
      : el("label", { className: "row" }, marks, texts.showDifferences),
    shown,
  );
}
