// Many tiny messages without a break for WebView2: they pile up in its browser process.
setInterval(() => {
  for (let i = 0; i < 20_000; i++) parent.postMessage("x", "*");
}, 5);
