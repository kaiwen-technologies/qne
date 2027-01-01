// Programs, workouts and what they add up to. Nothing here knows about the page.
import { count, monday, today, uncount } from "./days.js";
import { fold, forField, readNumber } from "./text.js";

/**
 * @typedef {{ reps: number, weight: number | null }} Done A set. Without a weight, null.
 *
 * @typedef {object} Program
 * @property {string} id
 * @property {string} name
 * @property {{ name: string, sets: number, reps: number, weight: number | null }[]} exercises
 * @property {number} created Milliseconds since 1970.
 * @property {number} changed
 *
 * @typedef {object} Workout
 * @property {string} id
 * @property {string | null} program The id of the program it followed, which may be gone.
 * @property {string} title
 * @property {string} date The day on which it began, `2027-01-31`.
 * @property {number} begun
 * @property {number} ended
 * @property {{ name: string, sets: Done[] }[]} exercises
 *
 * @typedef {{ reps: string, weight: string }} Typed What is in the fields, whatever that is.
 *
 * @typedef {object} Now The workout that goes on.
 * @property {string} id
 * @property {string | null} program
 * @property {string} title
 * @property {number} begun
 * @property {{ name: string, sets: (Typed & { done: boolean })[] }[]} exercises
 *
 * @typedef {object} Draft A program that is being written.
 * @property {string} name
 * @property {(Typed & { name: string, sets: string })[]} exercises
 */

export const PROGRAM = "program:";
export const WORKOUT = "workout:";
export const NOW = "now";

/** Exercises in a program or workout, and sets of an exercise. With more, what goes on might not fit
 * into one call of Qne. */
export const MOST = 30;
const LARGEST = 9999;

/** @param {Workout} workout */
export const workoutKey = ({ date, id }) => `${WORKOUT}${date}:${id}`;

/** @param {string} text
 * @param {number} most */
function whole(text, most) {
  const number = /^\d{1,4}$/.test(text.trim()) ? Number(text) : 0;
  return number > 0 && number <= most ? number : undefined;
}

/** What was typed for a set, or the field that is wrong.
 * @param {Typed} typed
 * @param {"en" | "tr"} language
 * @returns {Done | "reps" | "weight"} */
export function readSet({ reps, weight }, language) {
  const times = whole(reps, LARGEST);
  if (!times) return "reps";
  const number = weight.trim() ? readNumber(weight, language) : 0;
  if (number === null || number < 0 || number > LARGEST) return "weight";
  return { reps: times, weight: number || null };
}

/** A set as it stands in the fields.
 * @param {Done} set
 * @param {"en" | "tr"} language
 * @returns {Typed} */
export const typedSet = ({ reps, weight }, language) => ({
  reps: String(reps),
  weight: weight === null ? "" : forField(weight, language),
});

/** @param {Program | undefined} program
 * @param {"en" | "tr"} language
 * @returns {Draft} */
export const makeDraft = (program, language) => ({
  name: program?.name ?? "",
  exercises: program?.exercises.map((one) => ({
    name: one.name,
    sets: String(one.sets),
    ...typedSet(one, language),
  })) ?? [emptyExercise()],
});

export const emptyExercise = () => ({ name: "", sets: "3", reps: "10", weight: "" });

/** The program that was written, or what is wrong: a field, and of which exercise.
 * @param {Draft} draft
 * @param {"en" | "tr"} language
 * @param {{ id: string, created: number }} [before]
 * @returns {{ program: Program } | { wrong: "title" | "name" | "sets" | "reps" | "weight", at: number }} */
export function makeProgram(draft, language, before) {
  const name = draft.name.trim();
  if (!name) return { wrong: "title", at: -1 };
  const exercises = [];
  for (const [at, one] of draft.exercises.entries()) {
    if (!one.name.trim()) return { wrong: "name", at };
    const sets = whole(one.sets, MOST);
    if (!sets) return { wrong: "sets", at };
    const set = readSet(one, language);
    if (typeof set === "string") return { wrong: set, at };
    exercises.push({ name: one.name.trim(), sets, ...set });
  }
  const now = Date.now();
  return {
    program: {
      id: before?.id ?? crypto.randomUUID(),
      name,
      exercises,
      created: before?.created ?? now,
      changed: now,
    },
  };
}

/** The last one first.
 * @param {Workout[]} workouts */
export const inOrder = (workouts) => workouts.sort((a, b) => b.begun - a.begun);

/** The same exercise, however it is written.
 * @param {string} name */
export const same = (name) => fold(name).trim().replace(/\s+/g, " ");

/** The sets of an exercise the last time that it was done.
 * @param {Workout[]} workouts In order.
 * @param {string} name */
export function lastTime(workouts, name) {
  for (const { exercises } of workouts) {
    const sets = exercises
      .filter((one) => same(one.name) === same(name))
      .flatMap((one) => one.sets);
    if (sets.length) return sets;
  }
  return [];
}

