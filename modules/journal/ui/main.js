import { today } from "./days.js";
import { marked } from "./format.js";
import { drawPage } from "./page.js";
import { el, lengthen, problem } from "./parts.js";
import { shrink } from "./photo.js";
import { Saver } from "./saver.js";
import {
  ENTRY,
  find,
  gist,
  keyOf,
  load,
  MOST_PHOTOS,
  moveMonth,
  newEntry,
  ofDay,
  PHOTO,
  photoKey,
  TEMPLATE,
  weeksOf,
  yearsBefore,
} from "./store.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./store.js").Entry} Entry */

/** What fits into one call to Qne, unless it is full of quotation marks. */
const LONGEST = 50_000;

/** Of earlier years, for one day. The search finds the others. */
const MOST_BEFORE = 20;

let { language } = await qne.ready;
/** By their keys.
 * @type {Map<string, Entry>} */
let entries = new Map();
let day = today();
let month = day.slice(0, 7);
/** Whether the day of today is wanted, also when the next one begins. */
let following = true;
/** @type {"saving" | "saved" | { error: unknown, key?: string } | undefined} */
let saving;
let loaded = false;
/** Whether the entries are shown as their signs mean them, instead of being written. */
let reading = false;
/** A new one that nothing was written into. It is not kept.
 * @type {string | undefined} */
let fresh;
/** Brings back what was deleted last.
 * @type {(() => void) | undefined} */
let restore;
/** What was deleted last. */
let deleted = "";
/** The photos that were read or added, by their keys.
 * @type {Map<string, string>} */
const pictures = new Map();
/** Whether the photos of a day could be read, by the day.
 * @type {Map<string, Promise<boolean>>} */
const pictureDays = new Map();
/** Days whose photos were read, or could not be.
 * @type {Map<string, boolean>} */
const pictured = new Map();
/** What became of the photos that were chosen for an entry, by its key. It may be told only when the
 * user comes back to its day.
 * @type {Map<string, { busy: boolean, say: () => string }>} */
const news = new Map();

const t = () => TEXTS[language];
/** Making one takes longer than using it.
 * @type {Map<string, Intl.DateTimeFormat>} */
const formats = new Map();
/** Days are written as they are, not as they would be elsewhere.
 * @param {string} date
 * @param {Intl.DateTimeFormatOptions} options */
function say(date, options) {
  const key = language + JSON.stringify(options);
  const format =
    formats.get(key) ?? new Intl.DateTimeFormat(language, { ...options, timeZone: "UTC" });
  formats.set(key, format);
  return format.format(new Date(`${date}T00:00Z`));
}

const heading = el("h1");
const monthName = el("p", { className: "month", "aria-live": "polite" });
const earlier = el("button", { type: "button", className: "quiet", onclick: () => turn(-1) }, "‹");
const later = el("button", { type: "button", className: "quiet", onclick: () => turn(1) }, "›");
const toToday = el("button", { type: "button", onclick: () => go(today()) });
const calendar = el("table");
const search = el("input", { type: "search", oninput: searchFor });
const dayName = el("h2", { tabIndex: -1 });
const write = el("button", { type: "button", className: "primary", onclick: add });
const read = el("button", { type: "button", className: "quiet", onclick: toggleReading });
const status = el("p", { role: "status", className: "muted" });
const undo = el("button", { type: "button", hidden: true, onclick: bringBack });
const list = el("ul");
const further = lengthen(list, showDay);
/** What was written on this day in other years. */
const pastName = el("h3");
const pastList = el("ul");
const past = el("section", { hidden: true }, pastName, pastList);
const state = el("p", { role: "status", className: "muted grow" });
const alert = el("p", { role: "alert" });
const retry = el("button", { type: "button", hidden: true, onclick: () => saver.retry() });
const templateName = el("summary");
const templateMeaning = el("p", { className: "muted", id: "template-meaning" });
const template = el("textarea", {
  maxLength: LONGEST,
  "aria-describedby": "template-meaning",
  oninput: () => saver.save(TEMPLATE, template.value),
});
const more = el(
  "details",
  { className: "template", hidden: true },
  templateName,
  templateMeaning,
  template,
);
document.body.append(
  el(
    "main",
    {},
    el(
      "div",
      { className: "side" },
      heading,
      search,
      el("div", { className: "row" }, monthName, earlier, later),
      calendar,
      el("div", { className: "row" }, toToday),
      more,
    ),
    el(
      "div",
      { className: "content" },
      el("div", { className: "row" }, el("div", { className: "grow name" }, dayName), read, write),
      el("div", { className: "row" }, status, undo),
      alert,
      list,
      el("div", { className: "row" }, further.button),
      el("div", { className: "row" }, state, retry),
      past,
    ),
  ),
);

