export type Stop = "unresponsive" | "misbehaved";

const PING_MS = 2000;
/** Consecutive pings without an answer. Counted in ticks, so sleep and throttling do no harm. */
const MAX_MISSED = 3;
/** Until the page has loaded, silence only means that it is slow. */
const MAX_MISSED_WHILE_LOADING = 10;
/** Twice what module_host.js sends, as messages may arrive late. More would stall the shell. */
const MAX_MESSAGES = 20;
const MAX_LENGTH = 64 * 1024;

const COLORS = ["background", "surface", "foreground", "muted", "border", "focus"];

/** What a module needs to look like the rest of Qne. */
function context(): string {
  const root = document.documentElement;
  const style = getComputedStyle(root);
  const colors = Object.fromEntries(COLORS.map((c) => [c, style.getPropertyValue(`--${c}`)]));
  return JSON.stringify({
    context: { theme: root.dataset.theme, language: root.lang, colors },
  });
}

/**
 * Watches the module in `frame`, tells it how Qne looks, and passes its calls to `call`. Calls
 * `onStop` once if it hangs, floods the shell or breaks the rules of the interface; the caller then
 * removes the frame. Everything that arrives is under the module's control, so it is only counted
 * here, and read by the host. Returns a function that ends the watch.
 */
export function supervise(
  frame: HTMLIFrameElement,
  call: (message: string) => Promise<string>,
  onStop: (reason: Stop) => void,
): () => void {
  const { port1: port, port2 } = new MessageChannel();
  let missed = 0;
  let allowed = MAX_MISSED_WHILE_LOADING;
  let messages = 0;
  let ended = false;
  const look = new MutationObserver(() => port.postMessage(context()));

  function end() {
    ended = true;
    look.disconnect();
    clearInterval(timer);
    port.close();
    window.removeEventListener("message", onWindowMessage);
  }
  function stop(reason: Stop) {
    if (ended) return;
    end();
    onStop(reason);
  }
  function count(data: unknown) {
    const small = typeof data === "string" && data.length <= MAX_LENGTH;
    if (!small || ++messages > MAX_MESSAGES) stop("misbehaved");
    return !ended;
  }
  function onWindowMessage(event: MessageEvent) {
    // Not only frame.contentWindow: a frame inside the module can reach the shell as well.
    if (event.source !== window) count(event.data);
  }

  port.onmessage = (event) => {
    missed = 0;
    if (!count(event.data) || event.data === "pong") return;
    call(event.data).then(
      (answer) => port.postMessage(answer),
      () => stop("misbehaved"),
    );
  };
  window.addEventListener("message", onWindowMessage);
  // Only the first document gets the port. "*" is needed because a sandboxed page has no origin.
  frame.addEventListener(
    "load",
    () => {
      missed = 0;
      allowed = MAX_MISSED;
      frame.contentWindow?.postMessage("qne:connect", "*", [port2]);
      port.postMessage(context());
      look.observe(document.documentElement, { attributeFilter: ["data-theme", "lang"] });
    },
    { once: true },
  );
  const timer = setInterval(() => {
    messages = 0;
    if (++missed > allowed) return stop("unresponsive");
    // Pings to a page that is still loading would all be answered at once.
    if (allowed === MAX_MISSED) port.postMessage("ping");
  }, PING_MS);
  return end;
}
