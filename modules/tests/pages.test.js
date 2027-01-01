import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { today } from "../shared/ui/days.js";

let stored;
let reminders;
let refuse;
let say;

beforeEach(() => {
  vi.resetModules();
  document.body.replaceChildren();
  stored = new Map();
  reminders = new Map();
  refuse = undefined;
  const change = (key, value) => {
    if (refuse) throw Object.assign(new Error(), { code: refuse });
    // As `module-data` has it.
    if (!/^[A-Za-z0-9._:/-]{1,200}$/.test(key)) throw new Error(`not a key: ${key}`);
    if (value === undefined) stored.delete(key);
    else stored.set(key, structuredClone(value));
  };
  vi.stubGlobal("CSS", { escape: String });
  Element.prototype.scrollIntoView = () => {}; // jsdom has no layout.
  HTMLDialogElement.prototype.showModal ??= function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close ??= function () {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  };
  const context = { language: "en", theme: "light" };
  vi.stubGlobal("qne", {
    ready: Promise.resolve(context),
    onContext: (listener) => {
      say = listener;
    },
    storage: {
      get: async (key) => structuredClone(stored.get(key)),
      set: async (key, value) => change(key, value),
      remove: async (key) => change(key, undefined),
      write: async (changes) => {
        await undefined;
        // As `module_host.js` has it: each value is a text, and all of them are in another one.
        const all = Object.entries(changes).map(([key, value]) => [key, JSON.stringify(value)]);
        if (JSON.stringify(all).length > 65_000)
          throw Object.assign(new Error(), { code: "too-long" });
        for (const [key, value] of Object.entries(changes)) change(key, value);
      },
      async *entries(prefix = "") {
        for (const key of [...stored.keys()].sort())
          if (key.startsWith(prefix)) yield [key, structuredClone(stored.get(key))];
      },
    },
    notifications: {
      show: async ({ key, at, title }) => {
        if ([...title].length > 100) throw Object.assign(new Error(), { code: "invalid" });
        reminders.set(key, { at, title });
      },
      cancel: async (key) => void reminders.delete(key),
    },
  });
});
afterEach(() => vi.unstubAllGlobals());

const buttons = () =>
  [...document.querySelectorAll("button")].filter((b) => !b.closest("[hidden]"));
const press = (name) => {
  const button = buttons().find((b) => (b.ariaLabel ?? b.textContent) === name);
  if (!button) throw new Error(`no button ${name}: ${buttons().map((b) => b.textContent)}`);
  button.click();
};
const type = (selector, value) => {
  const field = document.querySelector(selector);
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
};
const alert = () => document.querySelector("[role=alert]").textContent;
const first = (prefix) => [...stored].find(([key]) => key.startsWith(prefix))?.[1];

test("a note is kept while it is written, and found again", async () => {
  await import("../notes/ui/main.js");
  press("New note");
  expect(stored.size).toBe(0); // Nothing was written yet.
  type("#title", "Shopping");
  type("#text", "<img src=x onerror=alert(1)>");
  type("#tags", "home, #food");
  await vi.waitFor(() =>
    expect(first("note:")).toMatchObject({ title: "Shopping", tags: ["home", "food"] }),
  );
  expect(document.querySelector("img")).toBeNull();
  press("Pin");
  await vi.waitFor(() => expect(first("note:").pinned).toBe(true));

  press("Move to trash");
  await vi.waitFor(() => expect(first("note:").deleted).toBeTypeOf("number"));
  expect(document.querySelectorAll(".note")).toHaveLength(0);
  press("Trash");
  document.querySelector(".note").click();
  expect(document.querySelector("#text").readOnly).toBe(true);
  press("Delete for good");
  const dialog = document.querySelector("dialog");
  expect(dialog.textContent).toContain("cannot be brought back");
  [...dialog.querySelectorAll("button")].at(-1).click();
  await vi.waitFor(() => expect(stored.size).toBe(0));
});

test("a note that cannot be saved says so and can be tried again", async () => {
  await import("../notes/ui/main.js");
  press("New note");
  refuse = "full";
  type("#text", "important");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(document.querySelector("#text").value).toBe("important");
  refuse = undefined;
  press("Try again");
  await vi.waitFor(() => expect(first("note:").text).toBe("important"));
  await vi.waitFor(() => expect(alert()).toBe(""));
});

test("notes that cannot be read are not written over", async () => {
  qne.storage.entries = () => {
    throw new Error();
  };
  await import("../notes/ui/main.js");
  expect(alert()).toContain("could not be read");
  expect(buttons().map((b) => b.textContent)).not.toContain("New note");
});

test("a task is added, reminds, repeats, and can be brought back", async () => {
  await import("../tasks/ui/main.js");
  press("Add");
  expect(alert()).toBe("Write what you have to do.");
  type("input.title", "Water the plants");
  type("select", "weekly");
  press("Add");
  expect(alert()).toBe("A time or a repetition needs a date.");
  type("[type=date]", "2099-01-05");
  type("[type=time]", "09:30");
  press("Add");
  await vi.waitFor(() => expect(reminders.size).toBe(1));
  const [id] = [...reminders.keys()];
  const at = (day) => new Date(`2099-01-${day}T09:30`).getTime();
  expect(reminders.get(id)).toEqual({ at: at("05"), title: "Water the plants" });
  // Nothing is left to be told.
  await vi.waitFor(() => expect(first("tell:")).toBeUndefined());

  document.querySelector("li [type=checkbox]").click();
  await vi.waitFor(() => expect(reminders.get(id).at).toBe(at("12")));
  expect(first("done:")).toMatchObject({ date: "2099-01-05" });
  expect(document.querySelector("[role=status]").textContent).toContain("Jan 12, 2099");
  press("Undo");
  await vi.waitFor(() => expect(reminders.get(id).at).toBe(at("05")));
  expect(first("done:")).toBeUndefined();

  press("Delete: Water the plants");
  await vi.waitFor(() => expect(reminders.size).toBe(0));
  expect(first("task:")).toBeUndefined();
  press("Undo");
  await vi.waitFor(() => expect(reminders.size).toBe(1));
  expect(first("task:").title).toBe("Water the plants");
});

test("a task waits for another one until that is done, also after undo", async () => {
  const plain = { date: null, time: null, repeat: null, day: null, done: null };
  stored.set("task:a", { ...plain, id: "a", title: "Buy paint", created: 2 });
  stored.set("task:b", { ...plain, id: "b", title: "Paint the wall", created: 1 });
  await import("../tasks/ui/main.js");
  const names = () => [...document.querySelectorAll("li[data-id]")].map((one) => one.dataset.id);
  const wall = () => document.querySelector("[data-id=b]").textContent;
  expect(names()).toEqual(["b", "a"]);
  press("Edit: Paint the wall");
  const field = document.querySelector("li .first");
  expect([...field.options].map((one) => one.textContent)).toEqual([
    "Waits for no other task",
    "After “Buy paint”",
  ]);
  type("li .first", "a");
  press("Save");
  await vi.waitFor(() => expect(names()).toEqual(["a", "b"]));
  expect(wall()).toContain("After “Buy paint”");
  press("Edit: Buy paint");
  expect(document.querySelector("li .first")).toBeNull(); // It would be a circle.
  press("Cancel");

  document.querySelector("[data-id=a] [type=checkbox]").click();
  const said = () => document.querySelector(".said [role=status]").textContent;
  await vi.waitFor(() => expect(said()).toBe("Done: Buy paint. “Paint the wall” no longer waits."));
  expect(wall()).not.toContain("After");
  press("Undo");
  await vi.waitFor(() => expect(wall()).toContain("After “Buy paint”"));

  // One that is gone for a moment is not forgotten by the open fields.
  press("Delete: Buy paint");
  await vi.waitFor(() => expect(names()).toEqual(["b"]));
  press("Edit: Paint the wall");
  press("Undo");
  await vi.waitFor(() => expect(names()).toContain("a"));
  type("li .title", "Paint");
  press("Save");
  await vi.waitFor(() => expect(stored.get("task:b").title).toBe("Paint"));
  await vi.waitFor(() => expect(wall()).toContain("After “Buy paint”"));
});

test("the tasks that can come first are in order, and those of one name have their day", async () => {
  const plain = { time: null, repeat: null, day: null, done: null, created: 1 };
  const one = (id, title, date, after) =>
    stored.set(`task:${id}`, { ...plain, id, title, date, ...(after && { after }) });
  one("a", "Shop", "2099-01-05");
  one("b", "Shop", "2099-01-02");
  one("c", "Cook", "2099-01-03");
  one("d", "Eat", "2099-01-04", { task: "c", since: 0 });
  one("e", "Wash up", "2099-01-04", { task: "c", since: 0 });
  await import("../tasks/ui/main.js");
  press("Edit: Cook");
  expect([...document.querySelector("li .first").options].map((o) => o.textContent)).toEqual([
    "Waits for no other task",
    "After “Shop”, Jan 2, 2099",
    "After “Shop”, Jan 5, 2099",
  ]);
  press("Cancel");
  document.querySelector("[data-id=c] [type=checkbox]").click();
  const said = document.querySelector(".said [role=status]");
  await vi.waitFor(() => expect(said.textContent).toBe("Done: Cook. 2 tasks no longer wait."));
});

test("a task that was done too early is not said to be free", async () => {
  const weekly = { time: null, repeat: "weekly", done: null, created: 1 };
  stored.set("task:a", { ...weekly, id: "a", title: "Wash", date: "2099-01-04", day: 4 });
  const after = { task: "a", since: 0 };
  stored.set("task:b", { ...weekly, id: "b", title: "Iron", date: "2099-01-05", day: 5, after });
  await import("../tasks/ui/main.js");
  const said = () => document.querySelector(".said [role=status]").textContent;
  const finish = async (id, words) => {
    document.querySelector(`[data-id=${id}] [type=checkbox]`).click();
    await vi.waitFor(() => expect(said()).toBe(words));
  };
  await finish("b", "Done: Iron. The next time is Jan 12, 2099.");
  await finish("a", "Done: Wash. The next time is Jan 11, 2099.");
  await finish("a", "Done: Wash. The next time is Jan 18, 2099. “Iron” no longer waits.");
});

test("a change that cannot be stored is not shown as done", async () => {
  await import("../tasks/ui/main.js");
  type("input.title", "Call");
  press("Add");
  await vi.waitFor(() => expect(document.querySelectorAll("li")).toHaveLength(1));
  refuse = "unavailable";
  document.querySelector("li [type=checkbox]").click();
  await vi.waitFor(() => expect(alert()).toContain("no profile"));
  expect(document.querySelector("li [type=checkbox]").checked).toBe(false);
  // The text of a change stays too.
  press("Edit: Call");
  type("li .title", "Call them");
  qne.storage.write = async () => {
    throw Object.assign(new Error(), { code: "full" });
  };
  press("Save");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(document.querySelector("li .title").value).toBe("Call them");
});

const LATER = {
  id: "one",
  title: "Later",
  date: "2099-01-05",
  time: "09:30",
  repeat: "daily",
  day: 5,
  created: 1,
  done: null,
};

test("what Qne was not told before the module closed is told at the next start", async () => {
  stored.set("task:one", LATER);
  stored.set("tell:one", true);
  // This one was deleted.
  stored.set("tell:gone", true);
  reminders.set("gone", {});
  await import("../tasks/ui/main.js");
  await vi.waitFor(() => expect([...reminders.keys()]).toEqual(["one"]));
  await vi.waitFor(() => expect(first("tell:")).toBeUndefined());
});

test("a task that is deleted while Qne is told of it stays deleted", async () => {
  stored.set("task:one", LATER);
  stored.set("tell:one", true);
  const { show } = qne.notifications;
  let go;
  qne.notifications.show = async (what) => {
    await new Promise((resolve) => {
      go = resolve;
    });
    await show(what);
  };
  await import("../tasks/ui/main.js");
  await vi.waitFor(() => expect(go).toBeTypeOf("function"));
  press("Delete: Later");
  go();
  await vi.waitFor(() => expect(first("task:")).toBeUndefined());
  await vi.waitFor(() => expect(stored.size + reminders.size).toBe(0));
});

test("two clicks finish a task only once, and the focus goes on", async () => {
  stored.set("task:one", { ...LATER, repeat: null });
  await import("../tasks/ui/main.js");
  const box = document.querySelector("li [type=checkbox]");
  box.focus();
  box.click();
  box.click();
  await vi.waitFor(() => expect(document.activeElement.textContent).toBe("Undo"));
  press("Undo");
  await vi.waitFor(() => expect(first("task:").done).toBeNull());
});

test("a long title is shortened for the reminder only", async () => {
  await import("../tasks/ui/main.js");
  type("input.title", "ş".repeat(300));
  type("[type=date]", "2099-01-05");
  type("[type=time]", "09:30");
  press("Add");
  await vi.waitFor(() => expect(reminders.size).toBe(1));
  expect([...[...reminders.values()][0].title]).toHaveLength(100);
  expect(first("task:").title).toHaveLength(300);
  expect(alert()).toBe("");
});

test("tasks that cannot be read are not written over", async () => {
  qne.storage.entries = () => {
    throw new Error();
  };
  await import("../tasks/ui/main.js");
  say({ language: "tr", theme: "dark" });
  expect(alert()).toContain("could not be read");
  expect(buttons()).toHaveLength(0);
});

test("tasks say how long they take, alone and together", async () => {
  const task = { date: null, time: null, repeat: null, day: null, done: null };
  stored.set("task:old", { ...task, id: "old", title: "Old", created: 1 });
  await import("../tasks/ui/main.js");
  const someday = () => document.querySelector("h2").textContent.replaceAll("\u00a0", " ");
  expect(someday()).toBe("Without a date");
  for (const [title, minutes] of [
    ["Call", "30"],
    ["Write", "90"],
  ]) {
    type("input.title", title);
    type(".minutes", minutes);
    press("Add");
    await vi.waitFor(() => expect(document.querySelector("section").textContent).toContain(title));
  }
  expect(document.querySelector(".minutes").value).toBe("");
  expect(someday()).toBe("Without a date at least 2 hr");
  expect(document.querySelector("section").textContent).toContain("1 hr 30 min");
  say({ language: "tr", theme: "dark" });
  expect(someday()).toMatch(/^Tarihsiz en az 2 sa\.?$/);
  say({ language: "en", theme: "dark" });
  press("Edit: Write");
  expect(document.querySelector("li .minutes").value).toBe("90");
  type("li .minutes", "");
  press("Save");
  await vi.waitFor(() => expect(someday()).toBe("Without a date at least 30 min"));
  press("Delete: Old");
  press("Delete: Write");
  await vi.waitFor(() => expect(someday()).toBe("Without a date about 30 min"));
});

test("a duration in the title of a new task is offered", async () => {
  await import("../tasks/ui/main.js");
  type("input.title", "Write report 30 min");
  const offer = () => buttons().find((b) => b.textContent.startsWith("Use “"));
  expect(offer().textContent).toBe("Use “Write report”: 30 min");
  type(".minutes", "5"); // Already chosen.
  expect(offer()).toBeUndefined();
  type("input.title", "Dentist 5 January 2099");
  expect(offer().textContent).toBe("Use “Dentist”: Jan 5, 2099, 5 min"); // The day is still offered.
  type("input.title", "Write report 30 min");
  type(".minutes", "");
  offer().click();
  expect(document.querySelector(".minutes").value).toBe("30");
  expect(document.querySelector("[type=date]").value).toBe("");
  press("Add");
  await vi.waitFor(() =>
    expect(first("task:")).toMatchObject({ title: "Write report", minutes: 30, date: null }),
  );
});

