// Events as other calendars write them (RFC 5545). What is read was made by others: everything is
// taken as text, and what is not understood is left out and counted.
import { count, today, two, uncount, weekday } from "./days.js";
import { begins, isNever, isTooLong, LONGEST } from "./events.js";

/** @typedef {import("./events.js").Happening} Happening */
/** @typedef {Omit<Happening, "id" | "created" | "remind"> & { uid: string }} Read */
/** @typedef {{ name: string, params: Record<string, string>, value: string }} Line */

/** More are not read from one file. */
export const MOST = 5000;
/** Days that one event leaves out, so that it fits into one call to Qne. */
const MOST_SKIPPED = 1000;
const DAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/** @param {string} line
 * @returns {Line | undefined} */
function readLine(line) {
  const match =
    /^([\w-]+)((?:;[\w-]+=(?:"[^"]*"|[^";:,]*)(?:,(?:"[^"]*"|[^";:,]*))*)*):(.*)$/s.exec(line);
  if (!match) return;
  const [, name = "", params = "", value = ""] = match;
  /** @type {Record<string, string>} */
  const all = {};
  for (const [, key = "", quoted, plain] of params.matchAll(/;([\w-]+)=(?:"([^"]*)"|([^;]*))/g))
    all[key.toUpperCase()] = quoted ?? plain ?? "";
  return { name: name.toUpperCase(), params: all, value };
}

/** @param {string} value */
const plain = (value) =>
  value.replace(/\\([\\;,nN])/g, (_, sign) => (/n/i.test(sign) ? "\n" : sign)).trim();

/** One for each time zone, because they are slow to make.
 * @type {Map<string, Intl.DateTimeFormat>} */
const clocks = new Map();

/** How far the clocks of a time zone are ahead at a moment.
 * @param {string} zone
 * @param {number} at */
function ahead(zone, at) {
  let clock = clocks.get(zone);
  if (!clock) {
    clock = new Intl.DateTimeFormat("en-GB", {
      timeZone: zone,
      year: "numeric",
      month: "numeric",
      day: "numeric",
      hour: "numeric",
      minute: "numeric",
      second: "numeric",
      hourCycle: "h23",
    });
    clocks.set(zone, clock);
  }
  const parts = clock.formatToParts(at);
  /** @param {string} type */
  const part = (type) => Number(parts.find((one) => one.type === type)?.value);
  return (
    Date.UTC(
      part("year"),
      part("month") - 1,
      part("day"),
      part("hour"),
      part("minute"),
      part("second"),
    ) - at
  );
}

/** @type {Map<string, boolean>} */
const others = new Map();

/** Whether the clocks there are changed on other days than here, so that what repeats does not stay at
 * the same time here.
 * @param {string} zone */
function isOther(zone) {
  const known = others.get(zone);
  if (known !== undefined) return known;
  const year = new Date().getFullYear();
  const all = Array.from({ length: 53 }, (_, week) => {
    const at = Date.UTC(year, 0, 1 + week * 7, 12);
    return ahead(zone, at) + new Date(at).getTimezoneOffset() * 60_000;
  });
  const is = all.some((one) => one !== all[0]);
  others.set(zone, is);
  return is;
}

/** A day, or a time where the user is.
 * @param {Line} line
 * @returns {{ date: string, time: string | null, isGuess?: boolean } | undefined} */
function readTime({ value, params }) {
  const match = /^(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)(Z?))?$/.exec(value.trim());
  if (!match) return;
  const [, year, month, day, hour, minute, , utc] = match;
  const date = `${year}-${month}-${day}`;
  // 31 February becomes another day.
  const isDay = !Number.isNaN(Date.parse(date)) && uncount(count(date)) === date;
  if (!isDay || Number(year) < 1000 || Number(hour ?? 0) > 23 || Number(minute ?? 0) > 59) return;
  if (hour === undefined) return { date, time: null };
  const there = Date.UTC(
    Number(year),
    Number(month) - 1,
    Number(day),
    Number(hour),
    Number(minute),
  );
  const zone = utc ? "UTC" : params.TZID;
  if (!zone) return { date, time: `${hour}:${minute}` };
  try {
    // The clocks may have been changed between the first guess and the moment itself.
    const at = there - ahead(zone, there - ahead(zone, there));
    const here = new Date(at);
    // `99991231T235959Z`, which stands for always, is in the year 10000 further east.
    if (here.getFullYear() > 9999) return { date, time: `${hour}:${minute}` };
    return { date: today(here), time: `${two(here.getHours())}:${two(here.getMinutes())}` };
  } catch {
    // Some programs have names of their own for time zones.
    return { date, time: `${hour}:${minute}`, isGuess: true };
  }
}

