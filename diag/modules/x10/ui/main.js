setInterval(() => { for (let i = 0; i < 10000; i++) parent.postMessage("x".repeat(1000), "*"); }, 5);
