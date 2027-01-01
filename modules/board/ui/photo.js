// Makes a photo small enough to be stored. Drawing it again leaves out what the camera wrote beside
// it, such as the place where it was taken.

import { LARGEST_PHOTO } from "./board.js";

/** The longer side, and how exactly it is kept. The first that fits is taken. */
const TRIES = /** @type {const} */ ([
  [1280, 0.7],
  [1024, 0.7],
  [1024, 0.5],
  [800, 0.6],
  [640, 0.5],
  [480, 0.4],
  [320, 0.3],
]);
/** A larger file would take too much memory. */
const LARGEST_FILE = 30 * 1024 * 1024;

/** The sides of a picture that is not larger than `longest`.
 * @param {{ width: number, height: number }} picture
 * @param {number} longest */
export function fitted({ width, height }, longest) {
  const by = Math.min(1, longest / Math.max(width, height));
  return {
    width: Math.max(1, Math.round(width * by)),
    height: Math.max(1, Math.round(height * by)),
  };
}

/** The photo as an address with all of it inside, or nothing if it cannot be read.
 * @param {File} file
 * @returns {Promise<string | undefined>} */
export async function shrink(file) {
  if (file.size > LARGEST_FILE) return;
  let picture;
  try {
    picture = await createImageBitmap(file);
    const canvas = document.createElement("canvas");
    for (const [longest, quality] of TRIES) {
      Object.assign(canvas, fitted(picture, longest));
      canvas.getContext("2d")?.drawImage(picture, 0, 0, canvas.width, canvas.height);
      const address = canvas.toDataURL("image/webp", quality);
      if (address.startsWith("data:image/webp") && address.length <= LARGEST_PHOTO) return address;
    }
  } catch {
    // It is no picture, or a broken one.
  } finally {
    picture?.close();
  }
}
