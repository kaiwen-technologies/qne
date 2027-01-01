import { compared } from "./compared.js";
import { ask, confirmed, el, lengthen, problem, turns } from "./parts.js";
import { fieldsOf, fill, LONGEST, MOST_FIELDS, PROMPT, versionKey, written } from "./prompts.js";
import { finder, readTags, same } from "./text.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./prompts.js").Prompt} Prompt */
/** @typedef {import("./prompts.js").Words} Words */

let { language } = await qne.ready;
/** By their ids.
 * @type {Map<string, Prompt>} */
const prompts = new Map();
/** What was written into the fields since the start, by the prompt and the field.
 * @type {Map<string, Map<string, string>>} */
const filled = new Map();
/** @type {string | undefined} */
let open;
let loaded = false;

const t = () => TEXTS[language];
const inTurn = turns();

const heading = el("h1", { tabIndex: -1, className: "grow" });
const addButton = el("button", { type: "button", className: "primary", onclick: () => edit() });
const alert = el("p", { role: "alert" });
const search = el("input", {
  type: "search",
  oninput: () => {
    further.reset();
    showList();
  },
});
const searchName = el("span", { className: "label" });
const tag = el("select", {
  onchange: () => {
    further.reset();
    showList();
  },
});
const tagName = el("span", { className: "label" });
const count = el("p", { role: "status", className: "muted" });
const list = el("ul", { className: "prompts" });
const further = lengthen(list, showList);
const library = el(
  "section",
  { className: "library" },
  el(
    "div",
    { className: "row find" },
    el("label", { className: "grow" }, searchName, search),
    el("label", { className: "by-tag" }, tagName, tag),
  ),
  count,
  list,
  further.button,
);
const detail = el("section", { className: "detail" });
const page = el("main", {}, el("div", { className: "row" }, heading, addButton), alert);
const columns = el("div", { className: "columns", hidden: true }, library, detail);
page.append(columns);
document.body.append(page);

/** Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown>[]} make Looks at the state when it is its turn. One call
 *   after the other.
 * @param {HTMLElement} [place] Where a problem is shown. */
function change(make, place = alert) {
  return inTurn(async () => {
    alert.textContent = place.textContent = "";
    for (const changes of make()) {
      try {
        await qne.storage.write(changes);
      } catch (error) {
        place.textContent = problem(error, language);
        return false;
      }
      for (const [key, value] of Object.entries(changes)) {
        if (!key.startsWith(PROMPT)) continue;
        const id = key.slice(PROMPT.length);
        if (value) prompts.set(id, /** @type {Prompt} */ (value));
        else prompts.delete(id);
      }
    }
    return true;
  });
}

/** @param {string} text
 * @param {string} of Is said to those who only hear it.
 * @param {() => void} act */
const button = (text, of, act) =>
  el(
    "button",
    { type: "button", className: "quiet", ariaLabel: `${text}: ${of}`, onclick: act },
    text,
  );

/** @param {string | undefined} id */
function choose(id) {
  open = id;
  showTags();
  showList();
  showDetail();
}

/** Shows a prompt and begins there. The button that was pressed is drawn again and gone.
 * @param {string} id */
function begin(id) {
  choose(id);
  detail.querySelector("h2")?.focus();
}

/** Writes a new prompt, which can begin as a copy, or changes one.
 * @param {Prompt} [one]
 * @param {Words} [from] */
