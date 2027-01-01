import { differences } from "./differences.js";
import { boxesIn } from "./format.js";
import { drawPage } from "./page.js";
import { ask, askText, confirmed, el, lengthen, problem } from "./parts.js";
import { PHOTO, Photos, photoKey } from "./photos.js";
import { Saver } from "./saver.js";
import {
  addBox,
  canBeLinked,
  FOLDER,
  find,
  inOrder,
  isWithin,
  isWorthKeeping,
  linkingTo,
  links,
  loadFolders,
  loadNotes,
  NOTE,
  NOWHERE,
  nameOf,
  namesakes,
  newNote,
  nextBox,
  placeOf,
  putAway,
  readTags,
  relink,
  versionKey,
  withoutFolder,
} from "./store.js";
import { fold } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./store.js").Note} Note */
/** @typedef {import("./store.js").Folder} Folder */
/** @typedef {import("./store.js").Version} Version */

/** What fits into one call to Qne, unless it is full of quotation marks. */
const LONGEST = 50_000;
/** The same with everything around the text, in the signs in which it is sent. */
const ONE_CALL = 59_000;

/** How many lines to tick are listed below the text. */
const MOST_BOXES = 200;

let { language } = await qne.ready;
/** @type {Map<string, Note>} */
let notes = new Map();
/** @type {Note | undefined} */
let open;
/** @type {Map<string, Folder>} */
let folders = new Map();
/** Of which folder the notes are listed: an id, `NOWHERE`, or empty for all. */
let folder = "";
/** The name of the open note when it was opened. Others may still link to that. */
let nameBefore = "";
let trash = false;
/** Whether the text is shown as its signs mean it, instead of being written. */
let reading = false;
let failed = false;
let loaded = false;

const t = () => TEXTS[language];

const heading = el("h1", { tabIndex: -1 });
const search = el("input", { type: "search", oninput: searchFor });
const create = el("button", { type: "button", className: "primary", onclick: () => write() });
const toTrash = el("button", { type: "button", className: "quiet", onclick: () => go(!trash) });
const emptyTrash = el("button", { type: "button", onclick: removeAll });
const inFolder = el("select", { className: "grow", onchange: () => enter(inFolder.value) });
const addFolder = el("button", { type: "button", className: "quiet", onclick: () => makeFolder() });
const addInside = el("button", {
  type: "button",
  className: "quiet",
  onclick: () => makeFolder({ inside: folder }),
});
const renameFolder = el("button", { type: "button", className: "quiet", onclick: rename });
const removeFolder = el("button", { type: "button", className: "quiet", onclick: dissolve });
const outer = el("select", { id: "outer", className: "grow", onchange: moveFolder });
const outerLabel = el("label", { htmlFor: "outer", className: "muted" });
const outerRow = el("div", { className: "row" }, outerLabel, outer);
const folderTools = el(
  "div",
  { className: "tools" },
  el("div", { className: "row" }, addInside, renameFolder, removeFolder),
  outerRow,
);
const folderRow = el("div", { className: "row" }, inFolder, addFolder);
const list = el("ul");
const further = lengthen(list, showList);
const count = el("p", { role: "status", className: "muted" });

