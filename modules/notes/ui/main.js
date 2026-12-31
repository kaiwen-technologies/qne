import { ask, el, lengthen, problem } from "./parts.js";
import { Saver } from "./saver.js";
import {
  find,
  isWorthKeeping,
  loadNotes,
  NOTE,
  nameOf,
  newNote,
  putAway,
  readTags,
  versionKey,
} from "./store.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./store.js").Note} Note */
/** @typedef {import("./store.js").Version} Version */

/** What fits into one call to Qne, unless it is full of quotation marks. */
const LONGEST = 50_000;

let { language } = await qne.ready;
/** @type {Map<string, Note>} */
let notes = new Map();
/** @type {Note | undefined} */
let open;
let trash = false;
let failed = false;
let loaded = false;

const t = () => TEXTS[language];

const heading = el("h1", { tabIndex: -1 });
const search = el("input", { type: "search", oninput: searchFor });
const create = el("button", { type: "button", className: "primary", onclick: () => write() });
const toTrash = el("button", { type: "button", className: "quiet", onclick: () => go(!trash) });
const emptyTrash = el("button", { type: "button", onclick: removeAll });
const list = el("ul");
const further = lengthen(list, showList);
const count = el("p", { role: "status", className: "muted" });

const title = el("input", { type: "text", id: "title", maxLength: 200, oninput: edit });
const text = el("textarea", { id: "text", maxLength: LONGEST, oninput: edit });
const tags = el("input", { type: "text", id: "tags", maxLength: 500, oninput: edit });
const tagsLabel = el("label", { htmlFor: "tags", className: "muted" });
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
  tagsLabel,
  tags,
  el("div", { className: "row" }, copy, pin, template, older, remove, forever),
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
  open = note;
  versions.hidden = true;
  title.value = note?.title ?? "";
  text.value = note?.text ?? "";
  tags.value = note?.tags.join(", ") ?? "";
  // What is in the trash is only looked at.
  for (const field of [title, text, tags]) field.readOnly = trash;
  update();
}

/** @param {Note} [from] The one of which the new one is a copy. */
function write(from) {
  if (trash) go(false);
  search.value = "";
  further.reset();
  const copied = from && { title: from.title, text: from.text, tags: from.tags };
  // Not kept before something is written.
  show({ ...newNote(), ...copied });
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
  const agreed = await ask({
    title: sayWhen(written),
    meaning: [version.title, version.text].filter(Boolean).join("\n\n"),
    cancel: t().cancel,
    confirm: t().bringBack,
  });
  if (!agreed || open?.id !== id) return;
  keepVersion(false);
  open = { ...open, ...version, changed: Date.now() };
  keep(open);
  show(open);
  text.focus();
}

/** @param {number} at */
const sayWhen = (at) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(at);

function toggleTrash() {
  if (!open) return;
  const said = t()[trash ? "restored" : "removed"];
  // A new one that nothing was written into was never kept.
  if (notes.has(open.id)) keep({ ...open, deleted: trash ? null : Date.now() });
  leave(said);
}

/** Back to the list, because what was open is no longer in it.
 * @param {string} said */
function leave(said) {
  show(undefined);
  count.textContent = said;
  heading.focus();
}

/** Forgets a version that could not be stored.
 * @param {string} copy */
function dropped(copy) {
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

/** Deletes versions that no note names, because the module was closed at that moment.
 * @param {Note[]} gone */
async function sweep(gone) {
  try {
    for (const { id } of gone) {
      const left = [];
      for await (const [key] of qne.storage.entries(versionKey(id, 0).slice(0, -1))) left.push(key);
      if (left.length) await saver.remove(left);
    }
  } catch {
    // Everything that the notes name is deleted without this.
  }
}

/** @param {Note[]} gone */
function discard(gone) {
  for (const { id } of gone) notes.delete(id);
  // The versions first: without its note nobody could find one that is left.
  saver.remove([
    ...gone.flatMap(({ id, versions = [] }) => versions.map((at) => versionKey(id, at))),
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
  const found = find(notes.values(), { query: search.value, trash });
  const date = new Intl.DateTimeFormat(language, { dateStyle: "medium" });
  const none = search.value ? texts.nothing : trash ? texts.trashEmpty : texts.empty;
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
              (trash ? title : text).focus();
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
  tagsLabel.textContent = texts.tags;
  pin.textContent = open?.pinned ? texts.unpin : texts.pin;
  pin.hidden = trash;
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
  notes = await loadNotes(qne.storage);
  loaded = true;
} catch {
  // Writing now could hide what is there.
  failed = true;
  alert.textContent = t().loadFailed;
}
update();