test("the time of a group counts tasks that are not drawn yet", async () => {
  const task = { date: null, time: null, repeat: null, day: null, done: null, minutes: 60 };
  for (let i = 0; i < 120; i++)
    stored.set(`task:${i}`, { ...task, id: `${i}`, title: `${i}`, created: i });
  await import("../tasks/ui/main.js");
  expect(document.querySelectorAll("li[data-id]")).toHaveLength(100);
  expect(document.querySelector("h2").textContent).toContain("about 120");
});

test("a habit is added, marked, archived and deleted with its days", async () => {
  await import("../habits/ui/main.js");
  type("input.title", "Read");
  type("select", "3");
  press("Add");
  await vi.waitFor(() => expect(first("habit:")).toMatchObject({ title: "Read", goal: 3 }));
  const current = () => document.querySelector(".day[aria-current]");
  current().focus();
  current().click();
  await vi.waitFor(() => expect(first("days:")).toHaveLength(1));
  expect(current().getAttribute("aria-pressed")).toBe("true");
  expect(document.activeElement).toBe(current());
  expect(document.querySelector(".habit p").textContent).toBe(
    "3 days a week, this week 1 of 3, 0 weeks in a row",
  );
  expect(document.querySelector("[role=img]").ariaLabel).toContain("Done on 1 day in");
  current().click();
  await vi.waitFor(() => expect(first("days:")).toBeUndefined());
  current().click();
  await vi.waitFor(() => expect(first("days:")).toHaveLength(1));

  press("Archive: Read");
  await vi.waitFor(() => expect(first("habit:").archived).toBe(true));
  expect(document.querySelector(".habit")).toBeNull();
  press("Delete for good: Read");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.size).toBe(0));
});

test("a habit can have a goal for a month", async () => {
  await import("../habits/ui/main.js");
  const times = (place = "") => document.querySelector(`${place} .times`);
  const about = () => document.querySelector(".habit p").textContent;
  expect(times().closest("label").hidden).toBe(true);
  type("input.title", "Swim");
  type("select", "month");
  expect(times().closest("label").hidden).toBe(false);
  for (const wrong of ["", "0", "32", "1.5", "x"]) {
    type(".times", wrong);
    press("Add");
    expect(alert()).toBe("Write on how many days, from 1 to 31.");
    expect(document.activeElement).toBe(times());
  }
  type(".times", "10");
  press("Add");
  await vi.waitFor(() => expect(first("habit:")).toMatchObject({ goal: 10, per: "month" }));
  document.querySelector(".day[aria-current]").click();
  await vi.waitFor(() =>
    expect(about()).toBe("10 days a month, this month 1 of 10, 0 months in a row"),
  );
  say({ language: "tr", theme: "dark" });
  expect(about()).toBe("Ayda 10 gün, bu ay 1/10, üst üste 0 ay");
  say({ language: "en", theme: "dark" });

  press("Edit: Swim");
  expect(times("li").value).toBe("10");
  say({ language: "tr", theme: "dark" });
  expect(times("li").closest("label").textContent).toBe("Kaç gün");
  expect(document.querySelector("li select").selectedOptions[0].textContent).toBe(
    "Ayda birkaç gün",
  );
  say({ language: "en", theme: "dark" });
  expect(times("li").value).toBe("10");
  type("li select", "4");
  press("Save");
  await vi.waitFor(() => expect(first("habit:")).toMatchObject({ goal: 4, per: "week" }));
});

test("an earlier day of a habit can be marked", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 6, 10, 0) });
  try {
    stored.set("habit:a", { id: "a", title: "Run", goal: 7, created: 1, archived: false });
    stored.set("habit:b", { id: "b", title: "Read", goal: 7, created: 2, archived: false });
    await import("../habits/ui/main.js");
    const dates = (id) =>
      [...document.querySelectorAll(`[data-id=${id}] [data-date]`)].map((b) => b.dataset.date);
    expect(dates("a")[0]).toBe("2026-12-31");
    expect(buttons().some((b) => b.ariaLabel === "Later days: Run")).toBe(false);
    press("Earlier days: Run");
    expect(dates("a")).toHaveLength(7);
    expect([dates("a")[0], dates("a")[6]]).toEqual(["2026-12-24", "2026-12-30"]);
    expect(dates("b")[0]).toBe("2026-12-31");
    expect(document.querySelector("[role=status]").textContent).toMatch(
      /^Run: December 24.*30, 2026/,
    );
    document.querySelector("[data-date='2026-12-25']").click();
    await vi.waitFor(() => expect(stored.get("days:a:2026-12")).toEqual(["2026-12-25"]));
    expect(dates("a")[0]).toBe("2026-12-24"); // It stays there.
    expect(document.querySelector("[data-date='2026-12-25']").ariaPressed).toBe("true");
    press("Earlier days: Run");
    expect(dates("a")[0]).toBe("2026-12-17");
    press("Later days: Run");
    expect(dates("a")[0]).toBe("2026-12-24");
    buttons()
      .find((b) => b.ariaLabel === "Later days: Run")
      .focus();
    press("Later days: Run");
    expect(dates("a")[6]).toBe("2027-01-06");
    expect(document.activeElement.ariaLabel).toBe("Earlier days: Run");
    // A restored one begins with the last days again.
    press("Earlier days: Run");
    press("Archive: Run");
    await vi.waitFor(() => expect(stored.get("habit:a").archived).toBe(true));
    press("Restore: Run");
    await vi.waitFor(() => expect(dates("a")[6]).toBe("2027-01-06"));
  } finally {
    vi.useRealTimers();
  }
});

test("an amount on an earlier day changes only that day", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 6, 10, 0) });
  try {
    const water = { id: "a", title: "Water", goal: 7, created: 1, amount: 2, unit: "glasses" };
    stored.set("habit:a", { ...water, archived: false });
    await import("../habits/ui/main.js");
    const more = () => buttons().some((b) => b.ariaLabel === "+1 glasses: Water");
    expect(more()).toBe(true);
    press("Earlier days: Water");
    expect(more()).toBe(false);
    const day = () => document.querySelector("[data-date='2026-12-24']");
    day().click();
    type("dialog input", "2");
    [...document.querySelectorAll("dialog button")].at(-1).click();
    await vi.waitFor(() => expect(stored.get("much:a:2026-12")).toEqual({ "2026-12-24": 2 }));
    expect(stored.get("days:a:2026-12")).toEqual(["2026-12-24"]);
    expect([...stored.keys()].some((key) => key.endsWith("2027-01"))).toBe(false);
    expect(day().textContent).toMatch(/: 2$/);

    vi.setSystemTime(new Date(2027, 0, 7, 0, 1));
    vi.advanceTimersByTime(30_000);
    expect(document.querySelector("[aria-current]").dataset.date).toBe("2027-01-07");
    expect(document.querySelector("[role=status]").textContent).toBe("");
  } finally {
    vi.useRealTimers();
  }
});

test("a day that cannot be stored is not shown as done", async () => {
  stored.set("habit:a", { id: "a", title: "Run", goal: 7, created: 1, archived: false });
  await import("../habits/ui/main.js");
  refuse = "full";
  document.querySelector(".day").click();
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(document.querySelector(".day").getAttribute("aria-pressed")).toBe("false");
  expect(document.querySelector(".day").disabled).toBe(false);
});

test("both follow the language", async () => {
  await import("../tasks/ui/main.js");
  type("[type=date]", "2099-01-05");
  say({ language: "tr", theme: "dark" });
  expect(document.querySelector("[type=date]").value).toBe("2099-01-05");
  expect(document.querySelector("h1").textContent).toBe("Görevler");
  expect(document.querySelector("input.title").placeholder).toBe("Ne yapmanız gerekiyor?");
  expect(document.documentElement.lang).toBe("tr");
});

test("a day of the journal has several entries, which can be found and brought back", async () => {
  stored.set("template", "Grateful for: ");
  await import("../journal/ui/main.js");
  const marked = () => document.querySelectorAll(".day.written").length;
  press("New entry");
  const field = () => document.querySelector("li textarea");
  expect(field().value).toBe("Grateful for: ");
  expect([stored.size, marked()]).toEqual([1, 0]); // Nothing was written yet.
  press("Today");
  expect(field()).toBeNull();

  press("New entry");
  type("li textarea", "<img src=x> sunshine");
  await vi.waitFor(() => expect(first("entry:")).toMatchObject({ mood: null }));
  expect(marked()).toBe(1);
  expect(document.querySelector("img")).toBeNull();
  const mood = document.querySelector("li select");
  mood.value = "4";
  mood.dispatchEvent(new Event("change"));
  await vi.waitFor(() => expect(first("entry:")).toMatchObject({ mood: 4 }));
  press("New entry");
  expect(document.querySelectorAll("li textarea")).toHaveLength(2);

  type("[type=search]", "SUNSHINE");
  expect(document.querySelectorAll(".found")).toHaveLength(1);
  document.querySelector(".found").click();
  expect(document.querySelectorAll("li textarea")).toHaveLength(1);

  document.querySelector("li button").click();
  await vi.waitFor(() => expect(first("entry:")).toBeUndefined());
  expect(marked()).toBe(0);
  press("Undo");
  await vi.waitFor(() => expect(first("entry:")).toMatchObject({ mood: 4 }));

  press("Month after");
  press("Month after");
  const day = document.querySelector(".day:not(.other)");
  day.click();
  expect(document.body.textContent).toContain("still to come");
  expect(buttons().map((b) => b.textContent)).not.toContain("New entry");
});

test("the journal goes on to the next day, but not while somebody writes", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 1, 23, 59) });
  try {
    await import("../journal/ui/main.js");
    press("New entry");
    type("li textarea", "late");
    document.querySelector("li textarea").focus();
    vi.setSystemTime(new Date(2027, 0, 2, 0, 5));
    vi.advanceTimersByTime(30_000);
    expect(document.querySelector("h2").textContent).toContain("January 1");
    expect(document.querySelector(".today").textContent).toBe("2");
    document.querySelector("h2").focus();
    press("New entry");
    expect(document.querySelector("h2").textContent).toContain("January 2");
    type("li textarea", "early");
    await vi.waitFor(() => expect(stored.size).toBe(2));
    expect([...stored.values()].map(({ date, text }) => `${date} ${text}`).sort()).toEqual([
      "2027-01-01 late",
      "2027-01-02 early",
    ]);
  } finally {
    vi.useRealTimers();
  }
});

test("a day of the journal shows what was written in earlier years", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 2, 10, 0) });
  try {
    const entry = {
      id: "a",
      date: "2026-01-02",
      time: "09:00",
      mood: null,
      created: 1,
      changed: 1,
    };
    stored.set("entry:2026-01-02:a", { ...entry, text: "First <b>snow</b>" });
    await import("../journal/ui/main.js");
    const past = () => document.querySelector("section");
    expect(past().hidden).toBe(false);
    expect(past().textContent).toContain("On this day in earlier yearsFirst <b>snow</b>");
    expect(document.querySelector("li textarea")).toBeNull();
    type("[type=search]", "snow");
    expect(past().hidden).toBe(true);
    type("[type=search]", "");
    past().querySelector("button").click();
    expect(document.querySelector("h2").textContent).toContain("January 2, 2026");
    expect(document.activeElement).toBe(document.querySelector("h2"));
    expect(document.querySelector("li textarea").value).toBe("First <b>snow</b>");
    expect(past().hidden).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});

test("only one habit is edited at a time, so that no text is lost", async () => {
  for (const id of ["a", "b"])
    stored.set(`habit:${id}`, { id, title: id, goal: 7, created: 1, archived: false });
  await import("../habits/ui/main.js");
  press("Edit: a");
  const field = () => document.querySelector("li input.title");
  field().value = "changed";
  press("Edit: b");
  expect(field().value).toBe("changed");
  expect(document.activeElement).toBe(field());
  expect(alert()).toContain("first");
});

test("work ends by itself, also while the module is closed", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 1, 9, 0) });
  try {
    await import("../focus/ui/main.js");
    type(".what", "Report");
    press("Start working");
    await vi.waitFor(() => expect(reminders.has("end")).toBe(true));
    expect(reminders.get("end")).toEqual({
      at: stored.get("now").begun + 25 * 60_000,
      title: "The time to work is over.",
    });
    vi.setSystemTime(new Date(2027, 0, 1, 9, 10));
    press("Pause");
    await vi.waitFor(() => expect(reminders.has("end")).toBe(false));
    press("Continue");
    await vi.waitFor(() => expect(reminders.has("end")).toBe(true));
    say({ language: "tr" });
    await vi.waitFor(() => expect(reminders.get("end").title).toBe("Çalışma süresi bitti."));

    // Opened again, long after the end.
    vi.clearAllTimers();
    vi.setSystemTime(new Date(2027, 0, 1, 11, 0));
    vi.resetModules();
    document.body.replaceChildren();
    await import("../focus/ui/main.js");
    await vi.waitFor(() => expect(stored.has("now")).toBe(false));
    expect(first("session:2027-01-01:")).toMatchObject({ what: "Report", minutes: 25 });
    expect(document.querySelector("[role=status]").textContent).toBe("The time to work is over.");
    // Qne may not have shown it yet.
    expect(reminders.has("end")).toBe(true);
    press("Start the short break");
    await vi.waitFor(() => expect(stored.get("now")).toMatchObject({ kind: "short", minutes: 5 }));
    press("Stop");
    await vi.waitFor(() => expect(stored.has("now")).toBe(false));
    expect(stored.size).toBe(1);
  } finally {
    vi.useRealTimers();
  }
});

test("an end that cannot be stored is not tried again every second", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 1, 9, 0) });
  try {
    await import("../focus/ui/main.js");
    press("Start working");
    await vi.waitFor(() => expect(reminders.has("end")).toBe(true));
    const write = vi.spyOn(qne.storage, "write");
    refuse = "full";
    vi.advanceTimersByTime(25 * 60_000 + 20_000);
    await vi.waitFor(() => expect(alert()).toContain("no room"));
    expect(write).toHaveBeenCalledTimes(1);
    refuse = undefined;
    vi.advanceTimersByTime(30_000);
    await vi.waitFor(() => expect(first("session:")).toMatchObject({ minutes: 25 }));
    expect(write).toHaveBeenCalledTimes(2);
  } finally {
    vi.useRealTimers();
  }
});

test("work that is stopped is kept, and nothing tells of its end any more", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 1, 9, 0) });
  try {
    await import("../focus/ui/main.js");
    const field = document.querySelector(".what");
    field.focus();
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await vi.waitFor(() => expect(document.activeElement.textContent).toBe("Pause"));
    // The clock is set back, which gives no time back.
    vi.advanceTimersByTime(10 * 60_000);
    vi.setSystemTime(new Date(2027, 0, 1, 8, 0));
    vi.advanceTimersByTime(1000);
    await vi.waitFor(() => expect(stored.get("now").left).toBeLessThan(16 * 60_000));
    // The module was ended after it had stored, but before it could cancel.
    const { cancel } = qne.notifications;
    qne.notifications.cancel = () => new Promise(() => {});
    press("Stop");
    await vi.waitFor(() => expect(stored.has("now")).toBe(false));
    expect(first("session:").minutes).toBe(10);
    expect(reminders.has("end")).toBe(true);
    vi.clearAllTimers();
    vi.resetModules();
    document.body.replaceChildren();
    qne.notifications.cancel = cancel;
    await import("../focus/ui/main.js");
    await vi.waitFor(() => expect(reminders.has("end")).toBe(false));
  } finally {
    vi.useRealTimers();
  }
});

