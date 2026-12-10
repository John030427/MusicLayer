// Runs in the Apple Music page's own JavaScript world (manifest "world": "MAIN") so it can use
// MusicKit, the API the web player itself is built on. Talks to bridge.js with window messages.
//
// MusicKit methods must be called on the instance (`kit.pause()`): taken off the instance they
// lose `this` and fail. That is the WebNowPlaying 3.1.0 bug found on the real device.
(() => {
  "use strict";
  if (window.__musicIslandPage) return;
  window.__musicIslandPage = true;

  const FROM_PAGE = "music-island:page";
  const TO_PAGE = "music-island:bridge";
  const POLL_MS = 500;
  const CALL_GRACE_MS = 1500;
  // Matches StateMode in wnp.js.
  const PLAYING = 0;
  const PAUSED = 1;
  const STOPPED = 2;

  const kit = () => {
    try {
      return window.MusicKit?.getInstance?.() ?? null;
    } catch {
      return null;
    }
  };
  const num = (v) => (typeof v === "number" && Number.isFinite(v) ? v : 0);
  const SIZE = "512";
  const fill = (url) => url.replace("{w}", SIZE).replace("{h}", SIZE).replace("{c}", "bb").replace("{f}", "jpg");

  // Several sources, because the real page left the island without covers when only
  // MusicKit.formatArtworkURL was used (real device E02). The service worker still accepts only
  // https URLs on Apple's mzstatic.com image servers.
  function coverUrl(item, attrs) {
    const art = attrs.artwork;
    if (art) {
      try {
        const url = window.MusicKit?.formatArtworkURL?.(art, 512, 512);
        if (typeof url === "string" && url) return fill(url);
      } catch {
        // fall through
      }
      if (typeof art.url === "string" && art.url) return fill(art.url);
    }
    if (typeof item.artworkURL === "string" && item.artworkURL) return fill(item.artworkURL);
    // The page's own Media Session metadata (what Windows shows in its media flyout).
    const list = navigator.mediaSession?.metadata?.artwork;
    if (list?.length) {
      const side = (a) => Math.max(0, ...String(a.sizes ?? "").split(/\s+/).map((s) => parseInt(s, 10) || 0));
      const best = [...list].sort((a, b) => Math.abs(side(a) - 512) - Math.abs(side(b) - 512))[0];
      if (typeof best?.src === "string") return best.src;
    }
    return "";
  }

  function read() {
    const mk = kit();
    if (!mk) return null;
    const item = mk.nowPlayingItem;
    if (!item) return null;
    const attrs = item.attributes ?? {};
    let cover = "";
    try {
      cover = coverUrl(item, attrs);
    } catch {
      cover = "";
    }
    const playing = typeof mk.isPlaying === "boolean" ? mk.isPlaying : mk.playbackState === 2;
    const caps = mk.capabilities ?? {};
    const can = (name) => (typeof caps[name] === "boolean" ? caps[name] : true);
    return {
      title: attrs.name ?? item.title ?? "",
      artist: attrs.artistName ?? item.artistName ?? "",
      album: attrs.albumName ?? item.albumName ?? "",
      cover,
      state: playing ? PLAYING : PAUSED,
      // Whole seconds, like the official extension; avoids a message per poll while playing.
      position: Math.round(num(mk.currentPlaybackTime)),
      duration: Math.round(num(mk.currentPlaybackDuration)),
      volume: Math.round(num(mk.volume) * 100),
      canSetState: can("canPause"),
      canSkipPrevious: can("canSkipToPreviousItem"),
      canSkipNext: can("canSkipToNextItem"),
      canSetPosition: can("canSeek"),
      canSetVolume: can("canSetVolume"),
    };
  }

  let last = "";
  function report(force) {
    const state = read();
    const json = JSON.stringify(state);
    if (!force && json === last) return;
    last = json;
    window.postMessage({ source: FROM_PAGE, type: "state", state }, location.origin);
  }

  /** Resolves to "" when the page accepted the call, otherwise to a short reason. */
  async function execute(event, data) {
    const mk = kit();
    if (!mk) return "no MusicKit";
    let call;
    switch (event) {
      case 0: // SET_STATE
        if (data === PLAYING) call = mk.play();
        else if (data === PAUSED) call = mk.pause();
        else if (data === STOPPED) call = typeof mk.stop === "function" ? mk.stop() : mk.pause();
        else return "bad state";
        break;
      case 1:
        call = mk.skipToPreviousItem();
        break;
      case 2:
        call = mk.skipToNextItem();
        break;
      case 3:
        if (!(data >= 0)) return "bad position";
        call = mk.seekToTime(data);
        break;
      case 4:
        mk.volume = Math.min(Math.max(data / 100, 0), 1);
        return "";
      default:
        return "unknown event";
    }
    // A rejection is a failure. A call still pending after the grace period counts as accepted:
    // the desktop side confirms commands by the state change, never by this result.
    return Promise.race([
      Promise.resolve(call).then(
        () => "",
        (e) => String(e?.name || e?.message || "rejected").slice(0, 60),
      ),
      new Promise((resolve) => setTimeout(() => resolve(""), CALL_GRACE_MS)),
    ]);
  }

  window.addEventListener("message", async (e) => {
    if (e.source !== window || e.origin !== location.origin) return;
    const d = e.data;
    if (!d || d.source !== TO_PAGE) return;
    if (d.type === "resend") {
      report(true);
      return;
    }
    if (d.type !== "command" || !Number.isInteger(d.id)) return;
    let error;
    try {
      error = await execute(d.event, d.data);
    } catch (e) {
      error = String(e?.name || "exception").slice(0, 60);
    }
    window.postMessage({ source: FROM_PAGE, type: "result", id: d.id, ok: !error, error }, location.origin);
    report(false);
  });

  setInterval(() => report(false), POLL_MS);
  report(true);
})();
