import {
  BOARD,
  CARD,
  cardsOf,
  KINDS,
  LONGEST_TEXT,
  MOST_CARDS,
  moved,
  newBoard,
  PHOTO,
  SIZES,
  TONES,
} from "./board.js";
import { ask, askText, confirmed, el, problem, turns } from "./parts.js";
import { shrink } from "./photo.js";
import { TEXTS } from "./texts.js";

/** @typedef {import("./board.js").Board} Board */
/** @typedef {import("./board.js").Card} Card */
/** @typedef {import("./board.js").Kind} Kind */

/** The id of the board that was open last. */
const LAST = "last";
/** How far the mouse goes before a card is dragged. */
const BEGIN = 6;

let { language } = await qne.ready;
/** @type {Map<string, Board>} */
const boards = new Map();
/** @type {Map<string, Card>} */
const cards = new Map();
/** By the ids of their cards.
 * @type {Map<string, string>} */
const photos = new Map();
/** @type {string | undefined} */
let open;
let arranging = false;
let loaded = false;
let failed = false;
/** What brings back the card that was deleted last.
 * @type {Record<string, unknown> | undefined} */
let before;

const t = () => TEXTS[language];

const heading = el("h1", { tabIndex: -1 });
const choice = el("select", {
  onchange: () => {
    open = choice.value;
    forget();
    show();
    // Only a convenience, so nothing is said if it fails.
    qne.storage.set(LAST, open).catch(() => {});
  },
});
const arrange = el("button", { type: "button", onclick: toggle });
const create = el("button", { type: "button", onclick: addBoard });
const rename = el("button", { type: "button", className: "quiet", onclick: renameBoard });
const discard = el("button", { type: "button", className: "quiet", onclick: removeBoard });
const adding = el("span", { className: "muted" });
const add = KINDS.map((kind) => el("button", { type: "button", onclick: () => addCard(kind) }));
const hint = el("p", { className: "muted" });
const said = el("p", { role: "status", className: "grow" });
const undo = el("button", { type: "button", hidden: true, onclick: takeBack });
const alert = el("p", { role: "alert" });
const nothing = el("p", { className: "muted" });
const list = el("ul", { className: "board" });
const tools = el(
  "div",
  { className: "tools" },
  el("div", { className: "row" }, adding, ...add),
  hint,
  el("div", { className: "row" }, create, rename, discard),
);
document.body.append(
  el(
    "main",
    {},
    el("div", { className: "row" }, heading, el("span", { className: "grow" }), choice, arrange),
    tools,
    alert,
    el("div", { className: "row" }, said, undo),
    nothing,
    list,
  ),
);

/** Changes what is known as the storage was changed. `undefined` removes something.
 * @param {Record<string, unknown>} changes */
function apply(changes) {
  for (const [key, value] of Object.entries(changes)) {
    for (const [prefix, map] of /** @type {const} */ ([
      [BOARD, boards],
      [CARD, cards],
      [PHOTO, photos],
    ])) {
      if (!key.startsWith(prefix)) continue;
      const id = key.slice(prefix.length);
      if (value === undefined) map.delete(id);
      else map.set(id, /** @type {never} */ (value));
    }
  }
}

const inTurn = turns();

/** Stores first, and shows it afterwards: what is on the page is what is kept.
 * @param {() => Record<string, unknown> | undefined} make Looks at the state when it is its turn.
 *   Nothing, if there is no longer anything to change.
 * @param {string} [message]
 * @returns {Promise<boolean>} */
function change(make, message = "") {
  return inTurn(async () => {
    alert.textContent = "";
    const changes = make();
    if (!changes) return false;
    try {
      await qne.storage.write(/** @type {Record<string, never>} */ (changes));
    } catch (error) {
      alert.textContent = problem(error, language);
      show();
      return false;
    }
    forget();
    apply(changes);
    said.textContent = message;
    show();
    return true;
  });
}