const title = el("input", { type: "text", id: "title", maxLength: 200, oninput: edit });
const text = el("textarea", { id: "text", maxLength: LONGEST, oninput: edit });
const page = el("article", { className: "page", tabIndex: 0, hidden: true, onchange: tick });
const read = el("button", { type: "button", className: "quiet", onclick: toggleReading });
const tags = el("input", { type: "text", id: "tags", maxLength: 500, oninput: edit });
const tagsLabel = el("label", { htmlFor: "tags", className: "muted" });
const place = el("select", { id: "place", onchange: move });
const placeLabel = el("label", { htmlFor: "place", className: "muted" });
const placeRow = el("div", { className: "row" }, placeLabel, place);
const boxesTitle = el("p", { className: "muted" });
const boxesList = el("ul", { onchange: tick });
const boxes = el("div", { className: "boxes" }, boxesTitle, boxesList);
const box = el("button", { type: "button", className: "quiet", onclick: putBox });
const linked = el("div", { className: "linked" });
const attached = el("div", { className: "attached" });
/** The button that adds photos. */
const attach = el("span");
const pin = el("button", { type: "button", className: "quiet", onclick: togglePin });
const template = el("button", { type: "button", className: "quiet", onclick: toggleTemplate });
const copy = el("button", { type: "button", onclick: () => write(open) });
const older = el("button", { type: "button", className: "quiet", onclick: toggleVersions });
const versions = el("ul", { className: "versions", hidden: true });
const remove = el("button", { type: "button", className: "quiet", onclick: toggleTrash });
const forever = el("button", { type: "button", className: "quiet", onclick: removeOne });
const state = el("p", { role: "status", className: "muted grow" });
const alert = el("p", { role: "alert" });
const retry = el("button", { type: "button", hidden: true, onclick: () => saver.retry() });
const choose = el("p", { className: "muted" });
const editor = el(
  "section",
  { className: "editor", hidden: true },
  title,
  text,
  page,
  boxes,
  attached,
  linked,
  tagsLabel,
  tags,
  placeRow,
  el("div", { className: "row" }, copy, read, box, attach, pin, template, older, remove, forever),
  versions,
);
document.body.append(
  el(
    "main",
    {},
    el(
      "div",
      { className: "side" },
      el("div", { className: "row" }, heading, create),
      folderRow,
      folderTools,
      search,
      count,
      list,
      el("div", { className: "row" }, further.button),
      el("div", { className: "row" }, toTrash, emptyTrash),
    ),
    el(
      "div",
      { className: "content" },
      choose,
      editor,
      alert,
      el("div", { className: "row" }, state, retry),
    ),
  ),
);

const saver = new Saver(
  qne.storage,
  (now) => {
    const error = typeof now === "object";
    state.textContent = error ? "" : t()[now];
    // It may be another one than the open one.
    const id = error ? now.key?.split(":")[1] : undefined; // Of the note or of its version.
    const other = id !== open?.id && notes.get(id ?? "");
    const name = other ? `${nameOf(other)}: ` : "";
    alert.textContent = error ? name + problem(now.error, language) : "";
    retry.hidden = !error;
  },
  dropped,
);

/** New notes for which photos are made small. Nothing of them is kept before the first is ready, also
 * if the user goes to another note meanwhile.
 * @type {Map<string, Note>} */
const expecting = new Map();

/** The note that is stored under a key, also a new one that is not kept yet.
 * @param {string} key */
const noteAt = (key) =>
  open && key === NOTE + open.id ? open : (notes.get(key.slice(NOTE.length)) ?? expecting.get(key));

const photos = new Photos({
  saver,
  within: attached,
  language: () => language,
  isLocked: () => trash || reading,
  get: (key) => {
    const note = noteAt(key);
    return note && (note.photos ?? []);
  },
  set: (key, photos) => {
    const note = noteAt(key);
    if (!note) return;
    const changed = { ...note, photos, changed: Date.now() };
    if (open?.id === note.id) open = changed;
    keep(changed);
  },
  remove: async (key, id) => {
    const texts = t();
    const agreed = await ask({
      title: texts.askPhoto,
      meaning: texts.photoMeaning,
      cancel: texts.cancel,
      confirm: texts.removePhoto,
    });
    if (!agreed || !photos.take(key, id)) return;
    attach.querySelector("button")?.focus();
  },
  onChosen: (key) => {
    const note = noteAt(key);
    if (note && !notes.has(note.id)) expecting.set(key, note);
  },
});

/** What is shown of the photos now, so that they are not drawn again while somebody writes. */
let shownPhotos = "";

function showPhotos() {
  const now = JSON.stringify([open?.id, trash, reading, language]);
  if (now === shownPhotos) return;
  shownPhotos = now;
  attached.replaceChildren();
  attach.replaceChildren();
  if (!open) return;
  const { list, news, files, button } = photos.view(NOTE + open.id);
  attached.append(list, news);
  if (!trash && !reading) attach.append(button, files);
}

/** @param {boolean} toTrash */
function go(toTrash) {
  trash = toTrash;
  search.value = "";
  further.reset();
  show(undefined);
  heading.focus();
}

