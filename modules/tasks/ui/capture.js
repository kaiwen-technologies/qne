// Finds a day, a time, a repetition and a duration at the end of what somebody wrote for a task.
import { count, today, two, uncount, weekday } from "./days.js";
import { LENGTHS } from "./tasks.js";
import { fold } from "./text.js";

/** @typedef {import("./tasks.js").Repeat} Repeat */
/** @typedef {{ title: string, date: string, time: string, repeat: Repeat | "", minutes: number }} Found */
/** @typedef {{ day?: number, time?: string, repeat?: Repeat, on?: number, minutes?: number }} Part */

// As `fold` leaves them.
const WEEKDAYS = [
  ["pazartesi", "monday"],
  ["sali", "tuesday"],
  ["carsamba", "wednesday"],
  ["persembe", "thursday"],
  ["cuma", "friday"],
  ["cumartesi", "saturday"],
  ["pazar", "sunday"],
];
const MONTHS = [
  ["ocak", "january"],
  ["subat", "february"],
  ["mart", "march"],
  ["nisan", "april"],
  ["mayis", "may"],
  ["haziran", "june"],
  ["temmuz", "july"],
  ["agustos", "august"],
  ["eylul", "september"],
  ["ekim", "october"],
  ["kasim", "november"],
  ["aralik", "december"],
];
const DAY = WEEKDAYS.flat().join("|");
const MONTH = MONTHS.flat().join("|");

/** @param {string[][]} names
 * @param {string | undefined} name */
const place = (names, name) => names.findIndex((some) => some.includes(name ?? ""));

/** A day that exists, or nothing.
 * @param {number} year
 * @param {number} month
 * @param {number} day */
function exact(year, month, day) {
  const date = `${String(year).padStart(4, "0")}-${two(month)}-${two(day)}`;
  const days = count(date);
  return Number.isFinite(days) && uncount(days) === date ? days : undefined;
}

/** The next day of this name in the year.
 * @param {number} now
 * @param {number} month
 * @param {number} day */
function coming(now, month, day) {
  const year = Number(uncount(now).slice(0, 4));
  // The 29th of February can be eight years away.
  for (let ahead = 0; ahead <= 8; ahead++) {
    const days = exact(year + ahead, month, day);
    if (days !== undefined && days >= now) return days;
  }
}

/** @param {number} hour
 * @param {string | undefined} minutes
 * @param {boolean} [late] After noon. */
function clock(hour, minutes = "00", late = false) {
  const all = late && hour < 12 ? hour + 12 : hour;
  return all < 24 && Number(minutes) < 60 ? { time: `${two(all)}:${minutes}` } : undefined;
}

/** @param {number | undefined} day
 * @returns {Part | undefined} */
const onDay = (day) => (day === undefined ? undefined : { day });

/** A duration that a task can have, or nothing.
 * @param {number} minutes
 * @returns {Part | undefined} */
const lasting = (minutes) => (LENGTHS.includes(minutes) ? { minutes } : undefined);

/** What can be written, and what it means on the day `now`.
 * @type {[RegExp, (now: number, ...groups: (string | undefined)[]) => Part | undefined][]} */
const RULES = [
  [/^(?:bugun|today)$/, (now) => ({ day: now })],
  [/^(?:yarin|tomorrow)$/, (now) => ({ day: now + 1 })],
  [/^(?:obur gun|(?:the )?day after tomorrow)$/, (now) => ({ day: now + 2 })],
  [/^(?:haftaya(?: bugun)?|in a week)$/, (now) => ({ day: now + 7 })],
  [
    /^(?:(\d{1,3}) (gun|hafta) sonra|in (\d{1,3}) (day|week)s?)$/,
    (now, before, kind, number = before, unit = kind) => ({
      day: now + Number(number) * (unit === "hafta" || unit === "week" ? 7 : 1),
    }),
  ],
  [
    new RegExp(`^(haftaya |next |bu |this )?(?:on |by |onumuzdeki )?(${DAY})(?: gunu)?$`),
    (now, next, name) => {
      const day = place(WEEKDAYS, name);
      if (next === "haftaya " || next === "next ") return { day: now - weekday(now) + 7 + day };
      const ahead = (day - weekday(now) + 7) % 7;
      return { day: now + (next ? ahead : ahead || 7) };
    },
  ],
  [
    new RegExp(`^(?:on |by )?(\\d{1,2}) (${MONTH})(?: (\\d{4}))?$`),
    (now, day, name, year) => dated(now, day, name, year),
  ],
  [
    new RegExp(`^(?:on |by )?(${MONTH}) (\\d{1,2})(?:,? (\\d{4}))?$`),
    (now, name, day, year) => dated(now, day, name, year),
  ],
  [
    /^(\d{1,2})[./](\d{1,2})[./](\d{4})$/,
    (_, day, month, year) => onDay(exact(Number(year), Number(month), Number(day))),
  ],
  [
    /^(\d{4})-(\d\d)-(\d\d)$/,
    (_, year, month, day) => onDay(exact(Number(year), Number(month), Number(day))),
  ],
  [/^(?:saat |at )?(\d{1,2}):(\d\d)$/, (_, hour, minutes) => clock(Number(hour), minutes)],
  [/^saat (\d{1,2})(?:\.(\d\d))?$/, (_, hour, minutes) => clock(Number(hour), minutes)],
  [
    /^(bu |her )?(sabah|ogleden sonra|aksam)(?: saat)? (\d{1,2})(?:[:.](\d\d))?$/,
    (now, which, part, hour, minutes) => {
      const time = clock(Number(hour), minutes, part !== "sabah");
      // Twelve in the evening may be midnight.
      if (!time || (part === "aksam" && Number(hour) === 12)) return;
      return { ...time, ...(which && (which === "bu " ? { day: now } : { repeat: "daily" })) };
    },
  ],
  [
    /^(?:at )?(1[0-2]|0?[1-9])(?::(\d\d))? ?(am|pm)$/,
    (_, hour, minutes, half) => clock(Number(hour) % 12, minutes, half === "pm"),
  ],
  [/^(?:her gun|every day|daily)$/, () => ({ repeat: "daily" })],
  [/^(?:hafta ici(?: her gun)?|every weekday)$/, () => ({ repeat: "weekdays" })],
  [/^(?:her hafta|every week|weekly)$/, () => ({ repeat: "weekly" })],
  [/^(?:her ay|every month|monthly)$/, () => ({ repeat: "monthly" })],
  [/^(?:her yil|every year|yearly)$/, () => ({ repeat: "yearly" })],
  [
    new RegExp(`^(?:her|every) (${DAY})(?: gunu)?$`),
    (_, name) => ({ repeat: "weekly", on: place(WEEKDAYS, name) }),
  ],
  [/^(?:for )?(\d{1,3}) ?(?:dk|dakika|min|mins|minutes?)$/, (_, number) => lasting(Number(number))],
  [
    /^(?:for )?(\d{1,2})(?:[.,](5))? ?(?:saat|sa|hours?|hrs?|h)(?: (\d{1,2}) ?(?:dk|dakika|min|mins|minutes?))?$/,
    (_, hours, half, minutes = "0") =>
      half && minutes !== "0"
        ? undefined
        : lasting(Number(hours) * 60 + (half ? 30 : Number(minutes))),
  ],
  [/^(?:yarim saat|(?:for )?half an hour)$/, () => lasting(30)],
  [/^(?:bir bucuk saat)$/, () => lasting(90)],
  [/^(?:bir saat|(?:for )?(?:an|one) hour)$/, () => lasting(60)],
];
/** Before a duration these give it another meaning, as in "in 30 minutes", "günde 1 saat" or
 * "1 hour 15 minutes", which cannot be chosen. */
