export type Stop = "unresponsive" | "misbehaved";

const PING_MS = 2000;
/** Consecutive pings without an answer. Counted in ticks, so sleep and throttling do no harm. */
const MAX_MISSED = 3;
/** Until the page has loaded, silence only means that it is slow. */
const MAX_MISSED_WHILE_LOADING = 10;
/** A module answers one ping per tick. More than this is a flood that would stall the shell. */
const MAX_MESSAGES = 10;
const MAX_LENGTH = 1000;

/**
 * Watches the module in `frame`. Calls `onStop` once if it hangs or floods the shell; the caller
 * then removes the frame. Calls `onReady` once when it first answers. Everything that arrives is under the module's control, so it is only
 * counted. Returns a function that ends the watch.
 */
export function supervise(
  frame: HTMLIFrameElement,
  onReady: () => void,
  onStop: (reason: Stop) => void,
): () => void {
  const { port1: port, port2 } = new MessageChannel();
  let missed = 0;
  let allowed = MAX_MISSED_WHILE_LOADING;
  let messages = 0;
  let ready = false;

  function end() {
    clearInterval(timer);
    port.close();
    window.removeEventListener("message", onWindowMessage);
  }
  function stop(reason: Stop) {
    end();
    onStop(reason);
  }
  function count(data: unknown) {
    const small = typeof data === "string" && data.length <= MAX_LENGTH;
    if (!small || ++messages > MAX_MESSAGES) stop("misbehaved");
  }
  function onWindowMessage(event: MessageEvent) {
    // Not only frame.contentWindow: a frame inside the module can reach the shell as well.
    if (event.source !== window) count(event.data);
  }

  port.onmessage = (event) => {
    missed = 0;
    if (!ready) onReady();
    ready = true;
    count(event.data);
  };
  window.addEventListener("message", onWindowMessage);
  // Only the first document gets the port. "*" is needed because a sandboxed page has no origin.
  frame.addEventListener(
    "load",
    () => {
      missed = 0;
      allowed = MAX_MISSED;
      frame.contentWindow?.postMessage("qne:connect", "*", [port2]);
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