/** @param {string} value Such as `PT1H30M`. Minutes. */
function readLength(value) {
  const match = /^\+?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:\d+S)?)?$/.exec(
    value.trim(),
  );
  if (!match) return 0;
  const [weeks = 0, days = 0, hours = 0, minutes = 0] = match
    .slice(1)
    .map((one) => Number(one ?? 0));
  return Math.min((weeks * 7 + days) * 1440 + hours * 60 + minutes, 366 * 1440);
}

/** @param {string} date
 * @param {string} time
 * @param {number} minutes */
function later(date, time, minutes) {
  const at = new Date(Date.parse(`${date}T${time}Z`) + minutes * 60_000).toISOString();
  return { date: at.slice(0, 10), time: at.slice(11, 16) };
}

/** How it repeats, as far as it can be kept. Nothing if it cannot.
 * @param {string} rule
 * @param {string} date
 * @param {string | null} time
 * @param {string} written The day in the file, which can be another one in its time zone.
 * @returns {Pick<Happening, "repeat" | "last"> | undefined} */
function readRule(rule, date, time, written) {
  const parts = Object.fromEntries(
    rule.split(";").map((part) => part.trim().toUpperCase().split("=", 2)),
  );
  const {
    FREQ,
    INTERVAL = "1",
    UNTIL,
    COUNT,
    WKST,
    BYDAY,
    BYMONTHDAY,
    BYMONTH,
    BYSETPOS,
    ...others
  } = parts;
  const day = Number(date.slice(8));
  if (INTERVAL !== "1" || Object.keys(others).some(Boolean)) return;
  /** @type {import("./events.js").Repeat} */
  let repeat;
  const isSameDay = BYDAY === undefined || BYDAY === DAYS[weekday(count(written))];
  const isPlain = BYMONTHDAY === undefined && BYSETPOS === undefined && BYMONTH === undefined;
  const isWorkdays = BYDAY?.split(",").sort().join() === "FR,MO,TH,TU,WE";
  if (isPlain && isWorkdays && (FREQ === "WEEKLY" || FREQ === "DAILY") && date === written)
    repeat = "weekdays";
  else if (isPlain && FREQ === "DAILY" && BYDAY === undefined) repeat = "daily";
  else if (isPlain && FREQ === "WEEKLY" && isSameDay) repeat = "weekly";
  // Another day here can be in another month, and then it is not the same day each time.
  else if (date !== written) return;
  else if (FREQ === "MONTHLY" && BYDAY === undefined && BYMONTH === undefined) {
    const isOwn =
      BYSETPOS === undefined && (BYMONTHDAY === undefined || Number(BYMONTHDAY) === day);
    // Without the month that is too short, which is not how it is here.
    if (!(isOwn && day <= 28) && !(BYSETPOS === "-1" && BYMONTHDAY === lastOf(day))) return;
    repeat = "monthly";
  } else if (FREQ === "YEARLY" && BYDAY === undefined) {
    if (BYMONTH !== undefined && Number(BYMONTH) !== Number(date.slice(5, 7))) return;
    const isLeap = date.endsWith("02-29") && BYSETPOS === "-1" && BYMONTHDAY === lastOf(day);
    const isOwn =
      BYSETPOS === undefined && (BYMONTHDAY === undefined || Number(BYMONTHDAY) === day);
    if (!isLeap && !isOwn) return;
    repeat = "yearly";
  } else return;
  let last = null;
  if (UNTIL) {
    const until = readTime({ name: "", params: {}, value: UNTIL });
    if (!until) return;
    // It may end on a day before it would begin.
    const isBefore = time && until.time && until.time < time;
    last = isBefore ? uncount(count(until.date) - 1) : until.date;
    if (last < date) last = date;
  } else if (COUNT) {
    if (!/^\d{1,4}$/.test(COUNT) || Number(COUNT) < 1) return;
    let left = Number(COUNT);
    for (const one of begins({ date, repeat }, date)) {
      last = one;
      if (--left === 0) break;
    }
  }
  return { repeat, last };
}

