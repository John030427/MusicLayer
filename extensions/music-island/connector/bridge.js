// Isolated-world content script: relays between page.js (MAIN world) and the service worker.
// The port to the service worker also wakes it after Chrome has stopped it for being idle.
(() => {
  "use strict";
  const FROM_PAGE = "music-island:page";
  const TO_PAGE = "music-island:bridge";
  let port = null;
  let stopped = false;

  function toPage(msg) {
    window.postMessage({ source: TO_PAGE, ...msg }, location.origin);
  }

  function connect() {
    if (stopped) return;
    try {
      port = chrome.runtime.connect({ name: "music-island-page" });
    } catch {
      // The extension was reloaded or removed: this script is orphaned.
      stopped = true;
      return;
    }
    port.onMessage.addListener((msg) => {
      if (msg?.type === "command" && Number.isInteger(msg.id)) {
        toPage({ type: "command", id: msg.id, event: msg.event, data: msg.data });
      }
    });
    port.onDisconnect.addListener(() => {
      port = null;
      setTimeout(connect, 1000);
    });
    // A new service worker knows nothing about this tab yet.
    toPage({ type: "resend" });
  }

  window.addEventListener("message", (e) => {
    if (e.source !== window || e.origin !== location.origin) return;
    const d = e.data;
    if (!d || d.source !== FROM_PAGE) return;
    let msg;
    if (d.type === "state") msg = { type: "state", state: d.state ?? null };
    else if (d.type === "result" && Number.isInteger(d.id)) {
      msg = { type: "result", id: d.id, ok: d.ok === true, error: typeof d.error === "string" ? d.error.slice(0, 60) : "" };
    }
    else return;
    try {
      port?.postMessage(msg);
    } catch {
      port = null;
    }
  });

  connect();
})();
