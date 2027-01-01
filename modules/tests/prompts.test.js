import { expect, test } from "vitest";
import { fieldsOf, fill, VERSIONS, written } from "../prompts/ui/prompts.js";

const words = (text, title = "T") => ({ title, text, tags: [] });

test("a field is there once, however its name is written", () => {
  const fields = fieldsOf("{{Topic}} and {{ topic }}, {{İŞ}} {{iş}} {{}} {{ }} {x} {{a\nb}}");
  expect([...fields.values()]).toEqual(["Topic", "İŞ"]);
  expect(fieldsOf("{{on}} {{ön}} {{acı}} {{açı}}").size).toBe(4);
});

test("only the fields change, and what is written into them stays as it is", () => {
  const text = "{{a}} {{ A }} {{b}} {{constructor}}";
  const values = new Map([["a", "$& {{b}} $1"]]);
  expect(fill(text, values)).toBe("$& {{b}} $1 $& {{b}} $1 {{b}} {{constructor}}");
  values.set("a", "");
  expect(fill(text, values)).toBe(text);
});

test("what a prompt was is kept, up to a number of versions", () => {
  let one = written(undefined, words("0"), "x", 1000)[0]["prompt:x"];
  const kept = new Map();
  for (let n = 1; n <= VERSIONS + 5; n++) {
    // The clock stands still, or was set back.
    const changes = Object.assign({}, ...written(one, words(String(n)), "x", 1000 - n));
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined) expect(kept.delete(key)).toBe(true);
      else if (key.startsWith("old:")) kept.set(key, value);
    }
    one = changes["prompt:x"];
  }
  expect(kept.size).toBe(VERSIONS);
  expect([...kept.keys()]).toEqual(one.versions.map((at) => `old:x:${at}`));
  expect(kept.get(`old:x:${one.versions.at(-1)}`).text).toBe(String(VERSIONS + 4));
  expect(written(one, words(one.text), "x")).toEqual([]);
});