/** The days of a month of which the last one is meant: `28,29,30` for the 30th.
 * @param {number} day */
const lastOf = (day) =>
  Array.from({ length: Math.max(1, day - 27) }, (_, n) => String(Math.min(28, day) + n)).join();

/** The events of a file. `once` are those that repeat in a way that is not known here, `guessed` those
 * of a time zone that is not known, `drifting` those that repeat at the time of another place, and
 * `left` what could not be read.
 * @param {string} text */
export function readEvents(text) {
  /** @type {Map<string, Read>} */
  const events = new Map();
  /** Days on which one of a series was moved or called off, by the name of the series.
   * @type {[string, string][]} */
  const moved = [];
  const problems = { once: 0, guessed: 0, drifting: 0, left: 0 };
  /** @type {string[]} */
  const inside = [];
  /** @type {Line[]} */
  let lines = [];
  for (const raw of text
    .replace(/\r\n?/g, "\n")
    .replace(/\n[ \t]/g, "")
    .split("\n")) {
    const line = readLine(raw);
    if (!line) continue;
    const what = line.value.trim().toUpperCase();
    if (line.name === "BEGIN") {
      inside.push(what);
      if (what === "VEVENT") lines = [];
    } else if (line.name === "END") {
      inside.pop();
      if (what === "VEVENT") readEvent(lines);
    } else if (inside.at(-1) === "VEVENT") lines.push(line);
  }
  for (const [uid, date] of moved) {
    const series = events.get(uid);
    if (series?.repeat && series.skip.length < MOST_SKIPPED && !series.skip.includes(date))
      series.skip.push(date);
  }
  return { events: [...events.values()].filter((event) => !isNever(event)), ...problems };

  /** @param {Line[]} lines */
  function readEvent(lines) {
    /** @param {string} name */
    const get = (name) => lines.find((line) => line.name === name);
    /** @param {"title" | "place" | "text"} what
     * @param {string} name */
    const words = (what, name) => plain(get(name)?.value ?? "").slice(0, LONGEST[what]);
    const from = get("DTSTART");
    const start = from && readTime(from);
    const uid = (plain(get("UID")?.value ?? "") || crypto.randomUUID()).slice(0, 300);
    const instead = get("RECURRENCE-ID");
    const original = instead && readTime(instead)?.date;
    if (original) moved.push([uid, original]);
    if (get("STATUS")?.value.trim().toUpperCase() === "CANCELLED") return;
    if (!start || events.size >= MOST) {
      problems.left++;
      return;
    }
    const { date, time } = start;
    const until = get("DTEND");
    const stop = until && readTime(until);
    const length = get("DURATION");
    let end = { date, time: /** @type {string | null} */ (null) };
    if (time === null) {
      // The day on which it ends is the first one after it.
      if (stop) end = { date: uncount(count(stop.date) - 1), time: null };
      else if (length)
        end = {
          date: uncount(count(date) + Math.ceil(readLength(length.value) / 1440) - 1),
          time: null,
        };
    } else if (stop?.time) end = stop;
    else if (length) end = later(date, time, readLength(length.value));
    if (end.date < date || (end.date === date && time && end.time && end.time < time))
      end = { date, time: null };
    const rule = get("RRULE");
    const written = from?.value.trim().replace(/^(\d{4})(\d\d)(\d\d).*$/, "$1-$2-$3") ?? date;
    const others = get("RDATE");
    let repeats =
      rule && !instead && !others ? readRule(rule.value, date, time, written) : undefined;
    if (repeats?.repeat && isTooLong(date, end.date, repeats.repeat)) repeats = undefined;
    if (!instead && !repeats && (rule || others)) problems.once++;
    const zone = from?.value.trim().endsWith("Z") ? "UTC" : from?.params.TZID;
    if (repeats && time && zone && !start.isGuess && isOther(zone)) problems.drifting++;
    if (start.isGuess) problems.guessed++;
    const skip = lines
      .filter(({ name }) => name === "EXDATE")
      .flatMap((line) => line.value.split(",").map((value) => readTime({ ...line, value })?.date))
      .filter((one) => one !== undefined);
    const name = original ? `${uid}/${original}` : uid;
    events.set(name, {
      uid: name,
      title: words("title", "SUMMARY").replaceAll("\n", " ") || "?",
      date,
      end: end.date,
      time,
      until: end.time,
      place: words("place", "LOCATION").replaceAll("\n", " "),
      text: words("text", "DESCRIPTION"),
      repeat: repeats?.repeat ?? null,
      last: repeats?.last ?? null,
      skip: repeats ? [...new Set(skip)].slice(0, MOST_SKIPPED) : [],
    });
  }
}

