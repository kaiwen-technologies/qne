import { expect, test } from "vitest";
import { differences } from "../shared/ui/differences.js";

/** @param {string} before
 * @param {string} after */
const marked = (before, after) =>
  differences(before, after)
    .map(([side, text]) => ({ both: text, before: `[-${text}]`, after: `[+${text}]` })[side])
    .join("");

test("the words that changed are marked, and nothing else", () => {
  expect(marked("Süt, ekmek ve zeytin", "Süt, peynir ve zeytin")).toBe(
    "Süt, [-ekmek][+peynir] ve zeytin",
  );
  expect(marked("a\nb\nc\n", "a\nc\nd\n")).toBe("a\n[-b\n]c\n[+d\n]");
  expect(marked("one two three four five", "one 2 3 four five")).toBe(
    "one [-two three][+2 3] four five",
  );
  // What was added at the end leaves the word before it alone.
  expect(marked("buy milk", "buy milk today")).toBe("buy milk[+ today]");
  expect(marked("milk", "milk\n\nand a whole new paragraph about it")).toBe(
    "milk[+\n\nand a whole new paragraph about it]",
  );
  expect(marked("same", "same")).toBe("same");
  expect(marked("", "new")).toBe("[+new]");
  expect(marked("", "")).toBe("");
  // Only "the" is in both.
  expect(marked("buy the milk tomorrow morning", "call the dentist about Friday")).toBe(
    "[-buy the milk tomorrow morning][+call the dentist about Friday]",
  );
});

test("both texts can be put together again from the pieces", () => {
  const words = ["a", "b ", "c", "\n", " ", "çok ", "\n\n", "d\t"];
  let seed = 7;
  const any = (most) => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return Math.floor((seed / 2 ** 31) * most);
  };
  const text = () => Array.from({ length: any(30) }, () => words[any(words.length)]).join("");
  for (let i = 0; i < 500; i += 1) {
    const [before, after] = [text(), text()];
    const pieces = differences(before, after);
    const of = (other) => pieces.map(([side, piece]) => (side === other ? "" : piece)).join("");
    expect([of("after"), of("before")]).toEqual([before, after]);
  }
});

test("two very long texts are not compared for ever", () => {
  // Most words are the same, so without the limit there would be thousands of pieces.
  const long = (word) =>
    Array.from({ length: 30_000 }, (_, i) => `${i % 3 ? "a" : word}${i} `).join("");
  expect(differences(long("x"), long("b")).length).toBeLessThan(10);
  expect(differences(`x\n${long("x")}`, `x\n${long("b")}`)[0]).toEqual(["both", "x\n"]);
});
