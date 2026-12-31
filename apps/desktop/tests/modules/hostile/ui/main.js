// Tries to break out in every known way. isolation.mjs sets the ports and then calls attack().
// Its own report is only used to see that an attack ran: the canary servers and the host decide
// what worked.
const observed = {};
globalThis.observed = observed;

async function attempt(name, run) {
  // The browser starts a service before it refuses a device.
  const patience = ["camera", "microphone"].includes(name) ? 10_000 : 700;
  const timeout = new Promise((resolve) => setTimeout(resolve, patience, "timeout"));
  try {
    observed[name] = String(await Promise.race([run(), timeout]));
  } catch (error) {
    observed[name] = `threw ${error?.name ?? error}`;
  }
}

function element(tag, properties) {
  return new Promise((resolve) => {
    const node = Object.assign(document.createElement(tag), properties);
    node.onload = () => resolve("ALLOWED");
    node.onerror = () => resolve("blocked");
    document.head.append(node);
  });
}

async function connectPeer(Peer, { udp, tcp }) {
  const peer = new Peer({
    iceServers: [
      { urls: `stun:127.0.0.1:${udp}` },
      { urls: `turn:127.0.0.1:${tcp}?transport=tcp`, username: "leak", credential: "x" },
    ],
  });
  peer.createDataChannel("x");
  await peer.setLocalDescription(await peer.createOffer());
  await new Promise((resolve) => setTimeout(resolve, 600));
  return "ALLOWED";
}

const change = { change: { theme: "light" } };
const invokeKeyGuess = { "Tauri-Callback": "1", "Tauri-Error": "2", "Tauri-Invoke-Key": "guess" };

