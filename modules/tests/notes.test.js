import { expect, test, vi } from "vitest";
import { find, nameOf, newNote, readTags, Saver } from "../notes/ui/store.js";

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
    storage: { set: (_, value) => wait(value.text), remove: (key) => wait(key) },
    written,
    answer: (error) => (error ? answer.reject(error) : answer.resolve()),
  };
}

test("the last state is always written, and never two at once", async () => {
  const { storage, written, answer } = slow();
  const states = [];
  const saver = new Saver(storage, (state) => states.push(state));
  const one = note({ text: "a" });
  saver.save(one);
  saver.save({ ...one, text: "ab" });
  saver.save({ ...one, text: "abc" });
  expect(written).toEqual(["a"]);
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
  saver.save(note({ text: "a" }));
  answer({ code: "full" });
  await vi.waitFor(() => expect(states.at(-1)).toEqual({ error: { code: "full" } }));
  saver.retry();
  expect(written).toEqual(["a", "a"]);
  answer();
  await vi.waitFor(() => expect(states.at(-1)).toBe("saved"));
  // Nothing is left.
  saver.retry();
  expect(written).toHaveLength(2);
});