test("a double click starts work and does not pause it at once", async () => {
  await import("../focus/ui/main.js");
  press("Start working");
  press("Start working");
  await vi.waitFor(() => expect(stored.has("now")).toBe(true));
  await new Promise((done) => setTimeout(done, 20));
  expect(stored.get("now").since).not.toBe(null);
});

test("a task that is being edited is not lost when another is opened", async () => {
  const task = { date: null, time: null, repeat: null, day: null, created: 1, done: null };
  for (const id of ["a", "b"]) stored.set(`task:${id}`, { ...task, id, title: id });
  await import("../tasks/ui/main.js");
  press("Edit: a");
  const field = () => document.querySelector("li input.title");
  field().value = "changed";
  press("Edit: b");
  expect(field().value).toBe("changed");
  expect(alert()).toContain("first");
});

test("progress brings a goal to its end", async () => {
  await import("../goals/ui/main.js");
  const inputs = () => document.querySelectorAll("main > .fields input");
  const [title, target, unit] = inputs();
  title.value = "Read";
  target.value = "many";
  press("Add");
  expect(alert()).toContain("number");
  expect(document.activeElement).toBe(target);
  target.value = "2,5";
  unit.value = "books";
  press("Add");
  await vi.waitFor(() => expect(first("goal:")).toMatchObject({ target: 2.5, unit: "books" }));
  type(".amount", "1");
  document.querySelector(".amount").focus();
  press("Add progress: Read");
  press("Add progress: Read"); // A double click adds it once.
  await vi.waitFor(() => expect(document.body.textContent).toContain("1 of 2.5 books, 40%"));
  expect([...stored.keys()].filter((key) => key.startsWith("step:"))).toHaveLength(1);
  expect(document.activeElement).toBe(document.querySelector(".amount"));
  expect(document.activeElement.value).toBe("");

  refuse = "full";
  type(".amount", "1.5");
  press("Add progress: Read");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  refuse = undefined;
  say({ language: "en" }); // Everything is drawn anew.
  expect(document.querySelector(".amount").value).toBe("1.5");
  press("Add progress: Read");
  await vi.waitFor(() =>
    expect(document.querySelector("[role=status]").textContent).toBe("Reached: Read"),
  );
  // More than fit into one call.
  const id = first("goal:").id;
  for (let i = 0; i < 1200; i++)
    stored.set(`step:${id}:${crypto.randomUUID()}`, { amount: 1, date: "2027-01-01", at: i });
  vi.resetModules();
  document.body.replaceChildren();
  await import("../goals/ui/main.js");
  press("Finish: Read");
  await vi.waitFor(() => expect(first("goal:").done).toBeGreaterThan(0));
  press("Delete for good: Read");
  press("Delete for good");
  await vi.waitFor(() => expect(stored.size).toBe(0));
});

test("what was added to a goal is drawn when it is looked at, and in parts", async () => {
  stored.set("goal:g", {
    id: "g",
    title: "Read",
    target: 500,
    unit: "",
    until: null,
    created: 1,
    done: null,
  });
  for (let at = 1; at <= 250; at += 1)
    stored.set(`step:g:${at}`, { amount: at, date: "2026-01-01", at });
  await import("../goals/ui/main.js");
  const drawn = () => document.querySelectorAll(".goal details .grow").length;
  expect(document.querySelector("summary").textContent).toBe("What was added (250)");
  expect(drawn()).toBe(0);
  document.querySelector("summary").click();
  await vi.waitFor(() => expect(drawn()).toBe(100));
  const more = buttons().find((one) => one.ariaLabel === "Show more: Read");
  more.focus();
  more.click();
  expect(drawn()).toBe(200);
  // On the first of the new ones: the last added comes first.
  expect(document.activeElement.ariaLabel).toMatch(/^Remove: Read, 150, /);
  press("Show more: Read");
  expect(drawn()).toBe(250);
  document.activeElement.click();
  await vi.waitFor(() => expect(stored.size).toBe(250));
  await vi.waitFor(() => expect(drawn()).toBe(249));
  expect(buttons().some((one) => one.ariaLabel?.startsWith("Show more"))).toBe(false);
});

test("a goal for each week counts only what was added in this one", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval"], now: new Date(2027, 0, 5, 10, 0) }); // A Tuesday.
  try {
    await import("../goals/ui/main.js");
    type(".fields .title", "Read");
    type("select", "week");
    press("Add");
    expect(alert()).toBe("Write how much, if the goal begins again.");
    const [, target, unit] = document.querySelectorAll("main > .fields input");
    target.value = "10";
    unit.value = "pages";
    press("Add");
    await vi.waitFor(() => expect(first("goal:")).toMatchObject({ target: 10, per: "week" }));
    expect(document.querySelector("select").value).toBe("");
    const { id } = first("goal:");
    const about = () => document.querySelector(".goal p").textContent;
    expect(about()).toBe("this week 0 of 10 pages, 0%");
    type(".amount", "10");
    press("Add progress: Read");
    await vi.waitFor(() =>
      expect(about()).toBe("this week 10 of 10 pages, 100%, reached 1 week in a row"),
    );
    const status = () => document.querySelector("[role=status]").textContent;
    expect(status()).toBe("Reached: Read");
    press("Edit: Read");
    expect(document.querySelector("li select").value).toBe("week");
    type("li .title", "Read more");
    press("Save");
    await vi.waitFor(() => expect(first("goal:").title).toBe("Read more"));
    expect(first("goal:").per).toBe("week");
    vi.setSystemTime(new Date(2027, 0, 11, 10, 0));
    vi.advanceTimersByTime(30_000);
    expect(about()).toBe("this week 0 of 10 pages, 0%, reached 1 week in a row");
    say({ language: "tr" });
    expect(about()).toBe("bu hafta 0 / 10 pages, %0, üst üste 1 hafta ulaşıldı");
    say({ language: "en" });
    type(".amount", "12");
    press("Add progress: Read more");
    await vi.waitFor(() => expect(about()).toContain("reached 2 weeks in a row"));
    expect(status()).toBe("Reached: Read more");
    press("Finish: Read more");
    await vi.waitFor(() => expect(stored.get(`goal:${id}`).done).toBeGreaterThan(0));
    expect(document.querySelector("details .muted").textContent).toBe("10 pages a week");
  } finally {
    vi.useRealTimers();
  }
});

const old = { tags: [], pinned: false, created: 1, changed: 1, deleted: null };

test("a note can go back to an older version, and takes its versions with it", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Plan", text: "a <b>long</b> text" });
  await import("../notes/ui/main.js");
  document.querySelector(".note").click();
  type("#text", "");
  type("#text", "oops");
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe("oops"));
  expect(stored.get("old:a:1")).toEqual({ title: "Plan", text: "a <b>long</b> text", tags: [] });
  press("Older versions (1)");
  document.querySelector(".versions button").click();
  await vi.waitFor(() => expect(document.querySelector("dialog")).not.toBeNull());
  const shown = [...document.querySelectorAll("dialog p *")];
  expect(shown.map(({ tagName, textContent }) => [tagName, textContent])).toEqual([
    ["SPAN", "Plan"],
    ["SPAN", "\n\n"],
    ["DEL", "oops"],
    ["INS", "a <b>long</b> text"],
  ]);
  // Only a key press on a button decides here.
  const marks = document.querySelector("dialog input");
  marks.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  marks.click();
  expect(document.querySelector("dialog .plain")).not.toBeNull();
  press("Go back to this");
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe("a <b>long</b> text"));
  expect(document.querySelector("#text").value).toBe("a <b>long</b> text");
  // What was written instead is not lost either.
  expect(stored.get("note:a").versions).toHaveLength(2);
  expect(stored.size).toBe(3);

  press("Move to trash");
  press("Trash");
  press("Empty the trash");
  document.querySelector("dialog button:last-child").click();
  await vi.waitFor(() => expect(stored.size).toBe(0));
});

test("a note is shown as its signs mean it, and can be ticked and followed there", async () => {
  const text = "# Plan\n\n- [ ] **Milk** <b>\n  - [x] Bread\n\nSee [[Idea]] and [[New]]";
  stored.set("note:a", { ...old, id: "a", title: "A", text });
  stored.set("note:b", { ...old, id: "b", title: "Idea", text: "*soon*", changed: 0 });
  await import("../notes/ui/main.js");
  document.querySelector("[data-id=a]").click();
  press("Show formatted");
  const page = document.querySelector(".page");
  expect(document.querySelector("#text").hidden).toBe(true);
  expect(page.querySelector("h2.title1").textContent).toBe("Plan");
  expect(page.querySelector("strong").textContent).toBe("Milk");
  expect(page.querySelector("b")).toBeNull();
  expect(page.querySelector("ul ul").textContent).toBe("Bread");
  const box = page.querySelector("input");
  expect(box.ariaLabel).toBe("Milk <b>");
  box.focus();
  box.click();
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe(text.replace("[ ]", "[x]")));
  expect(document.activeElement).toBe(page.querySelector("input"));
  expect(document.activeElement.checked).toBe(true);
  page.querySelector(".inline").click();
  expect(document.querySelector("#title").value).toBe("Idea");
  expect(page.querySelector("em").textContent).toBe("soon");
  expect(document.activeElement).toBe(page);
  document.querySelector("[data-id=a]").click();
  expect(document.activeElement).toBe(page);
  expect(page.querySelector("h2")).not.toBeNull();
  press("Move to trash");
  press("Trash");
  document.querySelector("[data-id=a]").click();
  expect(page.querySelector("input").disabled).toBe(true);
  expect(page.querySelector(".inline")).toBeNull();
  press("Restore");
  press("Back to the notes");
  document.querySelector("[data-id=a]").click();
  page.querySelectorAll(".inline")[1].click();
  // A new one is written first.
  expect(document.querySelector("#title").value).toBe("New");
  expect(document.querySelector("#text").hidden).toBe(false);
  // Nothing may still wait to be written when the next test begins.
  const states = () =>
    [...document.querySelectorAll("[role=status]")].map((one) => one.textContent);
  await vi.waitFor(() => expect(states()).toContain("Saved"), 3000);
});

test("an older version says what would change in the title and the tags as well", async () => {
  const now = { ...old, id: "a", title: "Plan", text: "buy milk", tags: ["home"] };
  stored.set("note:a", { ...now, versions: [1, 2, 3] });
  stored.set("old:a:1", { title: "", text: "Plan\n\nbuy milk", tags: ["home"] });
  stored.set("old:a:2", { title: "Plan", text: "buy milk", tags: ["work"] });
  stored.set("old:a:3", { title: "Plan", text: "buy milk", tags: ["home"] });
  await import("../notes/ui/main.js");
  document.querySelector(".note").click();
  press("Older versions (3)");
  const read = async (index) => {
    document.querySelectorAll(".versions button")[index].click();
    await vi.waitFor(() => expect(document.querySelector("dialog")).not.toBeNull());
    const said = document.querySelector("dialog .compared").textContent;
    const marks = [...document.querySelectorAll("dialog :is(ins, del)")];
    press("Cancel");
    await vi.waitFor(() => expect(document.querySelector("dialog")).toBeNull());
    return [said.includes("the same as now"), marks.map((one) => one.tagName + one.textContent)];
  };
  const all = [await read(0), await read(1), await read(2)];
  expect(all).toContainEqual([true, []]);
  expect(all).toContainEqual([false, ["DEL#home", "INS#work"]]);
  // The same words, but not in the same fields.
  expect(all).toContainEqual([false, ["DELPlan", "INSPlan\n\n"]]);
});

test("a text is not replaced before its older version is stored", async () => {
  stored.set("note:a", {
    ...old,
    id: "a",
    title: "Plan",
    text: "long ".repeat(100),
    kept: Date.now(),
  });
  const { write } = qne.storage;
  let full = true;
  qne.storage.write = async (changes) => {
    // Only what makes a note shorter still has room.
    if (full && Object.keys(changes).some((key) => key.startsWith("old:")))
      throw Object.assign(new Error(), { code: "full" });
    return write(changes);
  };
  await import("../notes/ui/main.js");
  document.querySelector(".note").click();
  type("#title", "Plans"); // So that the note waits already.
  type("#text", "");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(stored.get("note:a").text).toBe("long ".repeat(100));
  press("Older versions (1)");
  document.querySelector(".versions button").click();
  document.querySelector(".versions button").click();
  await vi.waitFor(() => expect(document.querySelectorAll("dialog")).toHaveLength(1));
  expect(document.querySelector("dialog p").textContent).toContain("long long");
  press("Cancel");
  full = false;
  press("Try again");
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe(""));
  expect([...stored.keys()].filter((key) => key.startsWith("old:"))).toHaveLength(1);
});

test("a template is copied into a new note and stays as it was", async () => {
  await import("../notes/ui/main.js");
  press("New note");
  type("#title", "Meeting");
  type("#text", "Who:");
  press("Use as a template");
  await vi.waitFor(() => expect(first("note:").template).toBe(true));
  press("New note from this");
  expect(document.querySelector("#text").value).toBe("Who:");
  type("#text", "Who: all");
  await vi.waitFor(() => expect(stored.size).toBe(2));
  expect([...stored.values()].map(({ text, template }) => [text, template])).toEqual([
    ["Who:", true],
    ["Who: all", undefined],
  ]);
});

test("of many notes only a part is drawn until more are wanted", async () => {
  for (let i = 0; i < 250; i++)
    stored.set(`note:${i}`, { ...old, id: String(i), title: `n${i}`, text: "", changed: i });
  await import("../notes/ui/main.js");
  const names = () => [...document.querySelectorAll(".name")].map((name) => name.textContent);
  expect(names()).toHaveLength(100);
  press("Show more");
  expect(names()).toHaveLength(200);
  expect(document.activeElement.textContent).toContain("n149");
  press("Show more");
  expect(names()).toHaveLength(250);
  expect(buttons().map((b) => b.textContent)).not.toContain("Show more");
  type("[type=search]", "n24");
  expect(names()).toHaveLength(11);
});

