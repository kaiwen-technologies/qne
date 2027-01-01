// What a board and its cards are. Nothing here knows about the page.

/** @typedef {"text" | "quote" | "goal" | "photo"} Kind */
/** @typedef {"small" | "medium" | "large"} Size */
/** @typedef {"plain" | "grey" | "dark" | "blue" | "green" | "purple" | "orange" | "yellow"} Tone */
/**
 * @typedef {object} Board
 * @property {string} id
 * @property {string} name
 * @property {number} created Milliseconds since 1970.
 * @property {string[]} cards Their ids, in their order.
 */
/**
 * @typedef {object} Card A photo lies beside it, so that not every change writes it again.
 * @property {string} id
 * @property {string} board
 * @property {Kind} kind
 * @property {string} text Of a photo, what it shows.
 * @property {string} by Who said it. Only of a quote.
 * @property {boolean} done Only of a goal.
 * @property {Size} size
 * @property {Tone} tone
 * @property {number} created
 */

export const BOARD = "board:";
export const CARD = "card:";
export const PHOTO = "photo:";

/** @type {Kind[]} */
export const KINDS = ["text", "quote", "goal", "photo"];
/** @type {Size[]} */
export const SIZES = ["small", "medium", "large"];
/** @type {Tone[]} */
export const TONES = ["plain", "grey", "dark", "blue", "green", "purple", "orange", "yellow"];

/** On one board. Their order must fit into one call to Qne beside a card with its photo. */
export const MOST_CARDS = 200;
export const LONGEST_TEXT = 1000;
/** Of a photo as it is stored, in letters. */
export const LARGEST_PHOTO = 45_000;

/** @param {string} name
 * @returns {Board} */
export const newBoard = (name) => ({
  id: crypto.randomUUID(),
  name,
  created: Date.now(),
  cards: [],
});

/** The cards of a board in their order. One that the board does not name comes last.
 * @param {Board} board
 * @param {Map<string, Card>} cards */
export function cardsOf(board, cards) {
  const named = board.cards.flatMap((id) => cards.get(id) ?? []);
  const known = new Set(named);
  const others = [...cards.values()].filter((one) => one.board === board.id && !known.has(one));
  return [...named, ...others.sort((a, b) => a.created - b.created)];
}

/** The ids after one of them was moved to the place `to`.
 * @param {string[]} ids
 * @param {string} id
 * @param {number} to */
export function moved(ids, id, to) {
  const without = ids.filter((one) => one !== id);
  return without.toSpliced(Math.max(0, Math.min(to, without.length)), 0, id);
}
