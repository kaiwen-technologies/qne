import { expect, test } from "vitest";
import {
  again,
  best,
  exercisesOf,
  finish,
  follow,
  lastTime,
  lifted,
  makeDraft,
  makeProgram,
  minutes,
  progress,
  readSet,
  thisWeek,
} from "../fitness/ui/fitness.js";

const set = (reps, weight = null) => ({ reps, weight });
const workout = (date, exercises, more = {}) => ({
  id: date,
  program: null,
  title: "",
  date,
  begun: Date.parse(date),
  ended: Date.parse(date) + 45 * 60_000,
  exercises: Object.entries(exercises).map(([name, sets]) => ({ name, sets })),
  ...more,
});

test("a set is read as people write it", () => {
  expect(readSet({ reps: " 8 ", weight: "42,5" }, "tr")).toEqual(set(8, 42.5));
  expect(readSet({ reps: "8", weight: "1.000" }, "tr")).toEqual(set(8, 1000));
  expect(readSet({ reps: "8", weight: "" }, "en")).toEqual(set(8));
  expect(readSet({ reps: "8", weight: "0" }, "en")).toEqual(set(8));
  for (const reps of ["", "0", "-1", "1.5", "10000", "x"])
    expect(readSet({ reps, weight: "" }, "en")).toBe("reps");
  for (const weight of ["-1", "10000", "x"])
    expect(readSet({ reps: "1", weight }, "en")).toBe("weight");
});

test("a program is only made of what is complete", () => {
  const draft = makeDraft(undefined, "en");
  expect(makeProgram(draft, "en")).toEqual({ wrong: "title", at: -1 });
  draft.name = " Push ";
  expect(makeProgram(draft, "en")).toEqual({ wrong: "name", at: 0 });
  Object.assign(draft.exercises[0], { name: "Bench", sets: "31" });
  expect(makeProgram(draft, "en")).toEqual({ wrong: "sets", at: 0 });
  Object.assign(draft.exercises[0], { sets: "4", weight: "40" });
  const { program } = makeProgram(draft, "en");
  expect(program).toMatchObject({
    name: "Push",
    exercises: [{ name: "Bench", sets: 4, reps: 10, weight: 40 }],
  });
  const next = makeProgram(makeDraft(program, "tr"), "tr", program).program;
  expect(next).toMatchObject({ id: program.id, created: program.created });
  expect(next.exercises).toEqual(program.exercises);
});

test("a program begins with the numbers of the last time, unless it was changed since", () => {
  const program = {
    id: "p",
    name: "Push",
    exercises: [
      { name: "Bench", sets: 3, reps: 10, weight: 40 },
      { name: "Dips", sets: 1, reps: 5, weight: null },
    ],
    created: 0,
    changed: Date.parse("2027-01-02"),
  };
  const sets = (workouts) =>
    follow(program, workouts, "tr").exercises.map((one) =>
      one.sets.map(({ reps, weight }) => `${reps}x${weight}`),
    );
  const mine = { program: "p" };
  const late = workout("2027-01-05", { BENCH: [set(8, 42.5), set(7, 42.5)] }, mine);
  const early = workout("2027-01-01", { Bench: [set(1, 1)] }, mine);
  const other = workout("2027-01-06", { Bench: [set(5, 100)] });
  expect(sets([other, late, early])).toEqual([["8x42,5", "7x42,5", "7x42,5"], ["5x"]]);
  expect(sets([other, early])).toEqual([["10x40", "10x40", "10x40"], ["5x"]]);
  // One that was left out the last time begins as the time before.
  const dips = workout("2027-01-04", { Dips: [set(12)] }, mine);
  expect(sets([late, dips])[1]).toEqual(["12x"]);
  expect(lastTime([other, late], "bench")).toEqual([set(5, 100)]);
});

test("an exercise that is in a program twice begins at its own place", () => {
  const exercises = [
    { name: "Bench", sets: 1, reps: 10, weight: 20 },
    { name: "Bench", sets: 2, reps: 5, weight: 80 },
  ];
  const program = { id: "p", name: "", exercises, created: 0, changed: 0 };
  const last = workout("2027-01-05", {}, { program: "p" });
  last.exercises = [
    { name: "Bench", sets: [set(10, 25)] },
    { name: "Bench", sets: [set(5, 85)] },
  ];
  const sets = (workouts) =>
    follow(program, workouts, "en").exercises.map((one) => one.sets.map(({ weight }) => weight));
  expect(sets([last])).toEqual([["25"], ["85", "85"]]);
  // Which of the two was left out is not known.
  last.exercises.shift();
  expect(sets([last])).toEqual([["20"], ["80", "80"]]);
});

test("only the sets that are ticked are kept", () => {
  const now = again(
    workout("2027-01-05", { Bench: [set(8, 40), set(8, 40)], Dips: [set(5)] }),
    "en",
  );
  expect(now.exercises[0].sets.every(({ done }) => !done)).toBe(true);
  now.exercises[0].sets[1] = { reps: "6", weight: "45", done: true };
  expect(finish(now, "en").workout.exercises).toEqual([{ name: "Bench", sets: [set(6, 45)] }]);
  now.exercises[1].sets[0] = { reps: "", weight: "", done: true };
  expect(finish(now, "en")).toEqual({ wrong: "reps", exercise: 1, set: 0 });
});

test("the best set is the heaviest, and of those the longest", () => {
  expect(best([set(10, 40), set(5, 50), set(6, 50), set(20)])).toEqual(set(6, 50));
  expect(best([set(10), set(12)])).toEqual(set(12));
});

test("progress finds an exercise however it was written", () => {
  const workouts = [
    workout("2027-01-05", { "bench  press": [set(5, 50)] }),
    workout("2027-01-03", { Squat: [set(5, 80)] }),
    workout("2027-01-01", { "Bench Press": [set(8, 40), set(8, 45)] }),
  ];
  expect([...exercisesOf(workouts).values()]).toEqual(["bench  press", "Squat"]);
  expect(progress(workouts, "bench press")).toEqual([
    { date: "2027-01-05", set: set(5, 50) },
    { date: "2027-01-01", set: set(8, 45) },
  ]);
  expect(thisWeek(workouts, "2027-01-05")).toBe(1); // A Tuesday.
});

test("what was lifted, and for how long", () => {
  expect(lifted(workout("2027-01-05", { Curl: [set(3, 0.1), set(9)] }))).toBe(0.3);
  const one = workout("2027-01-05", {});
  expect(minutes(one)).toBe(45);
  expect(minutes({ ...one, ended: one.begun - 1 })).toBeUndefined();
  expect(minutes({ ...one, ended: one.begun + 20 * 3_600_000 })).toBeUndefined();
});