const saver = new Saver(qne.storage, (now) => {
  saving = now;
  showState();
});

function showState() {
  const now = saving;
  if (!now) return;
  const error = typeof now === "object";
  state.textContent = error ? "" : t()[now];
  // It may be of a day that is not open.
  const [kind, ...rest] = (error && now.key?.split(":")) || [];
  const named = [ENTRY, PHOTO].includes(`${kind}:`) && ENTRY + rest.slice(0, 2).join(":");
  const other = named && entries.get(named);
  const name = other ? `${say(other.date, { dateStyle: "long" })}, ${other.time}: ` : "";
  alert.textContent = error ? name + problem(now.error, language) : "";
  retry.hidden = !error;
}

/** @param {number} by */
function turn(by) {
  month = moveMonth(month, by);
  showCalendar();
}

/** @param {string} date */
function go(date) {
  following = date === today();
  for (const [key, { busy }] of news) {
    if (!busy && entries.get(key)?.date === day) news.delete(key); // It was seen.
  }
  day = date;
  month = date.slice(0, 7);
  search.value = "";
  further.reset();
  leaveFresh();
  forget();
  update();
}

function leaveFresh() {
  if (fresh) entries.delete(fresh);
  fresh = undefined;
}

/** Goes on to the next day after midnight, unless the user is still writing. */
function followToday() {
  if (following && day !== today() && !search.value && !list.contains(document.activeElement)) {
    go(today());
  }
}

function forget() {
  restore = undefined;
  deleted = "";
  undo.hidden = true;
}

function toggleReading() {
  reading = !reading;
  showDay();
}

function add() {
  followToday();
  reading = false;
  leaveFresh();
  const entry = newEntry(day, template.value);
  fresh = keyOf(entry);
  entries.set(fresh, entry);
  forget();
  showDay();
  const field = list.querySelector(`[data-key="${CSS.escape(fresh)}"] textarea`);
  /** @type {HTMLTextAreaElement | null} */ (field)?.focus();
}

/** @param {Entry} entry */
function keep(entry) {
  if (fresh === keyOf(entry)) fresh = undefined;
  entries.set(keyOf(entry), entry);
  saver.save(keyOf(entry), entry);
}

/** @param {string} key
 * @param {Partial<Entry>} changes */
function change(key, changes) {
  const entry = entries.get(key);
  if (entry) keep({ ...entry, ...changes, changed: Date.now() });
}

/** Reads them once, and again only if that failed.
 * @param {string} date */
function readPhotos(date) {
  const read = async () => {
    let good = true;
    try {
      for await (const [key, value] of qne.storage.entries(`${PHOTO}${date}:`)) {
        pictures.set(key, String(value));
      }
    } catch {
      good = false;
    }
    pictured.set(date, good);
    if (good && alert.textContent === t().photosFailed) {
      alert.textContent = "";
      showState();
    }
    return good;
  };
  const failed = pictured.get(date) === false;
  if (failed) pictured.delete(date);
  const reading = (!failed && pictureDays.get(date)) || read();
  pictureDays.set(date, reading);
  return reading;
}

/** @param {string} key */
const placeOf = (key) => list.querySelector(`[data-key="${CSS.escape(key)}"] .photos`);

/** Draws the photos of an entry again, and nothing else: the user may be writing beside them.
 * @param {string} key */
function showPhotos(key) {
  const entry = entries.get(key);
  if (entry) placeOf(key)?.replaceChildren(...(entry.photos ?? []).map(onePhoto(entry)));
}

/** Shows the photos of a day that were just read. What the user is writing beside them stays. */
function fillPhotos() {
  for (const entry of entries.values()) {
    if (entry.date !== day) continue;
    for (const photo of entry.photos ?? []) {
      const item = placeOf(keyOf(entry))?.querySelector(`[data-photo="${CSS.escape(photo.id)}"]`);
      item?.firstElementChild?.replaceWith(picture(entry, photo));
    }
  }
}

/** @param {string} key
 * @param {boolean} busy
 * @param {() => string} say */
