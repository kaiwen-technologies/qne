import { today } from "./days.js";
import {
  again,
  best,
  emptyExercise,
  exercisesOf,
  finish,
  follow,
  free,
  inOrder,
  lastTime,
  lifted,
  MOST,
  makeDraft,
  makeProgram,
  minutes,
  NOW,
  PROGRAM,
  progress,
  readSet,
  thisWeek,
  ticked,
  typedSet,
  WORKOUT,
  workoutKey,
} from "./fitness.js";
import { ask, el, lengthen, problem, turns } from "./parts.js";
import { same } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./fitness.js").Done} Done */
/** @typedef {import("./fitness.js").Draft} Draft */
/** @typedef {import("./fitness.js").Now} Now */
/** @typedef {import("./fitness.js").Program} Program */
/** @typedef {import("./fitness.js").Workout} Workout */

/** Between two writes of what is being typed, because Qne lets a module call it ten times in two
 * seconds. */
const PAUSE = 220;
/** How many workouts the progress of an exercise shows. */
const NEWEST = 12;

let { language } = await qne.ready;
/** @type {Map<string, Program>} By their keys. */
const programs = new Map();
/** @type {Workout[]} The last one first. */
let workouts = [];
/** @type {Now | undefined} */
let now;
/** @typedef {{ id: string, of?: Program, draft: Draft }} Editing */
/** @type {Editing | undefined} The program that is being written. */
let editing;
/** The exercise of which the progress is shown, as `same` gives it. */
let chosen = "";
let day = today();
let loaded = false;

const t = () => TEXTS[language];
const inTurn = turns();

const heading = el("h1", { tabIndex: -1 });
const week = el("p", { className: "muted" });
const alert = el("p", { role: "alert" });
const said = el("p", { role: "status", className: "muted" });
/** Names that were used before, so that an exercise is written the same each time. */
const known = el("datalist", { id: "known" });
const place = el("section");
const exercise = el("select", {
  onchange: () => {
    chosen = exercise.value;
    showProgress();
  },
});
const exerciseName = el("span");
const progressTitle = el("h2");
const bestSet = el("p");
const newest = el("p", { className: "muted" });
const bars = el("ul", { className: "bars" });
const progressPlace = el(
  "section",
  {},
  progressTitle,
  el("label", {}, exerciseName, exercise),
  bestSet,
  newest,
  bars,
);
const historyTitle = el("h2");
const list = el("ul", { className: "history" });
const more = lengthen(list, showHistory);
const historyPlace = el("section", {}, historyTitle, list, more.button);
document.body.append(
  el("main", {}, heading, week, alert, said, place, progressPlace, historyPlace, known),
);

/** @param {number} number */
const written = (number) =>
  new Intl.NumberFormat(language, { maximumFractionDigits: 2 }).format(number);
/** @param {string} date */
const dated = (date) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeZone: "UTC" }).format(
    new Date(date),
  );
/** @param {Done} set */
const setText = ({ reps, weight }) =>
  t().times(reps, weight === null ? undefined : written(weight));
/** None of them is broken at the end of a line.
 * @param {Done[]} sets */
const setsText = (sets) => sets.map((set) => setText(set).replaceAll(" ", "\u00a0")).join(", ");
/** @param {{ title: string }} workout */
const titleOf = ({ title }) => title || t().unnamed;

/** The second click of a double click may be on what came there after the first.
 * @param {() => void} act
 * @returns {(event: MouseEvent) => void} */
const once = (act) => (event) => {
  if (event.detail <= 1) act();
};
/** @param {string} text
 * @param {() => void} act
 * @param {{ className?: string, of?: string }} [how] `of` is said to those who only hear it. */
const button = (text, act, { className = "quiet", of } = {}) =>
  el(
    "button",
    { type: "button", className, ariaLabel: of ? `${text}: ${of}` : null, onclick: once(act) },
    text,
  );

/**
 * Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 * @param {() => void} then Takes it over.
 */
const change = (make, then) =>
  inTurn(async () => {
    const changes = make();
    if (!changes) return false;
    alert.textContent = "";
    try {
      await qne.storage.write(changes);
    } catch (error) {
      alert.textContent = problem(error, language);
      return false;
    }
    then();
    show();
    // What could not be stored before may have room now.
    if (failed && now) keep();
    return true;
  });

/** The name of an exercise that is being added. */
let adding = "";
let queued = false;
/** Whether the alert is about what is being typed. */
let failed = false;
/** Stores the workout that goes on, always its last state. */
function keep() {
  if (queued) return;
  queued = true;
  inTurn(async () => {
    queued = false;
    if (!now) return;
    try {
      await qne.storage.write({ [NOW]: now });
      if (failed) alert.textContent = "";
      failed = false;
    } catch (error) {
      failed = true;
      alert.textContent = problem(error, language);
    }
    await new Promise((done) => setTimeout(done, PAUSE));
  });
}