/** @param {Note | undefined} note */
function show(note) {
  if (note?.id !== open?.id) {
    nameBefore = note ? nameOf(note) : "";
    if (open) photos.seen(NOTE + open.id);
  }
  open = note;
  versions.hidden = true;
  title.value = note?.title ?? "";
  text.value = note?.text ?? "";
  tags.value = note?.tags.join(", ") ?? "";
  // What is in the trash is only looked at.
  for (const field of [title, text, tags]) field.readOnly = trash;
  update();
}

/** @param {string} id */
function enter(id) {
  folder = id;
  further.reset();
  update();
}

/** @param {{ before?: Folder, inside?: string }} [what] The one to rename, or where a new one goes. */
async function makeFolder({ before, inside } = {}) {
  const texts = t();
  const name = await askText({
    title: before ? texts.renameFolder : inside ? texts.newInside : texts.newFolder,
    value: before?.name,
    maxLength: 100,
    cancel: texts.cancel,
    confirm: before ? texts.rename : texts.make,
  });
  if (!name) return;
  const made = {
    ...(before ?? { id: crypto.randomUUID(), ...(inside && { inside }) }),
    name,
  };
  const same = namesakes(folders, made).get(placeOf(folders, made));
  if (same) {
    enter(same.id);
    count.textContent = texts.folderThere(same.name);
    return;
  }
  folders.set(made.id, made);
  saver.save(FOLDER + made.id, made);
  enter(made.id);
  inFolder.focus();
}

function rename() {
  const one = folders.get(folder);
  if (one) makeFolder({ before: one });
}

/** Puts the folder into another one, or out of it. */
function moveFolder() {
  const one = folders.get(folder);
  if (!one) return;
  const moved = { id: one.id, name: one.name, ...(outer.value && { inside: outer.value }) };
  folders.set(moved.id, moved);
  saver.save(FOLDER + moved.id, moved);
  update();
}

/** Deletes the folder. What is in it stays, because a folder that is gone counts as none. */
async function dissolve() {
  const one = folders.get(folder);
  const texts = t();
  if (!one) return;
  const agreed = await ask({
    title: texts.askFolder(one.name),
    meaning: texts.folderMeaning,
    cancel: texts.cancel,
    confirm: texts.removeFolder,
  });
  if (!agreed) return;
  for (const child of withoutFolder(folders, one.id)) saver.save(FOLDER + child.id, child);
  saver.remove([FOLDER + one.id]);
  enter("");
  heading.focus();
}

function move() {
  if (!open) return;
  open = { ...open, folder: place.value || undefined };
  // A new one is not kept before something is written.
  if (notes.has(open.id)) keep(open);
  else update();
}

/** Puts folders into a list to choose from.
 * @param {HTMLSelectElement} select
 * @param {[id: string, name: string, disabled?: boolean][]} all
 * @param {string} chosen */
function offer(select, all, chosen) {
  const now = JSON.stringify(all);
  // Only when it changed, because the user may have it open.
  if (select.dataset.all !== now) {
    select.dataset.all = now;
    select.replaceChildren(
      ...all.map(([value, name, disabled]) => el("option", { value, disabled }, name)),
    );
  }
  select.value = chosen;
}

function showFolders() {
  const texts = t();
  if (!folders.has(folder) && folder !== NOWHERE) folder = "";
  if (!folders.size) folder = "";
  const all = inOrder(folders, language);
  /** @param {string} [id] */
  const known = (id = "") => (folders.has(id) ? id : "");
  offer(inFolder, [["", texts.allNotes], [NOWHERE, texts.noFolder], ...all], folder);
  offer(place, [["", texts.noFolder], ...all], known(open?.folder));
  // Not into itself, and not where its name is taken.
  const others = all.filter(([id]) => !isWithin(folders, id, folder));
  const chosen = folders.get(folder);
  const taken = chosen && namesakes(folders, chosen);
  /** @type {[string, string][]} */
  const places = [["", texts.outermost], ...others];
  offer(
    outer,
    places.map(([id, name]) => [id, name, taken?.has(id)]),
    known(chosen?.inside),
  );
  outerLabel.textContent = texts.inside;
  outerRow.hidden = !others.length;
  addInside.textContent = texts.newInside;
  inFolder.ariaLabel = placeLabel.textContent = texts.folder;
  inFolder.hidden = !folders.size;
  placeRow.hidden = trash || !folders.size;
  addFolder.textContent = texts.newFolder;
  renameFolder.textContent = texts.rename;
  removeFolder.textContent = texts.removeFolder;
  folderRow.hidden = trash || !loaded;
  folderTools.hidden = trash || !folders.has(folder);
}

