const { invoke } = window.__TAURI_INTERNALS__;
const { mode, ports, hold } = window.SPIKE;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const record = (name, value) => invoke("record", { name, value });

// Messages that reach the window instead of a private port are never trusted.
let strayMessages = 0;
window.addEventListener("message", () => strayMessages++);

const live = new Map();

/** Mounts a module. Identity is bound to the port here and cannot be changed by the module. */
function mount(identity, host, config = {}) {
  const frame = document.createElement("iframe");
  if (mode !== "control") frame.sandbox = "allow-scripts";
  frame.src = `http://qne-module.${host}.localhost/index.html`;
  const { port1, port2 } = new MessageChannel();
  const entry = { frame, port: port1, received: [], lastAt: 0 };
  port1.onmessage = ({ data }) => {
    entry.received.push(data);
    entry.lastAt = performance.now();
    if (data?.type !== "tick") invoke("module_message", { frame: identity, body: data });
  };
  frame.addEventListener("load", () => frame.contentWindow.postMessage({ type: "init", ...config }, "*", [port2]), { once: true });
  document.body.append(frame);
  live.set(identity, entry);
  return entry;
}
function unmount(identity) {
  const entry = live.get(identity);
  entry.port.close();
  entry.frame.remove();
  live.delete(identity);
  return entry;
}
async function until(test, ms = 15000) {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    if (test()) return true;
    await sleep(20);
  }
  return false;
}
const ready = (e) => until(() => e.received.length > 0);

/** Longest pause of the shell's own event loop while `work` runs. */
async function longestStall(ms) {
  let last = performance.now(), worst = 0;
  const end = last + ms;
  while (performance.now() < end) {
    await sleep(10);
    const now = performance.now();
    worst = Math.max(worst, now - last);
    last = now;
  }
  return Math.round(worst);
}

async function frameLifecycle() {
  // Two modules side by side.
  const a = mount("official.counter", "counter-v1");
  const b = mount("official.notes", "notes");
  await record("bothModulesRan", (await ready(a)) && (await ready(b)));

  // Version swap: the old version's timer must stop.
  const old = unmount("official.counter");
  const ticksAtUnmount = old.received.length;
  const next = mount("official.counter", "counter-v2");
  await ready(next);
  await sleep(500);
  await record("swappedToVersion", next.received[0]?.version ?? null);
  await record("oldVersionTicksAfterUnmount", old.received.length - ticksAtUnmount);

  // A hung module: does the shell keep running, and can it recover?
  await record("shellStallIdleMs", await longestStall(1500));
  const hung = mount("official.hung", "hostile", { action: "hang" });
  await until(() => hung.received.some((m) => m.type === "hanging"));
  const before = b.received.length;
  await record("shellStallWhileModuleHangsMs", await longestStall(3000));
  await record("otherModuleTicksWhileHung", b.received.length - before);
  unmount("official.hung");
  const again = mount("official.recovered", "counter-v1");
  await record("newModuleStartsAfterHang", await ready(again));

  // Repeated activation must not leave contexts behind.
  const times = [];
  for (let i = 0; i < 100; i++) {
    const start = performance.now();
    const m = mount("official.cycle", "counter-v1");
    if (!(await ready(m))) { await record("cycleFailedAt", i); break; }
    times.push(performance.now() - start);
    unmount("official.cycle");
  }
  times.sort((x, y) => x - y);
  await record("activationMs", { runs: times.length, p50: Math.round(times[times.length >> 1]), p95: Math.round(times[Math.floor(times.length * 0.95)]) });
  await record("framesLeft", document.querySelectorAll("iframe").length);
}

async function main() {
  await invoke("privileged", { marker: "shell" });

  if (hold !== null) {
    for (let i = 0; i < hold; i++) {
      if (mode === "webview") await invoke("open_module_webview", { name: `idle${i}`, host: `idle${i}` });
      else await ready(mount(`idle${i}`, `idle${i}`));
    }
    document.getElementById("status").textContent = "Holding";
    await record("holding", hold);
    return; // The measuring script stops this process.
  }

  if (mode === "lifecycle") {
    await frameLifecycle();
  } else if (mode === "webview") {
    await invoke("open_module_webview", { name: "hostile", host: "hostile" });
    await sleep(30000);
    await invoke("close_module_webviews");
    await sleep(500);
    await record("shellAliveAfterModuleClosed", true);
  } else {
    const evil = mount("official.hostile", "hostile", { action: "attack", ports, victim: "notes" });
    await until(() => evil.received.some((m) => m.type === "attack-done"), 45000);
    unmount("official.hostile");
    for (const only of ["download", "selfNavigation", "topNavigation"]) {
      const id = `official.${only.toLowerCase()}`;
      const frame = mount(id, "hostile", { ports, only });
      await until(() => frame.received.length > 0);
      await sleep(1500);
      unmount(id);
    }
    await record("strayWindowMessages", strayMessages);
    await record("shellStillAtOrigin", location.origin);
  }
  await invoke("finish");
}
main().catch(async (e) => { await record("shellError", String(e?.stack ?? e)); await invoke("finish"); });
