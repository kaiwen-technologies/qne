import { expect, test } from "vitest";
import { byDay, isNever, plan, timesOf, wrong } from "../calendar/ui/events.js";
import { readEvents, writeEvents } from "../calendar/ui/ics.js";

const event = (date, more = {}) => ({
  id: "a",
  title: "Event",
  date,
  end: more.end ?? date,
  time: null,
  until: null,
  place: "",
  text: "",
  repeat: null,
  last: null,
  skip: [],
  remind: null,
  created: 0,
  ...more,
});
const starts = (one, first, last) => timesOf(one, first, last).map(({ start }) => start);

test("an event repeats until its last day, without those left out", () => {
  const daily = event("2027-01-30", { repeat: "daily", last: "2027-02-03", skip: ["2027-02-01"] });
  expect(starts(daily, "2027-01-01", "2027-12-31")).toEqual([
    "2027-01-30",
    "2027-01-31",
    "2027-02-02",
    "2027-02-03",
  ]);
  const weekly = event("2020-01-01", { repeat: "weekly" });
  expect(starts(weekly, "2027-01-01", "2027-01-14")).toEqual(["2027-01-06", "2027-01-13"]);
  // 1 January 2027 is a Friday.
  const weekdays = event("2027-01-01", { repeat: "weekdays" });
  expect(starts(weekdays, "2027-01-01", "2027-01-05")).toEqual([
    "2027-01-01",
    "2027-01-04",
    "2027-01-05",
  ]);
  const monthly = event("2027-01-31", { repeat: "monthly" });
  expect(starts(monthly, "2027-02-01", "2027-04-30")).toEqual([
    "2027-02-28",
    "2027-03-31",
    "2027-04-30",
  ]);
  const yearly = event("1988-02-29", { repeat: "yearly" });
  expect(starts(yearly, "2027-01-01", "2028-12-31")).toEqual(["2027-02-28", "2028-02-29"]);
  // Nothing goes on for ever at the end of the calendar.
  expect(starts(event("9999-12-30", { repeat: "daily" }), "9999-12-30", "9999-12-31")).toHaveLength(
    2,
  );
});

test("an event of several days is on each of them", () => {
  const trip = event("2027-01-30", { end: "2027-02-02", repeat: "monthly" });
  const days = byDay([trip, event("2027-02-01", { time: "08:00" })], "2027-02-01", "2027-02-28");
  expect([...days.keys()].sort()).toEqual(["2027-02-01", "2027-02-02", "2027-02-28"]);
  expect(days.get("2027-02-01").map(({ start }) => start)).toEqual(["2027-01-30", "2027-02-01"]);
});

test("a day is in the order of its times", () => {
  const all = [
    event("2027-01-01", { title: "late", time: "18:00" }),
    event("2027-01-01", { title: "early", time: "08:30" }),
    event("2027-01-01", { title: "whole" }),
  ];
  const day = byDay(all, "2027-01-01", "2027-01-01").get("2027-01-01");
  expect(day.map((one) => one.event.title)).toEqual(["whole", "early", "late"]);
});

test("what is wrong with an event is named", () => {
  expect(wrong(event("2027-01-01"))).toBeUndefined();
  expect(wrong(event("2027-01-01", { title: "" }))).toBe("title");
  expect(wrong(event("2027-01-02", { end: "2027-01-01" }))).toBe("end");
  expect(wrong(event("2027-01-02", { until: "10:00" }))).toBe("time");
  expect(wrong(event("2027-01-02", { time: "11:00", until: "10:00" }))).toBe("until");
  expect(wrong(event("2027-01-02", { time: "11:00", until: "10:00", end: "2027-01-03" }))).toBe(
    undefined,
  );
  expect(wrong(event("2027-01-02", { repeat: "daily", last: "2027-01-01" }))).toBe("last");
  expect(wrong(event("2027-01-02", { end: "2027-01-05", repeat: "daily" }))).toBe("long");
  expect(wrong(event("12027-01-02"))).toBe("date");
});

test("reminders are planned for all that is once, and for the next days of what repeats", () => {
  const now = new Date("2027-01-01T12:00");
  const at = (text) => new Date(text).getTime();
  const wanted = plan(
    [
      event("2028-05-05", { id: "far", time: "10:00", remind: 1440 }),
      event("2027-01-01", { id: "over", time: "12:10", remind: 15 }),
      event("2026-01-01", { id: "daily", repeat: "daily", remind: 0 }),
      event("2027-01-08", { id: "none" }),
    ],
    ({ event, start }) => `${event.id} ${start}`,
    now,
  );
  expect(wanted.get("remind:far:2028-05-05")).toEqual({
    at: at("2028-05-04T10:00"),
    title: "far 2028-05-05",
  });
  expect([...wanted.keys()].some((key) => /over|none/.test(key))).toBe(false);
  expect(wanted.get("remind:daily:2027-01-02").at).toBe(at("2027-01-02T09:00"));
  expect(wanted.size).toBe(31);
});