const NOT_LASTING = new Set(
  (
    "in within after every each per once twice of over than last next first least most about around " +
    "her gunde haftada ayda yilda son ilk az cok fazla yaklasik and or ve veya ya ila ile " +
    "saat sa hour hours hr hrs h " +
    "bir iki uc dort bes alti yedi sekiz dokuz on yirmi otuz kirk elli altmis yetmis seksen doksan"
  ).split(" "),
);
/** After these the rest of the title would mean something else, as in "every 2 weeks", "last Friday"
 * or "15:00 - 16:00". */
const OPEN = new Set(
  (
    "- – — her gecen bu sabah aksam gece sonra every last this for from to until till before after " +
    "between and or morning afternoon evening night"
  ).split(" "),
);
/** Words in the longest of them. */
const LONGEST = 5;

/** @param {number} now
 * @param {string | undefined} day
 * @param {string | undefined} name
 * @param {string | undefined} year */
function dated(now, day, name, year) {
  const month = place(MONTHS, name) + 1;
  return onDay(year ? exact(Number(year), month, Number(day)) : coming(now, month, Number(day)));
}

/** What the last words mean, the most of them that mean something.
 * @param {string[]} words Folded.
 * @param {number} now
 * @returns {{ length: number, part: Part } | undefined} */
function last(words, now) {
  // One word is left for the title.
  for (let length = Math.min(LONGEST, words.length - 1); length > 0; length--) {
    const text = words.slice(-length).join(" ");
    for (const [pattern, mean] of RULES) {
      const [found, ...groups] = pattern.exec(text) ?? [];
      const part = found && mean(now, ...groups);
      if (part) return { length, part };
    }
  }
}

/**
 * Only the end is read, because in the middle such words are mostly part of what there is to do.
 * @param {string} text
 * @param {Date} [at]
 * @returns {Found | undefined} */
export function capture(text, at = new Date()) {
  const words = text.trim().split(/\s+/);
  // "5 Ocak'ta", "15:00’te,"
  const plain = words.map((word) => fold(word).replace(/(?:['’][a-z]{1,3})?[.,;!]*$/, ""));
  const now = count(today(at));
  /** @type {Part} */
  const all = {};
  let end = words.length;
  for (;;) {
    const found = last(plain.slice(0, end), now);
    if (!found) break;
    const { day, time, repeat, on, minutes } = found.part;
    if (minutes) {
      const before = plain[end - found.length - 1] ?? "";
      const another =
        NOT_LASTING.has(before) || OPEN.has(before) || /^\d+(?:sa|saat|h|hrs?)$/.test(before);
      if (another || /[-–—]$/.test(before)) break;
    }
    // The second day or time is part of the title, and so is all before it.
    if (
      (time && all.time) ||
      (repeat && all.repeat) ||
      (minutes && all.minutes) ||
      ((day ?? on) !== undefined && (all.day ?? all.on) !== undefined)
    )
      break;
    Object.assign(all, found.part);
    end -= found.length;
  }
  if (end === words.length || OPEN.has(plain[end - 1] ?? "") || /[-–—]$/.test(words[end - 1] ?? ""))
    return;
  const { time = "", repeat = "", on, minutes = 0 } = all;
  let { day } = all;
  const title = words.slice(0, end).join(" ");
  // A duration alone says nothing about a day.
  if (day === undefined && on === undefined && !time && !repeat)
    return { title, date: "", time, repeat, minutes };
  if (day === undefined) {
    const over = time && time <= `${two(at.getHours())}:${two(at.getMinutes())}`;
    day = over ? now + 1 : now;
    if (on !== undefined) day += (on - weekday(day) + 7) % 7;
    if (repeat === "weekdays") while (weekday(day) > 4) day++;
  }
  return { title, date: uncount(day), time, repeat, minutes };
}