/** @param {keyof typeof TEXTS.en.needs} why
 * @param {string} [selector] The field that is wrong. */
function refuse(why, selector) {
  failed = false;
  alert.textContent = t().needs[why];
  if (selector) focus(selector);
}

/** @param {string} selector */
const focus = (selector) =>
  /** @type {HTMLElement | null} */ (place.querySelector(selector))?.focus();

/** Draws the upper part again. Without a selector, what has the focus keeps it.
 * @param {string} [selector] */
function draw(selector) {
  const controls = "button, input";
  const active = /** @type {Element} */ (document.activeElement);
  const at = [...place.querySelectorAll(controls)].indexOf(active);
  place.replaceChildren(...(now ? drawNow(now) : editing ? drawDraft(editing) : drawPrograms()));
  if (selector) focus(selector);
  else if (at >= 0)
    /** @type {HTMLElement} */ (place.querySelectorAll(controls)[at] ?? heading).focus();
}

/* Programs */

/** @returns {Node[]} */
function drawPrograms() {
  const texts = t();
  const all = [...programs.values()].sort((a, b) => a.created - b.created);
  return [
    el("h2", {}, texts.programs),
    all.length
      ? el("ul", { className: "programs" }, ...all.map(drawProgram))
      : el("p", { className: "muted" }, texts.noPrograms),
    el(
      "div",
      { className: "row" },
      button(texts.newProgram, () => edit(), { className: "new" }),
      button(texts.free, () => begin(() => free(language))),
    ),
  ];
}

/** @param {Program} program */
function drawProgram(program) {
  const texts = t();
  const { name, exercises } = program;
  return el(
    "li",
    { className: "row", "data-id": program.id },
    el(
      "div",
      { className: "grow" },
      el("h3", {}, name),
      el("p", { className: "muted" }, exercises.map((one) => one.name).join(", ")),
    ),
    button(texts.start, () => begin(() => follow(program, workouts, language)), {
      className: "primary",
      of: name,
    }),
    button(texts.edit, () => edit(program), { className: "quiet edit", of: name }),
    button(texts.remove, () => removeProgram(program), { of: name }),
  );
}

/** @param {Program} [of] */
function edit(of) {
  editing = { id: of?.id ?? crypto.randomUUID(), of, draft: makeDraft(of, language) };
  alert.textContent = said.textContent = "";
  showHistory();
  draw(".title");
}

/** @param {Editing} what
 * @returns {Node[]} */
function drawDraft({ of, draft }) {
  const texts = t();
  const { exercises } = draft;
  const title = el("input", {
    type: "text",
    className: "title",
    maxLength: 80,
    value: draft.name,
    oninput: () => {
      draft.name = title.value;
    },
  });
  /** @param {number} at */
  const row = (at) => {
    const one = exercises[at] ?? emptyExercise();
    /** @type {(() => void)[]} Give the buttons their names, which have that of the exercise. */
    const tools = [];
    /** @param {"name" | "sets" | "reps" | "weight"} what
     * @param {string} label */
    const field = (what, label) => {
      const input = el("input", {
        type: "text",
        className: what,
        maxLength: what === "name" ? 80 : 7,
        value: one[what],
        oninput: () => {
          one[what] = input.value;
          for (const name of tools) name();
        },
      });
      if (what === "name") input.setAttribute("list", "known");
      else input.inputMode = what === "weight" ? "decimal" : "numeric";
      return el("label", { className: what === "name" ? "wide" : "" }, label, input);
    };
    /** @param {string} text
     * @param {() => void} act */
    const tool = (text, act) => {
      const tool = button(text, act, { of: one.name || texts.exercise });
      tools.push(() => {
        tool.ariaLabel = `${text}: ${one.name || texts.exercise}`;
      });
      return tool;
    };
    return el(
      "li",
      { className: "row fields", role: "group", "aria-label": `${texts.exercise} ${at + 1}` },
      field("name", texts.exercise),
      field("sets", texts.sets),
      field("reps", texts.reps),
      field("weight", texts.weight),
      at > 0 &&
        tool(texts.up, () => {
          exercises.splice(at - 1, 0, ...exercises.splice(at, 1));
          draw(`li:nth-child(${at}) .name`);
        }),
      exercises.length > 1 &&
        tool(texts.removeExercise, () => {
          exercises.splice(at, 1);
          draw(`li:nth-child(${Math.min(at + 1, exercises.length)}) .name`);
        }),
    );
  };
  return [
    el("h2", {}, of ? texts.editProgram : texts.newProgram),
    el("label", {}, texts.name, title),
    el("ul", { className: "draft" }, ...exercises.map((_, at) => row(at))),
    el(
      "div",
      { className: "row" },
      button(texts.addExercise, () => {
        if (exercises.length >= MOST) {
          alert.textContent = texts.full;
          return;
        }
        exercises.push(emptyExercise());
        draw("li:last-child .name");
      }),
      button(texts.save, save, { className: "primary" }),
      button(texts.cancel, leave),
    ),
  ];
}

