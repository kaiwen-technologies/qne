// The photos that belong to something a module keeps, such as a note: adding, showing and taking
// them away. Each is stored beside its owner, and only read when its owner is shown.

import { el } from "./parts.js";
import { shrink } from "./photo.js";

/** @typedef {{ id: string, text: string }} Photo With what it shows, if the user said it. */
/** @typedef {{ photo: Photo, index: number, picture?: string }} Taken */
/**
 * @typedef {object} Host Who has the photos. An owner is named by the key under which it is stored.
 * @property {import("./saver.js").Saver} saver
 * @property {ParentNode} within Where they are shown.
 * @property {() => "en" | "tr"} language
 * @property {() => boolean} isLocked Whether they are only looked at.
 * @property {(key: string) => Photo[] | undefined} get Nothing, if the owner is gone.
 * @property {(key: string, photos: Photo[]) => void} set Keeps them with the owner, and stores it.
 * @property {(key: string, id: string) => void} remove What the button for that does.
 * @property {(key: string) => string} [nameOf] Tells several owners on one page apart.
 * @property {(key: string) => void} [onChosen] Before files are made into photos. The owner is asked
 *   for again when they are, also if it is not shown any more.
 * @property {() => void} [onAdd] Before each is added.
 * @property {() => void} [onRead]
 */

export const PHOTO = "photo:";
/** With one owner. */
export const MOST_PHOTOS = 10;

const TEXTS = {
  en: {
    photo: "Photo",
    add: "Add photos",
    /** @param {string} name */
    addTo: (name) => `Add photos to the entry of ${name}`,
    shows: "What the photo shows",
    /** @param {number} number
     * @param {string} name */
    showsAt: (number, name) => `What photo ${number}${name && ` of ${name}`} shows`,
    delete: "Delete",
    /** @param {number} number
     * @param {string} name */
    deleteAt: (number, name) => `Delete photo ${number}${name && ` of ${name}`}`,
    missing: "This photo is not there.",
    loading: "The photo is being read…",
    failed: "The photo could not be read.",
    preparing: "Preparing the photos…",
    /** @param {string} names */
    wrong: (names) =>
      `These cannot be used: ${names}. Choose pictures of up to 30 MB and 100 megapixels.`,
    noRoom: "There was no room to store a photo, so it was not added.",
    full: `There is only room for ${MOST_PHOTOS} photos here.`,
  },
  tr: {
    photo: "Fotoğraf",
    add: "Fotoğraf ekle",
    /** @param {string} name */
    addTo: (name) => `${name} kaydına fotoğraf ekle`,
    shows: "Fotoğrafta ne var",
    /** @param {number} number
     * @param {string} name */
    showsAt: (number, name) =>
      name ? `${name} kaydının ${number}. fotoğrafında ne var` : `${number}. fotoğrafta ne var`,
    delete: "Sil",
    /** @param {number} number
     * @param {string} name */
    deleteAt: (number, name) =>
      name ? `${name} kaydının ${number}. fotoğrafını sil` : `${number}. fotoğrafı sil`,
    missing: "Bu fotoğraf yerinde yok.",
    loading: "Fotoğraf okunuyor…",
    failed: "Fotoğraf okunamadı.",
    preparing: "Fotoğraflar hazırlanıyor…",
    /** @param {string} names */
    wrong: (names) =>
      `Şunlar kullanılamıyor: ${names}. En fazla 30 MB ve 100 megapiksel olan resimler seçin.`,
    noRoom: "Bir fotoğrafı saklayacak yer kalmadığı için eklenmedi.",
    full: `Burada en fazla ${MOST_PHOTOS} fotoğrafa yer var.`,
  },
};

/** What is read at once: in Journal the photos of a day, in Notes those of a note.
 * @param {string} key */
const groupOf = (key) => `${PHOTO}${key.split(":")[1]}:`;

/** Where a photo is stored.
 * @param {string} key Of its owner.
 * @param {string} id */
export const photoKey = (key, id) => `${PHOTO}${key.slice(key.indexOf(":") + 1)}:${id}`;

export class Photos {
  /** Those that were read or added, by their keys.
   * @type {Map<string, string>} */
  #pictures = new Map();
  /** Whether a group could be read.
   * @type {Map<string, Promise<boolean>>} */
  #reads = new Map();
  /** The same, as soon as it is known.
   * @type {Map<string, boolean>} */
  #good = new Map();
  /** What became of the files that were chosen for an owner. It may be told only when the user comes
   * back to it.
   * @type {Map<string, { busy: boolean, say: () => string }>} */
  #news = new Map();
  /** Owners for a photo of which there was no room. */
  #noRoom = new Set();
  /** The owners of photos that are to be stored, by the keys of the photos.
   * @type {Map<string, string>} */
  #owners = new Map();
  #host;