test("a task has steps", async () => {
  await import("../tasks/ui/main.js");
  type("input.title", "Move");
  press("Add");
  await vi.waitFor(() => expect(first("task:")).toBeDefined());
  const step = (title) => {
    type("[data-control=step]", title);
    document.querySelector("[data-control=step]").focus();
    press("Add step: Move");
  };
  step("Pack");
  await vi.waitFor(() => expect(first("task:").steps).toHaveLength(1));
  expect(document.activeElement).toBe(document.querySelector("[data-control=step]"));
  expect(document.activeElement.value).toBe("");
  step("Drive");
  await vi.waitFor(() => expect(first("task:").steps).toHaveLength(2));
  document.querySelector("[data-control='done 0']").click();
  await vi.waitFor(() => expect(document.querySelector("summary").textContent).toContain("1 of 2"));
  press("Delete: Pack");
  press("Delete: Pack"); // Before the page is drawn again.
  await vi.waitFor(() => expect(first("task:").steps).toEqual([{ title: "Drive", done: false }]));
  await vi.waitFor(() => expect(document.activeElement.textContent).toBe("Undo"));
  const second = [...document.querySelectorAll("button")].find(
    (b) => b.ariaLabel === "Delete: Drive",
  );
  second.dispatchEvent(new MouseEvent("click", { detail: 2, bubbles: true })); // Of a double click.
  press("Undo");
  await vi.waitFor(() => expect(first("task:").steps).toHaveLength(2));

  refuse = "full";
  step("Unpack");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(document.querySelector("[data-control=step]").value).toBe("Unpack");
});

test("deleting a note for good leaves no version, also one that no note names", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Plan", text: "x", deleted: 1 });
  stored.set("old:a:7", { title: "", text: "secret", tags: [] });
  stored.set("old:b:7", { title: "", text: "of another", tags: [] });
  await import("../notes/ui/main.js");
  press("Trash");
  press("Empty the trash");
  document.querySelector("dialog button:last-child").click();
  await vi.waitFor(() => expect([...stored.keys()]).toEqual(["old:b:7"]));
});

test("what is done while reminders are planned counts at once", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 6, 10, 0) });
  try {
    for (const id of ["a", "b"])
      stored.set(`habit:${id}`, { id, title: id, goal: 7, created: 1, reminder: "20:00" });
    await import("../habits/ui/main.js");
    await vi.waitFor(() => expect(reminders.size).toBeGreaterThan(2));
    // Today comes first for both.
    expect([...reminders.keys()].slice(0, 2)).toEqual([
      "remind:a:2027-01-06",
      "remind:b:2027-01-06",
    ]);
    document.querySelectorAll(".day[aria-current]")[1].click();
    await vi.waitFor(() => expect(reminders.has("remind:b:2027-01-06")).toBe(false));
    expect(reminders.size).toBeLessThan(13); // Before all others are planned.
    await vi.waitFor(() => expect(reminders.size).toBe(13), { timeout: 15_000 });
  } finally {
    vi.useRealTimers();
  }
}, 20_000);

test("a habit reminds in the next days until it is done, renamed or archived", async () => {
  const SLOW = { timeout: 5000 }; // The reminders wait for each other.
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 6, 10, 0) });
  try {
    const known = () => [...stored.keys()].filter((key) => key.startsWith("remind:")).length;
    stored.set("remind:x:2027-01-01", { at: 1, title: "seen or not" });
    stored.set("remind:x:2027-01-08", false); // The module was closed in between.
    reminders.set("remind:x:2027-01-01", {});
    reminders.set("remind:x:2027-01-08", {});
    await import("../habits/ui/main.js");
    await vi.waitFor(() => expect(known()).toBe(0), SLOW);
    expect([...reminders.keys()]).toEqual(["remind:x:2027-01-01"]);
    reminders.clear();

    type("input.title", "Read");
    type("[type=time]", "20:00");
    press("Add");
    await vi.waitFor(() => expect(known()).toBe(7), SLOW);
    await vi.waitFor(() => expect(Object.values(first("remind:"))).toContain("Read"), SLOW);
    expect(reminders.size).toBe(7);
    document.querySelector(".day[aria-current]").click();
    await vi.waitFor(() => expect(reminders.size).toBe(6), SLOW);
    document.querySelector(".day[aria-current]").click();
    await vi.waitFor(() => expect(reminders.size).toBe(7), SLOW);

    press("Edit: Read");
    expect(document.querySelector("li [type=time]").value).toBe("20:00");
    type("li .title", "Read more");
    press("Save");
    await vi.waitFor(
      () =>
        expect(new Set([...reminders.values()].map(({ title }) => title))).toEqual(
          new Set(["Read more"]),
        ),
      SLOW,
    );
    press("Archive: Read more");
    await vi.waitFor(() => expect(reminders.size).toBe(0), SLOW);
    await vi.waitFor(() => expect(known()).toBe(0), SLOW);
  } finally {
    vi.useRealTimers();
  }
}, 20_000);

/** Answers the dialog that asks for a line of text. */
const answer = (value) => {
  const field = document.querySelector("dialog input");
  field.value = value;
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
};

test("notes are in folders, which can be renamed and deleted without them", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Outside", text: "" });
  await import("../notes/ui/main.js");
  press("New folder");
  answer("Work");
  await vi.waitFor(() => expect(first("folder:")).toMatchObject({ name: "Work" }));
  await vi.waitFor(() => expect(document.querySelectorAll(".note")).toHaveLength(0));
  press("New note");
  type("#title", "Inside");
  await vi.waitFor(() => expect(stored.size).toBe(3));
  const { id } = first("folder:");
  expect([...stored.values()].find(({ title }) => title === "Inside").folder).toBe(id);

  press("New folder");
  answer("WORK"); // It is there already.
  await vi.waitFor(() =>
    expect(document.querySelector("[role=status]").textContent).toContain("Work"),
  );
  expect(stored.size).toBe(3);
  press("Rename");
  answer("Job");
  await vi.waitFor(() => expect(stored.get(`folder:${id}`).name).toBe("Job"));
  expect(document.querySelector(".side select").value).toBe(id);

  press("Delete folder");
  document.querySelector("dialog button:last-child").click();
  await vi.waitFor(() => expect(first("folder:")).toBeUndefined());
  expect(document.querySelectorAll(".note")).toHaveLength(2);
  expect(document.querySelector("#title").value).toBe("Inside");
});

test("a link opens its note, or begins one", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Plan", text: "see [[idea]] and [[<b>New</b>]]" });
  stored.set("note:b", { ...old, id: "b", title: "Idea", text: "" });
  await import("../notes/ui/main.js");
  document.querySelector("[data-id=a]").click();
  press("Idea");
  expect(document.querySelector("#title").value).toBe("Idea");
  expect(document.querySelector(".linked").textContent).toBe("Linked fromPlan");
  press("Plan");
  press("<b>New</b> (new note)");
  expect(document.querySelector("#title").value).toBe("<b>New</b>");
  expect(stored.size).toBe(2); // Nothing was written into it yet.
  type("#text", "x");
  await vi.waitFor(() => expect(stored.size).toBe(3));
  expect(document.querySelector(".linked").textContent).toBe("Linked fromPlan");
});

test("a step can be renamed and moved up", async () => {
  const steps = ["one", "two", "three"].map((title) => ({ title, done: title === "two" }));
  stored.set("task:a", {
    id: "a",
    title: "Move",
    date: null,
    time: null,
    repeat: null,
    day: 1,
    created: 1,
    done: null,
    steps,
  });
  await import("../tasks/ui/main.js");
  const titles = () =>
    stored
      .get("task:a")
      .steps.map(({ title }) => title)
      .join();
  press("Move up: three");
  await vi.waitFor(() => expect(titles()).toBe("one,three,two"));
  await vi.waitFor(() => expect(document.activeElement.ariaLabel).toBe("Move up: three"));
  press("Move up: three");
  await vi.waitFor(() => expect(titles()).toBe("three,one,two"));
  await vi.waitFor(() => expect(document.activeElement.ariaLabel).toBe("Edit: three"));
  press("Edit: two");
  answer("second");
  await vi.waitFor(() => expect(titles()).toBe("three,one,second"));
  expect(stored.get("task:a").steps[2].done).toBe(true);

  // A tick that is stored meanwhile does not undo the new name.
  document.querySelector("[data-control='done 0']").click();
  press("Edit: three");
  answer("third");
  await vi.waitFor(() =>
    expect(stored.get("task:a").steps[0]).toEqual({ title: "third", done: true }),
  );
  await vi.waitFor(() => press("Edit: one"));
  refuse = "full";
  answer("first");
  await vi.waitFor(() => expect(document.querySelector("dialog input")?.value).toBe("first"));
  refuse = undefined;
  press("Save");
  await vi.waitFor(() => expect(titles()).toBe("third,first,second"));
});

test("a note is moved between folders, and new ones begin where they belong", async () => {
  stored.set("folder:f", { id: "f", name: "Work" });
  stored.set("note:a", { ...old, id: "a", title: "Plan", text: "[[Next]]", template: true });
  await import("../notes/ui/main.js");
  document.querySelector(".note").click();
  const place = document.querySelector("#place");
  const move = (to) => {
    place.value = to;
    place.dispatchEvent(new Event("change"));
  };
  move("f");
  await vi.waitFor(() => expect(stored.get("note:a").folder).toBe("f"));
  press("Next (new note)");
  expect(place.value).toBe("f");
  type("#text", "x");
  await vi.waitFor(() => expect(stored.size).toBe(3));
  document.querySelector("[data-id=a]").click();
  press("New note from this");
  expect(place.value).toBe("f");
  document.querySelector("[data-id=a]").click();
  move("");
  await vi.waitFor(() => expect(stored.get("note:a").folder).toBeUndefined());
});

test("a folder is made in another one, moved out, and outlives it", async () => {
  stored.set("folder:w", { id: "w", name: "Work" });
  stored.set("folder:p", { id: "p", name: "Plans" });
  stored.set("note:a", { ...old, id: "a", title: "Deep", text: "", folder: "p" });
  await import("../notes/ui/main.js");
  const choose = (select, to) => {
    document.querySelector(select).value = to;
    document.querySelector(select).dispatchEvent(new Event("change"));
  };
  const offered = (select) => [...document.querySelector(select).options].map(({ text }) => text);
  const side = ".side select";
  choose(side, "p");
  choose("#outer", "w");
  await vi.waitFor(() => expect(stored.get("folder:p").inside).toBe("w"));
  expect(offered("#place")).toEqual(["Without a folder", "Work", "Work / Plans"]);
  choose(side, "w");
  expect(document.querySelectorAll(".note")).toHaveLength(1);
  // It cannot go into what is in it.
  expect(document.querySelector("#outer").parentElement.hidden).toBe(true);

  press("New folder in it");
  answer("plans"); // It is there already.
  await vi.waitFor(() => expect(document.querySelector(side).value).toBe("p"));
  press("New folder");
  answer("Plans"); // Not at the top.
  await vi.waitFor(() => expect(stored.size).toBe(4));
  const top = document.querySelector(side).value;
  // Two of one name are not put together.
  const refused = () =>
    [...document.querySelectorAll("#outer option:disabled")].map(({ text }) => text);
  expect(refused()).toEqual(["Work"]);
  press("New folder in it");
  answer("Deeper");
  await vi.waitFor(() => expect(stored.size).toBe(5));
  const deeper = document.querySelector(side).value;
  expect(stored.get(`folder:${deeper}`)).toEqual({ id: deeper, name: "Deeper", inside: top });
  choose("#outer", "");
  await vi.waitFor(() =>
    expect(stored.get(`folder:${deeper}`)).toEqual({ id: deeper, name: "Deeper" }),
  );

  choose(side, "p");
  press("Rename");
  answer("PLANS");
  await vi.waitFor(() =>
    expect(stored.get("folder:p")).toEqual({ id: "p", name: "PLANS", inside: "w" }),
  );
  choose(side, "w");
  press("Delete folder");
  document.querySelector("dialog button:last-child").click();
  await vi.waitFor(() => expect(stored.has("folder:w")).toBe(false));
  expect(offered("#place")).toEqual(["Without a folder", "Deeper", "Plans", "PLANS (2)"]);
  await vi.waitFor(() => expect(stored.get("folder:p")).toEqual({ id: "p", name: "PLANS (2)" }));
  expect(stored.get("note:a").folder).toBe("p");
});

test("only a deliberate Enter in the field confirms a dialog", async () => {
  const { ask, askText } = await import("../shared/ui/parts.js");
  const texts = { title: "Delete?", cancel: "Cancel", confirm: "Delete" };
  const enter = (target, more) =>
    target.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...more }));
  const deleted = ask({ ...texts, meaning: "For good." });
  const buttons = [...document.querySelectorAll("dialog button")];
  for (const button of buttons) enter(button);
  expect(document.querySelector("dialog")).not.toBeNull();
  buttons[0].click();
  expect(await deleted).toBe(false);

  const named = askText({ ...texts, value: "old", maxLength: 9 });
  const field = document.querySelector("dialog input");
  enter(field, { repeat: true });
  enter(field, { isComposing: true });
  expect(document.querySelector("dialog")).not.toBeNull();
  document.querySelector("dialog").close(); // As Escape does.
  expect(await named).toBeUndefined();
});

test("a habit with an amount is done when the amount is reached", async () => {
  const date = today();
  stored.set("habit:a", { id: "a", title: "Water", goal: 7, created: 1, archived: false });
  stored.set(`days:a:${date.slice(0, 7)}`, [date]);
  await import("../habits/ui/main.js");
  const current = () => document.querySelector(".day[aria-current]");
  const about = () => document.querySelector(".habit p").textContent;
  press("Edit: Water");
  type("li .unit", "glasses");
  press("Save");
  expect(alert()).toContain("above zero"); // A unit of nothing.
  type("li .amount", "3");
  press("Save");
  await vi.waitFor(() => expect(first("habit:")).toMatchObject({ amount: 3, unit: "glasses" }));
  expect(about()).toContain("today 3 of 3 glasses"); // It was marked before.

  current().click();
  answer("-1");
  await vi.waitFor(() => expect(document.querySelector("dialog input")?.value).toBe("-1"));
  answer("1.5");
  await vi.waitFor(() => expect(first("much:")).toEqual({ [date]: 1.5 }));
  expect(first("days:")).toBeUndefined();
  expect(current().className).toBe("day");
  press("+1 glasses: Water");
  press("+1 glasses: Water");
  await vi.waitFor(() => expect(first("much:")).toEqual({ [date]: 3.5 }));
  expect(first("days:")).toEqual([date]);
  expect(current().className).toBe("day done");

  press("Edit: Water");
  type("li .amount", "4");
  press("Save");
  await vi.waitFor(() => expect(first("days:")).toBeUndefined());
  expect(about()).toContain("today 3.5 of 4 glasses");
  current().click();
  answer("0");
  await vi.waitFor(() => expect(first("much:")).toBeUndefined());

  press("+1 glasses: Water");
  await vi.waitFor(() => expect(first("much:")).toBeDefined());
  press("Archive: Water");
  await vi.waitFor(() => press("Delete for good: Water"));
  document.querySelector("dialog button:last-child").click();
  await vi.waitFor(() => expect(stored.size).toBe(0));
});