/** Changes the text as if the user had typed it, so that Ctrl+Z works.
 * @param {{ from: number, to: number, put: string, cursor?: number }} change
 * @returns {boolean} Whether there was room for it. */
function typeIn({ from, to, put, cursor }) {
  if (text.value.length - (to - from) + put.length > LONGEST) return false;
  text.focus();
  text.setSelectionRange(from, to);
  // Old, but nothing newer keeps what can be undone.
  if (!document.execCommand?.(put ? "insertText" : "delete", false, put)) {
    text.setRangeText(put, from, to, "end");
    edit();
  }
  if (cursor !== undefined) text.setSelectionRange(cursor, cursor);
  return true;
}

function putBox() {
  if (!open || trash || typeIn(addBox(text.value, text.selectionStart))) return;
  alert.textContent = problem({ code: "too-long" }, language);
}

text.addEventListener("keydown", (event) => {
  const { key, shiftKey, ctrlKey, altKey, metaKey, isComposing } = event;
  if (key !== "Enter" || shiftKey || ctrlKey || altKey || metaKey || isComposing || trash) return;
  if (text.selectionStart !== text.selectionEnd) return;
  const next = nextBox(text.value, text.selectionStart);
  // Without room for a box it is a line like any other.
  if (next && typeIn(next)) event.preventDefault();
});

/** Writes into the text what was ticked in the list below it.
 * @param {Event} event */
function tick({ target }) {
  if (!(target instanceof HTMLInputElement) || !open || trash) return;
  const one = boxesIn(text.value)[Number(target.dataset.index)];
  if (!one) return;
  text.setRangeText(target.checked ? "x" : " ", one.at, one.at + 1, "preserve");
  edit();
}

/** The lines of the open note that can be ticked. The list has them in the order of the text. */
function showBoxes() {
  const all = open && !trash ? boxesIn(open.text) : [];
  boxes.hidden = reading || !all.length; // The page has them in their places.
  const done = all.filter((one) => one.done).length;
  boxesTitle.textContent = t().boxes(done, all.length);
  boxesList.ariaLabel = t().list;
  const shown = all.slice(0, MOST_BOXES);
  const rows = [...boxesList.querySelectorAll("label")];
  // Rows are used again, so that the focus stays where it is.
  shown.forEach(({ title, done }, index) => {
    const row =
      rows[index] ??
      el(
        "label",
        { className: "row" },
        el("input", { type: "checkbox", "data-index": index }),
        el("span", { className: "grow" }),
      );
    if (!rows[index]) boxesList.append(el("li", {}, row));
    const [field, name] = row.children;
    if (field instanceof HTMLInputElement) field.checked = done;
    if (name && name.textContent !== title) name.textContent = title;
  });
  for (const row of rows.slice(shown.length)) row.parentElement?.remove();
}

/** The notes that link to the name which the open one had. None, if another note has that name now, or
 * has the new one: the links would lead there. */
function outdated() {
  if (!open || trash || !nameBefore || !notes.has(open.id)) return [];
  const name = nameOf(open);
  const [before, after] = [nameBefore, name].map((one) => fold(one).trim());
  if (before === after || !canBeLinked(name)) return [];
  for (const note of notes.values()) {
    if (note.deleted || note.id === open.id) continue;
    const other = fold(nameOf(note)).trim();
    if (other === before || other === after) return [];
  }
  return linkingTo(nameBefore, notes.values());
}

/** Whether it can be stored.
 * @param {Note} note */
const fits = (note) => note.text.length <= LONGEST && JSON.stringify(note).length < ONE_CALL;

let renewing = false;

