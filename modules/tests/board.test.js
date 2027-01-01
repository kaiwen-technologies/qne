import { afterEach, expect, test, vi } from "vitest";
import { cardsOf, LARGEST_PHOTO, moved, newBoard } from "../board/ui/board.js";
import { fitted, shrink } from "../board/ui/photo.js";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test("the cards of a board keep their order, and none is lost", () => {
  const board = { ...newBoard("2027"), cards: ["b", "gone", "a"] };
  const card = (id, created, of = board.id) => [id, { id, board: of, created }];
  const cards = new Map([
    card("a", 1),
    card("b", 2),
    card("d", 4),
    card("c", 3),
    card("x", 0, "y"),
  ]);
  expect(cardsOf(board, cards).map(({ id }) => id)).toEqual(["b", "a", "c", "d"]);
});

test("a card goes to the place of another one", () => {
  expect(moved(["a", "b", "c"], "a", 2)).toEqual(["b", "c", "a"]);
  expect(moved(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
  expect(moved(["a", "b", "c"], "b", 9)).toEqual(["a", "c", "b"]);
});

test("a photo keeps its shape and is never made larger", () => {
  expect(fitted({ width: 4000, height: 3000 }, 1000)).toEqual({ width: 1000, height: 750 });
  expect(fitted({ width: 300, height: 200 }, 1000)).toEqual({ width: 300, height: 200 });
  expect(fitted({ width: 9000, height: 1 }, 320)).toEqual({ width: 320, height: 1 });
});

test("the first copy of a photo that fits is taken, and what is no picture is refused", async () => {
  const close = vi.fn();
  vi.stubGlobal("createImageBitmap", async ({ name }) => {
    if (name !== "a.png") throw new Error("broken");
    return { width: 2000, height: 1000, close };
  });
  const { prototype } = HTMLCanvasElement;
  vi.spyOn(prototype, "getContext").mockReturnValue({ drawImage() {} });
  vi.spyOn(prototype, "toDataURL").mockImplementation(function () {
    return "data:image/webp;base64,".padEnd(this.width > 800 ? LARGEST_PHOTO + 1 : this.width, "A");
  });
  expect(await shrink(new File(["x"], "a.png"))).toHaveLength(800);
  expect(close).toHaveBeenCalledOnce();
  expect(await shrink(new File(["x"], "b.txt"))).toBeUndefined();
  expect(await shrink({ size: 31 * 1024 * 1024, name: "a.png" })).toBeUndefined();
  // Never one that could not be stored.
  prototype.toDataURL.mockReturnValue("data:image/webp;".padEnd(LARGEST_PHOTO + 1));
  expect(await shrink(new File(["x"], "a.png"))).toBeUndefined();
});