test("amounts survive another language, another amount and a time without one", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 6, 10, 0) });
  try {
    stored.set("habit:a", { id: "a", title: "Water", goal: 7, created: 1, archived: false });
    stored.set("days:a:2027-01", ["2027-01-05", "2027-01-06"]);
    await import("../habits/ui/main.js");
    const day = (date) => document.querySelector(`.day[data-date="${date}"]`);
    const save = (amount) => {
      press("Edit: Water");
      type("li .amount", amount);
      press("Save");
    };
    const amount = (value) =>
      vi.waitFor(() => expect(stored.get("habit:a").amount ?? null).toBe(value));
    save("2,000");
    await amount(2000);
    expect(first("much:")).toEqual({ "2027-01-05": 2000, "2027-01-06": 2000 });

    press("Edit: Water");
    say({ language: "tr" });
    press("Kaydet");
    await vi.waitFor(() => expect(document.querySelector("li input")).toBeNull());
    expect(stored.get("habit:a").amount).toBe(2000);
    say({ language: "en" });

    save("3000");
    await amount(3000);
    expect(first("days:")).toEqual(["2027-01-05"]); // Today is decided again, no earlier day.
    expect(day("2027-01-05").ariaLabel).toContain("2,000 of 3,000, done");
    day("2027-01-05").click();
    answer("2500");
    await vi.waitFor(() => expect(first("much:")["2027-01-05"]).toBe(2500));
    expect(first("days:")).toEqual(["2027-01-05"]);
    expect(document.querySelector("[role=status]").textContent).toBe("Water: 2,500 of 3,000");
    day("2027-01-05").click();
    answer("100");
    await vi.waitFor(() => expect(first("days:")).toBeUndefined());

    save("");
    await amount(null);
    day("2027-01-06").click();
    await vi.waitFor(() => expect(first("days:")).toEqual(["2027-01-06"]));
    day("2027-01-06").click();
    await vi.waitFor(() => expect(first("days:")).toBeUndefined());
    expect(first("much:")).toEqual({ "2027-01-05": 100, "2027-01-06": 2000 });
  } finally {
    vi.useRealTimers();
  }
});

test("a day at the end of a new task is offered, and taken only when the user wants", async () => {
  await import("../tasks/ui/main.js");
  const offered = () => buttons().find((b) => b.textContent.startsWith("Use “"));
  type("input.title", "Call <b>Ada</b> 2099-01-05 09:30");
  expect(offered().textContent).toBe("Use “Call <b>Ada</b>”: Jan 5, 2099 09:30");
  press("Add"); // Without taking it.
  await vi.waitFor(() => expect(first("task:")).toMatchObject({ date: null }));
  expect(first("task:").title).toBe("Call <b>Ada</b> 2099-01-05 09:30");
  await vi.waitFor(() => expect(offered()).toBeUndefined());
  stored.clear();

  type("input.title", "Rent 2099-01-05 every month");
  offered().click();
  expect(document.querySelector("input.title").value).toBe("Rent");
  expect(offered()).toBeUndefined();
  press("Add");
  await vi.waitFor(() =>
    expect(first("task:")).toMatchObject({ title: "Rent", date: "2099-01-05", repeat: "monthly" }),
  );
  await vi.waitFor(() => expect(document.querySelector("[type=date]").value).toBe(""));

  type("[type=date]", "2099-02-01");
  type("input.title", "Pay tomorrow");
  expect(offered()).toBeUndefined(); // The user chose a day.
});

test("what is offered is what is taken, also after midnight", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 6, 23, 59) });
  try {
    await import("../tasks/ui/main.js");
    type("input.title", "Dentist tomorrow");
    vi.setSystemTime(new Date(2027, 0, 7, 0, 1));
    press("Use “Dentist”: Jan 7, 2027");
    expect(document.querySelector("[type=date]").value).toBe("2027-01-07");
  } finally {
    vi.useRealTimers();
  }
});

test("a line of a note is ticked below the text", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Shop", text: "- [ ] <b>Milk</b>\n- [x] Bread" });
  await import("../notes/ui/main.js");
  document.querySelector("[data-id=a]").click();
  const boxes = () => [...document.querySelectorAll(".boxes input")];
  const text = document.querySelector("#text");
  expect(document.querySelector(".boxes p").textContent).toBe("1 of 2 done");
  expect(document.querySelector(".boxes li").textContent).toBe("<b>Milk</b>");
  const [milk] = boxes();
  milk.focus();
  milk.click();
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe("- [x] <b>Milk</b>\n- [x] Bread"));
  expect(document.activeElement).toBe(milk);
  boxes()[1].click();
  await vi.waitFor(() => expect(stored.get("note:a").text).toBe("- [x] <b>Milk</b>\n- [ ] Bread"));

  text.setSelectionRange(text.value.length, text.value.length);
  text.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
  expect(text.value).toBe("- [x] <b>Milk</b>\n- [ ] Bread\n- [ ] ");
  expect(boxes()).toHaveLength(2); // Nothing is beside the new one yet.
  type("#text", `${text.value}Eggs`);
  expect(boxes()).toHaveLength(3);

  press("New note");
  expect(document.querySelector(".boxes").hidden).toBe(true);
  type("#text", "Milk");
  text.setSelectionRange(4, 4);
  press("Add a box to tick");
  expect(text.value).toBe("- [ ] Milk");
  expect(text.selectionStart).toBe(10);

  const full = `- [ ] ${"a".repeat(49_990)}`;
  type("#text", full);
  text.setSelectionRange(full.length, full.length);
  const enter = new KeyboardEvent("keydown", { key: "Enter", cancelable: true });
  text.dispatchEvent(enter);
  expect(enter.defaultPrevented).toBe(false); // The browser puts a plain line.
  press("Add a box to tick");
  expect(text.value).toBe(full);
  expect(alert()).toContain("long");
  // Else it would still write while the next test runs.
  await vi.waitFor(() => expect(stored.get("note:a").text).toContain("Eggs"));
  await vi.waitFor(() => expect([...stored.values()].some((one) => one.text === full)).toBe(true));
});

test("links follow a note to its new title when the user wants", async () => {
  stored.set("note:a", { ...old, id: "a", title: "Plan", text: "me: [[plan]]" });
  stored.set("note:b", { ...old, id: "b", title: "B", text: "see [[Plan]] and [[Other]]" });
  await import("../notes/ui/main.js");
  document.querySelector("[data-id=a]").click();
  const offered = () => buttons().find((b) => b.textContent.includes("Use the new title"));
  expect(offered()).toBeUndefined();
  type("#title", "Idea ]");
  expect(offered()).toBeUndefined(); // Nothing can link to that.
  type("#title", "Idea");
  expect(offered().textContent).toContain("2 notes link to “Plan”");
  offered().click();
  await vi.waitFor(() => expect(stored.get("note:b").text).toBe("see [[Idea]] and [[Other]]"));
  await vi.waitFor(() =>
    expect(stored.get("note:a")).toMatchObject({ title: "Idea", text: "me: [[Idea]]" }),
  );
  expect(document.querySelector("#text").value).toBe("me: [[Idea]]");
  expect(stored.get("note:b").changed).toBe(old.changed);
  expect(offered()).toBeUndefined();
});

test("of many tasks a part is drawn, and never without the one that is edited", async () => {
  for (let i = 100; i < 250; i++)
    stored.set(`task:${i}`, { ...LATER, id: `${i}`, title: `Task ${i}`, time: null, created: i });
  await import("../tasks/ui/main.js");
  const rows = () => document.querySelectorAll("li[data-id]");
  expect(rows()).toHaveLength(100);
  press("Edit: Task 199");
  type("li .title", "Changed");
  type("input.title", "First");
  type("[type=date]", "2099-01-01");
  press("Add");
  await vi.waitFor(() => expect(rows()[0].textContent).toContain("First"));
  expect(document.querySelector("li .title").value).toBe("Changed");
  press("Cancel");
  expect(rows()).toHaveLength(100);

  // What was written last is there, wherever it belongs.
  type("input.title", "Someday");
  press("Add");
  await vi.waitFor(() => expect([...rows()].at(-1).textContent).toContain("Someday"));
  press("Edit: Task 110");
  type("li [type=date]", "2099-03-01");
  press("Save");
  await vi.waitFor(() =>
    expect(document.activeElement.closest("li")?.textContent).toContain("110"),
  );
  press("Show more");
  expect(rows()).toHaveLength(152);
  expect(rows()[100].contains(document.activeElement)).toBe(true);
  expect(buttons().map((b) => b.textContent)).not.toContain("Show more");
});

test("links are not moved to another note, and what does not fit is said", async () => {
  const many = "[[Plan]] ".repeat(4000);
  const link = (id, text, more) =>
    stored.set(`note:${id}`, { ...old, id, title: id, text, ...more });
  link("a", "", { title: "Plan" });
  link("ideas", "", { title: "Ideas", created: 0 });
  link("long", many);
  for (let i = 0; i < 40; i++) link(`n${i}`, `[[Plan]] ${"x".repeat(5000)}`);
  await import("../notes/ui/main.js");
  document.querySelector("[data-id=a]").click();
  const offered = () => buttons().find((b) => b.textContent.includes("Use the new title"));
  type("#title", "ideas");
  expect(offered()).toBeUndefined(); // There is one already.
  type("#title", "A much longer title");
  await vi.waitFor(() => expect(stored.get("note:a").title).toBe("A much longer title"));

  refuse = "full";
  offered().click();
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(offered().textContent).toContain("41 notes");
  refuse = undefined;
  const write = vi.spyOn(qne.storage, "write");
  offered().click();
  await vi.waitFor(() => expect(alert()).toContain("too long to be saved: long"));
  expect(write.mock.calls.length).toBeLessThan(6);
  for (let i = 0; i < 40; i++)
    expect(stored.get(`note:n${i}`).text).toMatch(/^\[\[A much longer title\]\] x/);
  expect(stored.get("note:long").text).toBe(many);
  expect(offered().textContent).toContain("1 note links");
});

test("the entries of a day are shown as their signs mean them, and can be ticked there", async () => {
  const text = "# Trip\n- [ ] Pack [[bag]]\n- [ ] Lock";
  const entry = { id: "a", date: today(), time: "09:00", text, mood: null, created: 1, changed: 1 };
  stored.set(`entry:${today()}:a`, entry);
  await import("../journal/ui/main.js");
  press("Show formatted");
  expect(document.querySelector(".entry textarea")).toBeNull();
  expect(document.querySelector(".entry h3").textContent).toBe("Trip");
  expect(document.querySelector(".page").textContent).toContain("Pack [[bag]]");
  expect(document.querySelector(".page input").ariaLabel).toBe("Pack [[bag]]");
  for (const box of document.querySelectorAll(".page input")) box.click();
  await vi.waitFor(() => expect(first("entry:").text).toBe(text.replaceAll("[ ]", "[x]")));
  press("Edit the text");
  expect(document.querySelector(".entry textarea").value).toBe(text.replaceAll("[ ]", "[x]"));
  press("Show formatted");
  // A new one is written first.
  press("New entry");
  expect(document.activeElement.tagName).toBe("TEXTAREA");
  document.activeElement.value = "x";
  document.activeElement.dispatchEvent(new Event("input", { bubbles: true }));
  await vi.waitFor(() => expect(stored.size).toBe(2));
});

test("a new entry that only got a tick is kept, marks its day and comes back after Undo", async () => {
  stored.set("template", "- [ ] Water");
  await import("../journal/ui/main.js");
  const marked = () => document.querySelector(".day.today").classList.contains("written");
  press("New entry");
  press("Show formatted");
  expect(marked()).toBe(false);
  document.querySelector(".page input").click();
  expect(marked()).toBe(true);
  await vi.waitFor(() => expect(first("entry:")?.text).toBe("- [x] Water"));
  buttons()
    .find((button) => button.ariaLabel?.startsWith("Delete the entry"))
    .click();
  await vi.waitFor(() => expect(first("entry:")).toBeUndefined());
  press("Undo");
  expect(document.querySelector(".page input").checked).toBe(true);
  await vi.waitFor(() => expect(first("entry:")?.text).toBe("- [x] Water"));
  // Nothing to show as formatted in what the search finds.
  type("[type=search]", "Water");
  expect(buttons().map((button) => button.textContent)).not.toContain("Edit the text");
});

test("tasks are found by their titles and steps, also those that are done", async () => {
  const plain = { date: null, time: null, repeat: null, day: null, done: null, created: 1 };
  const steps = [{ title: "Çay", done: false }];
  stored.set("task:a", { ...plain, id: "a", title: "Shop", steps });
  stored.set("task:b", { ...plain, id: "b", title: "Call" });
  stored.set("task:c", { ...plain, id: "c", title: "Tea cups", done: 5 });
  for (let n = 0; n < 101; n++) {
    const done = { task: "x", title: n ? "Run" : "Drink tea", date: "2027-01-01", done: n };
    stored.set(`done:x:${n}`, done);
  }
  await import("../tasks/ui/main.js");
  const names = () => [...document.querySelectorAll("li[data-id]")].map((one) => one.dataset.id);
  const details = [...document.querySelectorAll("main > details")][0];
  const done = () => [...details.querySelectorAll("li")].map((one) => one.firstChild.textContent);
  const found = () => document.querySelector(".search [role=status]").textContent;
  expect(done()).not.toContain("Drink tea");
  expect(details.textContent).toContain("These are the last 100.");

  type("[type=search]", "cay");
  expect(names()).toEqual(["a"]);
  expect(found()).toBe("Found: 1 to do, 0 done");
  type("[type=search]", "run");
  expect(found()).toBe("Found: 0 to do, 100 done");
  type("[type=search]", "tea");
  expect(names()).toEqual([]);
  expect(details.open).toBe(true);
  expect(done()).toEqual(["Tea cups", "Drink tea"]);
  type("[type=search]", "nowhere");
  expect(found()).toBe("Nothing found.");

  // One that is being changed stays, also when it no longer fits.
  type("[type=search]", "call");
  press("Edit: Call");
  type("li .title", "Write");
  type("[type=search]", "shop");
  expect(names().toSorted()).toEqual(["a", "b"]);
  expect(found()).toBe("Found: 1 to do, 0 done");
  expect(document.querySelector("li .title").value).toBe("Write");
  press("Save");
  await vi.waitFor(() => expect(stored.get("task:b").title).toBe("Write"));
  await vi.waitFor(() => expect(document.activeElement.closest("li")?.dataset.id).toBe("b"));
  // A new one is seen, whatever was searched.
  type("input.title", "Sleep");
  press("Add");
  await vi.waitFor(() => expect(names()).toHaveLength(3));
  expect(document.querySelector("[type=search]").value).toBe("");
  expect(found()).toBe("");
  expect(details.open).toBe(false);
});

test("what was found can be done, brought back and changed", async () => {
  const plain = { date: null, time: null, repeat: null, day: null, done: null, created: 1 };
  stored.set("task:a", {
    ...plain,
    id: "a",
    title: "Shop",
    steps: [{ title: "Milk", done: false }],
  });
  stored.set("task:b", { ...plain, id: "b", title: "Call" });
  for (let n = 0; n < 120; n++) {
    stored.set(`done:x:${n}`, { task: "x", title: "Run", date: "2027-01-01", done: n + 1 });
  }
  await import("../tasks/ui/main.js");
  const names = () => [...document.querySelectorAll("li[data-id]")].map((one) => one.dataset.id);
  const found = () => document.querySelector(".search [role=status]").textContent;
  type("[type=search]", "run");
  expect(document.querySelector("main > details").textContent).toContain("Only the last 100");
  type("[type=search]", "milk");
  document.querySelector("[data-id=a] label input").click();
  await vi.waitFor(() => expect(found()).toBe("Found: 0 to do, 1 done"));
  press("Undo");
  await vi.waitFor(() => expect(found()).toBe("Found: 1 to do, 0 done"));
  // It stays although it no longer fits, until something else is searched.
  document.querySelector("[data-id=a] summary").click();
  press("Edit: Milk");
  type("dialog input", "Bread");
  press("Save");
  await vi.waitFor(() => expect(found()).toBe("Nothing found."));
  expect(names()).toEqual(["a"]);
  type("[type=search]", "milk ");
  expect(names()).toEqual(["a"]);
  type("[type=search]", "call");
  expect(names()).toEqual(["b"]);
});