/** Lets those links lead to the open note again. */
async function renew() {
  if (!open || renewing) return;
  renewing = true;
  const [before, name, { id }] = [nameBefore, nameOf(open), open];
  const all = outdated().map((note) => ({
    note,
    changed: { ...note, text: relink(note.text, before, name) },
  }));
  const some = all.filter(({ changed }) => fits(changed));
  alert.textContent = "";
  try {
    // Many at once, because the user can close the module at any time.
    while (some.length) {
      let length = 0;
      const more = some.findIndex(({ changed }) => {
        length += JSON.stringify(changed).length + 100;
        return length > ONE_CALL;
      });
      const part = some.splice(0, more > 0 ? more : some.length);
      // What waits to be written goes the usual way, or it would be written over this.
      const [waiting, still] = [true, false].map((waits) =>
        part.filter(
          // Also one that was changed since the links were looked for.
          ({ note }) =>
            waits ===
            (note.id === id ||
              notes.get(note.id) !== note ||
              Boolean(saver.waiting(NOTE + note.id))),
        ),
      );
      for (const { note } of waiting ?? []) {
        /** @type {Note | undefined} */
        const now = open?.id === note.id ? open : notes.get(note.id);
        /** @type {Note | undefined} */
        const changed = now && { ...now, text: relink(now.text, before, name) };
        if (!changed || !fits(changed)) continue;
        notes.set(note.id, changed);
        saver.save(NOTE + note.id, changed);
        if (open?.id !== note.id) continue;
        open = changed;
        text.value = changed.text;
      }
      if (!still?.length) continue;
      await qne.storage.write(
        /** @type {Record<string, any>} */ (
          Object.fromEntries(still.map(({ note, changed }) => [NOTE + note.id, changed]))
        ),
      );
      // One that was changed meanwhile is written again as it is now.
      for (const { note, changed } of still)
        if (notes.get(note.id) === note) notes.set(note.id, changed);
    }
    const long = all.filter(({ changed }) => !fits(changed)).map(({ note }) => nameOf(note));
    if (long.length) alert.textContent = t().tooLong(long.join(", "));
    else if (open?.id === id && nameBefore === before) nameBefore = name;
  } catch (error) {
    // The offer stays for those that are left.
    alert.textContent = problem(error, language);
  }
  renewing = false;
  update();
  if (open?.id === id) focusText();
}

/** The notes to which the open one links, and those that link to it. */
function showLinks() {
  const { to, from } = open && !trash ? links(open, notes.values()) : { to: [], from: [] };
  const texts = t();
  /** @param {string} name
   * @param {(HTMLElement)[]} buttons */
  const group = (name, buttons) =>
    buttons.length > 0 &&
    el(
      "div",
      { className: "row", role: "group", "aria-label": name },
      el("span", { className: "muted" }, name),
      ...buttons,
    );
  /** @param {Note} note */
  const goTo = (note) => () => {
    show(notes.get(note.id));
    focusText();
  };
  const button = (/** @type {string} */ name, /** @type {() => void} */ onclick) =>
    el("button", { type: "button", className: "quiet link", onclick }, name);
  const old = outdated();
  linked.replaceChildren(
    ...[
      old.length > 0 &&
        el(
          "div",
          { className: "row" },
          el("button", { type: "button", onclick: renew }, texts.renew(nameBefore, old.length)),
        ),
      group(
        texts.linksTo,
        to.map(({ name, note }) =>
          note
            ? button(nameOf(note), goTo(note))
            : button(texts.writeLinked(name), () =>
                write({ title: name, text: "", tags: [], folder: open?.folder }),
              ),
        ),
      ),
      group(
        texts.linkedFrom,
        from.slice(0, 50).map((note) => button(nameOf(note) || texts.untitled, goTo(note))),
      ),
    ].filter((one) => one !== false),
  );
  linked.hidden = !linked.children.length;
}

function toggleReading() {
  reading = !reading;
  update();
}

const focusText = () => (reading ? page : text).focus();

/** What the page shows now, so that it is not drawn again for nothing. */
let drawn = "";
/** @type {string | undefined} */
let drawnNote;