async function save() {
  const what = editing;
  if (!what) return;
  const made = makeProgram(what.draft, language, {
    id: what.id,
    created: what.of?.created ?? Date.now(),
  });
  if ("wrong" in made) {
    const { wrong, at } = made;
    return refuse(wrong, wrong === "title" ? ".title" : `li:nth-child(${at + 1}) .${wrong}`);
  }
  const { program } = made;
  const before = JSON.stringify(what.draft);
  await change(
    () => (editing === what ? { [PROGRAM + program.id]: program } : undefined),
    () => {
      programs.set(PROGRAM + program.id, program);
      if (editing !== what) return;
      // What was typed meanwhile is not in it.
      if (JSON.stringify(what.draft) === before) leave(program.id);
      else what.of = program;
    },
  );
}

/** @param {string} [id] */
function leave(id = editing?.of?.id) {
  editing = undefined;
  alert.textContent = "";
  showHistory();
  draw(id ? `[data-id="${CSS.escape(id)}"] .edit` : ".new");
}

/** @param {Program} program */
async function removeProgram({ id, name }) {
  const { removeTitle: title, cancel, remove: confirm, removeProgram, removed } = t();
  if (!(await ask({ title, meaning: removeProgram(name), cancel, confirm }))) return;
  const gone = await change(
    () => ({ [PROGRAM + id]: undefined }),
    () => {
      programs.delete(PROGRAM + id);
      said.textContent = removed(name);
    },
  );
  if (gone) heading.focus();
}

/* The workout that goes on */

/** @param {() => Now} make */
async function begin(make) {
  /** @type {Now | undefined} */
  let made;
  const begun = await change(
    () => {
      if (now || editing) return;
      made = make();
      return { [NOW]: made };
    },
    () => {
      now = made;
      adding = "";
      said.textContent = "";
    },
  );
  if (begun) focus(now?.exercises.length ? ".reps" : ".add");
}

/** @param {Now} workout
 * @returns {Node[]} */
function drawNow(workout) {
  const texts = t();
  const { exercises } = workout;
  const time = new Intl.DateTimeFormat(language, { timeStyle: "short" }).format(workout.begun);
  const counted = el("span");
  const countAgain = () => {
    const { done, all } = ticked(workout);
    counted.textContent = all ? `, ${texts.ticked(done, all)}` : "";
  };
  countAgain();
  const name = el("input", {
    type: "text",
    className: "add",
    value: adding,
    oninput: () => {
      adding = name.value;
    },
    maxLength: 80,
    "aria-label": texts.exercise,
    onkeydown: (/** @type {KeyboardEvent} */ event) => {
      if (event.key === "Enter" && !event.isComposing) add();
    },
  });
  name.setAttribute("list", "known");
  name.placeholder = texts.exercise;
  const add = () => {
    if (!name.value.trim()) return refuse("name", ".add");
    if (exercises.length >= MOST) {
      alert.textContent = texts.full;
      return;
    }
    alert.textContent = "";
    const [last] = lastTime(workouts, name.value);
    const set = last ? typedSet(last, language) : { reps: "", weight: "" };
    adding = "";
    exercises.push({ name: name.value.trim(), sets: [{ ...set, done: false }] });
    keep();
    draw(".exercise:last-child .reps");
  };
  return [
    el("h2", {}, titleOf(workout)),
    el("p", { className: "muted" }, texts.begun(time), counted),
    exercises.length
      ? el(
          "ul",
          { className: "exercises" },
          ...exercises.map((_, at) => drawExercise(workout, at, countAgain)),
        )
      : el("p", {}, texts.emptyWorkout),
    el("div", { className: "row" }, name, button(texts.addExercise, add, { className: "" })),
    el(
      "div",
      { className: "row" },
      button(texts.finish, end, { className: "primary" }),
      button(texts.discard, discard),
    ),
  ];
}

/** @param {Now} workout
 * @param {number} at
 * @param {() => void} countAgain */