const ofBoard = (id, kind, text, more) => {
  const plain = { by: "", done: false, size: "small", tone: "plain", created: 1, board: "x" };
  stored.set(`card:${id}`, { ...plain, id, kind, text, ...more });
};
const onBoard = () => [...document.querySelectorAll(".card")].map((one) => one.dataset.id);

test("a board is made, gets a card, and both are kept", async () => {
  await import("../board/ui/main.js");
  press("New board");
  expect(document.querySelector("dialog input").value).toBe(String(new Date().getFullYear()));
  press("Save");
  await vi.waitFor(() => expect(first("board:")).toBeDefined());
  press("Quote");
  press("Save");
  // Nothing was written, so it is asked again.
  await vi.waitFor(() =>
    expect(document.querySelector("dialog [role=alert]").textContent).toBe(
      "Write something first.",
    ),
  );
  type("dialog textarea", "Keep <b>going</b>");
  type("dialog input", "Ada");
  refuse = "full";
  press("Save");
  await vi.waitFor(() =>
    expect(document.querySelector("dialog [role=alert]").textContent).toContain("no room"),
  );
  refuse = undefined;
  expect(document.querySelector("dialog textarea").value).toBe("Keep <b>going</b>");
  press("Save");
  await vi.waitFor(() => expect(first("card:")).toMatchObject({ kind: "quote", by: "Ada" }));
  expect(document.querySelector(".words").textContent).toBe("Keep <b>going</b>");
  await vi.waitFor(() => expect(document.activeElement.dataset.control).toBe("edit"));
  // Without the tools there are only the cards.
  press("Done");
  expect(buttons().map((button) => button.textContent)).toEqual(["Edit the board"]);
});

test("cards are moved, deleted and brought back with their photo", async () => {
  stored.set("board:x", { id: "x", name: "2027", created: 1, cards: ["a", "b", "c"] });
  ofBoard("a", "text", "One");
  ofBoard("b", "photo", "", { size: "large" });
  stored.set("photo:b", "data:image/webp;base64,AAAA");
  ofBoard("c", "goal", "Run");
  await import("../board/ui/main.js");
  document.querySelector(".goal input").click();
  await vi.waitFor(() => expect(stored.get("card:c").done).toBe(true));
  expect(document.querySelector(".photo img").alt).toBe("Photo without a description");

  press("Edit the board");
  press("Move earlier: One");
  press("Move later: One");
  await vi.waitFor(() => expect(onBoard()).toEqual(["b", "a", "c"]));
  expect(document.querySelector(".row [role=status]").textContent).toBe("Now at place 2 of 3.");

  press("Delete: Photo without a description");
  await vi.waitFor(() => expect(onBoard()).toEqual(["a", "c"]));
  expect(stored.has("photo:b")).toBe(false);
  expect(document.activeElement.textContent).toBe("Undo");
  press("Undo");
  await vi.waitFor(() => expect(onBoard()).toEqual(["b", "a", "c"]));
  expect(stored.get("photo:b")).toBe("data:image/webp;base64,AAAA");
  expect(stored.get("board:x").cards).toEqual(["b", "a", "c"]);
});

test("the mouse drags a card to the place of another", async () => {
  stored.set("board:x", { id: "x", name: "2027", created: 1, cards: ["a", "b", "c"] });
  for (const id of ["a", "b", "c"]) ofBoard(id, "text", id);
  await import("../board/ui/main.js");
  press("Edit the board");
  const card = (id) => document.querySelector(`.card[data-id=${id}]`);
  const drag = (type, x, pointerType = "mouse", buttons = 1) => {
    const event = new MouseEvent(type, { bubbles: true, clientX: x, clientY: 0, buttons });
    // A quick mouse has left the card before it moves.
    const on = type === "pointerdown" ? card("a") : card("b");
    on.dispatchEvent(Object.assign(event, { pointerType, pointerId: 1 }));
  };
  card("a").setPointerCapture = () => {};
  document.elementsFromPoint = () => [card("a"), card("c")];
  drag("pointerdown", 0, "touch");
  drag("pointermove", 50);
  expect(card("a").className).not.toContain("held");
  drag("pointerdown", 0);
  drag("pointermove", 3);
  expect(card("a").className).not.toContain("held");
  drag("pointermove", 50);
  expect(card("c").className).toContain("over");
  // Released where the page could not see it.
  drag("pointermove", 60, "mouse", 0);
  expect(card("a").className).not.toContain("held");
  drag("pointerdown", 0);
  drag("pointermove", 50);
  drag("pointerup", 50);
  await vi.waitFor(() => expect(onBoard()).toEqual(["b", "c", "a"]));
});

test("a board is deleted with its cards after a question, and no other one", async () => {
  stored.set("board:x", { id: "x", name: "2027", created: 1, cards: ["a"] });
  stored.set("board:y", { id: "y", name: "2028", created: 2, cards: ["z"] });
  stored.set("last", "x");
  ofBoard("a", "photo", "Sea");
  stored.set("photo:a", "data:image/webp;base64,AAAA");
  ofBoard("z", "text", "Other", { board: "y" });
  await import("../board/ui/main.js");
  expect(onBoard()).toEqual(["a"]);
  press("Edit the board");
  press("Delete the board");
  expect(document.querySelector("dialog").textContent).toContain("Delete “2027”?");
  press("Cancel");
  await undefined;
  expect(stored.has("board:x")).toBe(true);
  press("Delete the board");
  press("Delete");
  await vi.waitFor(() => expect(onBoard()).toEqual(["z"]));
  expect([...stored.keys()].toSorted()).toEqual(["board:y", "card:z", "last"]);
});

test("boards that cannot be read are not written over", async () => {
  qne.storage.entries = () => {
    throw new Error();
  };
  await import("../board/ui/main.js");
  expect(alert()).toContain("could not be read");
  expect(buttons()).toEqual([]);
});

test("a photo is waited for in the dialog, and only the last chosen file counts", async () => {
  /** What answers for each file, by its name. */
  const ready = {};
  vi.doMock("../shared/ui/photo.js", () => ({
    shrink: ({ name }) => new Promise((resolve) => (ready[name] = resolve)),
  }));
  stored.set("board:x", { id: "x", name: "2027", created: 1, cards: ["a"] });
  ofBoard("a", "photo", "Sea");
  stored.set("photo:a", "old");
  await import("../board/ui/main.js");
  const choose = (name) => {
    const field = document.querySelector("dialog [type=file]");
    Object.defineProperty(field, "files", { configurable: true, value: [{ name }] });
    field.dispatchEvent(new Event("change"));
  };
  const wrong = () => document.querySelector("dialog [role=alert]").textContent;
  const settle = () => new Promise((resolve) => setTimeout(resolve));
  press("Edit the board");
  press("Edit: Sea");
  choose("slow");
  choose("good");
  ready.good("new");
  await settle();
  ready.slow(undefined);
  await settle();
  expect(wrong()).toBe("");

  choose("broken");
  press("Save");
  press("Save");
  expect(document.querySelector("dialog [role=status]").textContent).toBe("Preparing the photo…");
  ready.broken(undefined);
  await settle();
  expect(wrong()).toContain("cannot be used");
  expect(stored.get("photo:a")).toBe("old");
  // It was said, so now the good one before is kept.
  press("Save");
  await vi.waitFor(() => expect(stored.get("photo:a")).toBe("new"));
  await vi.waitFor(() => expect(document.querySelector("dialog")).toBeNull());

  press("Edit: Sea");
  choose("late");
  press("Save");
  press("Cancel");
  ready.late("unwanted");
  await settle();
  expect(stored.get("photo:a")).toBe("new");
  vi.doUnmock("../shared/ui/photo.js");
});

test("a full board takes no more cards", async () => {
  const ids = Array.from({ length: 200 }, (_, index) => `c${index}`);
  stored.set("board:x", { id: "x", name: "2027", created: 1, cards: ids });
  for (const id of ids) ofBoard(id, "text", id);
  await import("../board/ui/main.js");
  press("Edit the board");
  press("Text");
  expect(alert()).toContain("no room for more cards");
  expect(document.querySelector("dialog")).toBeNull();
});

test("photos of the journal are kept beside their entry and come back with it", async () => {
  vi.doMock("../shared/ui/photo.js", () => ({
    shrink: async ({ name }) => (name.startsWith("bad") ? undefined : `data:image/webp,${name}`),
  }));
  await import("../journal/ui/main.js");
  const choose = (...names) => {
    const field = document.querySelector(".entry [type=file]");
    Object.defineProperty(field, "files", {
      configurable: true,
      value: names.map((name) => ({ name })),
    });
    field.dispatchEvent(new Event("change"));
  };
  const photos = () => [...stored].filter(([key]) => key.startsWith("photo:")).map(([, v]) => v);
  const shown = () => [...document.querySelectorAll(".photos img")].map(({ alt }) => alt);
  const saved = () =>
    vi.waitFor(() => expect(document.body.textContent).toContain("Saved"), { timeout: 3000 });
  press("New entry");
  choose("sea", "bad.txt", "sky");
  await vi.waitFor(() => expect(shown()).toEqual(["Photo", "Photo"]));
  expect(document.querySelector(".entry [role=status]").textContent).toContain("bad.txt");
  type(".photos input", "The <b>sea</b>");
  await vi.waitFor(() => expect(first("entry:")?.photos?.[0].text).toBe("The <b>sea</b>"), {
    timeout: 3000,
  });
  await saved();
  expect(photos().sort()).toEqual(["data:image/webp,sea", "data:image/webp,sky"]);

  // Found by what it shows.
  type("[type=search]", "SEA");
  expect(document.querySelector(".found").textContent).toContain("The <b>sea</b>");
  type("[type=search]", "");

  const { time } = first("entry:");
  press(`Delete photo 1 of ${time}`);
  await vi.waitFor(() => expect(photos()).toEqual(["data:image/webp,sky"]));
  expect(document.activeElement.textContent).toBe("Undo");
  press("Undo");
  expect(shown()).toEqual(["The <b>sea</b>", "Photo"]);
  await vi.waitFor(() => expect(photos()).toHaveLength(2));

  press(`Delete the entry of ${time}`);
  await vi.waitFor(() => expect(stored.size).toBe(0), { timeout: 3000 });
  press("Undo");
  await vi.waitFor(() => expect(stored.size).toBe(3), { timeout: 3000 });
  expect(first("entry:").photos.map(({ text }) => text)).toEqual(["The <b>sea</b>", ""]);

  choose(...Array.from({ length: 9 }, (_, index) => `p${index}`));
  await vi.waitFor(() => expect(shown()).toHaveLength(10));
  await vi.waitFor(() => expect(document.body.textContent).toContain("room for 10 photos"));
  await vi.waitFor(() => expect(photos()).toHaveLength(10), { timeout: 5000 });
  await saved();
  vi.doUnmock("../shared/ui/photo.js");
}, 15_000);

test("photos of the journal are read with their day, and not deleted unread", async () => {
  const day = today();
  const entry = { id: "a", date: day, time: "09:00", mood: null, text: "Trip", created: 1 };
  stored.set(`entry:${day}:a`, { ...entry, photos: [{ id: "p", text: "Sea" }] });
  stored.set(`photo:${day}:a:p`, "data:image/webp,sea");
  const { entries } = qne.storage;
  const asked = [];
  qne.storage.entries = (prefix) => {
    asked.push(prefix);
    if (prefix.startsWith("photo:")) throw new Error("broken");
    return entries(prefix);
  };
  await import("../journal/ui/main.js");
  await vi.waitFor(() =>
    expect(document.querySelector(".photos").textContent).toContain("could not be read"),
  );
  expect(new Set(asked)).toEqual(new Set(["entry:", `photo:${day}:`]));
  press("Delete photo 1 of 09:00");
  press("Delete the entry of 09:00");
  await vi.waitFor(() => expect(alert()).toContain("could not be read"));
  expect(stored.size).toBe(2);

  qne.storage.entries = entries;
  press("Today");
  await vi.waitFor(() => expect(document.querySelector(".photos img")?.alt).toBe("Sea"));
  expect(alert()).toBe("");
  press("Show formatted");
  expect(document.querySelector(".photos").textContent).toBe("Sea");
  expect(document.querySelector(".photos button")).toBeNull();
});

test("photos of the journal that come late disturb nothing", async () => {
  /** What goes on with each, by its name. */
  const ready = {};
  vi.doMock("../shared/ui/photo.js", () => ({
    shrink: ({ name }) => new Promise((resolve) => (ready[name] = resolve)),
  }));
  const day = today();
  const entry = { id: "a", date: day, time: "09:00", mood: null, text: "Trip", created: 1 };
  const photos = Array.from({ length: 9 }, (_, index) => ({ id: `p${index}`, text: "" }));
  stored.set(`entry:${day}:a`, { ...entry, photos });
  for (const { id } of photos) stored.set(`photo:${day}:a:${id}`, `data:image/webp,${id}`);
  const { entries } = qne.storage;
  let read;
  qne.storage.entries = async function* (prefix) {
    if (prefix.startsWith("photo:")) await new Promise((resolve) => (read = resolve));
    yield* entries(prefix);
  };
  await import("../journal/ui/main.js");
  const field = document.querySelector(".photos input");
  const settle = () => new Promise((resolve) => setTimeout(resolve));
  const shown = () => document.querySelectorAll(".photos li").length;
  // Asked for while they are read, and then the user looks for something else.
  press("Delete the entry of 09:00");
  type("[type=search]", "x");
  type("[type=search]", "");
  press("Today");
  type("[type=search]", "x");
  read();
  await settle();
  await settle();
  expect(stored.has(`entry:${day}:a`)).toBe(true);
  type("[type=search]", "");
  expect(field.isConnected).toBe(false);
  expect(document.querySelectorAll(".photos img")).toHaveLength(9);

  // Two choices at once, with room for one.
  const choose = (name) => {
    const files = document.querySelector(".entry [type=file]");
    Object.defineProperty(files, "files", { configurable: true, value: [{ name }] });
    files.dispatchEvent(new Event("change"));
  };
  choose("one");
  choose("two");
  ready.one("data:image/webp,one");
  await settle();
  document.querySelector(".day:not([aria-pressed=true])").click();
  ready.two("data:image/webp,two");
  await settle();
  press("Today");
  expect(shown()).toBe(10);
  // It is told when the user is back.
  expect(document.querySelector(".news").textContent).toContain("room for 10 photos");

  press("Delete photo 1 of 09:00");
  await vi.waitFor(() => expect(shown()).toBe(9));
  choose("three");
  ready.three("data:image/webp,three");
  await settle();
  expect(shown()).toBe(10);
  expect(buttons().map((button) => button.textContent)).not.toContain("Undo");
  await vi.waitFor(() => expect(document.body.textContent).toContain("Saved"), { timeout: 5000 });
  vi.doUnmock("../shared/ui/photo.js");
}, 15_000);

