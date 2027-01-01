import { expect, test, vi } from "vitest";
import {
  addBox,
  canBeLinked,
  find,
  inOrder,
  isWorthKeeping,
  linkingTo,
  links,
  linksIn,
  NOWHERE,
  nameOf,
  namesakes,
  newNote,
  nextBox,
  putAway,
  relink,
  VERSIONS,
  withoutFolder,
} from "../notes/ui/store.js";
import { boxesIn } from "../shared/ui/format.js";
import { Saver } from "../shared/ui/saver.js";
import { readTags } from "../shared/ui/text.js";

const note = (fields) => ({ ...newNote(), ...fields });

test("search finds words in any order, without regard to case, accents or the dotless i", () => {
  const notes = [
    note({ title: "Çalışma planı", text: "Pazartesi", tags: ["İş"] }),
    note({ title: "Alışveriş", text: "Süt", tags: [] }),
  ];
  const titles = (query) => find(notes, { query }).map(({ title }) => title);
  expect(titles("PLANI calisma")).toEqual(["Çalışma planı"]);
  expect(titles("#is")).toEqual(["Çalışma planı"]);
  expect(titles("sut")).toEqual(["Alışveriş"]);
  expect(titles("sut plan")).toEqual([]);
  expect(titles("")).toHaveLength(2);
});

test("pinned notes come first, and the trash is separate", () => {
  const notes = [
    note({ title: "old", changed: 1 }),
    note({ title: "new", changed: 3 }),
    note({ title: "pinned", changed: 0, pinned: true }),
    note({ title: "gone", changed: 9, deleted: 9 }),
  ];
  expect(find(notes).map(({ title }) => title)).toEqual(["pinned", "new", "old"]);
  expect(find(notes, { trash: true }).map(({ title }) => title)).toEqual(["gone"]);
});

test("tags and names are read from what people write", () => {
  expect(readTags(" #work, home ,, #work")).toEqual(["work", "home"]);
  expect(nameOf(note({ text: "\n first line\nsecond" }))).toBe("first line");
  expect(nameOf(note({ title: " ", text: "" }))).toBe("");
});

/** Storage that answers only when told to. */
function slow() {
  const written = [];
  let answer;
  const wait = (what) =>
    new Promise((resolve, reject) => {
      written.push(what);
      answer = { resolve, reject };
    });
  return {
    storage: {
      write: (all) =>
        wait(
          Object.values(all)
            .map((value) => value?.text)
            .join(),
        ),
    },
    written,
    answer: (error) => (error ? answer.reject(error) : answer.resolve()),
  };
}

test("the last state is always written, and never two at once", async () => {
  const { storage, written, answer } = slow();
  const states = [];
  const saver = new Saver(storage, (state) => states.push(state));
  const one = note({ text: "a" });
  saver.save("one", one);
  saver.save("one", { ...one, text: "ab" });
  saver.save("one", { ...one, text: "abc" });
  expect(written).toEqual(["a"]);
  // Does not wait for the end of the pause.
  setTimeout(() => saver.hurry(), 20);
  answer();
  await vi.waitFor(() => expect(written).toEqual(["a", "abc"]));
  expect(states).toEqual(["saving"]);
  answer();
  await vi.waitFor(() => expect(states).toEqual(["saving", "saved"]));
});

test("what could not be written is kept for the next attempt", async () => {
  const { storage, written, answer } = slow();
  const states = [];
  const saver = new Saver(storage, (state) => states.push(state));
  saver.save("one", note({ text: "a" }));
  answer({ code: "full" });
  await vi.waitFor(() => expect(states.at(-1)).toMatchObject({ error: { code: "full" } }));
  saver.retry();
  expect(written).toEqual(["a", "a"]);
  answer();
  await vi.waitFor(() => expect(states.at(-1)).toBe("saved"));
  // Nothing is left.
  saver.retry();
  expect(written).toHaveLength(2);
});