function drawExercise({ exercises }, at, countAgain) {
  const texts = t();
  const { name, sets } = exercises[at] ?? { name: "", sets: [] };
  const last = lastTime(workouts, name);
  const here = `.exercise:nth-child(${at + 1})`;
  return el(
    "li",
    { className: "exercise" },
    el("h3", {}, name),
    last.length > 0 && el("p", { className: "muted" }, texts.last(setsText(last))),
    el(
      "div",
      { className: "set muted", "aria-hidden": true },
      el("span", {}),
      el("span", {}, texts.reps),
      el("span", {}, texts.weight),
    ),
    ...sets.map((set, index) => {
      const row = `${here} [data-set="${index}"]`;
      /** @param {"reps" | "weight"} what */
      const field = (what) => {
        const input = el("input", {
          type: "text",
          className: what,
          maxLength: 7,
          inputMode: what === "reps" ? "numeric" : "decimal",
          value: set[what],
          "aria-label": texts[what],
          oninput: () => {
            set[what] = input.value;
            keep();
          },
          onkeydown: (/** @type {KeyboardEvent} */ event) => {
            if (event.key !== "Enter" || event.isComposing || event.repeat) return;
            if (!box.checked) box.click();
            if (box.checked) focus(`${here} [data-set="${index + 1}"] .reps`);
          },
        });
        return input;
      };
      const box = el("input", {
        type: "checkbox",
        checked: set.done,
        "aria-label": texts.done,
        onchange: () => {
          const read = readSet(set, language);
          if (box.checked && typeof read === "string") {
            box.checked = false;
            return refuse(read, `${row} .${read}`);
          }
          set.done = box.checked;
          alert.textContent = "";
          countAgain();
          keep();
        },
      });
      return el(
        "div",
        {
          className: "set",
          role: "group",
          "aria-label": texts.set(name, index + 1),
          "data-set": index,
        },
        el("span", { className: "muted", "aria-hidden": true }, String(index + 1)),
        field("reps"),
        field("weight"),
        el("label", {}, box),
      );
    }),
    el(
      "div",
      { className: "row" },
      button(
        texts.addSet,
        () => {
          if (sets.length >= MOST) {
            alert.textContent = texts.full;
            return;
          }
          const { reps, weight } = sets.at(-1) ?? { reps: "", weight: "" };
          sets.push({ reps, weight, done: false });
          keep();
          draw(`${here} [data-set="${sets.length - 1}"] .reps`);
        },
        { of: name },
      ),
      sets.length > 1 &&
        button(
          texts.removeSet,
          () => {
            sets.pop();
            keep();
            draw(`${here} [data-set="${sets.length - 1}"] .reps`);
          },
          { of: name },
        ),
      button(
        texts.removeExercise,
        async () => {
          const { dropTitle: title, dropMeaning, cancel, removeExercise: confirm } = t();
          const asks = { title, meaning: dropMeaning(name), cancel, confirm };
          if (sets.some(({ done }) => done) && !(await ask(asks))) return;
          exercises.splice(at, 1);
          keep();
          draw(".add");
        },
        { of: name },
      ),
    ),
  );
}

async function end() {
  const workout = now;
  if (!workout) return;
  const { done, all } = ticked(workout);
  if (!done) return refuse("ticked");
  const made = finish(workout, language);
  if ("wrong" in made) {
    const { wrong, exercise, set } = made;
    return refuse(wrong, `.exercise:nth-child(${exercise + 1}) [data-set="${set}"] .${wrong}`);
  }
  const { openTitle: title, openSets, cancel, finish: confirm } = t();
  if (done < all && !(await ask({ title, meaning: openSets(all - done), cancel, confirm }))) return;
  const finished = await change(
    // In one write, so that it is never there twice and never lost.
    () =>
      now === workout ? { [workoutKey(made.workout)]: made.workout, [NOW]: undefined } : undefined,
    () => {
      workouts = inOrder([made.workout, ...workouts]);
      now = undefined;
      chosen = same(made.workout.exercises[0]?.name ?? "");
      said.textContent = t().finished(titleOf(workout));
    },
  );
  if (finished) heading.focus();
}

async function discard() {
  const workout = now;
  const { discardTitle: title, discardMeaning: meaning, cancel, discard: confirm } = t();
  if (!(await ask({ title, meaning, cancel, confirm }))) return;
  const gone = await change(
    () => (now === workout ? { [NOW]: undefined } : undefined),
    () => {
      now = undefined;
    },
  );
  if (gone) heading.focus();
}

/* What was done */