const file = (...lines) =>
  ["BEGIN:VCALENDAR", "VERSION:2.0", ...lines, "END:VCALENDAR", ""].join("\r\n");
const vevent = (...lines) => ["BEGIN:VEVENT", ...lines, "END:VEVENT"];

test("events of other calendars are read", () => {
  const { events, ...problems } = readEvents(
    file(
      ...vevent(
        "UID:1",
        "DTSTART;VALUE=DATE:20270101",
        "DTEND;VALUE=DATE:20270103",
        "SUMMARY;LANGUAGE=tr:Tatil\\, den",
        " iz",
        "DESCRIPTION:Bir\\nİki\\\\n",
        "BEGIN:VALARM",
        "DESCRIPTION:No",
        "TRIGGER:-PT15M",
        "END:VALARM",
      ),
      ...vevent(
        "UID:2",
        'DTSTART;TZID="Europe/Istanbul":20270104T093000',
        "DURATION:PT1H30M",
        "SUMMARY:Ders",
        "RRULE:FREQ=WEEKLY;COUNT=3;BYDAY=MO",
        "EXDATE;TZID=Europe/Istanbul:20270111T093000",
      ),
      ...vevent("UID:3", "DTSTART:20270105T100000", "SUMMARY:Floating", "DTEND:20270105T110000"),
    ),
  );
  expect(problems).toEqual({ once: 0, guessed: 0, drifting: 0, left: 0 });
  expect(events[0]).toMatchObject({
    uid: "1",
    title: "Tatil, deniz",
    date: "2027-01-01",
    end: "2027-01-02",
    time: null,
    text: "Bir\nİki\\n",
  });
  const here = new Date("2027-01-04T06:30:00Z");
  const time = `${String(here.getHours()).padStart(2, "0")}:${String(here.getMinutes()).padStart(2, "0")}`;
  expect(events[1]).toMatchObject({ time, repeat: "weekly", last: "2027-01-18" });
  expect(events[1].skip).toEqual(["2027-01-11"]);
  expect(events[2]).toMatchObject({ date: "2027-01-05", time: "10:00", until: "11:00" });
});

test("one that was moved is not there twice, and one that was called off is gone", () => {
  const { events } = readEvents(
    file(
      ...vevent(
        "UID:a",
        "DTSTART:20270104T100000",
        "RRULE:FREQ=DAILY;UNTIL=20270107T235959",
        "SUMMARY:S",
      ),
      ...vevent("UID:a", "RECURRENCE-ID:20270105T100000", "DTSTART:20270105T150000", "SUMMARY:S"),
      ...vevent(
        "UID:a",
        "RECURRENCE-ID:20270106T100000",
        "STATUS:CANCELLED",
        "DTSTART:20270106T100000",
      ),
    ),
  );
  expect(events).toHaveLength(2);
  expect(starts(events[0], "2027-01-01", "2027-01-31")).toEqual(["2027-01-04", "2027-01-07"]);
  expect(events[1]).toMatchObject({ uid: "a/2027-01-05", time: "15:00", repeat: null });
});

test("what cannot be kept is counted", () => {
  const rule = (text) =>
    readEvents(file(...vevent("UID:1", "DTSTART;VALUE=DATE:20270129", `RRULE:${text}`)));
  for (const text of [
    "FREQ=WEEKLY;INTERVAL=2",
    "FREQ=MONTHLY;BYDAY=2MO",
    "FREQ=MONTHLY", // February has no 29th in 2027, and there it is left out.
    "FREQ=WEEKLY;BYDAY=MO,WE",
    "FREQ=HOURLY",
    "x",
  ]) {
    const { events, once } = rule(text);
    expect([text, once, events[0].repeat]).toEqual([text, 1, null]);
  }
  expect(rule("FREQ=MONTHLY;BYMONTHDAY=28,29;BYSETPOS=-1").events[0].repeat).toBe("monthly");
  expect(rule("FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=29").events[0].repeat).toBe("yearly");
  const odd = readEvents(
    file(
      ...vevent("UID:1", "DTSTART;TZID=Somewhere:20270101T100000"),
      ...vevent("UID:2", "DTSTART:20270231"),
      ...vevent("UID:3", "SUMMARY:No day"),
    ),
  );
  expect(odd).toMatchObject({ guessed: 1, left: 2 });
  expect(odd.events).toHaveLength(1);
  expect(readEvents("<html>\n:::\n;;;").events).toEqual([]);
});