function tell(key, busy, say) {
  news.set(key, { busy, say });
  const place = list.querySelector(`[data-key="${CSS.escape(key)}"] .news`);
  if (place) place.textContent = say();
}

/** @param {string} key
 * @param {File[]} files */
async function addPhotos(key, files) {
  const entry = entries.get(key);
  if (!entry || !files.length) return;
  // From now on it is wanted, also if the user goes to another day meanwhile.
  if (key === fresh) {
    keep(entry);
    showCalendar();
  }
  tell(key, true, () => t().preparing);
  /** @type {string[]} */
  const wrong = [];
  const isFull = () => (entries.get(key)?.photos?.length ?? 0) >= MOST_PHOTOS;
  let full = false;
  // One after the other, because each takes much memory.
  for (const file of files) {
    full = isFull();
    if (full) break;
    const small = await shrink(file);
    const now = entries.get(key);
    if (!now) return void news.delete(key); // It was deleted meanwhile.
    if (!small) {
      wrong.push(file.name);
      continue;
    }
    full = isFull(); // Others may have been added meanwhile.
    if (full) break;
    if (restore) {
      // One that comes back could be one too many.
      forget();
      status.textContent = "";
    }
    const id = crypto.randomUUID();
    const name = photoKey(now, id);
    pictures.set(name, small);
    saver.copyFirst(key, name, small);
    const photo = { id, text: "" };
    change(key, { photos: [...(now.photos ?? []), photo] });
    // Beside the others, in which the user may be writing.
    placeOf(key)?.append(onePhoto(now)(photo, now.photos?.length ?? 0));
  }
  tell(key, false, () =>
    [full && t().photosFull(MOST_PHOTOS), wrong.length && t().photoFailed(wrong.join(", "))]
      .filter(Boolean)
      .join(" "),
  );
}

/** @param {string} key
 * @param {string} id */
async function removePhoto(key, id) {
  if (!(await canBringBack(key))) return;
  const entry = entries.get(key);
  const photos = entry?.photos ?? [];
  const index = photos.findIndex((photo) => photo.id === id);
  const [photo] = photos.slice(index, index + 1);
  if (!entry || !photo) return;
  const name = photoKey(entry, id);
  const picture = pictures.get(name);
  saver.remove([name]);
  change(key, { photos: photos.toSpliced(index, 1) });
  showPhotos(key);
  offerBack(t().photoDeleted, () => {
    const now = entries.get(key);
    if (!now) return;
    if (picture) saver.copyFirst(key, name, picture);
    change(key, { photos: (now.photos ?? []).toSpliced(index, 0, photo) });
  });
}

/** Whether the photos of an entry are known, without which a deletion would be final.
 * @param {string} key */
async function canBringBack(key) {
  const date = entries.get(key)?.date;
  const [before, query] = [day, search.value];
  const can = date !== undefined && (await readPhotos(date));
  if (day !== before || search.value !== query) return false; // The user went on meanwhile.
  if (!can) alert.textContent = t().photosFailed;
  return can;
}

/** @param {string} message
 * @param {() => void} how */
function offerBack(message, how) {
  restore = how;
  deleted = message;
  status.textContent = message;
  undo.hidden = false;
  undo.focus();
}

/** @param {string} key */
async function remove(key) {
  if (key === fresh) {
    leaveFresh();
    showDay();
    write.focus();
    return;
  }
  if (entries.get(key)?.photos?.length && !(await canBringBack(key))) return;
  const entry = entries.get(key);
  if (!entry) return;
  const names = (entry.photos ?? []).map(({ id }) => photoKey(entry, id));
  entries.delete(key);
  saver.remove([...names, key]);
  showDay();
  showCalendar();
  offerBack(t().deleted, () => {
    for (const name of names) {
      const picture = pictures.get(name);
      if (picture) saver.copyFirst(key, name, picture);
    }
    keep(entry);
  });
}

function bringBack() {
  if (!restore) return;
  restore();
  forget();
  showDay();
  showCalendar();
  dayName.focus();
}

