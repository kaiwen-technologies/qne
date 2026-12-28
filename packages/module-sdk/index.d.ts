// Types of `window.qne`, which Qne puts into every module (ADR-0008, ADR-0009, ADR-0013,
// ADR-0015). There is no code
// here: Qne brings its own, so a module never carries an old version of it.
//
// The version of this package is the version that `sdkRange` in a module's manifest refers to.

/** How Qne looks at the moment. */
export interface QneContext {
  readonly theme: "light" | "dark";
  readonly language: "en" | "tr";
}

/**
 * Why a call failed.
 *
 * - `denied`: no permission in the manifest, an address that is not listed there, or a permission
 *   that the user has taken away.
 * - `inactive`: the user has not just clicked or typed in the module, or Qne's window is not in front.
 * - `invalid`: an address, method, header, key or value that is not allowed.
 * - `busy`: too many requests are waiting.
 * - `full`: the module has stored as much as it may, or the disk is full. Nothing was changed.
 * - `unavailable`: there is no encrypted profile to store data in.
 * - `too-long`: the call or the answer is too large.
 * - `unknown`: this Qne does not know the call.
 * - `failed`: anything else. Qne does not say why, because that could describe the user's network.
 */
export type QneErrorCode =
  | "denied"
  | "inactive"
  | "invalid"
  | "busy"
  | "full"
  | "unavailable"
  | "too-long"
  | "unknown"
  | "failed";

/** What a failed call rejects with. Treat a code that is not listed here like `failed`. */
export interface QneError extends Error {
  readonly code: QneErrorCode;
}

export interface QneRequest {
  /** `GET` if it is left out. */
  method?: string;
  headers?: HeadersInit;
  body?: string;
}

export interface QneNotification {
  /** 1 to 100 characters of plain text. */
  title: string;
  /** Up to 500 characters of plain text. */
  body?: string;
  /** A date or milliseconds since 1970. Now if it is left out or has passed. */
  at?: Date | number;
  /** A name of your own, to replace or cancel it before it is shown. The same characters as in
   * the keys of `storage`. */
  key?: string;
}

/** What `jobs.fetch` stores. */
export interface QneFetched {
  readonly status: number;
  readonly headers: readonly (readonly [name: string, value: string])[];
  readonly body: string;
  /** When it was loaded, in milliseconds since 1970. */
  readonly at: number;
}

export interface Qne {
  /** Settles once Qne is connected. Calls may be made before that; they wait. */
  readonly ready: Promise<QneContext>;
  /** `undefined` until `ready` has settled. */
  readonly context: QneContext | undefined;
  /** Calls `listener` whenever the theme or language changes. Returns how to end that. */
  onContext(listener: (context: QneContext) => void): () => void;
  /**
   * Needs `network.fetch` in the manifest, and reaches only the hosts listed there, over HTTPS.
   * Text only. The whole call, written as JSON, can have 64 K characters, so quotes and line breaks
   * count twice; an answer can have 1 MB. Redirects are returned, not followed.
   */
  fetch(url: string | URL, request?: QneRequest): Promise<Response>;
  /**
   * Needs `storage.module` in the manifest. Values are whatever `JSON.stringify` can write. Keys have
   * 1 to 200 of the characters `A-Z a-z 0-9 . _ : / -`. A module can keep 100,000 values, 64 MB in
   * all. No other module can read them.
   *
   * Something is stored once the promise has settled. The user can close a module at any time, so
   * store every change at once, and not when the module ends.
   *
   * An update finds what the version before it stored, and has to convert it if it needs another
   * form. If the user undoes the update, everything is again as it was before the update.
   */
  readonly storage: {
    /** `undefined` if there is nothing under this key. */
    get(key: string): Promise<unknown>;
    set(key: string, value: unknown): Promise<void>;
    remove(key: string): Promise<void>;
    /** Makes all changes or none. `undefined` removes a key. One call can have 64 K characters,
     * and the quotation marks and backslashes in the JSON of a value count twice. */
    write(changes: Record<string, unknown>): Promise<void>;
    /** What is stored under keys that start with `prefix`, ordered by key. */
    entries(prefix?: string): AsyncGenerator<[key: string, value: unknown], void, undefined>;
  };
  /** Needs `notifications.show` in the manifest. */
  readonly notifications: {
    /**
     * Shows a notification in Qne, now or at a time, also when the module is closed by then. Windows
     * shows only the module's name unless the user allows the text. While Qne is closed nothing is
     * shown; the notification is then listed as missed.
     *
     * A module can have 1,000 scheduled ones (`full`). Qne keeps those that were shown for 30 days, and
     * 5,000 of a module at most.
     */
    show(notification: QneNotification): Promise<void>;
    /** Only before it is shown. It is no error if there is none. */
    cancel(key: string): Promise<void>;
  };
  /** Needs `jobs.enqueue`, `network.fetch` and `storage.module` in the manifest. */
  readonly jobs: {
    /**
     * Qne makes a `GET` request, also when the module is closed by then, and stores a `QneFetched`
     * under `key` in `storage`. It replaces an earlier request for the same key that has not ended.
     *
     * Without a connection, or if the server answers 429 or 5xx, it is tried again for some hours
     * while Qne runs. It can happen more than once. A module can have 100 of them.
     */
    fetch(
      url: string | URL,
      options: { key: string; headers?: HeadersInit; at?: Date | number },
    ): Promise<void>;
    /** `undefined` once the answer is stored, or if there was no such request. */
    state(key: string): Promise<"waiting" | "failed" | undefined>;
    cancel(key: string): Promise<void>;
  };
  readonly clipboard: {
    /**
     * Needs `clipboard.write` in the manifest, and a click or key press in the module within about
     * the last five seconds.
     */
    writeText(text: string): Promise<void>;
  };
}

declare global {
  interface Window {
    readonly qne: Qne;
  }
  /** The same as `window.qne`. */
  const qne: Qne;
}