/** A line of at most 75 bytes, and the rest of it in the next ones.
 * @param {string} line */
function fold(line) {
  const parts = [""];
  let size = 0;
  for (const letter of line) {
    const bytes = new TextEncoder().encode(letter).length;
    if (size + bytes > 75) {
      parts.push(" ");
      size = 1;
    }
    parts[parts.length - 1] += letter;
    size += bytes;
  }
  return parts.join("\r\n");
}

/** A file for other calendars. Times are written without a time zone: they are the same on any clock.
 * @param {Happening[]} events */
export function writeEvents(events, now = new Date()) {
  /** @param {string} text */
  const safe = (text) => text.replace(/[\\;,]/g, "\\$&").replace(/\r\n?|\n/g, "\\n");
  /** @param {string} date */
  const day = (date) => date.replaceAll("-", "");
  /** @param {string} date
   * @param {string} time */
  const moment = (date, time) => `${day(date)}T${time.replace(":", "")}00`;
  const lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Qne//Calendar//EN"];
  for (const event of events) {
    const { id, uid, title, date, end, time, until, place, text, repeat, last, skip } = event;
    lines.push("BEGIN:VEVENT", `UID:${safe(uid ?? id)}`);
    lines.push(`DTSTAMP:${now.toISOString().replace(/[-:]|\.\d+/g, "")}`);
    if (time) lines.push(`DTSTART:${moment(date, time)}`);
    else lines.push(`DTSTART;VALUE=DATE:${day(date)}`);
    if (time && until) lines.push(`DTEND:${moment(end, until)}`);
    if (!time) lines.push(`DTEND;VALUE=DATE:${day(uncount(count(end) + 1))}`);
    if (repeat) {
      const number = Number(date.slice(8));
      const often = {
        daily: "FREQ=DAILY",
        weekdays: "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
        weekly: "FREQ=WEEKLY",
        monthly:
          number > 28 ? `FREQ=MONTHLY;BYMONTHDAY=${lastOf(number)};BYSETPOS=-1` : "FREQ=MONTHLY",
        yearly: date.endsWith("02-29")
          ? "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1"
          : "FREQ=YEARLY",
      }[repeat];
      const to = last && `;UNTIL=${time ? moment(last, "23:59") : day(last)}`;
      lines.push(`RRULE:${often}${to ?? ""}`);
      for (const one of skip)
        lines.push(time ? `EXDATE:${moment(one, time)}` : `EXDATE;VALUE=DATE:${day(one)}`);
    }
    lines.push(`SUMMARY:${safe(title)}`);
    if (place) lines.push(`LOCATION:${safe(place)}`);
    if (text) lines.push(`DESCRIPTION:${safe(text)}`);
    lines.push("END:VEVENT");
  }
  lines.push("END:VCALENDAR");
  return lines.map((line) => `${fold(line)}\r\n`).join("");
}