test("what is written beside a photo stays while the photo is read", async () => {
  const day = today();
  const entry = { id: "a", date: day, time: "09:00", mood: null, text: "Trip", created: 1 };
  stored.set(`entry:${day}:a`, { ...entry, photos: [{ id: "p", text: "" }] });
  stored.set(`photo:${day}:a:p`, "data:image/webp,sea");
  const { entries } = qne.storage;
  let read;
  qne.storage.entries = async function* (prefix) {
    if (prefix.startsWith("photo:")) await new Promise((resolve) => (read = resolve));
    yield* entries(prefix);
  };
  await import("../journal/ui/main.js");
  const field = document.querySelector(".photos input");
  expect(field.ariaLabel).toBe("What photo 1 of 09:00 shows");
  field.focus();
  type(".photos input", "Sea");
  read();
  await vi.waitFor(() => expect(document.querySelector(".photos img")?.alt).toBe("Sea"));
  expect(document.activeElement).toBe(field);
  type(".photos input", "Sea and sky");
  expect(document.querySelector(".photos img").alt).toBe("Sea and sky");
  await vi.waitFor(() => expect(stored.get(`entry:${day}:a`).photos[0].text).toBe("Sea and sky"));
});

/** Lets no photo be stored. */
const refusePhotos = (code) => {
  const { write } = qne.storage;
  qne.storage.write = async (changes) => {
    const has = Object.entries(changes).some(([key, value]) => key.startsWith("photo:") && value);
    if (has) throw Object.assign(new Error(), { code });
    return write(changes);
  };
};
const chooseFile = (name) => {
  const files = document.querySelector("[type=file]");
  Object.defineProperty(files, "files", { configurable: true, value: [{ name }] });
  files.dispatchEvent(new Event("change"));
};
const SLOWLY = { timeout: 3000 };

test.each([
  ["journal", "New entry", "li textarea", "entry:"],
  ["notes", "New note", "#text", "note:"],
])("in %s, a photo without room is given up and the text is kept", async (name, add, text, key) => {
  vi.doMock("../shared/ui/photo.js", () => ({ shrink: async () => "data:image/webp,big" }));
  await import(`../${name}/ui/main.js`);
  refusePhotos("full");
  press(add);
  type(text, "Trip");
  chooseFile("big");
  const news = () => document.querySelector(".news").textContent;
  await vi.waitFor(() => expect(news()).toContain("no room"), SLOWLY);
  expect(document.querySelector(".photos li")).toBeNull();
  type(text, "Trip home");
  const kept = { text: "Trip home", photos: [] };
  await vi.waitFor(() => expect(first(key)).toMatchObject(kept), SLOWLY);
  await vi.waitFor(() => expect(document.body.textContent).toContain("Saved"), SLOWLY);
  expect(alert()).toBe("");
  vi.doUnmock("../shared/ui/photo.js");
});

test("another failure of a photo names its entry and is tried again", async () => {
  vi.doMock("../shared/ui/photo.js", () => ({ shrink: async () => "data:image/webp,big" }));
  await import("../journal/ui/main.js");
  const { write } = qne.storage;
  refusePhotos("failed");
  press("New entry");
  chooseFile("big");
  await vi.waitFor(() => expect(alert()).toMatch(/2\d{3}, \d\d:\d\d: ./), SLOWLY);
  qne.storage.write = write;
  press("Try again");
  await vi.waitFor(() => expect(first("entry:")?.photos).toHaveLength(1), SLOWLY);
  expect(first("photo:")).toBe("data:image/webp,big");
  vi.doUnmock("../shared/ui/photo.js");
});

test.each([
  ["journal", "New entry", "Today", "entry"],
  ["notes", "New note", "New note", "note"],
])("in %s, something new is only kept once it has a photo", async (name, add, leave, kind) => {
  const ready = {};
  vi.doMock("../shared/ui/photo.js", () => ({
    shrink: ({ name }) => new Promise((resolve) => (ready[name] = resolve)),
  }));
  await import(`../${name}/ui/main.js`);
  press(add);
  chooseFile("bad");
  ready.bad(undefined);
  await vi.waitFor(() => expect(document.querySelector(".news").textContent).toContain("bad"));
  expect(stored.size).toBe(0);
  // Also if it is not shown any more when its photo is ready.
  chooseFile("good");
  press(leave);
  ready.good("data:image/webp,good");
  const kinds = () => [...stored.keys()].map((key) => key.split(":")[0]).sort();
  await vi.waitFor(() => expect(kinds()).toEqual([kind, "photo"].sort()), SLOWLY);
  vi.doUnmock("../shared/ui/photo.js");
});

test("photos of a note are kept with it, found, and deleted for good with it", async () => {
  vi.doMock("../shared/ui/photo.js", () => ({
    shrink: async ({ name }) => (name === "bad" ? undefined : `data:image/webp,${name}`),
  }));
  const photos = () => [...stored.keys()].filter((key) => key.startsWith("photo:"));
  await import("../notes/ui/main.js");
  press("New note");
  const choose = (...names) => {
    const files = document.querySelector(".editor [type=file]");
    Object.defineProperty(files, "files", {
      configurable: true,
      value: names.map((name) => ({ name })),
    });
    files.dispatchEvent(new Event("change"));
  };
  // A new note is kept with its first photo, also without words.
  choose("sea", "bad", "sky");
  await vi.waitFor(() => expect(document.querySelectorAll(".photos img")).toHaveLength(2));
  await vi.waitFor(() => expect(document.querySelector(".news").textContent).toContain("bad"));
  await vi.waitFor(() => expect(first("note:")?.photos).toHaveLength(2), { timeout: 3000 });
  expect(photos()).toHaveLength(2);

  const field = document.querySelector(".photos input");
  field.focus();
  type(".photos input", "Harbour");
  type("#text", "Trip");
  expect(document.activeElement).toBe(field); // Nothing was drawn again.
  expect(field.isConnected).toBe(true);
  await vi.waitFor(
    () =>
      expect(first("note:")).toMatchObject({
        text: "Trip",
        photos: [{ text: "Harbour" }, { text: "" }],
      }),
    { timeout: 3000 },
  );
  type("[type=search]", "harbour");
  expect(document.querySelectorAll(".note")).toHaveLength(1);
  type("[type=search]", "");

  press("Delete photo 2");
  expect(document.querySelector("dialog").textContent).toContain("for good");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(photos()).toHaveLength(1));
  await vi.waitFor(() => expect(first("note:").photos).toHaveLength(1));

  press("Show formatted");
  expect(document.querySelector(".photos").textContent).toBe("Harbour");
  expect(buttons().map((button) => button.textContent)).not.toContain("Add photos");
  press("Edit the text");

  press("Move to trash");
  press("Trash");
  document.querySelector(".note").click();
  expect(document.querySelector(".photos button, .photos input")).toBeNull();
  expect(document.querySelector(".photos img").alt).toBe("Harbour");
  // One that no note names, because the module was closed at a bad moment.
  stored.set(`photo:${first("note:").id}:left`, "x");
  press("Delete for good");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.size).toBe(0), { timeout: 3000 });
  vi.doUnmock("../shared/ui/photo.js");
});

test("a workout follows a program, goes on after closing, and becomes progress", async () => {
  await import("../fitness/ui/main.js");
  press("New program");
  press("Save");
  expect(alert()).toBe("Give the program a name.");
  type(".title", "Push");
  type(".name", "Bench");
  type(".weight", "40");
  press("Add exercise");
  expect(document.activeElement).toBe(document.querySelector("li:nth-child(2) .name"));
  type("li:nth-child(2) .name", "Dips");
  type("li:nth-child(2) .sets", "1");
  press("Move up: Dips");
  press("Save");
  await vi.waitFor(() => expect(first("program:")?.exercises).toHaveLength(2));
  expect(first("program:").exercises.map(({ name }) => name)).toEqual(["Dips", "Bench"]);
  expect(document.activeElement.ariaLabel).toBe("Edit: Push");

  press("Start: Push");
  await vi.waitFor(() => expect(stored.get("now")?.exercises).toHaveLength(2));
  press("Finish workout");
  expect(alert()).toContain("Tick at least one set");
  const reps = '[aria-label="Bench, set 1"] .reps';
  type(reps, "x");
  document.querySelector('[aria-label="Bench, set 1"] [type=checkbox]').click();
  expect(alert()).toContain("whole number of repetitions");
  expect(document.activeElement).toBe(document.querySelector(reps));
  type(reps, "8");
  document
    .querySelector(reps)
    .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  expect(document.activeElement).toBe(document.querySelector('[aria-label="Bench, set 2"] .reps'));
  await vi.waitFor(() =>
    expect(stored.get("now").exercises[1].sets[0]).toEqual({ reps: "8", weight: "40", done: true }),
  );

  // Closed and opened again.
  vi.resetModules();
  document.body.replaceChildren();
  await import("../fitness/ui/main.js");
  expect(document.body.textContent).toContain("1 of 4 sets done");
  press("Add a set: Bench");
  expect(document.querySelectorAll("[data-set]")).toHaveLength(5);
  press("Finish workout");
  expect(document.querySelector("dialog").textContent).toContain("4 sets are not ticked");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(first("workout:")).toBeDefined(), { timeout: 3000 });
  expect(stored.has("now")).toBe(false);
  expect(first("workout:")).toMatchObject({
    title: "Push",
    exercises: [{ name: "Bench", sets: [{ reps: 8, weight: 40 }] }],
  });
  await vi.waitFor(() => expect(document.body.textContent).toContain("Best set: 8 × 40 kg"));
  expect(document.body.textContent).toContain("1 workout this week");

  // The next one begins where this one ended.
  press("Start: Push");
  await vi.waitFor(() => expect(document.querySelector(reps)?.value).toBe("8"));
  expect(document.body.textContent).toContain("Last time: 8\u00a0×\u00a040\u00a0kg");
  press("Discard");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.has("now")).toBe(false));
  buttons()
    .find((b) => b.ariaLabel?.startsWith("Delete: Push,"))
    .click();
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(first("workout:")).toBeUndefined());
  expect(first("program:")).toBeDefined();
});

test("a workout that cannot be stored stays on the page", async () => {
  await import("../fitness/ui/main.js");
  refuse = "full";
  press("Start without a program");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  expect(document.querySelector(".add")).toBeNull();
  refuse = undefined;
  press("Start without a program");
  await vi.waitFor(() => expect(document.querySelector(".add")).not.toBeNull());
  type(".add", "Squat");
  press("Add exercise");
  type(".reps", "5");
  await vi.waitFor(() => expect(stored.get("now").exercises[0]?.sets[0].reps).toBe("5"));
  refuse = "failed";
  document.querySelector("[type=checkbox]").click();
  press("Finish workout");
  await vi.waitFor(() => expect(alert()).not.toBe(""));
  await new Promise((done) => setTimeout(done, 500));
  expect(document.querySelector(".reps").value).toBe("5");
  expect(alert()).not.toBe("");
  refuse = undefined;
  // Another language leaves what was typed.
  say({ language: "tr", theme: "light" });
  expect(document.querySelector(".reps").value).toBe("5");
  press("Antrenmanı bitir");
  await vi.waitFor(() => expect(first("workout:")).toBeDefined(), { timeout: 3000 });
  expect(alert()).toBe("");
});

test("a workout that had no room is stored once there is some", async () => {
  stored.set("workout:2026-12-01:a", {
    id: "a",
    program: null,
    title: "Old",
    date: "2026-12-01",
    begun: 1,
    ended: 2,
    exercises: [{ name: "Squat", sets: [{ reps: 5, weight: null }] }],
  });
  await import("../fitness/ui/main.js");
  press("Start without a program");
  await vi.waitFor(() => expect(document.querySelector(".add")).not.toBeNull());
  type(".add", "Squat");
  press("Add exercise");
  await vi.waitFor(() => expect(stored.get("now").exercises).toHaveLength(1));
  refuse = "full";
  type(".reps", "7");
  await vi.waitFor(() => expect(alert()).toContain("no room"));
  type(".add", "Deadli");
  refuse = undefined;
  press("Delete: Old, Dec 1, 2026");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.get("now").exercises[0].sets[0].reps).toBe("7"), {
    timeout: 3000,
  });
  expect(alert()).toBe("");
  // Drawing again leaves the name that is being written.
  expect(document.querySelector(".add").value).toBe("Deadli");
});

test("a program that is written while it is stored is not doubled or lost", async () => {
  stored.set("workout:2026-12-01:a", {
    id: "a",
    program: null,
    title: "Old",
    date: "2026-12-01",
    begun: 1,
    ended: 2,
    exercises: [{ name: "Squat", sets: [{ reps: 5, weight: null }] }],
  });
  await import("../fitness/ui/main.js");
  const programs = () => [...stored].filter(([key]) => key.startsWith("program:"));
  const isOffered = () => buttons().some((b) => b.ariaLabel?.startsWith("Do it again"));
  expect(isOffered()).toBe(true);
  press("New program");
  expect(isOffered()).toBe(false);
  type(".title", "One");
  type(".name", "Squat");
  press("Save");
  type(".title", "Two");
  press("Save");
  await vi.waitFor(() => expect(first("program:")?.name).toBe("Two"));
  expect(programs()).toHaveLength(1);
  await vi.waitFor(() => expect(isOffered()).toBe(true));

  press("New program");
  type(".title", "Three");
  type(".name", "Squat");
  const { write } = qne.storage;
  let go;
  qne.storage.write = (changes) =>
    new Promise((resolve) => {
      go = () => resolve(write(changes));
    });
  press("Save");
  await vi.waitFor(() => expect(go).toBeDefined());
  press("Cancel");
  press("New program");
  type(".title", "Four");
  go();
  await vi.waitFor(() => expect(programs()).toHaveLength(2));
  await new Promise((done) => setTimeout(done, 20));
  expect(document.querySelector(".title").value).toBe("Four");
});

test("expenses are added, changed, budgeted and deleted", async () => {
  await import("../finance/ui/main.js");
  const agree = () => [...document.querySelectorAll("dialog button")].at(-1).click();
  press("Add");
  expect(alert()).toBe("");
  expect(document.querySelector(".fields [role=alert]").textContent).toContain("above zero");
  const [, category] = document.querySelectorAll(".fields input");
  type(".fields .amount", "1,200.50");
  category.value = "Ev & bahçe";
  press("Add");
  await vi.waitFor(() => expect(first("entry:")).toMatchObject({ cents: 120050, out: true }));
  expect(stored.get("currency")).toBe("USD");
  // The category stays for the next one, the amount does not.
  await vi.waitFor(() => expect(document.querySelector(".amount").value).toBe(""));
  expect(category.value).toBe("Ev & bahçe");
  const text = () => document.querySelector("main").textContent;
  expect(text()).toContain("$1,200.50");

  press("Budget: Ev & bahçe");
  type("dialog input", "1000");
  agree();
  await vi.waitFor(() => expect(first("budget:")?.cents).toBe(100000));
  expect(text()).toContain("$1,200.50 of $1,000.00, 120%");
  expect(text()).toContain("$200.50 over the budget");
  expect(document.activeElement.ariaLabel).toBe("Budget: Ev & bahçe");

  // With another month it is no longer shown in this one.
  const edit = () => buttons().find((b) => b.ariaLabel?.startsWith("Edit: Ev & bahçe"));
  edit().click();
  type("dialog .amount", "");
  agree();
  expect(document.querySelector("dialog [role=alert]").textContent).toContain("above zero");
  await new Promise((done) => setTimeout(done)); // The first attempt ends.
  type("dialog .amount", "5");
  type("dialog [type=date]", "2020-02-29");
  agree();
  await vi.waitFor(() => expect(edit()).toBeUndefined());
  const keys = [...stored.keys()].filter((key) => key.startsWith("entry:"));
  expect(keys).toEqual([expect.stringMatching(/^entry:2020-02-29:/)]);
  // A budget that is emptied goes away.
  press("Budget: Ev & bahçe");
  type("dialog input", "");
  agree();
  await vi.waitFor(() => expect(first("budget:")).toBeUndefined());

  // The sign stays with the amounts if the language changes.
  category.value = "";
  type(".fields .amount", "1,500");
  say({ language: "tr", theme: "light" });
  expect(text()).toContain("$0,00");
  // What was typed means the same in another language.
  expect(document.querySelector(".amount").value).toBe("1500");
  press("Ekle");
  await vi.waitFor(() => expect(text()).toContain("$1.500,00"));
  press("Bütçe: Kategorisiz");
  expect(document.querySelector("dialog h2").textContent).toContain("Kategorisiz");
});

