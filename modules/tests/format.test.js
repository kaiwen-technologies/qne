import { expect, test } from "vitest";
import { blocksOf, boxesIn, marked, partsOf, wordsOf } from "../shared/ui/format.js";

const plain = (text) => [{ kind: "plain", text }];

test("the lines of a text become what their signs mean", () => {
  const text = [
    "# One",
    "#no title",
    "second line",
    "",
    "- a",
    "  - [x] b",
    "2. c",
    "> said",
    "> again",
    "---",
    "```js",
    "- [ ] # not this",
    "```",
    "- [ ] d",
    "```",
    "open",
  ];
  expect(blocksOf(text.join("\n"))).toEqual([
    { kind: "heading", level: 1, parts: plain("One") },
    { kind: "text", parts: plain("#no title\nsecond line") },
    { kind: "item", depth: 0, parts: plain("a") },
    { kind: "item", depth: 1, parts: plain("b"), box: { index: 0, done: true, title: "b" } },
    { kind: "item", depth: 0, number: 2, parts: plain("c") },
    { kind: "quote", parts: plain("said\nagain") },
    { kind: "line" },
    { kind: "code", text: "- [ ] # not this" },
    // The one in the code counts, as in the list of boxes.
    { kind: "item", depth: 0, parts: plain("d"), box: { index: 2, done: false, title: "d" } },
    { kind: "code", text: "open" },
  ]);
  expect(blocksOf("")).toEqual([]);
});

test("a box has the same place as in the whole text, whatever ends a line", () => {
  const text = "- [ ] a\u2028- [ ] b\n```\n- [x] c\n```\n\t* [X] **d** [[e]]";
  const all = blocksOf(text).flatMap((block) => (block.kind === "item" ? [block] : []));
  expect(all.map(({ box }) => box.index)).toEqual([0, 1, 3]);
  expect(all.map(({ box }) => box.title)).toEqual(
    [0, 1, 3].map((index) => boxesIn(text)[index].title),
  );
  expect(wordsOf(all[2].parts)).toBe("d e");
  expect(marked(text, 3, false)).toBe(text.replace("[X]", "[ ]"));
  expect(marked(text, 1, true)).toBe(text.replace("[ ] b", "[x] b"));
  expect(marked(text, 4, true)).toBe(text);
});

test("no text disappears", () => {
  expect(blocksOf("```ls -la``` lists files")).toEqual([
    { kind: "text", parts: [{ kind: "code", text: "ls -la" }, ...plain(" lists files")] },
  ]);
  expect(blocksOf("```\na\n``` b\n```")).toEqual([{ kind: "code", text: "a\n``` b" }]);
  expect(partsOf("[[   ]]")).toEqual(plain("[[   ]]"));
});

test("signs in a line are read only where they are meant", () => {
  const kinds = (text) => partsOf(text).map(({ kind }) => kind);
  // Marks in marks are not read, apart from links.
  expect(partsOf("**a *b* [[c]]**")).toEqual([
    { kind: "plain", text: "**a " },
    { kind: "em", parts: plain("b") },
    { kind: "plain", text: " " },
    { kind: "link", text: "c" },
    { kind: "plain", text: "**" },
  ]);
  expect(partsOf("**see [[c]]**")).toEqual([
    {
      kind: "strong",
      parts: [
        { kind: "plain", text: "see " },
        { kind: "link", text: "c" },
      ],
    },
  ]);
  expect(kinds("(*a*), ~~b~~ `**c**`")).toEqual(["plain", "em", "plain", "s", "plain", "code"]);
  for (const text of ["5*3*2", "2 * 3 * 4", "** a **", "snake_case_name", "a ~ b", "***", "`"]) {
    expect(partsOf(text)).toEqual(plain(text));
  }
});

test("a long text full of signs is read quickly", () => {
  const begun = performance.now();
  for (const sign of ["*", "**a ", "`", "~~a", "[[", "*a", "> ", "- [ ] a\n"]) {
    blocksOf(sign.repeat(50_000 / sign.length));
  }
  expect(performance.now() - begun).toBeLessThan(2000);
});