function forget() {
  before = undefined;
  undo.hidden = true;
  said.textContent = "";
}

function toggle() {
  arranging = !arranging;
  forget();
  show();
}

const here = () => (open ? boards.get(open) : undefined);

/** @param {string} title
 * @param {string} value */
const askName = (title, value) =>
  askText({ title, value, maxLength: 100, cancel: t().cancel, confirm: t().save });

async function addBoard() {
  const name = await askName(t().boardName, String(new Date().getFullYear()));
  if (!name) return;
  const board = newBoard(name);
  const added = await change(() => {
    open = board.id;
    arranging = true;
    return { [BOARD + board.id]: board, [LAST]: board.id };
  });
  if (!added) open = [...boards.keys()].at(-1);
  show();
  if (added) add[0]?.focus();
}

async function renameBoard() {
  const board = here();
  const name = board && (await askName(t().boardName, board.name));
  if (!name) return;
  await change(() => {
    const now = boards.get(board.id);
    return now && { [BOARD + board.id]: { ...now, name } };
  });
}

async function removeBoard() {
  const board = here();
  if (!board) return;
  const some = cardsOf(board, cards);
  const agreed = await ask({
    title: t().removeTitle(board.name),
    meaning: t().removeMeaning(some.length),
    cancel: t().cancel,
    confirm: t().remove,
  });
  if (!agreed) return;
  const removed = await change(() => {
    const keys = cardsOf(board, cards).flatMap(({ id }) => [
      CARD + id,
      ...(photos.has(id) ? [PHOTO + id] : []),
    ]);
    return Object.fromEntries([BOARD + board.id, ...keys].map((key) => [key, undefined]));
  });
  if (!removed) return;
  open = [...boards.keys()].at(-1);
  show();
  heading.focus();
}

/** Asks for what is on a card.
 * @param {Card} card
 * @param {string} title
 * @param {(card: Card, photo: string | undefined) => Promise<boolean>} keep Whether it was stored. */
async function askCard(card, title, keep) {
  const texts = t();
  const { kind } = card;
  /** @param {string} name
   * @param {HTMLElement} field */
  const labelled = (name, field) => el("label", {}, el("span", {}, name), field);
  /** @param {readonly string[]} values
   * @param {Record<string, string>} names
   * @param {string} value */
  const select = (values, names, value) => {
    const field = el(
      "select",
      {},
      ...values.map((one) => el("option", { value: one }, names[one])),
    );
    field.value = value;
    return field;
  };
  const text = el("textarea", { maxLength: LONGEST_TEXT, value: card.text, rows: 4 });
  const by = el("input", { type: "text", maxLength: 100, value: card.by });
  const size = select(SIZES, texts.sizes, card.size);
  const tone = select(TONES, texts.tones, card.tone);
  const wrong = el("p", { role: "alert" });
  const waiting = el("p", { role: "status" });
  const preview = el("img", { alt: "", className: "preview", hidden: true });
  const meaning = el("p", { className: "muted", id: "photo-meaning" }, texts.photoMeaning);
  /** @param {string | undefined} address */
  const look = (address) => {
    preview.hidden = !address;
    if (address) preview.src = address;
  };
  let photo = Promise.resolve(photos.get(card.id));
  let broken = false;
  look(photos.get(card.id));
  const file = el("input", {
    type: "file",
    accept: "image/*",
    "aria-describedby": "photo-meaning",
    onchange: async () => {
      const [chosen] = file.files ?? [];
      if (!chosen) return;
      const last = photo;
      wrong.textContent = "";
      const made = shrink(chosen);
      // Without a new one, the one before stays.
      const mine = made.then((address) => address ?? last);
      photo = mine;
      const good = await made;
      if (photo !== mine) return; // Another file was chosen meanwhile.
      broken = !good;
      if (broken) wrong.textContent = texts.photoFailed;
      look(await mine);
    },
  });
  const content = el(
    "div",
    { className: "card-fields" },
    kind === "photo" && labelled(texts.photo, file),
    kind === "photo" && meaning,
    kind === "photo" && preview,
    labelled(texts.words[kind], text),
    kind === "quote" && labelled(texts.by, by),
    labelled(texts.size, size),
    kind !== "photo" && labelled(texts.tone, tone),
    waiting,
    wrong,
  );
  const attempt = async () => {
    broken = false;
    waiting.textContent = kind === "photo" ? texts.preparing : "";
    let address;
    for (let seen; seen !== photo; ) {
      seen = photo;
      address = await seen;
    }
    await undefined; // So that a file that cannot be used was noticed.
    waiting.textContent = "";
    if (broken || !content.isConnected) return false;
    const missing =
      kind === "photo" ? !address && texts.needsPhoto : !text.value.trim() && texts.needsText;
    wrong.textContent = missing || "";
    if (missing) return false;
    const written = {
      ...card,
      text: text.value.trim(),
      by: by.value.trim(),
      size: /** @type {Card["size"]} */ (size.value),
      tone: /** @type {Card["tone"]} */ (tone.value),
    };
    if (await keep(written, kind === "photo" ? address : undefined)) return true;
    wrong.textContent = alert.textContent;
    return !wrong.textContent; // There is nothing to change any more.
  };
  const answer = confirmed({ title, cancel: texts.cancel, confirm: texts.save }, content, attempt);
  (kind === "photo" ? file : text).focus();
  return answer;
}

