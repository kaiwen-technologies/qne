// Makes a photo small enough to be stored. Drawing it again leaves out what the camera wrote beside
// it, such as the place where it was taken.

/** As it is stored, in letters. It must fit into one call to Qne beside what names it. */
export const LARGEST_PHOTO = 45_000;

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
/** Four bytes each, however small the file is. */
const MOST_PIXELS = 100_000_000;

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

/** Reads the file, but does not unpack the picture: its sides are known before.
 * @param {File} file
 * @returns {Promise<HTMLImageElement>} */
const opened = (file) =>
  new Promise((resolve, reject) => {
    const picture = new Image();
    picture.onload = () => resolve(picture);
    picture.onerror = reject;
    const reader = new FileReader();
    reader.onload = () => {
      picture.src = String(reader.result);
    };
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });

/** The photo as an address with all of it inside, or nothing if it cannot be used.
 * @param {File} file
 * @returns {Promise<string | undefined>} */
export async function shrink(file) {
  if (file.size > LARGEST_FILE) return;
  try {
    const picture = await opened(file);
    const { naturalWidth: width, naturalHeight: height } = picture;
    if (!width || !height || width * height > MOST_PIXELS) return;
    /** @type {HTMLImageElement | HTMLCanvasElement} */
    let from = picture;
    for (const [longest, quality] of TRIES) {
      const canvas = document.createElement("canvas");
      Object.assign(canvas, fitted({ width, height }, longest));
      canvas.getContext("2d")?.drawImage(from, 0, 0, canvas.width, canvas.height);
      const address = canvas.toDataURL("image/webp", quality);
      if (address.startsWith("data:image/webp") && address.length <= LARGEST_PHOTO) return address;
      from = canvas; // The large one is unpacked only once.
    }
  } catch {
    // It is no picture, or a broken one.
  }
}