function showCalendar() {
  const now = today();
  const written = new Set(
    [...entries].filter(([key]) => key !== fresh).map(([, { date }]) => date),
  );
  const weeks = weeksOf(month);
  const focused = document.activeElement?.getAttribute("data-date");
  monthName.textContent = say(`${month}-01`, { month: "long", year: "numeric" });
  calendar.replaceChildren(
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        ...(weeks[0] ?? []).map((date) =>
          el(
            "th",
            { scope: "col", abbr: say(date, { weekday: "long" }) },
            say(date, { weekday: "short" }),
          ),
        ),
      ),
    ),
    el(
      "tbody",
      {},
      ...weeks.map((week) =>
        el(
          "tr",
          {},
          ...week.map((date) => {
            const has = written.has(date);
            const name = say(date, { dateStyle: "full" });
            const looks = [
              "day",
              has && "written",
              !date.startsWith(month) && "other",
              date === now && "today",
            ];
            return el(
              "td",
              {},
              el(
                "button",
                {
                  type: "button",
                  className: looks.filter(Boolean).join(" "),
                  "data-date": date,
                  "aria-label": has ? `${name}, ${t().written}` : name,
                  "aria-pressed": date === day,
                  "aria-current": date === now ? "date" : undefined,
                  onclick: () => go(date),
                },
                String(Number(date.slice(8))),
              ),
            );
          }),
        ),
      ),
    ),
  );
  if (focused) {
    /** @type {HTMLElement | null} */ (calendar.querySelector(`[data-date="${focused}"]`))?.focus();
  }
}

function searchFor() {
  further.reset();
  showDay();
}

function showDay() {
  const texts = t();
  const query = search.value.trim();
  write.hidden = !loaded || Boolean(query) || day > today();
  dayName.textContent = query ? texts.search : say(day, { dateStyle: "full" });
  const before = query ? [] : yearsBefore(entries.values(), day);
  const some = query ? [] : ofDay(entries.values(), day);
  read.hidden = !some.length;
  read.textContent = reading ? texts.writing : texts.reading;
  past.hidden = !before.length;
  pastName.textContent = texts.yearsBefore;
  pastList.replaceChildren(...before.slice(0, MOST_BEFORE).map(foundOne));
  if (query) {
    leaveFresh();
    forget();
    const found = find(entries.values(), query);
    status.textContent = found.length ? texts.found(found.length) : texts.nothing;
    list.replaceChildren(...found.slice(0, further.limit()).map(foundOne));
    further.button.hidden = found.length <= further.limit();
    return;
  }
  further.button.hidden = true;
  const none = day > today() ? texts.ahead : texts.empty;
  status.textContent = loaded && !some.length ? none : "";
  list.replaceChildren(...some.map(one));
  if (some.some((entry) => entry.photos?.length) && !pictured.get(day)) {
    readPhotos(day).then(fillPhotos);
  }
}

/** @param {Entry} entry */
function foundOne(entry) {
  return el(
    "li",
    {},
    el(
      "button",
      {
        type: "button",
        className: "found",
        onclick: () => {
          go(entry.date);
          dayName.focus();
        },
      },
      el("span", {}, (gist(entry) || (entry.photos?.length ? t().photo : "")).slice(0, 200)),
      el(
        "span",
        { className: "muted" },
        `${say(entry.date, { dateStyle: "long" })}, ${entry.time}`,
      ),
    ),
  );
}

/** A photo, or why it is not there.
 * @param {Entry} entry
 * @param {import("./store.js").Photo} photo */
function picture(entry, { id, text }) {
  const texts = t();
  const src = pictures.get(photoKey(entry, id));
  if (src) return el("img", { src, alt: text || texts.photo });
  const good = pictured.get(entry.date);
  const why =
    good === undefined ? texts.photosLoading : good ? texts.photoMissing : texts.photosFailed;
  return el("p", { className: "muted" }, why);
}

/** @param {Entry} entry */
const onePhoto =
  (entry) =>
  /** @param {import("./store.js").Photo} photo
   * @param {number} index */
  ({ id, text }, index) => {
    const texts = t();
    const key = keyOf(entry);
    const shown = picture(entry, { id, text });
    if (reading)
      return el(
        "li",
        { "data-photo": id },
        shown,
        text ? el("p", { className: "muted" }, text) : "",
      );
    const field = el("input", {
      type: "text",
      maxLength: 200,
      value: text,
      placeholder: texts.photoShows,
      ariaLabel: texts.photoShowsAt(index + 1, entry.time),
      oninput: () => {
        const photos = entries.get(key)?.photos ?? [];
        change(key, {
          photos: photos.map((one) => (one.id === id ? { id, text: field.value } : one)),
        });
        const image = item.querySelector("img");
        if (image) image.alt = field.value || texts.photo;
      },
    });
    const gone = el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: texts.deletePhoto(index + 1, entry.time),
        onclick: () => removePhoto(key, id),
      },
      texts.delete,
    );
    const item = el(
      "li",
      { "data-photo": id },
      shown,
      el("div", { className: "row" }, field, gone),
    );
    return item;
  };