/** @param {Kind} kind */
async function addCard(kind) {
  const board = here();
  if (!board) return;
  if (cardsOf(board, cards).length >= MOST_CARDS) {
    alert.textContent = t().full;
    return;
  }
  /** @type {Card} */
  const card = {
    id: crypto.randomUUID(),
    board: board.id,
    kind,
    text: "",
    by: "",
    done: false,
    size: kind === "photo" ? "medium" : "small",
    tone: "plain",
    created: Date.now(),
  };
  const added = await askCard(card, t().newCard[kind], (written, photo) =>
    change(() => {
      const now = boards.get(board.id);
      if (!now) return;
      const ids = cardsOf(now, cards).map(({ id }) => id);
      return {
        [BOARD + now.id]: { ...now, cards: [...ids, card.id] },
        [CARD + card.id]: written,
        ...(photo && { [PHOTO + card.id]: photo }),
      };
    }),
  );
  if (added) focusOn(card.id, "edit");
}

/** @param {string} id */
async function editCard(id) {
  const card = cards.get(id);
  if (!card) return;
  const changed = await askCard(card, t().change, (written, photo) =>
    change(() => {
      const now = cards.get(id);
      if (!now) return;
      const renewed = photo && photo !== photos.get(id);
      return {
        [CARD + id]: { ...written, done: now.done },
        ...(renewed && { [PHOTO + id]: photo }),
      };
    }),
  );
  if (changed) focusOn(id, "edit");
}

/** @param {string} id */
async function removeCard(id) {
  /** @type {Record<string, unknown>} */
  let kept = {};
  const removed = await change(() => {
    const board = here();
    const card = cards.get(id);
    if (!board || !card) return;
    const photo = photos.get(id);
    kept = {
      [BOARD + board.id]: board,
      [CARD + id]: card,
      ...(photo && { [PHOTO + id]: photo }),
    };
    return {
      [BOARD + board.id]: { ...board, cards: board.cards.filter((one) => one !== id) },
      [CARD + id]: undefined,
      ...(photo && { [PHOTO + id]: undefined }),
    };
  }, t().removed);
  if (!removed) return;
  before = kept;
  undo.hidden = false;
  undo.focus();
}

async function takeBack() {
  const changes = before;
  if (changes) await change(() => changes, t().undone);
  heading.focus();
}

/** @param {string} id
 * @param {(ids: string[]) => number} place Where it goes, among the ids of all. */