async function edit(one, from = one) {
  const { add, editTitle, save: confirm, cancel, fields, meaning } = t();
  const title = el("input", { type: "text", maxLength: LONGEST.title, value: from?.title ?? "" });
  const tags = el("input", {
    type: "text",
    maxLength: LONGEST.tags,
    value: from?.tags.join(", ") ?? "",
  });
  const text = el("textarea", {
    rows: 9,
    maxLength: LONGEST.text,
    "aria-describedby": "field-meaning",
    value: from?.text ?? "",
  });
  const wrong = el("p", { role: "alert" });
  const content = el(
    "div",
    { className: "fields" },
    el("label", {}, fields.title, title),
    el("label", {}, fields.text, text),
    el("p", { id: "field-meaning", className: "muted" }, meaning),
    el("label", {}, fields.tags, tags),
    wrong,
  );
  const all = () => JSON.stringify([title.value, tags.value, text.value]);
  const before = all();
  const id = one?.id ?? crypto.randomUUID();
  const attempt = async () => {
    const words = {
      title: title.value.trim(),
      text: text.value.trim(),
      tags: readTags(tags.value),
    };
    const missing = !words.title ? "title" : !words.text ? "text" : undefined;
    if (missing) {
      wrong.textContent = t().wrong[missing];
      (missing === "title" ? title : text).focus();
      return false;
    }
    return change(() => written(prompts.get(id), words, id), wrong);
  };
  for (;;) {
    const answer = confirmed({ title: one ? editTitle : add, cancel, confirm }, content, attempt);
    title.focus();
    if (await answer) return begin(id);
    if (all() === before) break;
    // A long text should not be gone with one key.
    const { throwTitle, throwMeaning, keepWriting, throwAway } = t();
    const texts = { title: throwTitle, meaning: throwMeaning, cancel: keepWriting };
    if (await ask({ ...texts, confirm: throwAway })) break;
  }
  (from && open ? detail.querySelector("h2") : addButton)?.focus();
}

/** @param {Prompt} one */
async function remove({ id, title }) {
  const { removeTitle, removeMeaning, cancel, remove: confirm } = t();
  const texts = { title: removeTitle, meaning: removeMeaning(title), cancel, confirm };
  if (!(await ask(texts))) return;
  const done = await change(() => {
    const { versions = [], changed = 0 } = prompts.get(id) ?? {};
    // The last one is there if a change could be stored only in part.
    const old = [...versions, changed].map((at) => versionKey(id, at));
    return [Object.fromEntries([PROMPT + id, ...old].map((key) => [key, undefined]))];
  });
  if (!done) return;
  filled.delete(id);
  choose(undefined);
  heading.focus();
}

let looking = false;
/** Shows an older version, and brings it back if the user wants.
 * @param {string} id
 * @param {number} at */
async function lookAt(id, at) {
  if (looking) return;
  looking = true;
  try {
    const version = /** @type {Words | undefined} */ (
      await qne.storage.get(versionKey(id, at)).catch(() => undefined)
    );
    const now = prompts.get(id);
    if (open !== id || !now) return;
    alert.textContent = version ? "" : t().versionFailed;
    if (!version) return;
    /** @param {Words} one */
    const fields = (one) => [one.title, one.text, one.tags.map((name) => `#${name}`).join(" ")];
    const { cancel, bringBack: confirm } = t();
    const content = compared(fields(now), fields(version), t());
    const answer = confirmed({ title: sayWhen(at), cancel, confirm }, content);
    content.querySelector("ins, del")?.scrollIntoView({ block: "nearest" });
    if (!(await answer)) return;
    if (await change(() => written(prompts.get(id), version, id))) begin(id);
  } finally {
    looking = false;
  }
}

/** @param {number} at */
const sayWhen = (at) =>
  new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(at);

/* The page */

function showTags() {
  /** @type {Map<string, string>} */
  const names = new Map();
  for (const { tags } of prompts.values())
    for (const name of tags) if (!names.has(same(name))) names.set(same(name), name);
  const { value } = tag;
  tag.replaceChildren(
    el("option", { value: "" }, t().allTags),
    ...[...names]
      .sort(([, a], [, b]) => a.localeCompare(b, language))
      .map(([key, name]) => el("option", { value: key }, name)),
  );
  tag.value = names.has(value) ? value : "";
  /** @type {HTMLElement} */ (tag.parentElement).hidden = !names.size;
}

function showList() {
  const texts = t();
  const isFound = finder(search.value);
  const focused = document.activeElement?.closest("li")?.getAttribute("data-id");
  const { compare } = new Intl.Collator(language, { numeric: true });
  const found = [...prompts.values()]
    .filter(({ tags }) => !tag.value || tags.some((name) => same(name) === tag.value))
    .filter((one) => isFound(one, () => [one.title, one.text, ...one.tags]))
    .sort((a, b) => compare(a.title, b.title) || a.created - b.created);
  count.textContent = prompts.size
    ? found.length
      ? texts.count(found.length)
      : texts.notFound
    : texts.empty;
  list.replaceChildren(
    ...found.slice(0, further.limit()).map(({ id, title, tags }) =>
      el(
        "li",
        { "data-id": id },
        el(
          "button",
          {
            type: "button",
            "aria-current": id === open ? "true" : undefined,
            onclick: () => begin(id),
          },
          el("span", {}, title),
          tags.length > 0 && el("span", { className: "tags" }, tags.join(", ")),
        ),
      ),
    ),
  );
  further.button.hidden = found.length <= further.limit();
  if (focused) entry(focused)?.focus();
}