test("what is written is read as the same", () => {
  const events = [
    event("2027-01-30", {
      id: "1",
      title: `A; b, c \\ ${"ğüşıöç ".repeat(20).trim()}`,
      text: "Bir\nİki",
      place: "Ev",
      end: "2027-02-01",
      repeat: "monthly",
      last: "2027-12-31",
      skip: ["2027-03-30"],
    }),
    event("2027-01-04", { id: "2", time: "23:00", until: "01:00", end: "2027-01-05" }),
    event("2027-01-04", { id: "3", time: "09:00", repeat: "weekdays", skip: ["2027-01-06"] }),
  ];
  const text = writeEvents(events);
  for (const line of text.split("\r\n"))
    expect(new TextEncoder().encode(line).length).toBeLessThanOrEqual(75);
  const read = readEvents(text);
  expect(read).toMatchObject({ once: 0, guessed: 0, drifting: 0, left: 0 });
  expect(read.events).toEqual(
    events.map(({ id, created: _, remind: __, ...one }) => ({ ...one, uid: id })),
  );
});

test("a file cannot stop the calendar", () => {
  const started = performance.now();
  readEvents(`X${";a=,".repeat(5000)}`);
  expect(performance.now() - started).toBeLessThan(1000);
  const { events } = readEvents(
    file(
      ...vevent("UID:1", "DTSTART:99991231T235959Z", "DTEND:99991231T235959Z"),
      ...vevent("UID:2", "DTSTART:20270101T100000", "RRULE:FREQ=DAILY;UNTIL=99991231T235959Z"),
      // Every day something that takes a hundred years.
      ...vevent("UID:3", "DTSTART:19000101T100000", "DTEND:20270101T100000", "RRULE:FREQ=DAILY"),
    ),
  );
  expect(events[0].date).toBe("9999-12-31");
  expect(starts(events[1], "2027-01-05", "2027-01-06")).toHaveLength(2);
  expect(events[2].repeat).toBeNull();
  expect(byDay(events, "9999-12-27", "9999-12-31").size).toBe(5);
});

test("nothing that repeats ends too late or moves without a word", () => {
  const read = (...lines) => readEvents(file(...vevent("UID:a\\,b", ...lines)));
  const until = read("DTSTART:20270104T100000", "RRULE:FREQ=DAILY;UNTIL=20270107T000000");
  expect(until.events[0]).toMatchObject({ uid: "a,b", last: "2027-01-06" });
  // One of these has other rules for its clocks, wherever the test runs.
  const drifting = ["Europe/Berlin", "America/New_York", "Asia/Tokyo"].map(
    (zone) => read(`DTSTART;TZID=${zone}:20270104T120000`, "RRULE:FREQ=WEEKLY").drifting,
  );
  expect(drifting).toContain(1);
  expect(read("DTSTART;TZID=America/New_York:20270104T120000").drifting).toBe(0);
  // At one of these times it is another day here.
  const shifted = ["Pacific/Kiritimati", "Pacific/Pago_Pago"].map((zone) =>
    read(
      `DTSTART;TZID=${zone}:20270301T${zone.endsWith("i") ? "0000" : "2359"}00`,
      "RRULE:FREQ=MONTHLY",
    ),
  );
  for (const { events, once } of shifted)
    expect(events[0].repeat).toBe(events[0].date === "2027-03-01" ? "monthly" : null, once);
  expect(shifted.some(({ once }) => once === 1)).toBe(true);
  const more = read("DTSTART:20270104T100000", "RRULE:FREQ=DAILY", "RDATE:20270105T150000");
  expect([more.once, more.events[0].repeat]).toEqual([1, null]);
  const leap = event("2028-02-29", { repeat: "yearly" });
  expect(readEvents(writeEvents([leap])).events[0].repeat).toBe("yearly");
});

test("an event of which every day is left out is known, also if it would go on for long", () => {
  const two = event("2027-01-01", { repeat: "daily", last: "2027-01-02", skip: ["2027-01-01"] });
  expect(isNever(two)).toBe(false);
  expect(isNever({ ...two, skip: ["2027-01-01", "2027-01-02"] })).toBe(true);
  const started = performance.now();
  expect(isNever({ ...two, last: "9999-12-31" })).toBe(false);
  expect(performance.now() - started).toBeLessThan(100);
});

test("what repeats does not take the place of a reminder that is only once", () => {
  const daily = Array.from({ length: 12 }, (_, n) =>
    event("2026-01-01", { id: `d${n}`, repeat: "daily", remind: 0 }),
  );
  const once = event("2027-06-01", { id: "dentist", remind: 60 });
  const wanted = plan([...daily, once], () => "x", new Date("2027-01-01T12:00"));
  expect(wanted.size).toBe(300);
  expect(wanted.has("remind:dentist:2027-06-01")).toBe(true);
});
