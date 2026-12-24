export type Stop = "unresponsive" | "misbehaved";

const PING_MS = 2000;
/** Consecutive pings without an answer. Counted in ticks, so sleep and throttling do no harm. */
const MAX_MISSED = 3;
/** A module answers one ping per tick. More than this is a flood that would stall the shell. */
const MAX_MESSAGES = 10;

/**
 * Watches the module in `frame` and calls `onStop` once if it hangs or floods the shell.
 * The caller then removes the frame. Returns a function that ends the watch.
 */
export function supervise(frame: HTMLIFrameElement, onStop: (reason: Stop) => void): () => void {
  const { port1: port, port2 } = new MessageChannel();
  let missed = 0;
  let messages = 0;

  function end() {
    clearInterval(timer);
    port.close();
    window.removeEventListener("message", onWindowMessage);
  }
  function stop(reason: Stop) {
    end();
    onStop(reason);
  }
  function count() {
    if (++messages > MAX_MESSAGES) stop("misbehaved");
  }
  // Nothing arrives here by design. Counting is the only use made of it.
  function onWindowMessage(event: MessageEvent) {
    if (event.source === frame.contentWindow) count();
  }

  port.onmessage = () => {
    missed = 0;
    count();
  };
  window.addEventListener("message", onWindowMessage);
  // Only the first document gets the port. "*" is needed because a sandboxed page has no origin.
  frame.addEventListener(
    "load",
    () => frame.contentWindow?.postMessage("qne:connect", "*", [port2]),
    { once: true },
  );
  const timer = setInterval(() => {
    messages = 0;
    if (++missed > MAX_MISSED) return stop("unresponsive");
    port.postMessage("ping");
  }, PING_MS);
  return end;
}
