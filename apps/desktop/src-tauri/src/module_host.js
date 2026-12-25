// Runs in every module frame before the module's own code, and gives it `window.qne` (ADR-0008).
// The module can change all of this. It then only breaks itself: the shell and the host check
// everything that arrives.
if (location.hostname.startsWith("qne-module.")) {
  // The shell closes a module that sends more or longer messages. So calls wait here, and a call that
  // is too long fails.
  const MAX_CALLS = 10;
  const MAX_LENGTH = 64 * 1024;
  const WINDOW_MS = 2000;

  const listeners = new Set();
  const pending = new Map();
  const queue = [];
  let port;
  let context;
  let last = 0;
  let sent = [];
  let timer;
  let connected;
  const ready = new Promise((resolve) => {
    connected = resolve;
  });

  const flush = () => {
    timer = undefined;
    const now = Date.now();
    sent = sent.filter((time) => now - time < WINDOW_MS);
    while (port && queue.length > 0 && sent.length < MAX_CALLS) {
      sent.push(now);
      port.postMessage(queue.shift());
    }
    if (port && queue.length > 0) timer = setTimeout(flush, WINDOW_MS - (now - sent[0]));
  };
  const failure = (code) => Object.assign(new Error(`Qne: ${code}`), { code });
  const call = (name, args) =>
    new Promise((resolve, reject) => {
      const id = ++last;
      const message = JSON.stringify({ id, name, args });
      if (message.length > MAX_LENGTH) return reject(failure("too-long"));
      pending.set(id, { resolve, reject });
      queue.push(message);
      if (!timer) flush();
    });

  const apply = (next) => {
    context = Object.freeze({ theme: next.theme, language: next.language });
    const root = document.documentElement;
    root.lang = context.language;
    root.dataset.theme = context.theme;
    root.style.colorScheme = context.theme;
    for (const [name, value] of Object.entries(next.colors)) {
      root.style.setProperty(`--qne-${name}`, value);
    }
    connected(context);
    for (const listener of listeners) listener(context);
  };
  const settle = ({ id, error, result }) => {
    const call = pending.get(id);
    pending.delete(id);
    if (error) call?.reject(failure(error));
    else call?.resolve(result);
  };

  addEventListener("message", (event) => {
    if (event.source !== parent || event.data !== "qne:connect" || !event.ports[0]) return;
    event.stopImmediatePropagation();
    port = event.ports[0];
    port.onmessage = ({ data }) => {
      // Answered here, so that a module needs no code for it.
      if (data === "ping") return port.postMessage("pong");
      const message = JSON.parse(data);
      if (message.context) apply(message.context);
      else settle(message);
    };
    flush();
  });

  window.qne = Object.freeze({
    ready,
    get context() {
      return context;
    },
    onContext(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    /** Like the browser's fetch, for text, and only to the hosts in the manifest. */
    async fetch(url, { method = "GET", headers = {}, body } = {}) {
      let named;
      try {
        named = Object.fromEntries(new Headers(headers));
      } catch {
        throw failure("invalid");
      }
      const { status, ...answer } = await call("network.fetch", {
        url: String(url).toWellFormed(),
        method: String(method).toUpperCase().toWellFormed(),
        headers: named,
        body: body == null ? undefined : String(body).toWellFormed(),
      });
      // These must not have a body, not even an empty one.
      const empty = [204, 205, 304].includes(status);
      try {
        return new Response(empty ? null : answer.body, { status, headers: answer.headers });
      } catch {
        throw failure("failed"); // a status that a Response cannot have
      }
    },
    clipboard: Object.freeze({
      async writeText(text) {
        // Right after a click in Qne itself, the shell cannot tell for up to five seconds whether
        // the user has clicked here as well. So "inactive" may only mean "not yet".
        for (let tries = 1; ; tries++) {
          try {
            return await call("clipboard.writeText", { text: String(text).toWellFormed() });
          } catch (error) {
            if (error.code !== "inactive" || tries === 15) throw error;
            await new Promise((resolve) => setTimeout(resolve, 400));
          }
        }
      },
    }),
  });
}