  /** @param {Host} host */
  constructor(host) {
    this.#host = host;
  }

  get #texts() {
    return TEXTS[this.#host.language()];
  }

  /** Reads those of the owner once, and again only if that failed.
   * @param {string} key
   * @returns {Promise<boolean>} */
  read(key) {
    const group = groupOf(key);
    const failed = this.#good.get(group) === false;
    if (failed) this.#good.delete(group);
    const read = async () => {
      let good = true;
      try {
        for await (const [name, value] of qne.storage.entries(group)) {
          this.#pictures.set(name, String(value));
        }
      } catch {
        good = false;
      }
      this.#good.set(group, good);
      if (good) this.#host.onRead?.();
      this.#fill(group);
      return good;
    };
    const reading = (!failed && this.#reads.get(group)) || read();
    this.#reads.set(group, reading);
    return reading;
  }

  /** What the page shows of an owner. The photos are read if they were not.
   * @param {string} key */
  view(key) {
    const photos = this.#host.get(key) ?? [];
    if (photos.length && !this.#good.get(groupOf(key))) this.read(key);
    const list = el(
      "ul",
      { className: "photos", "data-photos": key },
      ...photos.map((photo, index) => this.#one(key, photo, index)),
    );
    const news = el(
      "p",
      { role: "status", className: "muted news", "data-news": key },
      this.#said(key),
    );
    const files = el("input", {
      type: "file",
      accept: "image/*",
      multiple: true,
      hidden: true,
      onchange: () => {
        const chosen = [...(files.files ?? [])];
        files.value = ""; // So that the same can be chosen again.
        this.add(key, chosen);
      },
    });
    const name = this.#host.nameOf?.(key);
    const button = el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: name ? this.#texts.addTo(name) : this.#texts.add,
        onclick: () => files.click(),
      },
      this.#texts.add,
    );
    return { list, news, files, button };
  }

  /** Draws them again, and nothing else: the user may be writing beside them.
   * @param {string} key */
  show(key) {
    const photos = this.#host.get(key) ?? [];
    this.#listOf(key)?.replaceChildren(
      ...photos.map((photo, index) => this.#one(key, photo, index)),
    );
  }

  /** Forgets what was told about the files, unless it is still to come.
   * @param {string} key */
  seen(key) {
    if (this.#news.get(key)?.busy) return;
    this.#news.delete(key);
    this.#noRoom.delete(key);
  }

  /** For what the saver gave up. The photo is taken away again, and the user is told.
   * @param {string} name The key of the photo. */
  dropped(name) {
    const key = this.#owners.get(name) ?? "";
    this.#pictures.delete(name);
    this.#owners.delete(name);
    const photos = this.#host.get(key);
    if (!photos) return;
    const id = name.slice(name.lastIndexOf(":") + 1);
    this.#listOf(key)
      ?.querySelector(`[data-photo="${CSS.escape(id)}"]`)
      ?.remove();
    this.#host.set(
      key,
      photos.filter((photo) => photo.id !== id),
    );
    this.#noRoom.add(key);
    const { busy = false, say = () => "" } = this.#news.get(key) ?? {};
    this.#tell(key, busy, say);
  }

  /** @param {string} key
   * @param {File[]} files */
  async add(key, files) {
    const host = this.#host;
    if (!host.get(key) || !files.length) return;
    host.onChosen?.(key);
    this.#noRoom.delete(key);
    this.#tell(key, true, () => this.#texts.preparing);
    /** @type {string[]} */
    const wrong = [];
    const isFull = () => (host.get(key)?.length ?? 0) >= MOST_PHOTOS;
    let full = false;
    // One after the other, because each takes much memory.
    for (const file of files) {
      full = isFull();
      if (full) break;
      const picture = await shrink(file);
      if (!host.get(key)) return void this.#news.delete(key); // It was deleted meanwhile.
      if (!picture) {
        wrong.push(file.name);
        continue;
      }
      full = isFull(); // Others may have been added meanwhile.
      if (full) break;
      host.onAdd?.();
      const photo = { id: crypto.randomUUID(), text: "" };
      const photos = host.get(key) ?? [];
      this.#store(key, photo.id, picture);
      host.set(key, [...photos, photo]);
      // Beside the others, in which the user may be writing.
      this.#listOf(key)?.append(this.#one(key, photo, photos.length));
    }
    this.#tell(key, false, () =>
      [full && this.#texts.full, wrong.length && this.#texts.wrong(wrong.join(", "))]
        .filter(Boolean)
        .join(" "),
    );
  }

  /** Deletes one. What is returned can be given to `putBack`.
   * @param {string} key
   * @param {string} id
   * @returns {Taken | undefined} */
  take(key, id) {
    const photos = this.#host.get(key) ?? [];
    const index = photos.findIndex((photo) => photo.id === id);
    const photo = photos[index];
    if (!photo) return;
    const picture = this.#pictures.get(photoKey(key, id));
    this.#host.saver.remove([photoKey(key, id)]);
    this.#host.set(key, photos.toSpliced(index, 1));
    this.show(key);
    return { photo, index, picture };
  }

  /** @param {string} key
   * @param {Taken} taken */
  putBack(key, { photo, index, picture }) {
    const photos = this.#host.get(key);
    if (!photos) return;
    if (picture) this.#store(key, photo.id, picture);
    this.#host.set(key, photos.toSpliced(index, 0, photo));
  }

  /** Stores the pictures of an owner that was deleted with them. Follow it with storing the owner.
   * @param {string} key
   * @param {Photo[]} photos */
  storeAgain(key, photos) {
    for (const { id } of photos) {
      const picture = this.#pictures.get(photoKey(key, id));
      if (picture) this.#store(key, id, picture);
    }
  }

  /** Before its owner, which names it.
   * @param {string} key
   * @param {string} id
   * @param {string} picture */
  #store(key, id, picture) {
    this.#pictures.set(photoKey(key, id), picture);
    this.#owners.set(photoKey(key, id), key);
    // What is written beside it is worth more.
    this.#host.saver.copyFirst(key, photoKey(key, id), picture, [], true);
  }