async function move(id, place) {
  let message = "";
  const went = await change(() => {
    const board = here();
    if (!board) return;
    const ids = cardsOf(board, cards).map((card) => card.id);
    const to = place(ids);
    if (!ids.includes(id) || to < 0 || to >= ids.length || ids[to] === id) return;
    message = t().moved(to + 1, ids.length);
    return { [BOARD + board.id]: { ...board, cards: moved(ids, id, to) } };
  });
  if (went) said.textContent = message;
}

/** @param {string} id
 * @param {boolean} done */
const mark = (id, done) =>
  change(() => {
    const card = cards.get(id);
    return card && { [CARD + id]: { ...card, done } };
  });

/** @param {string} id */
const placeOf = (id) => list.querySelector(`[data-id="${CSS.escape(id)}"]`);

/** @param {string} id
 * @param {string} control */
function focusOn(id, control) {
  /** @type {HTMLElement | null | undefined} */ (
    placeOf(id)?.querySelector(`[data-control="${control}"]`)
  )?.focus();
}

/** Lets the mouse drag a card. A finger scrolls the page, and has the arrows.
 * @param {HTMLElement} item
 * @param {string} id */
function draggable(item, id) {
  /** @type {{ x: number, y: number, begun: boolean } | undefined} */
  let held;
  /** @type {Element | undefined} */
  let over;
  // On the page, because a quick mouse has left the card before the first of them.
  const events = { pointermove: follow, pointerup: drop, pointercancel: end };
  const names = /** @type {(keyof typeof events)[]} */ (Object.keys(events));
  function end() {
    for (const name of names) document.removeEventListener(name, events[name]);
    over?.classList.remove("over");
    item.classList.remove("held");
    item.style.transform = "";
    held = over = undefined;
  }
  /** @param {PointerEvent} event */
  function follow({ clientX, clientY, buttons, pointerId }) {
    if (!held) return;
    if (!(buttons & 1)) return end(); // Released where the page could not see it.
    const [x, y] = [clientX - held.x, clientY - held.y];
    if (!held.begun) {
      if (Math.hypot(x, y) < BEGIN) return;
      held.begun = true;
      // Not before, or a click would no longer reach the box of a goal.
      item.setPointerCapture(pointerId);
      item.classList.add("held");
    }
    item.style.transform = `translate(${x}px, ${y}px)`;
    over?.classList.remove("over");
    over =
      document
        .elementsFromPoint(clientX, clientY)
        .map((one) => one.closest(".card"))
        .find((one) => one && one !== item && list.contains(one)) ?? undefined;
    over?.classList.add("over");
  }
  function drop() {
    const other = held?.begun ? over?.getAttribute("data-id") : undefined;
    end();
    if (other) move(id, (ids) => ids.indexOf(other));
  }
  item.addEventListener("pointerdown", (event) => {
    const { target, button, pointerType, clientX: x, clientY: y } = event;
    if (button || pointerType === "touch" || !(target instanceof Element)) return;
    if (target.closest("button, input")) return;
    held = { x, y, begun: false };
    for (const name of names) document.addEventListener(name, events[name]);
  });
  item.addEventListener("lostpointercapture", end);
}

/** @param {Card} card
 * @param {number} index
 * @param {number} all */