function showPage() {
  page.hidden = !reading;
  text.hidden = reading;
  page.ariaLabel = t().text;
  const now = JSON.stringify([reading, trash, open?.id, reading && text.value]);
  if (now === drawn) return;
  drawn = now;
  const top = drawnNote === open?.id ? page.scrollTop : 0;
  drawnNote = open?.id;
  const active = page.contains(document.activeElement) ? document.activeElement : null;
  const index = active?.getAttribute("data-index");
  page.replaceChildren(...(reading ? drawPage(text.value, { locked: trash, link: drawLink }) : []));
  page.scrollTop = top;
  /** @type {HTMLElement | null | undefined} */
  const again = index ? page.querySelector(`[data-index="${index}"]`) : undefined;
  again?.focus({ preventScroll: true });
}

/** @param {string} name */
function drawLink(name) {
  const words = name.trim();
  if (trash) return words;
  return el("button", { type: "button", className: "inline", onclick: () => follow(words) }, words);
}

/** Opens the note of that name, or begins it.
 * @param {string} name */
function follow(name) {
  if (!open || !name) return;
  const note = links(open, notes.values()).to.find((one) => fold(one.name) === fold(name))?.note;
  if (!note) return write({ title: name, text: "", tags: [], folder: open.folder });
  show(notes.get(note.id));
  page.focus();
}

/** @param {Version & { folder?: string }} [from] Of which the new one is a copy. */
function write(from) {
  reading = false;
  if (trash) go(false);
  search.value = "";
  further.reset();
  const inside = from ? from.folder : folder === NOWHERE ? "" : folder;
  const copied = from && { title: from.title, text: from.text, tags: from.tags };
  // Not kept before something is written.
  show({ ...newNote(), ...copied, ...(inside && { folder: inside }) });
  title.focus();
}

/** The last version of each note, as far as one was kept since the start.
 * @type {Map<string, string>} */
const lastVersions = new Map();
let looking = false;

/** Keeps the present state of the open note as an older version.
 * @param {boolean} [trim] */
function keepVersion(trim = true) {
  if (!open || !notes.has(open.id)) return;
  const { id, title, text, tags, changed } = open;
  const version = { title, text, tags };
  const same = JSON.stringify(version);
  if (lastVersions.get(id) === same) {
    open = { ...open, kept: Date.now() };
    return;
  }
  lastVersions.set(id, same);
  const { note, gone } = putAway(open, Date.now(), trim);
  const old = gone.map((written) => versionKey(id, written));
  saver.copyFirst(NOTE + id, versionKey(id, changed), version, old);
  open = note;
}

function edit() {
  if (!open || trash) return;
  if (isWorthKeeping(open, text.value)) keepVersion();
  open = {
    ...open,
    title: title.value,
    text: text.value,
    tags: readTags(tags.value),
    changed: Date.now(),
  };
  keep(open);
}

/** @param {Note} note */
function keep(note) {
  expecting.delete(NOTE + note.id);
  notes.set(note.id, note);
  saver.save(NOTE + note.id, note);
  update();
}

function togglePin() {
  if (!open) return;
  open = { ...open, pinned: !open.pinned };
  keep(open);
}

function toggleTemplate() {
  if (!open) return;
  open = { ...open, template: !open.template };
  keep(open);
}

function toggleVersions() {
  versions.hidden = !versions.hidden;
  update();
}

/** Shows an older version, and brings it back if the user wants.
 * @param {string} id
 * @param {number} written */
async function lookAt(id, written) {
  if (looking) return;
  looking = true;
  try {
    await compare(id, written);
  } finally {
    looking = false;
  }
}

/** @param {string} id
 * @param {number} written */
async function compare(id, written) {
  const key = versionKey(id, written);
  /** @type {Version | undefined} */
  let version;
  try {
    version = /** @type {Version | undefined} */ (
      saver.waiting(key) ?? (await qne.storage.get(key))
    );
  } catch {
    // Said below, like one that is not there.
  }
  if (open?.id !== id) return;
  if (!version) {
    alert.textContent = t().versionFailed;
    return;
  }
  const texts = { title: sayWhen(written), cancel: t().cancel, confirm: t().bringBack };
  const answer = confirmed(texts, compared(version, open));
  document.querySelector("dialog :is(ins, del)")?.scrollIntoView({ block: "nearest" });
  if (!(await answer) || open?.id !== id) return;
  keepVersion(false);
  open = { ...open, ...version, changed: Date.now() };
  keep(open);
  show(open);
  focusText();
}

