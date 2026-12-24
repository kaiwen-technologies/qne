// Pauses between batches, so that it still answers the heartbeat.
setInterval(() => {
  for (let i = 0; i < 1000; i++) parent.postMessage("x".repeat(1000), "*");
}, 5);