  /** @param {string} key */
  #listOf(key) {
    return this.#host.within.querySelector(`[data-photos="${CSS.escape(key)}"]`);
  }

  /** Shows those that were just read. What the user is writing beside them stays.
   * @param {string} group */
  #fill(group) {
    for (const list of this.#host.within.querySelectorAll("[data-photos]")) {
      const key = list.getAttribute("data-photos") ?? "";
      if (groupOf(key) !== group) continue;
      for (const photo of this.#host.get(key) ?? []) {
        const item = list.querySelector(`[data-photo="${CSS.escape(photo.id)}"]`);
        item?.firstElementChild?.replaceWith(this.#picture(key, photo));
      }
    }
  }

  /** @param {string} key */
  #said(key) {
    const say = this.#news.get(key)?.say() ?? "";
    return [say, this.#noRoom.has(key) && this.#texts.noRoom].filter(Boolean).join(" ");
  }

  /** @param {string} key
   * @param {boolean} busy
   * @param {() => string} say */
  #tell(key, busy, say) {
    this.#news.set(key, { busy, say });
    const place = this.#host.within.querySelector(`[data-news="${CSS.escape(key)}"]`);
    if (place) place.textContent = this.#said(key);
  }

  /** A photo, or why it is not there.
   * @param {string} key
   * @param {Photo} photo */
  #picture(key, { id, text }) {
    const texts = this.#texts;
    const src = this.#pictures.get(photoKey(key, id));
    if (src) return el("img", { src, alt: text || texts.photo });
    const good = this.#good.get(groupOf(key));
    const why = good === undefined ? texts.loading : good ? texts.missing : texts.failed;
    return el("p", { className: "muted" }, why);
  }

  /** @param {string} key
   * @param {Photo} photo
   * @param {number} index */
  #one(key, photo, index) {
    const texts = this.#texts;
    const host = this.#host;
    const { id, text } = photo;
    const shown = this.#picture(key, photo);
    if (host.isLocked()) {
      const words = text ? el("p", { className: "muted" }, text) : "";
      return el("li", { "data-photo": id }, shown, words);
    }
    const name = host.nameOf?.(key) ?? "";
    const field = el("input", {
      type: "text",
      maxLength: 200,
      value: text,
      placeholder: texts.shows,
      ariaLabel: texts.showsAt(index + 1, name),
      oninput: () => {
        const photos = host.get(key) ?? [];
        host.set(
          key,
          photos.map((one) => (one.id === id ? { id, text: field.value } : one)),
        );
        const image = item.querySelector("img");
        if (image) image.alt = field.value || texts.photo;
      },
    });
    const gone = el(
      "button",
      {
        type: "button",
        className: "quiet",
        ariaLabel: texts.deleteAt(index + 1, name),
        onclick: () => host.remove(key, id),
      },
      texts.delete,
    );
    const row = el("div", { className: "row" }, field, gone);
    const item = el("li", { "data-photo": id }, shown, row);
    return item;
  }
}