/** @param {{ id: string | null, title: string }} of
 * @param {{ name: string, sets: Done[] }[]} exercises
 * @param {"en" | "tr"} language
 * @returns {Now} */
const begun = ({ id, title }, exercises, language) => ({
  id: crypto.randomUUID(),
  program: id,
  title,
  begun: Date.now(),
  exercises: exercises.map(({ name, sets }) => ({
    name,
    sets: sets.map((set) => ({ ...typedSet(set, language), done: false })),
  })),
});

/** A workout with a program. Each exercise begins with the numbers of the last time that it was done
 * in this program, unless the program was changed since.
 * @param {Program} program
 * @param {Workout[]} workouts In order.
 * @param {"en" | "tr"} language */
export function follow(program, workouts, language) {
  const before = workouts.filter(
    (one) => one.program === program.id && one.begun > program.changed,
  );
  const exercises = program.exercises.map(({ name, sets, reps, weight }, place) => {
    /** @param {{ name: string }} one */
    const isSame = (one) => same(one.name) === same(name);
    // One that is there twice, such as to warm up, is found again by its place among them.
    const all = program.exercises.filter(isSame).length;
    const at = program.exercises.slice(0, place).filter(isSame).length;
    const last = before
      .map((workout) => workout.exercises.filter(isSame))
      .find((found) => found.length === all)?.[at]?.sets;
    return {
      name,
      sets: Array.from(
        { length: sets },
        (_, set) => last?.[set] ?? last?.at(-1) ?? { reps, weight },
      ),
    };
  });
  return begun({ id: program.id, title: program.name }, exercises, language);
}

/** The same workout once more.
 * @param {Workout} workout
 * @param {"en" | "tr"} language */
export const again = ({ program, title, exercises }, language) =>
  begun({ id: program, title }, exercises, language);

/** A workout without a program.
 * @param {"en" | "tr"} language */
export const free = (language) => begun({ id: null, title: "" }, [], language);

/** What is kept of a workout: the sets that are ticked. Or the first of them that is wrong.
 * @param {Now} now
 * @param {"en" | "tr"} language
 * @returns {{ workout: Workout } | { wrong: "reps" | "weight", exercise: number, set: number }} */
export function finish(now, language) {
  const exercises = [];
  for (const [exercise, { name, sets }] of now.exercises.entries()) {
    const done = [];
    for (const [at, typed] of sets.entries()) {
      if (!typed.done) continue;
      const set = readSet(typed, language);
      if (typeof set === "string") return { wrong: set, exercise, set: at };
      done.push(set);
    }
    if (done.length) exercises.push({ name, sets: done });
  }
  const { id, program, title, begun } = now;
  const date = today(new Date(begun));
  return { workout: { id, program, title, date, begun, ended: Date.now(), exercises } };
}

/** How many sets there are, and how many of them are ticked.
 * @param {Now} now */
export function ticked({ exercises }) {
  const sets = exercises.flatMap((one) => one.sets);
  return { done: sets.filter(({ done }) => done).length, all: sets.length };
}

/** In whole minutes. Nothing if the clock was changed or somebody forgot to finish.
 * @param {Workout} workout */
export function minutes({ begun, ended }) {
  const length = Math.round((ended - begun) / 60_000);
  return length > 0 && length <= 12 * 60 ? length : undefined;
}

/** Each weight as often as it was lifted. Counted in hundredths, so that three times 0.1 are 0.3.
 * @param {Workout} workout */
export const lifted = ({ exercises }) =>
  exercises
    .flatMap(({ sets }) => sets)
    .reduce((all, { reps, weight }) => all + reps * Math.round((weight ?? 0) * 100), 0) / 100;

/** The heaviest set, and of those the longest.
 * @param {Done[]} sets */
export const best = (sets) =>
  sets.reduce((one, other) => {
    const more = (other.weight ?? 0) - (one.weight ?? 0) || other.reps - one.reps;
    return more > 0 ? other : one;
  });

/** Every exercise that was done, as it was written the last time. The last one first.
 * @param {Workout[]} workouts In order.
 * @returns {Map<string, string>} */
export function exercisesOf(workouts) {
  const names = new Map();
  for (const { name } of workouts.flatMap(({ exercises }) => exercises))
    if (!names.has(same(name))) names.set(same(name), name);
  return names;
}

/** The best set of an exercise in each workout that has it. The last one first.
 * @param {Workout[]} workouts In order.
 * @param {string} exercise As `same` gives it. */
export const progress = (workouts, exercise) =>
  workouts.flatMap((workout) => {
    const sets = workout.exercises
      .filter(({ name }) => same(name) === exercise)
      .flatMap((one) => one.sets);
    return sets.length ? [{ date: workout.date, set: best(sets) }] : [];
  });

/** The workouts of this week.
 * @param {Workout[]} workouts
 * @param {string} day */
export function thisWeek(workouts, day) {
  const first = uncount(monday(count(day)));
  return workouts.filter(({ date }) => date >= first && date <= day).length;
}
