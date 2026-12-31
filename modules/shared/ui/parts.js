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

/**
 * Asks before something that cannot be undone. Cancel comes first, so it has the focus.
 * @param {{ title: string, meaning: string, cancel: string, confirm: string }} texts
 * @returns {Promise<boolean>}
 */
export function ask({ title, meaning, cancel, confirm }) {
  return new Promise((resolve) => {
    let agreed = false;
    const dialog = el(
      "dialog",
      { "aria-labelledby": "ask-title", "aria-describedby": "ask-meaning" },
      el("h2", { id: "ask-title" }, title),
      el("p", { id: "ask-meaning" }, meaning),
      el(
        "div",
        { className: "row end" },
        el("button", { type: "button", onclick: () => dialog.close() }, cancel),
        el(
          "button",
          {
            type: "button",
            onclick: () => {
              agreed = true;
              dialog.close();
            },
          },
          confirm,
        ),
      ),
    );
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(agreed);
    });
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** How much of a long list is drawn at first. Drawing thousands makes each key press slow. */
export const PART = 100;

/** The button that shows more of a long list.
 * @param {HTMLElement} list
 * @param {() => void} draw Draws the list again, with `limit()` items.
 * @returns {{ button: HTMLButtonElement, limit: () => number, reset: () => void }} */
export function lengthen(list, draw) {
  let shown = PART;
  const button = el("button", {
    type: "button",
    hidden: true,
    onclick: () => {
      const first = shown;
      shown += PART;
      draw();
      /** @type {HTMLElement | null | undefined} */ (
        list.children[first]?.querySelector("button")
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