test("a note that cannot be written does not hold up the others", async () => {
  const kept = new Map();
  const write = async (all) => {
    for (const [key, value] of Object.entries(all)) {
      if (value?.text === "too long") throw { code: "too-long" };
      if (value) kept.set(key, value.text);
      else kept.delete(key);
    }
  };
  let last;
  const saver = new Saver({ write }, (state) => {
    last = state;
  });
  const [long, short, old] = [
    note({ text: "too long" }),
    note({ text: "short" }),
    note({ text: "old" }),
  ];
  await saver.save("old", old);
  await saver.save("long", long);
  expect(last).toMatchObject({ error: { code: "too-long" }, key: "long" });
  await saver.save("short", short);
  await saver.remove(["old"]);
  expect([...kept.values()]).toEqual(["short"]);
  expect(last).toMatchObject({ key: "long" }); // It is still said.
  await saver.save("long", { ...long, text: "shorter" });
  expect(last).toBe("saved");
  expect([...kept.values()].sort()).toEqual(["short", "shorter"]);
});

test("the trash is emptied in one step", async () => {
  const calls = [];
  const saver = new Saver(
    { write: async (all) => void calls.push(Object.keys(all).length) },
    () => {},
  );
  await saver.remove(Array.from({ length: 30 }, (_, n) => String(n)));
  expect(calls).toEqual([30]);
});

test("whoever leaves while something is written does not wait for the pause", async () => {
  const { storage, written, answer } = slow();
  const saver = new Saver(storage, () => {});
  saver.save("one", note({ text: "a" }));
  saver.save("one", note({ text: "ab" }));
  saver.hurry();
  vi.useFakeTimers(); // A pause would never end.
  try {
    answer();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(written).toEqual(["a", "ab"]);
  } finally {
    vi.useRealTimers();
  }
});

test("an older version is kept every half hour, and before much is deleted", () => {
  const minutes = (n) => n * 60_000;
  const one = note({ text: "a".repeat(1000), created: 0, changed: 0 });
  expect(isWorthKeeping(one, one.text, minutes(29))).toBe(false);
  expect(isWorthKeeping(one, one.text, minutes(31))).toBe(true);
  expect(isWorthKeeping(one, "a".repeat(600), minutes(1))).toBe(false);
  expect(isWorthKeeping(one, "", minutes(1))).toBe(true);
  const { note: kept, gone } = putAway(one, minutes(31));
  expect([kept.versions, kept.kept, gone]).toEqual([[0], minutes(31), []]);
  // Not with each letter after that.
  expect(isWorthKeeping(kept, one.text, minutes(32))).toBe(false);
  expect(isWorthKeeping(note({ created: 0 }), "", minutes(90))).toBe(false); // It is empty.
});

test("only the last versions stay", () => {
  let one = note({ changed: 0 });
  for (let i = 1; i < VERSIONS; i++) one = { ...putAway(one).note, changed: i };
  const { note: full, gone } = putAway({ ...putAway(one).note, changed: 99 });
  expect(full.versions).toHaveLength(VERSIONS);
  expect(full.versions.at(-1)).toBe(99);
  expect(gone).toEqual([0]);
});

test("a copy is stored first, and what it replaces goes with the value", async () => {
  const calls = [];
  const saver = new Saver({ write: async (all) => void calls.push(all) }, () => {});
  saver.save("other", 1);
  saver.save("a", "long");
  saver.copyFirst("a", "copy", "long", ["oldest"]);
  const all = saver.save("a", "");
  setTimeout(() => saver.hurry(), 20);
  await all;
  await vi.waitFor(() => expect(calls).toHaveLength(3));
  expect(calls).toEqual([{ other: 1 }, { oldest: undefined, copy: "long" }, { a: "" }]);
});

