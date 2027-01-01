import { afterEach, expect, test, vi } from "vitest";
import { cardsOf, moved, newBoard } from "../board/ui/board.js";
import { fitted, LARGEST_PHOTO, shrink } from "../shared/ui/photo.js";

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

test("the first copy of a photo that fits is taken, and what cannot be used is refused", async () => {
  let sides = [2000, 1000];
  vi.stubGlobal(
    "Image",
    class {
      set src(address) {
        [this.naturalWidth, this.naturalHeight] = sides;
        // "broken" in base64
        queueMicrotask(address.endsWith("YnJva2Vu") ? this.onerror : this.onload);
      }
    },
  );
  const { prototype } = HTMLCanvasElement;
  const drawImage = vi.fn();
  vi.spyOn(prototype, "getContext").mockReturnValue({ drawImage });
  vi.spyOn(prototype, "toDataURL").mockImplementation(function () {
    return "data:image/webp;base64,".padEnd(this.width > 800 ? LARGEST_PHOTO + 1 : this.width, "A");
  });
  expect(await shrink(new File(["x"], "a.png"))).toHaveLength(800);
  expect(await shrink(new File(["broken"], "b.txt"))).toBeUndefined();
  expect(await shrink({ size: 31 * 1024 * 1024 })).toBeUndefined();
  // A small file can hold a picture that fills the memory. It is not drawn at all.
  drawImage.mockClear();
  sides = [17_000, 17_000];
  expect(await shrink(new File(["x"], "a.png"))).toBeUndefined();
  expect(drawImage).not.toHaveBeenCalled();
  // Never one that could not be stored.
  sides = [2000, 1000];
  prototype.toDataURL.mockReturnValue("data:image/webp;".padEnd(LARGEST_PHOTO + 1));
  expect(await shrink(new File(["x"], "a.png"))).toBeUndefined();
});
