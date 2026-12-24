// Never returns, so the messages pile up in the module's own process.
for (;;) parent.postMessage("x".repeat(1000), "*");
