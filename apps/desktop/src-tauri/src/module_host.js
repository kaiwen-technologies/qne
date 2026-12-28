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

  /** All of these changes, or none. `undefined` removes a key. */
  const store = async (changes) => {
    const texts = Object.entries(changes).map(([key, value]) => {
      if (!key.isWellFormed()) throw failure("invalid"); // two could become the same
      if (value === undefined) return [key, null];
      const text = JSON.stringify(value);
      if (text === undefined) throw failure("invalid"); // a function, for example
      return [key, text];
    });
    await call("storage.write", { changes: Object.fromEntries(texts) });
  };

  /** A date or milliseconds since 1970, as a whole number. */
  const time = (at) => {
    if (at === undefined) return null;
    const milliseconds = Math.floor(Number(at));
    if (!Number.isSafeInteger(milliseconds)) throw failure("invalid");
    return milliseconds;
  };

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
    /** JSON values under names, kept when the module is closed, updated or uninstalled. */
    storage: Object.freeze({
      async get(key) {
        const value = await call("storage.get", { key: String(key).toWellFormed() });
        return value === null ? undefined : JSON.parse(value);
      },
      set: (key, value) => store({ [key]: value }),
      remove: (key) => store({ [key]: undefined }),
      write: (changes) => store(changes),
      async *entries(prefix = "") {
        for (let after = null, more = true; more; ) {
          const page = await call("storage.page", { prefix: String(prefix).toWellFormed(), after });
          for (const [key, value] of page.items) yield [key, JSON.parse(value)];
          after = page.items.at(-1)?.[0];
          more = page.more;
        }
      },
    }),
    /** Shown by Qne, now or later, also when the module is closed. */
    notifications: Object.freeze({
      show: async ({ title, body = "", at, key }) => {
        await call("notifications.show", {
          title: String(title).toWellFormed(),
          body: String(body).toWellFormed(),
          at: time(at),
          key: key === undefined ? null : String(key).toWellFormed(),
        });
      },
      cancel: (key) => call("notifications.cancel", { key: String(key).toWellFormed() }),
    }),
    /** Work that Qne does, also when the module is closed. */
    jobs: Object.freeze({
      async fetch(url, { key, headers = {}, at } = {}) {
        let named;
        try {
          named = Object.fromEntries(new Headers(headers));
        } catch {
          throw failure("invalid");
        }
        await call("jobs.fetch", {
          url: String(url).toWellFormed(),
          key: String(key).toWellFormed(),
          headers: named,
          at: time(at),
        });
      },
      async state(key) {
        return (await call("jobs.state", { key: String(key).toWellFormed() })) ?? undefined;
      },
      cancel: (key) => call("jobs.cancel", { key: String(key).toWellFormed() }),
    }),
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