test("a copy that is too long does not hold up its value for ever", async () => {
  const kept = [];
  const write = async (all) => {
    if (all.copy) throw { code: "too-long" };
    kept.push(...Object.keys(all));
  };
  let last;
  const dropped = [];
  const saver = new Saver(
    { write },
    (state) => {
      last = state;
    },
    (copy) => dropped.push(copy),
  );
  saver.copyFirst("a", "copy", "x", ["oldest"]);
  saver.save("a", "short");
  await vi.waitFor(() => expect(last).toBe("saved"));
  expect(kept).toEqual(["a"]); // And the oldest stays.
  expect(dropped).toEqual(["copy"]);
});

test("what waits to be replaced is deleted with the value", async () => {
  const gone = [];
  const write = async (all) => {
    gone.push(...Object.keys(all).filter((key) => all[key] === undefined));
  };
  const saver = new Saver({ write }, () => {});
  saver.copyFirst("a", "copy", "x", ["oldest"]);
  saver.remove(["copy", "a"]);
  await vi.waitFor(() => expect(new Set(gone)).toEqual(new Set(["a", "copy", "oldest"])));
});

test("a long note keeps fewer versions", () => {
  const versions = Array.from({ length: 10 }, (_, n) => n);
  const long = note({ text: "a".repeat(50_000), versions, changed: 50 });
  expect(putAway(long).note.versions).toEqual([8, 9, 50]);
});

test("notes are found by folder, and one that is gone counts as none", () => {
  const folders = new Map([["f", { id: "f", name: "Work" }]]);
  const notes = [
    note({ title: "in", folder: "f" }),
    note({ title: "lost", folder: "gone" }),
    note({ title: "none" }),
  ];
  const titles = (folder) =>
    find(notes, { folder, folders })
      .map(({ title }) => title)
      .sort();
  expect(titles("f")).toEqual(["in"]);
  expect(titles(NOWHERE)).toEqual(["lost", "none"]);
  expect(titles("")).toHaveLength(3);
});

test("a folder counts with those inside it, and they are listed after it", () => {
  const folders = new Map(
    [
      { id: "z", name: "Work 2" },
      { id: "b", name: "Plans", inside: "a" },
      { id: "c", name: "Old", inside: "b" },
      { id: "a", name: "Work" },
      { id: "l", name: "Lost", inside: "gone" },
    ].map((one) => [one.id, one]),
  );
  expect(inOrder(folders, "en")).toEqual([
    ["l", "Lost"],
    ["a", "Work"],
    ["b", "Work / Plans"],
    ["c", "Work / Plans / Old"],
    ["z", "Work 2"],
  ]);
  const notes = ["a", "c", "z"].map((folder) => note({ title: folder, folder }));
  const titles = (folder) => find(notes, { folder, folders }).map(({ title }) => title);
  expect(titles("a").sort()).toEqual(["a", "c"]);
  expect(titles("b")).toEqual(["c"]);
  expect(titles(NOWHERE)).toEqual([]);

  const taken = (id, name) => [...namesakes(folders, { id, name }).keys()];
  expect(taken("x", "PLANS")).toEqual(["a"]);
  expect(taken("b", "Plans")).toEqual([]);
  expect(taken("x", "lost")).toEqual([""]); // It counts as being at the top.

  // Two in each other, as in a damaged profile, end nothing.
  folders.set("a", { id: "a", name: "Work", inside: "c" });
  expect(inOrder(folders, "en")).toHaveLength(5);
  expect(titles("a").sort()).toEqual(["a", "c"]);
});

test("folders whose names sort the same keep what is in them together", () => {
  const folders = new Map(
    [
      { id: "1", name: "Week 1" },
      { id: "2", name: "Week 01" },
      { id: "3", name: "B", inside: "1" },
      { id: "4", name: "A", inside: "2" },
    ].map((one) => [one.id, one]),
  );
  expect(inOrder(folders, "en").map(([id]) => id)).toEqual(["1", "3", "2", "4"]);
});

