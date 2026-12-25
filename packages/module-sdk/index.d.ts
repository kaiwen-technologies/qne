// Types of `window.qne`, which Qne puts into every module (ADR-0008, ADR-0009). There is no code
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
 * - `invalid`: an address, method or header that is not allowed.
 * - `busy`: too many requests are waiting.
 * - `too-long`: the call or the answer is too large.
 * - `unknown`: this Qne does not know the call.
 * - `failed`: anything else. Qne does not say why, because that could describe the user's network.
 */
export type QneErrorCode =
  | "denied"
  | "inactive"
  | "invalid"
  | "busy"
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