/** The older version, with what would go away and what would come back.
 * @param {Version} version
 * @param {Version} now */
function compared(version, now) {
  const texts = t();
  const fields = (/** @type {Version} */ one) => [
    one.title,
    one.text,
    one.tags.map((tag) => `#${tag}`).join(" "),
  ];
  const before = fields(now);
  const after = fields(version);
  const same = after.every((field, index) => field === before[index]);
  /** @type {import("./differences.js").Piece[]} */
  const pieces = [];
  for (const [index, field] of after.entries()) {
    const present = before[index] ?? "";
    // Tags are only worth a line if they would change.
    if (!(field || present) || (index === 2 && field === present)) continue;
    if (pieces.length) pieces.push(["both", "\n\n"]);
    pieces.push(...differences(present, field));
  }
  const names = /** @type {const} */ ({ both: "span", before: "del", after: "ins" });
  const shown = el("p", {}, ...pieces.map(([side, piece]) => el(names[side], {}, piece)));
  const marks = el("input", {
    type: "checkbox",
    checked: true,
    onchange: () => shown.classList.toggle("plain", !marks.checked),
  });
  return el(
    "div",
    { className: "compared" },
    same
      ? el("p", { className: "muted" }, texts.noDifference)
      : el("label", { className: "row" }, marks, texts.showDifferences),
    shown,
  );
}

/** @param {number} at */
const sayWhen = (at) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(at);

function toggleTrash() {
  if (!open) return;
  const said = t()[trash ? "restored" : "removed"];
  // A new one that nothing was written into was never kept.
  if (notes.has(open.id)) keep({ ...open, deleted: trash ? null : Date.now() });
  else expecting.delete(NOTE + open.id);
  leave(said);
}

/** Back to the list, because what was open is no longer in it.
 * @param {string} said */
function leave(said) {
  show(undefined);
  count.textContent = said;
  heading.focus();
}

/** Forgets a version or a photo that could not be stored.
 * @param {string} copy */
function dropped(copy) {
  if (copy.startsWith(PHOTO)) return photos.dropped(copy);
  const [, id = "", written] = copy.split(":");
  const note = notes.get(id);
  if (!note) return;
  const versions = note.versions?.filter((at) => at !== Number(written));
  lastVersions.delete(id);
  if (open?.id === id) open = { ...open, versions };
  notes.set(id, { ...note, versions });
  saver.save(NOTE + id, { ...note, versions });
  update();
}

/** Deletes versions and photos that no note names, because the module was closed at that moment.
 * @param {Note[]} gone */
async function sweep(gone) {
  try {
    for (const { id } of gone) {
      const left = [];
      for (const prefix of [versionKey(id, 0).slice(0, -1), `${PHOTO}${id}:`]) {
        for await (const [key] of qne.storage.entries(prefix)) left.push(key);
      }
      if (left.length) await saver.remove(left);
    }
  } catch {
    // Everything that the notes name is deleted without this.
  }
}

/** @param {Note[]} gone */
function discard(gone) {
  for (const { id } of gone) notes.delete(id);
  // The note last: without it nobody could find what is left.
  saver.remove([
    ...gone.flatMap(({ id, versions = [] }) => versions.map((at) => versionKey(id, at))),
    ...gone.flatMap(({ id, photos = [] }) => photos.map((one) => photoKey(NOTE + id, one.id))),
    ...gone.map(({ id }) => NOTE + id),
  ]);
  sweep(gone);
  leave(t().deleted);
}

async function removeOne() {
  const note = open;
  if (note && (await confirm(t().askOne))) discard([note]);
}

async function removeAll() {
  const all = find(notes.values(), { trash: true });
  if (await confirm(t().askAll(all.length))) discard(all);
}

/** @param {string} meaning */
const confirm = (meaning) =>
  ask({ title: t().askTitle, meaning, cancel: t().cancel, confirm: t().forever });

