// Finds a day, a time and a repetition at the end of what somebody wrote for a task.
import { count, today, two, uncount, weekday } from "./days.js";
import { fold } from "./text.js";

/** @typedef {import("./tasks.js").Repeat} Repeat */
/** @typedef {{ title: string, date: string, time: string, repeat: Repeat | "" }} Found */
/** @typedef {{ day?: number, time?: string, repeat?: Repeat, on?: number }} Part */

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

/** What can be written, and what it means on the day `now`.
 * @type {[RegExp, (now: number, ...groups: (string | undefined)[]) => Part | undefined][]} */
const RULES = [
  [/^(?:bugun|today)$/, (now) => ({ day: now })],
  [/^(?:yarin|tomorrow)$/, (now) => ({ day: now + 1 })],
  [/^(?:obur gun|(?:the )?day after tomorrow)$/, (now) => ({ day: now + 2 })],
  [/^(?:haftaya(?: bugun)?|in a week)$/, (now) => ({ day: now + 7 })],
  [
    /^(?:in )?(\d{1,3}) (gun sonra|hafta sonra|days?|weeks?)$/,
    (now, number, unit = "") => ({ day: now + Number(number) * (/^[hw]/.test(unit) ? 7 : 1) }),
  ],
  [
    new RegExp(`^(haftaya |next )?(?:on )?(${DAY})(?: gunu)?$`),
    (now, next, name) => {
      const day = place(WEEKDAYS, name);
      if (next) return { day: now - weekday(now) + 7 + day };
      return { day: now + ((day - weekday(now) + 7) % 7 || 7) };
    },
  ],
  [
    new RegExp(`^(?:on )?(\\d{1,2}) (${MONTH})(?: (\\d{4}))?$`),
    (now, day, name, year) => dated(now, day, name, year),
  ],
  [
    new RegExp(`^(?:on )?(${MONTH}) (\\d{1,2})(?:,? (\\d{4}))?$`),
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
    /^(sabah|ogleden sonra|aksam)(?: saat)? (\d{1,2})(?:[:.](\d\d))?$/,
    (_, part, hour, minutes) => clock(Number(hour), minutes, part !== "sabah"),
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
];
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
    const { day, time, repeat, on } = found.part;
    // The second day or time is part of the title, and so is all before it.
    if (
      (time && all.time) ||
      (repeat && all.repeat) ||
      ((day ?? on) !== undefined && (all.day ?? all.on) !== undefined)
    )
      break;
    Object.assign(all, found.part);
    end -= found.length;
  }
  if (end === words.length) return;
  const { time = "", repeat = "", on } = all;
  let { day } = all;
  if (day === undefined) {
    const over = time && time <= `${two(at.getHours())}:${two(at.getMinutes())}`;
    day = over ? now + 1 : now;
    if (on !== undefined) day += (on - weekday(day) + 7) % 7;
    if (repeat === "weekdays") while (weekday(day) > 4) day++;
  }
  return { title: words.slice(0, end).join(" "), date: uncount(day), time, repeat };
}
