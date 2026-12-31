import { expect, test } from "vitest";
import { begin, clock, goOn, kept, left, MINUTE, pause, rest } from "../focus/ui/focus.js";

const AT = new Date(2027, 0, 31, 23, 50).getTime();

test("time passes by the clock, but not in a pause", () => {
  const now = begin("focus", 25, " Report ", AT);
  expect(now.what).toBe("Report");
  expect(left(now, AT + 10 * MINUTE)).toBe(15 * MINUTE);
  const paused = pause(now, AT + 10 * MINUTE);
  expect(left(paused, AT + 60 * MINUTE)).toBe(15 * MINUTE);
  const again = goOn(paused, AT + 60 * MINUTE);
  expect(left(again, AT + 70 * MINUTE)).toBe(5 * MINUTE);
  expect(left(again, AT + 700 * MINUTE)).toBe(0);
  // A clock that was set back.
  expect(left(again, AT)).toBe(15 * MINUTE);
});

test("whole minutes of work are kept on the day on which they began", () => {
  const now = begin("focus", 25, "Report", AT);
  expect(kept(now, AT + MINUTE - 1)).toEqual({});
  const key = `session:2027-01-31:${now.id}`;
  expect(kept(now, AT + 12.5 * MINUTE)).toEqual({
    [key]: { what: "Report", begun: AT, minutes: 12 },
  });
  expect(kept(now, AT + 90 * MINUTE)[key].minutes).toBe(25);
  expect(kept(begin("long", 15, "", AT), AT + 90 * MINUTE)).toEqual({});
});

test("every fourth break is long", () => {
  expect([0, 1, 2, 3, 4, 5, 8].map(rest)).toEqual([
    ...["short", "short", "short", "short", "long", "short", "long"],
  ]);
});

test("the clock shows zero only at the end", () => {
  expect([25 * MINUTE, 61_000, 59_001, 1, 0].map(clock)).toEqual([
    ...["25:00", "1:01", "1:00", "0:01", "0:00"],
  ]);
});
