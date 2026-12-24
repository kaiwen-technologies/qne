// Few messages, but huge ones.
setInterval(() => parent.postMessage("x".repeat(50_000_000), "*"), 500);
