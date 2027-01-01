// What Qne's own modules share.

/**
 * An element. Names with a dash are attributes, everything else is a property.
 * @template {keyof HTMLElementTagNameMap} T
 * @param {T} tag
 * @param {Record<string, unknown>} [properties]
 * @param {...(Node | string | false | undefined)} children
 * @returns {HTMLElementTagNameMap[T]}
 */
export function el(tag, properties = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(properties)) {
    if (name.includes("-") || name === "role") {
      if (value !== undefined) element.setAttribute(name, String(value));
    } else {
      /** @type {Record<string, unknown>} */ (/** @type {unknown} */ (element))[name] = value;
    }
  }
  element.append(...children.filter((child) => child !== undefined && child !== false));
  return element;
}

/** Asks with anything in the dialog.
 * @param {{ title: string, cancel?: string, confirm: string }} texts Without `cancel` there is only
 *   one button.
 * @param {HTMLElement} content Described by it, if it has an id.
 * @param {() => Promise<boolean>} [attempt] Done when the user confirms. The dialog stays open until
 *   it succeeds.
 * @returns {Promise<boolean>} Whether the user confirmed. */
export function confirmed({ title, cancel, confirm }, content, attempt) {
  return new Promise((resolve) => {
    /** Not left to the `close` event, which can come late.
     * @param {boolean} agreed */
    const end = (agreed) => {
      resolve(agreed);
      dialog.close();
      dialog.remove();
    };
    let busy = false;
    const agree = async () => {
      if (busy) return;
      busy = true;
      try {
        if (!attempt || (await attempt())) end(true);
      } finally {
        busy = false;
      }
    };
    const dialog = el(
      "dialog",
      { "aria-labelledby": "ask-title", "aria-describedby": content.id || undefined },
      el("h2", { id: "ask-title" }, title),
      content,
      el(
        "div",
        { className: "row end" },
        cancel !== undefined && el("button", { type: "button", onclick: () => end(false) }, cancel),
        el("button", { type: "button", onclick: agree }, confirm),
      ),
    );
    dialog.addEventListener("keydown", (event) => {
      const { target, key, isComposing, repeat } = event;
      if (key !== "Enter" || isComposing || repeat) return;
      if (!(target instanceof HTMLInputElement) || target.type !== "text") return;
      event.preventDefault();
      agree();
    });
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(false); // With Escape. After `end` this does nothing.
    });
    document.body.append(dialog);
    dialog.showModal();
  });
}

/**
 * Asks before something that cannot be undone. Cancel comes first, so it has the focus.
 * @param {{ title: string, meaning: string, cancel: string, confirm: string }} texts
 */
export const ask = ({ meaning, ...texts }) =>
  confirmed(texts, el("p", { id: "ask-meaning" }, meaning));

/**
 * Asks for one line of text.
 * @param {{ title: string, value?: string, maxLength: number, cancel: string, confirm: string }} texts
 * @returns {Promise<string | undefined>} Nothing if the user cancelled or left it empty.
 */
export async function askText({ value = "", maxLength, ...texts }) {
  const field = el("input", {
    type: "text",
    "aria-labelledby": "ask-title",
    maxLength,
    value,
  });
  const answer = confirmed(texts, field);
  field.focus();
  field.select();
  return (await answer) ? field.value.trim() || undefined : undefined;
}

/** How much of a long list is drawn at first. Drawing thousands makes each key press slow. */
export const PART = 100;

/** The button that shows more of a long list.
 * @param {HTMLElement} list
 * @param {() => void} draw Draws the list again, with `limit()` items.
 * @param {string} [items] Finds them, if they are not the children of the list.
 * @returns {{ button: HTMLButtonElement, limit: () => number, reset: () => void }} */
export function lengthen(list, draw, items = ":scope > *") {
  let shown = PART;
  const button = el("button", {
    type: "button",
    hidden: true,
    onclick: () => {
      const first = shown;
      shown += PART;
      draw();
      /** @type {HTMLElement | null | undefined} */ (
        list.querySelectorAll(items)[first]?.querySelector("button, summary")
      )?.focus();
    },
  });
  const reset = () => {
    shown = PART;
  };
  return { button, limit: () => shown, reset };
}

/** Runs what stores something one after the other, each on what the last one left. */
export function turns() {
  let queue = Promise.resolve();
  /** @template T
   * @param {() => Promise<T>} work
   * @returns {Promise<T>} */
  return (work) => {
    const result = queue.then(work);
    queue = result.then(
      () => {},
      () => {},
    );
    return result;
  };
}

const PROBLEMS = /** @type {const} */ ({
  en: {
    full: "There is no room for more. Your last change is not saved.",
    "too-long": "This text is too long to be saved. Shorten it or divide it.",
    unavailable: "Nothing can be saved, because Qne has no profile open.",
    failed: "Your last change could not be saved.",
  },
  tr: {
    full: "Daha fazlası için yer yok. Son değişikliğiniz kaydedilmedi.",
    "too-long": "Bu yazı kaydedilemeyecek kadar uzun. Kısaltın ya da bölün.",
    unavailable: "Qne'de açık bir profil olmadığı için hiçbir şey kaydedilemiyor.",
    failed: "Son değişikliğiniz kaydedilemedi.",
  },
});

/** Why storing did not work, for the user.
 * @param {unknown} error
 * @param {"en" | "tr"} language */
export function problem(error, language) {
  const texts = PROBLEMS[language];
  const { code } = /** @type {{ code?: string }} */ (error ?? {});
  return code && code in texts ? texts[/** @type {keyof typeof texts} */ (code)] : texts.failed;
}