test("what is in a deleted folder goes to the top and can be told apart", () => {
  const folders = new Map(
    [
      { id: "w", name: "Work" },
      { id: "p", name: "Plans" },
      { id: "q", name: "Plans (2)" },
      { id: "in", name: "plans", inside: "w" },
      { id: "deep", name: "Old", inside: "in" },
    ].map((one) => [one.id, one]),
  );
  expect(withoutFolder(folders, "w")).toEqual([{ id: "in", name: "plans (3)" }]);
  expect([...folders.keys()].sort()).toEqual(["deep", "in", "p", "q"]);
  expect(folders.get("deep").inside).toBe("in");
});

test("links are found by the name that people write, in both directions", () => {
  expect(linksIn("[[A]] [[ a ]] [[]] [[x\ny]] [[B]]")).toEqual(["a", "B"]);
  const plan = note({ title: "Işık planı", created: 1 });
  const twin = note({ title: "ışık PLANI", created: 2 });
  const gone = note({ title: "Gone", deleted: 1, text: "[[Işık planı]]" });
  const one = note({ title: "One", text: "[[isik plani]] and [[Gone]] and [[One]]" });
  const notes = [twin, plan, gone, one];
  const { to, from } = links(one, notes);
  expect(to.map(({ name, note }) => [name, note?.id])).toEqual([
    ["isik plani", plan.id],
    ["Gone", undefined],
    ["One", one.id],
  ]);
  expect(from).toEqual([]);
  expect(links(plan, notes).from).toEqual([one]);
  expect(links(twin, notes).from).toEqual([]); // The link does not lead there.
});

test("lines to tick are found, and Enter goes on with them", () => {
  const text = "Shop\n- [ ] Milk\n  * [x] Bread \n- [ ]\n-[ ] no\nsee - [ ] no";
  expect(boxesIn(text)).toEqual([
    { at: text.indexOf("] Milk") - 1, done: false, title: "Milk" },
    { at: text.indexOf("] Bread") - 1, done: true, title: "Bread" },
  ]);
  /** `|` is the cursor. */
  const after = (make, marked) => {
    const at = marked.indexOf("|");
    const plain = marked.replace("|", "");
    const change = make(plain, at);
    return change && plain.slice(0, change.from) + change.put + plain.slice(change.to);
  };
  expect(after(nextBox, "- [x] Milk|")).toBe("- [x] Milk\n- [ ] ");
  expect(after(nextBox, "a\n  * [ ] Mi|lk\nb")).toBe("a\n  * [ ] Mi\n  * [ ] lk\nb");
  expect(after(nextBox, "- [ ] a\n- [ ] |\nb")).toBe("- [ ] a\n\nb");
  expect(after(nextBox, "Milk|")).toBeUndefined();
  expect(after(nextBox, "|- [ ] Milk")).toBeUndefined();
  expect(after(addBox, "|\nMilk")).toBe("- [ ] \nMilk");
  expect(addBox("a\nMilk", 4).cursor).toBe(10); // Still after "Mi".
  expect(addBox("- Milk", 0).cursor).toBe(6);
  expect(after(addBox, "|")).toBe("- [ ] ");
  expect(after(addBox, "a\nMi|lk\nb")).toBe("a\n- [ ] Milk\nb");
  expect(after(addBox, "  - Mi|lk")).toBe("  - [ ] Milk");
  expect(after(addBox, "- [ ] Mi|lk\nb")).toBe("- [ ] Milk\n- [ ] \nb");
});

test("links get a new name wherever they are, and nothing else does", () => {
  const text = "Işık [[Işık]] [[ isik ]] [[Işıklar]] $& [[IŞIK]]";
  expect(relink(text, "ışık", "A $& B")).toBe(
    "Işık [[A $& B]] [[A $& B]] [[Işıklar]] $& [[A $& B]]",
  );
  expect(["a", "a]b", "[[a]]", "", " "].map(canBeLinked)).toEqual([
    true,
    false,
    false,
    false,
    false,
  ]);
  const [one, gone] = [note({ text }), note({ text, deleted: 1 })];
  expect(linkingTo("isik", [one, gone, note({ text: "Işık" })])).toEqual([one]);
});