function searchFor() {
  further.reset();
  showList();
}

function showList() {
  const texts = t();
  const found = find(notes.values(), {
    query: search.value,
    trash,
    folder: trash ? "" : folder,
    folders,
  });
  const date = new Intl.DateTimeFormat(language, { dateStyle: "medium" });
  const none = search.value
    ? texts.nothing
    : trash
      ? texts.trashEmpty
      : folder
        ? texts.folderEmpty
        : texts.empty;
  count.textContent = !loaded ? "" : found.length ? texts.count(found.length) : none;
  const focused = document.activeElement?.getAttribute("data-id");
  list.replaceChildren(
    ...found.slice(0, further.limit()).map((note) =>
      el(
        "li",
        {},
        el(
          "button",
          {
            type: "button",
            className: "note",
            "data-id": note.id,
            "aria-current": note.id === open?.id ? "true" : undefined,
            onclick: () => {
              show(note);
              if (trash) title.focus();
              else focusText();
            },
          },
          el("span", { className: "name" }, nameOf(note) || texts.untitled),
          el(
            "span",
            { className: "muted" },
            [
              note.pinned && texts.pinned,
              note.template && texts.template,
              date.format(note.changed),
              ...note.tags.map((tag) => `#${tag}`),
            ]
              .filter(Boolean)
              .join(", "),
          ),
        ),
      ),
    ),
  );
  if (focused) {
    const again = list.querySelector(`[data-id="${CSS.escape(focused)}"]`);
    /** @type {HTMLElement | null} */ (again)?.focus();
  }
  further.button.hidden = found.length <= further.limit();
  emptyTrash.hidden = !trash || ![...notes.values()].some((note) => note.deleted);
}

function update() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = trash ? texts.trash : texts.title;
  create.textContent = texts.create;
  create.hidden = !loaded;
  search.placeholder = texts.search;
  search.ariaLabel = texts.search;
  list.ariaLabel = heading.textContent;
  toTrash.textContent = trash ? texts.back : texts.trash;
  emptyTrash.textContent = texts.emptyTrash;
  title.placeholder = texts.noteTitle;
  title.ariaLabel = texts.noteTitle;
  text.ariaLabel = texts.text;
  text.placeholder = trash ? "" : texts.linkHint;
  tagsLabel.textContent = texts.tags;
  pin.textContent = open?.pinned ? texts.unpin : texts.pin;
  pin.hidden = trash;
  box.textContent = texts.box;
  box.hidden = trash || reading;
  read.textContent = reading ? (trash ? texts.asWritten : texts.writing) : texts.reading;
  template.textContent = open?.template ? texts.noTemplate : texts.makeTemplate;
  template.hidden = trash;
  copy.textContent = texts.copy;
  copy.hidden = trash || !open?.template;
  const written = open?.versions ?? [];
  older.textContent = texts.versions(written.length);
  older.hidden = trash || !written.length;
  older.ariaExpanded = String(!versions.hidden);
  if (!versions.hidden) {
    versions.replaceChildren(
      ...written.toReversed().map((at) => {
        const id = open?.id ?? "";
        const onclick = () => lookAt(id, at);
        return el(
          "li",
          {},
          el("button", { type: "button", className: "quiet", onclick }, sayWhen(at)),
        );
      }),
    );
  }
  further.button.textContent = texts.more;
  remove.textContent = trash ? texts.restore : texts.remove;
  forever.textContent = texts.forever;
  forever.hidden = !trash;
  retry.textContent = texts.retry;
  choose.textContent = texts.choose;
  choose.hidden = Boolean(open) || trash || failed;
  editor.hidden = !open;
  showFolders();
  showBoxes();
  showPage();
  showPhotos();
  showLinks();
  showList();
}

// Whoever closes the module clicks beside it first.
addEventListener("blur", () => saver.hurry());
qne.onContext((context) => {
  ({ language } = context);
  update();
});
update();
try {
  folders = await loadFolders(qne.storage);
  notes = await loadNotes(qne.storage);
  loaded = true;
} catch {
  // Writing now could hide what is there.
  failed = true;
  alert.textContent = t().loadFailed;
}
update();
