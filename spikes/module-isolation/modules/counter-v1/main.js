// Benign module. Ticks so the host can see whether it is still running.
addEventListener("message", ({ data, ports: [port] }) => {
  if (data?.type !== "init" || !port) return;
  let n = 0;
  const tick = () => port.postMessage({ type: "tick", version: 1, n: n++ });
  tick();
  setInterval(tick, 50);
}, { once: true });