test("what is regular is offered on its day, and added once", async () => {
  await import("../finance/ui/main.js");
  press("New regular one");
  type("dialog .amount", "50");
  const [, , name] = document.querySelectorAll("dialog input");
  name.value = "Rent";
  type("dialog [type=date]", "2020-01-31");
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(first("regular:")?.day).toBe(31));
  const offered = (what) => buttons().find((b) => b.ariaLabel?.startsWith(`${what}: Rent`));
  await vi.waitFor(() => expect(offered("Add")).toBeDefined());
  const add = offered("Add");
  add.click();
  add.click();
  await vi.waitFor(() => expect(first("regular:").date).toBe("2020-02-29"));
  await new Promise((done) => setTimeout(done, 20));
  const entries = () => [...stored.keys()].filter((key) => key.startsWith("entry:"));
  expect(entries()).toHaveLength(1);
  expect(first("entry:")).toMatchObject({ date: "2020-01-31", text: "Rent", cents: 5000 });
  offered("Skip").click();
  // The 31st comes back after the short month.
  await vi.waitFor(() => expect(first("regular:").date).toBe("2020-03-31"));
  expect(entries()).toHaveLength(1);
  offered("Skip").click();
  await vi.waitFor(() => expect(first("regular:").date).toBe("2020-04-30"));
  expect(document.activeElement.ariaLabel).toContain("Skip: Rent");
  // Once a year from now on, and then on this day.
  offered("Edit").click();
  const often = document.querySelector("dialog label:last-of-type select");
  often.value = "year";
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(first("regular:")).toMatchObject({ per: "year", day: 30 }));
});

test("an entry that cannot be stored stays in the fields, and the table can be copied", async () => {
  await import("../finance/ui/main.js");
  refuse = "full";
  type(".amount", "5");
  press("Add");
  const problem = () => document.querySelector(".fields [role=alert]").textContent;
  await vi.waitFor(() => expect(problem()).toContain("no room"));
  expect(document.querySelector(".amount").value).toBe("5");
  refuse = undefined;
  press("Add");
  await vi.waitFor(() => expect(first("entry:")).toBeDefined());
  press("As a table (CSV)");
  const area = document.querySelector("dialog textarea");
  expect(area.value).toBe(`"Date","Category","Description","Amount"\n${today()},"","",-5.00\n`);
  expect(area.selectionEnd).toBe(area.value.length);
  expect(document.querySelectorAll("dialog button")).toHaveLength(1);
});

test("an event is made, repeated, left out once and deleted", async () => {
  await import("../calendar/ui/main.js");
  const agree = () => [...document.querySelectorAll("dialog button")].at(-1).click();
  const field = (name) =>
    [...document.querySelectorAll("dialog label")]
      .find((label) => label.textContent.startsWith(name))
      .querySelector("input, select, textarea");
  const text = () => document.querySelector(".list").textContent;
  press("New event");
  agree();
  expect(document.querySelector("dialog [role=alert]").textContent).toBe("Write what it is.");
  await new Promise((done) => setTimeout(done));
  field("What").value = "Standup";
  field("First day").value = "2030-01-31";
  field("First day").dispatchEvent(new Event("change"));
  expect(field("Last day").value).toBe("2030-01-31");
  field("From").value = "09:30";
  field("Repeats").value = "monthly";
  field("Reminder").value = "60";
  agree();
  await vi.waitFor(() => expect(first("event:")).toMatchObject({ title: "Standup", remind: 60 }));
  // It goes to the day of the event.
  await vi.waitFor(() => expect(text()).toContain("Standup"));
  expect(document.querySelector("h2").textContent).toBe("January 2030");
  await vi.waitFor(() => expect(document.activeElement.ariaLabel).toContain("Standup"));

  press("Later month");
  const cell = (date) => document.querySelector(`[data-date="${date}"]`);
  expect(cell("2030-02-28").getAttribute("aria-label")).toContain("1 event");
  cell("2030-02-28").click();
  expect(text()).toContain("Standup");
  press("Leave out this day: Standup, Feb 28, 2030");
  agree();
  await vi.waitFor(() => expect(first("event:").skip).toEqual(["2030-02-28"]));
  expect(text()).toBe("Nothing is planned.");
  cell("2030-02-01").click();
  press("Today");
  expect(document.querySelector("h2").textContent).not.toBe("February 2030");

  // Another title leaves the days that were left out, another day does not.
  for (let n = 0; n < 60 && !cell("2030-01-31"); n++) press("Later month");
  cell("2030-01-31").click();
  press("Edit every time: Standup, Jan 31, 2030");
  field("What").value = "Meeting";
  agree();
  await vi.waitFor(() => expect(first("event:").title).toBe("Meeting"));
  expect(first("event:").skip).toHaveLength(1);
  await vi.waitFor(() => expect(document.querySelector("dialog")).toBeNull());
  press("Delete: Meeting, Jan 31, 2030");
  agree();
  await vi.waitFor(() => expect(first("event:")).toBeUndefined());
});

test("Qne reminds of an event also if the calendar is not opened again", async () => {
  stored.set("event:a", {
    id: "a",
    title: "Dentist",
    date: "2040-05-05",
    end: "2040-05-05",
    time: "14:00",
    until: null,
    place: "",
    text: "",
    repeat: null,
    last: null,
    skip: [],
    remind: 1440,
    created: 1,
  });
  await import("../calendar/ui/main.js");
  await vi.waitFor(() => expect(reminders.size).toBe(1));
  expect(reminders.get("remind:a:2040-05-05")).toEqual({
    at: new Date("2040-05-04T14:00").getTime(),
    title: expect.stringMatching(/^Dentist, May 5, 2040, 2:00\sPM$/),
  });
});

test("a file of another calendar is read after a question, and again without doubles", async () => {
  await import("../calendar/ui/main.js");
  const lines = ["BEGIN:VCALENDAR"];
  for (let n = 0; n < 300; n++)
    lines.push("BEGIN:VEVENT", `UID:${n} ğ`, "DTSTART:20300101T100000", `SUMMARY:E${n}`);
  // Many new lines in each text take more room than they seem to.
  for (let at = lines.length - 1; at > 0; at -= 4)
    lines.splice(at, 0, `DESCRIPTION:a${"\\n".repeat(1500)}b`);
  const text = lines.flatMap((l) => (l.startsWith("SUMMARY") ? [l, "END:VEVENT"] : [l])).join("\n");
  const choose = (content, size = 1) => {
    const files = document.querySelector("[type=file]");
    Object.defineProperty(files, "files", {
      configurable: true,
      value: [{ size, text: async () => content }],
    });
    Object.defineProperty(files, "value", { configurable: true, value: "", writable: true });
    files.dispatchEvent(new Event("change"));
  };
  const count = () => [...stored.keys()].filter((key) => key.startsWith("event:")).length;
  const agree = () => [...document.querySelectorAll("dialog button")].at(-1).click();
  choose("nothing");
  await vi.waitFor(() => expect(alert()).toContain("no events"));
  choose(text, 6 * 1024 * 1024);
  expect(alert()).toContain("5 MB");
  choose(text);
  await vi.waitFor(() =>
    expect(document.querySelector("dialog").textContent).toContain("300 events will be added."),
  );
  expect(count()).toBe(0);
  agree();
  await vi.waitFor(() => expect(count()).toBe(300));
  await vi.waitFor(() => expect(document.body.textContent).toContain("300 events were stored."));
  choose(text.replaceAll("SUMMARY:E", "SUMMARY:F"));
  await vi.waitFor(() =>
    expect(document.querySelector("dialog").textContent).toContain("300 events will replace"),
  );
  agree();
  await vi.waitFor(() => expect(first("event:").title).toMatch(/^F/));
  expect(count()).toBe(300);
});

test("the last day that is left goes only after the question about deleting", async () => {
  const base = { time: null, until: null, place: "", text: "", remind: null, created: 1 };
  const series = { repeat: "daily", last: "2030-01-02", skip: ["2030-01-01"], uid: "s" };
  const [date, end] = ["2030-01-01", "2030-01-01"];
  stored.set("event:a", { ...base, ...series, id: "a", title: "Course", date, end });
  const moved = { repeat: null, last: null, skip: [], uid: "s/2030-01-01", date, end };
  stored.set("event:b", { ...base, ...moved, id: "b", title: "Course" });
  await import("../calendar/ui/main.js");
  const now = new Date();
  const months = (2030 - now.getFullYear()) * 12 - now.getMonth();
  for (let n = 0; n < months; n++) press("Later month");
  document.querySelector('[data-date="2030-01-02"]').click();
  press("Leave out this day: Course, Jan 2, 2030");
  expect(document.querySelector("dialog").textContent).toContain("Delete for good?");
  press("Cancel");
  await vi.waitFor(() => expect(document.querySelector("dialog")).toBeNull());
  expect(stored.size).toBe(2);

  // In a new version of the file, the day that was moved is as all others again.
  const files = document.querySelector("[type=file]");
  const lines = ["BEGIN:VEVENT", "UID:s", "DTSTART;VALUE=DATE:20300101", "RRULE:FREQ=DAILY"];
  const text = [...lines, "END:VEVENT"].join("\n");
  Object.defineProperty(files, "files", { value: [{ size: 1, text: async () => text }] });
  Object.defineProperty(files, "value", { value: "", writable: true });
  files.dispatchEvent(new Event("change"));
  await vi.waitFor(() =>
    expect(document.querySelector("dialog")?.textContent).toContain("1 changed day from before is"),
  );
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.has("event:b")).toBe(false));
  expect(stored.get("event:a")).toMatchObject({ skip: [], last: null });
});

test("a prompt is written, filled in, changed, brought back and deleted", async () => {
  await import("../prompts/ui/main.js");
  const agree = () => [...document.querySelectorAll("dialog button")].at(-1).click();
  const closed = () => vi.waitFor(() => expect(document.querySelector("dialog")).toBeNull());
  const ready = () => document.querySelector(".ready textarea").value;
  press("New prompt");
  agree();
  expect(document.querySelector("dialog [role=alert]").textContent).toBe("Write a title.");
  await new Promise((done) => setTimeout(done));
  const fields = () => [...document.querySelectorAll("dialog :is(input[type=text], textarea)")];
  fields()[0].value = "Mail";
  fields()[1].value = "Write to {{name}} about {{topic}}.";
  fields()[2].value = "work, #Şirket";

  // One key does not throw it away.
  press("Cancel");
  await vi.waitFor(() => press("Keep writing"));
  await vi.waitFor(() => expect(fields()[0].value).toBe("Mail"));
  agree();
  await closed();
  expect(first("prompt:")).toMatchObject({ title: "Mail", tags: ["work", "Şirket"] });

  expect(ready()).toBe("Write to {{name}} about {{topic}}.");
  type(".detail .fields textarea", "Ada");
  expect(ready()).toBe("Write to Ada about {{topic}}.");
  expect(document.querySelector(".detail [role=status]").textContent).toContain("1 field is");
  const options = () => [...document.querySelectorAll(".by-tag option")].map((o) => o.textContent);
  expect(options()).toEqual(["All tags", "Şirket", "work"]);
  expect(document.activeElement.textContent).toBe("Mail");
  press("Select all");
  const area = document.querySelector(".ready textarea");
  expect([area.selectionStart, area.selectionEnd]).toEqual([0, area.value.length]);

  press("Edit: Mail");
  fields()[1].value = "Call {{name}}.";
  agree();
  await closed();
  expect(ready()).toBe("Call Ada.");
  const old = () => document.querySelectorAll(".old");
  expect(old()).toHaveLength(1);
  old()[0].click();
  await vi.waitFor(() => expect(document.querySelector("dialog ins")).not.toBeNull());
  agree();
  await vi.waitFor(() => expect(ready()).toBe("Write to Ada about {{topic}}."));
  expect(document.activeElement.textContent).toBe("Mail");
  expect(stored.size).toBe(3);

  // A copy is a prompt of its own.
  press("Make a copy: Mail");
  fields()[0].value = "Letter";
  agree();
  await closed();
  expect([...stored.keys()].filter((key) => key.startsWith("prompt:"))).toHaveLength(2);
  const shown = () => [...document.querySelectorAll(".prompts li")].map((li) => li.textContent);
  expect(shown()).toHaveLength(2);
  type("[type=search]", "lett ŞIRKET");
  expect(shown()).toHaveLength(1);
  type("[type=search]", "");
  document.querySelectorAll(".prompts button")[1].click();
  press("Delete: Mail");
  agree();
  await vi.waitFor(() => expect(stored.size).toBe(1));
  expect(first("prompt:").title).toBe("Letter");
});

test("a prompt that could not be stored stays in the dialog", async () => {
  await import("../prompts/ui/main.js");
  press("New prompt");
  const [title, text] = document.querySelectorAll("dialog :is(input, textarea)");
  [title.value, text.value] = ["A", "B"];
  refuse = "full";
  const agree = () => [...document.querySelectorAll("dialog button")].at(-1).click();
  agree();
  await vi.waitFor(() =>
    expect(document.querySelector("dialog [role=alert]").textContent).toContain("no room"),
  );
  expect(document.querySelectorAll(".prompts li")).toHaveLength(0);
  refuse = undefined;
  await new Promise((done) => setTimeout(done));
  agree();
  await vi.waitFor(() => expect(first("prompt:")).toMatchObject({ title: "A", text: "B" }));
});

test("the longest prompt can be changed, whatever is in it", async () => {
  const text = '"'.repeat(15_000);
  const one = { id: "a", title: "A", text, tags: [], created: 1, changed: 1, versions: [] };
  stored.set("prompt:a", one);
  await import("../prompts/ui/main.js");
  document.querySelector(".prompts button").click();
  press("Edit: A");
  const field = document.querySelector("dialog textarea");
  expect(field.maxLength).toBe(text.length);
  field.value = `x${text.slice(1)}`;
  [...document.querySelectorAll("dialog button")].at(-1).click();
  await vi.waitFor(() => expect(stored.get("prompt:a").text[0]).toBe("x"));
  expect(stored.get("old:a:1").text).toBe(text);
});