function showProgress() {
  const texts = t();
  const names = exercisesOf(workouts);
  progressPlace.hidden = !names.size;
  const all = new Map(names);
  for (const { name } of [...programs.values()].flatMap(({ exercises }) => exercises))
    if (!all.has(same(name))) all.set(same(name), name);
  known.replaceChildren(...[...all.values()].map((value) => el("option", { value })));
  if (!names.size) return;
  if (!names.has(chosen)) chosen = names.keys().next().value ?? "";
  exercise.replaceChildren(...[...names].map(([value, name]) => el("option", { value }, name)));
  exercise.value = chosen;
  progressTitle.textContent = texts.progress;
  exerciseName.textContent = texts.exercise;
  const sets = progress(workouts, chosen);
  const top = best(sets.map(({ set }) => set));
  const since = sets.findLast(({ set }) => set.weight === top.weight && set.reps === top.reps);
  bestSet.textContent = texts.best(setText(top), dated(since?.date ?? ""));
  const last = sets.slice(0, NEWEST);
  newest.textContent = texts.newest(last.length);
  /** @param {Done} set */
  const size = ({ reps, weight }) => (top.weight ? (weight ?? 0) : reps);
  const most = Math.max(...last.map(({ set }) => size(set)));
  bars.replaceChildren(
    ...last.map(({ date, set }) => {
      const bar = el("i");
      bar.style.width = `${most ? (size(set) / most) * 100 : 0}%`;
      return el(
        "li",
        {},
        el("span", { className: "muted" }, dated(date)),
        el("span", {}, setText(set)),
        el("div", { className: "bar", "aria-hidden": true }, bar),
      );
    }),
  );
}

function showHistory() {
  const texts = t();
  historyTitle.textContent = texts.history;
  more.button.textContent = texts.more;
  more.button.hidden = workouts.length <= more.limit();
  const open = new Set(
    [...list.querySelectorAll("details[open]")].map((one) => one.getAttribute("data-id")),
  );
  list.replaceChildren(
    ...workouts.slice(0, more.limit()).map((workout) => {
      const { id, date, exercises } = workout;
      const title = titleOf(workout);
      const length = minutes(workout);
      const weight = lifted(workout);
      const about = [
        dated(date),
        length && texts.minutes(length),
        texts.setCount(exercises.reduce((all, { sets }) => all + sets.length, 0)),
        weight > 0 && texts.lifted(written(weight)),
      ];
      const of = `${title}, ${dated(date)}`;
      return el(
        "li",
        {},
        el(
          "details",
          { open: open.has(id), "data-id": id },
          el(
            "summary",
            {},
            title,
            el("span", { className: "muted" }, about.filter(Boolean).join(", ")),
          ),
          el(
            "ul",
            {},
            ...exercises.map(({ name, sets }) => el("li", {}, `${name}: ${setsText(sets)}`)),
          ),
          el(
            "div",
            { className: "row" },
            !now &&
              !editing &&
              button(texts.again, () => begin(() => again(workout, language)), { of }),
            button(texts.remove, () => removeWorkout(workout), { of }),
          ),
        ),
      );
    }),
  );
  if (!workouts.length) list.append(el("li", { className: "muted" }, texts.noHistory));
}

/** @param {Workout} workout */
async function removeWorkout(workout) {
  const { removeTitle: title, cancel, remove: confirm, removeWorkout, removed } = t();
  const name = titleOf(workout);
  const meaning = removeWorkout(name, dated(workout.date));
  if (!(await ask({ title, meaning, cancel, confirm }))) return;
  const gone = await change(
    () => ({ [workoutKey(workout)]: undefined }),
    () => {
      workouts = workouts.filter((one) => one !== workout);
      said.textContent = removed(name);
    },
  );
  if (gone) heading.focus();
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  progressPlace.hidden = historyPlace.hidden = !loaded;
  if (!loaded) return;
  week.textContent = texts.week(thisWeek(workouts, day));
  showProgress();
  showHistory();
  draw();
}

qne.onContext((context) => {
  ({ language } = context);
  show();
});
// Another day may have begun.
setInterval(() => {
  if (day === today()) return;
  day = today();
  if (loaded) week.textContent = t().week(thisWeek(workouts, day));
}, 30_000);

show();
try {
  for await (const [key, value] of qne.storage.entries()) {
    if (key === NOW) now = /** @type {any} */ (value);
    else if (key.startsWith(PROGRAM)) programs.set(key, /** @type {any} */ (value));
    else if (key.startsWith(WORKOUT)) workouts.push(/** @type {any} */ (value));
  }
  inOrder(workouts);
  loaded = true;
  show();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