/** @param {Entry} entry */
function one(entry) {
  const texts = t();
  const key = keyOf(entry);
  const text = el("textarea", {
    ariaLabel: texts.textAt(entry.time),
    maxLength: LONGEST,
    value: entry.text,
    oninput: () => {
      change(key, { text: text.value });
      showCalendar();
    },
  });
  const page = el(
    "article",
    {
      className: "page",
      ariaLabel: texts.textAt(entry.time),
      onchange: (/** @type {Event} */ { target }) => {
        if (!(target instanceof HTMLInputElement)) return;
        const now = entries.get(key)?.text ?? "";
        change(key, { text: marked(now, Number(target.dataset.index), target.checked) });
        showCalendar(); // It may have been a new one.
      },
    },
    ...(reading ? drawPage(entry.text, { heading: 3 }) : []),
  );
  const mood = el(
    "select",
    {
      onchange: () => {
        change(key, { mood: Number(mood.value) || null });
        showCalendar();
      },
    },
    ...texts.moods.map((name, value) => el("option", { value: String(value) }, name)),
  );
  mood.value = String(entry.mood ?? 0);
  const time = el("input", {
    type: "time",
    value: entry.time,
    // Its place in the day is looked up again only later, so that it does not jump away.
    onchange: () => {
      if (!time.value) return;
      const now = time.value.slice(0, 5);
      change(key, { time: now });
      text.ariaLabel = page.ariaLabel = t().textAt(now);
      gone.ariaLabel = t().deleteAt(now);
      more.ariaLabel = t().addPhotosAt(now);
      showPhotos(key);
    },
  });
  const gone = el(
    "button",
    {
      type: "button",
      className: "quiet",
      ariaLabel: texts.deleteAt(entry.time),
      onclick: () => remove(key),
    },
    texts.delete,
  );
  const message = el("p", { role: "status", className: "muted news" }, news.get(key)?.say() ?? "");
  const files = el("input", {
    type: "file",
    accept: "image/*",
    multiple: true,
    hidden: true,
    onchange: () => {
      const chosen = [...(files.files ?? [])];
      files.value = ""; // So that the same can be chosen again.
      addPhotos(key, chosen);
    },
  });
  const more = el(
    "button",
    {
      type: "button",
      className: "quiet",
      ariaLabel: texts.addPhotosAt(entry.time),
      onclick: () => files.click(),
    },
    texts.addPhotos,
  );
  return el(
    "li",
    { className: "entry", "data-key": key },
    el(
      "div",
      { className: "row" },
      el("label", { className: "row" }, texts.time, time),
      el("label", { className: "row" }, texts.mood, mood),
      el("span", { className: "grow" }),
      gone,
    ),
    reading ? page : text,
    el(
      "ul",
      { className: reading ? "photos read" : "photos" },
      ...(entry.photos ?? []).map(onePhoto(entry)),
    ),
    !reading && el("div", { className: "row" }, more, files, message),
  );
}

function update() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  earlier.ariaLabel = texts.earlier;
  later.ariaLabel = texts.later;
  toToday.textContent = texts.today;
  search.placeholder = texts.search;
  search.ariaLabel = texts.search;
  write.textContent = texts.write;
  undo.textContent = texts.undo;
  retry.textContent = texts.retry;
  further.button.textContent = texts.more;
  templateName.textContent = texts.template;
  templateMeaning.textContent = texts.templateMeaning;
  template.ariaLabel = texts.template;
  more.hidden = !loaded;
  showState();
  showCalendar();
  showDay();
  if (restore) status.textContent = deleted;
}

// Whoever closes the module clicks beside it first.
addEventListener("blur", () => saver.hurry());
qne.onContext((context) => {
  if (context.language === language) return;
  ({ language } = context);
  update();
});
setInterval(() => {
  followToday();
  // The mark of today moves.
  if (!calendar.querySelector(`.today[data-date="${today()}"]`)) showCalendar();
}, 30_000);
update();
try {
  const kept = await load(qne.storage);
  entries = kept.entries;
  template.value = kept.template;
  loaded = true;
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
update();