function draw(card, index, all) {
  const texts = t();
  const { id, kind, text, by, done } = card;
  const name = text.split("\n", 1)[0]?.slice(0, 80) || texts.photoWithoutWords;
  const words = el("p", { className: "words" }, text);
  /** @type {HTMLElement[]} */
  let inside = [words];
  if (kind === "quote") {
    inside = [el("blockquote", {}, words), ...(by ? [el("p", { className: "by" }, by)] : [])];
  }
  if (kind === "goal") {
    const box = el("input", {
      type: "checkbox",
      checked: done,
      "data-control": "done",
      onchange: () => mark(id, box.checked),
    });
    inside = [el("label", { className: done ? "done" : "" }, box, words)];
  }
  if (kind === "photo") {
    const photo = el("img", {
      src: photos.get(id) ?? "",
      draggable: false, // The browser would drag the picture alone.
      alt: text ? "" : texts.photoWithoutWords,
    });
    inside = [photo, ...(text ? [words] : [])];
  }
  /** @param {string} control
   * @param {string} label
   * @param {string} sign
   * @param {() => void} onclick
   * @param {boolean} [off] Not `disabled`, because that would take the focus away. */
  const button = (control, label, sign, onclick, off = false) =>
    el(
      "button",
      {
        type: "button",
        className: "quiet",
        "data-control": control,
        ariaLabel: `${label}: ${name}`,
        title: label,
        "aria-disabled": off ? "true" : undefined,
        onclick: () => off || onclick(),
      },
      sign,
    );
  const item = el(
    "li",
    {
      className: `card ${kind} ${card.size} tone-${kind === "photo" ? "plain" : card.tone}`,
      "data-id": id,
    },
    ...inside,
    arranging &&
      el(
        "div",
        { className: "row controls" },
        button("earlier", texts.earlier, "‹", () => move(id, (ids) => ids.indexOf(id) - 1), !index),
        button(
          "later",
          texts.later,
          "›",
          () => move(id, (ids) => ids.indexOf(id) + 1),
          index === all - 1,
        ),
        button("edit", texts.edit, texts.edit, () => editCard(id)),
        button("remove", texts.remove, texts.remove, () => removeCard(id)),
      ),
  );
  if (arranging) draggable(item, id);
  return item;
}

function show() {
  const texts = t();
  const board = here();
  document.documentElement.lang = language;
  heading.textContent = texts.title;
  choice.ariaLabel = texts.board;
  choice.replaceChildren(
    ...[...boards.values()]
      .sort((a, b) => a.name.localeCompare(b.name, language, { numeric: true }))
      .map(({ id, name }) => el("option", { value: id }, name)),
  );
  choice.value = board?.id ?? "";
  choice.hidden = !board;
  arrange.hidden = !board;
  arrange.textContent = arranging ? texts.finish : texts.arrange;
  create.textContent = texts.newBoard;
  create.className = board ? "quiet" : "primary";
  rename.textContent = texts.rename;
  discard.textContent = texts.removeBoard;
  adding.textContent = texts.add;
  for (const [index, kind] of KINDS.entries()) {
    const button = add[index];
    if (button) button.textContent = texts.kinds[kind];
  }
  undo.textContent = texts.undo;
  for (const one of [adding, ...add, rename, discard]) one.hidden = !board;
  const some = board ? cardsOf(board, cards) : [];
  hint.textContent = texts.drag;
  hint.hidden = some.length < 2;
  tools.hidden = !loaded || (Boolean(board) && !arranging);
  nothing.textContent = loaded ? (board ? texts.noCards : texts.empty) : texts.loading;
  nothing.hidden = failed || some.length > 0;

  const active = document.activeElement;
  const [id, control] = [
    active?.closest(".card")?.getAttribute("data-id"),
    active?.getAttribute("data-control"),
  ];
  list.replaceChildren(...some.map((card, index) => draw(card, index, some.length)));
  if (id && control) focusOn(id, control);
}

qne.onContext((context) => {
  if (context.language === language) return;
  ({ language } = context);
  forget();
  show();
});
show();
try {
  /** @type {Record<string, unknown>} */
  const stored = {};
  for await (const [key, value] of qne.storage.entries()) stored[key] = value;
  apply(stored);
  const last = stored[LAST];
  open = typeof last === "string" && boards.has(last) ? last : [...boards.keys()].at(-1);
  loaded = true;
} catch {
  // Writing now could hide what is there.
  failed = true;
  alert.textContent = t().loadFailed;
}
show();