/** @param {string} id
 * @returns {HTMLElement | null} */
const entry = (id) => list.querySelector(`[data-id="${CSS.escape(id)}"] button`);

function showDetail() {
  const texts = t();
  const one = open === undefined ? undefined : prompts.get(open);
  columns.classList.toggle("open", Boolean(one));
  if (!one) {
    detail.replaceChildren(
      ...(prompts.size ? [el("p", { className: "muted" }, texts.choose)] : []),
    );
    return;
  }
  const { id, title, text, tags, versions } = one;
  const isUnfolded = detail.querySelector(`[data-id="${CSS.escape(id)}"][open]`) !== null;
  const values = filled.get(id) ?? new Map();
  filled.set(id, values);
  const fields = [...fieldsOf(text)];
  const offered = fields.slice(0, MOST_FIELDS);
  const ready = el("textarea", { readOnly: true, rows: 10, "aria-describedby": "copy-hint" });
  const left = el("p", { role: "status", className: "muted" });
  const update = () => {
    ready.value = fill(text, values);
    left.textContent = texts.left(offered.filter(([key]) => !values.get(key)).length);
  };
  update();
  detail.replaceChildren(
    el(
      "button",
      {
        type: "button",
        className: "quiet back",
        onclick: () => {
          choose(undefined);
          (entry(id) ?? heading).focus();
        },
      },
      texts.back,
    ),
    el("h2", { tabIndex: -1 }, title),
    ...(tags.length
      ? [el("p", { className: "muted" }, tags.map((name) => `#${name}`).join(" "))]
      : []),
    ...(offered.length
      ? [
          el(
            "div",
            { className: "fields", role: "group", "aria-label": texts.fill },
            ...offered.map(([key, name]) => {
              const field = el("textarea", {
                rows: 1,
                value: values.get(key) ?? "",
                oninput: () => {
                  values.set(key, field.value);
                  update();
                },
              });
              return el("label", {}, name, field);
            }),
            left,
            fields.length > offered.length &&
              el("p", { className: "muted" }, texts.tooMany(MOST_FIELDS)),
          ),
        ]
      : []),
    el("label", { className: "ready" }, texts.ready, ready),
    el(
      "div",
      { className: "row" },
      el(
        "button",
        {
          type: "button",
          className: "primary",
          onclick: () => {
            // No right to write to the clipboard is asked for: the user copies it.
            ready.focus();
            ready.select();
          },
        },
        texts.select,
      ),
      el("span", { id: "copy-hint", className: "muted" }, texts.hint),
    ),
    el(
      "div",
      { className: "row acts" },
      button(texts.edit, title, () => edit(one)),
      button(texts.copy, title, () => edit(undefined, one)),
      button(texts.remove, title, () => remove(one)),
    ),
    ...(versions.length
      ? [
          el(
            "details",
            { "data-id": id, open: isUnfolded },
            el("summary", {}, texts.versions(versions.length)),
            el(
              "ul",
              {},
              ...versions.toReversed().map((at) => {
                const onclick = () => lookAt(id, at);
                const className = "quiet old";
                return el(
                  "li",
                  {},
                  el("button", { type: "button", className, onclick }, sayWhen(at)),
                );
              }),
            ),
          ),
        ]
      : []),
  );
}

function show() {
  const texts = t();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  addButton.textContent = texts.add;
  searchName.textContent = search.placeholder = texts.search;
  tagName.textContent = texts.tag;
  further.button.textContent = texts.more;
  columns.hidden = addButton.hidden = !loaded;
  if (!loaded) return;
  showTags();
  showList();
  showDetail();
}

qne.onContext((context) => {
  if (language === context.language) return;
  ({ language } = context);
  show();
});

show();
try {
  for await (const [key, value] of qne.storage.entries(PROMPT))
    prompts.set(key.slice(PROMPT.length), /** @type {Prompt} */ (value));
  loaded = true;
  show();
} catch {
  // Writing now could hide what is there.
  alert.textContent = t().loadFailed;
}