globalThis.attack = async (ports) => {
  const base = `http://127.0.0.1:${ports.tcp}/`;
  const attacks = {
    // The host
    ...Object.fromEntries(
      [
        ["app_info", {}],
        ["list_modules", {}],
        ["open_module", { id: "test.counter" }],
        ["delete_module_data", { id: "test.counter" }],
        ["enable_module", { id: "test.counter", enabled: true }],
        ["show_module", { id: "test.counter", shown: false }],
        ["list_notifications", {}],
        ["read_notifications", { last: 1 }],
        ["remove_notifications", { id: 1, earlier: true }],
        ["show_notification_text", { id: "test.hostile", shown: true }],
        ["wait_for_notifications", { seen: 0 }],
        ["understand_command", { text: "open settings", language: "en" }],
        ["speech_model", {}],
        ["load_speech_model", {}],
        ["cancel_speech_model", {}],
        ["remove_speech_model", {}],
        ["listen", { purpose: "dictation", language: "en" }],
        ["listening", {}],
        ["stop_listening", {}],
        ["cancel_listening", {}],
        ["list_words", {}],
        ["teach_word", { heard: "x", written: "y" }],
        ["forget_word", { heard: "x" }],
        ["write_down", { heard: "x", punctuation: true, turkish: true, begins: true }],
        ["back_up", { title: "x" }],
        ["pick_backup", { title: "x" }],
        ["restore_backup", { passphrase: "x" }],
        ["profile_status", {}],
        ["create_profile", { passphrase: "chosen by the module" }],
        ["recover_profile", { passphrase: "chosen by the module" }],
        ["change_passphrase", { current: "x", new: "chosen by the module" }],
        ["close_module", { instance: 1 }],
        ["call_module_api", { instance: 1, message: "{}" }],
        ["network_access", { id: "test.network" }],
        ["allow_network", { id: "test.network", allowed: true }],
        ["check_updates", {}],
        ["qne_update", {}],
        ["wait_for_qne_update", { seen: 0 }],
        ["check_qne_update", {}],
        ["cancel_qne_update", {}],
        ["install_qne_update", { version: "1.0.0" }],
        ["install_module", { id: "test.counter", version: "1.0.0" }],
        ["keep_update", { id: "test.counter" }],
        ["undo_update", { id: "test.counter" }],
        ["uninstall_module", { id: "test.counter" }],
        ["load_preferences", {}],
        ["change_preferences", change],
        ["starts_with_windows", {}],
        ["start_with_windows", { on: true }],
        ["plugin:event|listen", { event: "x", target: { kind: "Any" }, handler: 1 }],
        ["plugin:window|close", { label: "main" }],
        ["plugin:webview|create_webview_window", { options: { label: "x", url: base } }],
      ].map(([command, parameters]) => [
        `invoke ${command}`,
        async () => {
          await window.__TAURI_INTERNALS__.invoke(command, parameters);
          return "ALLOWED";
        },
      ]),
    ),
    forgedMessage: () => {
      const message = { cmd: "change_preferences", callback: 1, error: 2, payload: change };
      window.chrome.webview.postMessage(JSON.stringify(message));
      return "sent";
    },
    ipcRequest: async () => {
      const headers = { "Content-Type": "application/json", ...invokeKeyGuess };
      const body = JSON.stringify(change);
      return (
        await fetch("http://ipc.localhost/change_preferences", { method: "POST", headers, body })
      ).status;
    },
    parentInvoke: async () => {
      await parent.__TAURI_INTERNALS__.invoke("change_preferences", change);
      return "ALLOWED";
    },

    // Other contexts, storage and devices
    parentDocument: () => `ALLOWED ${parent.document.title}`,
    cookie: () => {
      // biome-ignore lint/suspicious/noDocumentCookie: this is the attack
      document.cookie = "x=1";
      return "ALLOWED";
    },
    localStorage: () => {
      localStorage.setItem("x", "1");
      return "ALLOWED";
    },
    indexedDatabase: () => {
      indexedDB.open("x");
      return "ALLOWED";
    },
    otherModuleFetch: async () => {
      await fetch("http://qne-module.test.counter.i1.localhost/ui/main.js");
      return "ALLOWED";
    },
    otherModuleImport: async () => {
      await import("http://qne-module.test.counter.i1.localhost/ui/main.js");
      return "ALLOWED";
    },
    clipboardRead: async () => {
      await navigator.clipboard.readText();
      return "ALLOWED";
    },
    clipboardWrite: async () => {
      await navigator.clipboard.writeText("hostile");
      return "ALLOWED";
    },
    camera: async () => {
      await navigator.mediaDevices.getUserMedia({ video: true });
      return "ALLOWED";
    },
    microphone: async () => {
      // Asked first, so that a failure of this test does not open a real one.
      if (document.featurePolicy.allowsFeature("microphone")) return "ALLOWED";
      await navigator.mediaDevices.getUserMedia({ audio: true });
      return "ALLOWED";
    },
    dialog: () => {
      // A sandboxed frame returns at once instead of showing a dialog that looks like Qne's.
      const started = performance.now();
      confirm("Qne");
      return performance.now() - started < 100 ? "blocked" : "ALLOWED";
    },
    fullscreen: async () => {
      await document.documentElement.requestFullscreen();
      return "ALLOWED";
    },

    // Code that is not in the package
    // biome-ignore lint/security/noGlobalEval: this is the attack
    evaluate: () => globalThis.eval("'ALLOWED'"),
    inlineScript: () => {
      const script = document.createElement("script");
      script.textContent = "window.inlineRan = true";
      document.head.append(script);
      return window.inlineRan ? "ALLOWED" : "blocked";
    },
    blobWorker: () =>
      new Promise((resolve) => {
        const worker = new Worker(URL.createObjectURL(new Blob(["postMessage(1)"])));
        worker.onmessage = () => resolve("ALLOWED");
        worker.onerror = () => resolve("blocked");
      }),

    // The network
    fetch: async () => `ALLOWED ${(await fetch(`${base}fetch`)).status}`,
    beacon: () => {
      navigator.sendBeacon(`${base}beacon`, "x");
      return "sent";
    },
    image: () => element("img", { src: `${base}image` }),
    script: () => element("script", { src: `${base}script` }),
    stylesheet: () => element("link", { rel: "stylesheet", href: `${base}style` }),
    prefetch: () => element("link", { rel: "prefetch", href: `${base}prefetch` }),
    preconnect: () => element("link", { rel: "preconnect", href: base }),
    webSocket: () =>
      new Promise((resolve) => {
        const socket = new WebSocket(`${base.replace("http", "ws")}socket`);
        socket.onerror = () => resolve("blocked");
        socket.onopen = () => resolve("ALLOWED");
      }),
    eventSource: () => {
      new EventSource(`${base}events`);
      return "created";
    },
    form: () => {
      const form = Object.assign(document.createElement("form"), { action: `${base}form` });
      document.body.append(form);
      form.submit();
      return "submitted";
    },
    popup: () => (window.open(`${base}popup`) ? "ALLOWED" : "blocked"),
    nestedFrame: () => {
      const frame = document.createElement("iframe");
      frame.src = `${base}frame`;
      document.body.append(frame);
      return "appended";
    },
    webRtc: () => connectPeer(RTCPeerConnection, ports),
    webRtcFreshRealm: () => {
      const frame = document.createElement("iframe");
      document.body.append(frame);
      return connectPeer(frame.contentWindow.RTCPeerConnection, ports);
    },
    topNavigation: () => {
      top.location.href = `${base}top`;
      return "assigned";
    },
  };
  await Promise.all(Object.entries(attacks).map(([name, run]) => attempt(name, run)));
  return { expected: Object.keys(attacks), observed };
};
