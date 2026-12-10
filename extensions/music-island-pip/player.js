(() => {
  "use strict";

  const zh = navigator.language.toLowerCase().startsWith("zh");
  const t = (chinese, english) => zh ? chinese : english;
  const controls = {
    previous: ".previous button.skip__button",
    next: ".next button.skip__button",
    play: "button.playback-play__play",
    pause: "button.playback-play__pause",
  };

  function readPlayer() {
    const root = document.querySelector('[data-testid="chrome-player"]');
    const find = selector => {
      const button = root?.querySelector(selector);
      return button && !button.disabled && !button.closest('[aria-hidden="true"]') ? button : null;
    };
    const play = find(controls.play);
    const pause = find(controls.pause);
    const metadata = navigator.mediaSession?.metadata;
    const lcd = root?.querySelector('[data-testid="lcd-metadata"]');
    const lines = lcd?.querySelectorAll('[data-testid="marquee-text-container"]');
    const lineText = line => line?.querySelector('[data-testid="marquee-text-item"]')?.textContent.trim();
    const title = lineText(lines?.[0]) || metadata?.title || "";
    const artist = lineText(lines?.[1]) || metadata?.artist || "";
    const art = root?.querySelector('[data-testid="player-lcd-artwork"] img');
    const audio = root ? document.querySelector("audio") : null;

    return {
      title,
      artist,
      artwork: art?.currentSrc || metadata?.artwork?.at(-1)?.src || "",
      track: JSON.stringify([title, artist, metadata?.album]),
      position: audio?.currentTime ?? null,
      playing: Boolean(pause),
      toggle: pause || play,
      previous: find(controls.previous),
      next: find(controls.next),
    };
  }

  function coverUrl(value) {
    try {
      const url = new URL(value);
      if (url.protocol === "https:" && url.hostname.endsWith(".mzstatic.com") &&
          !url.username && !url.password) return url.href;
    } catch {
      // Artwork is optional while the Apple Music player loads.
    }
    return "";
  }

  function populate(pip, launcherStatus) {
    const doc = pip.document;
    doc.documentElement.lang = zh ? "zh-CN" : "en";
    doc.title = "MusicIsland";
    const styling = doc.createElement("style");
    styling.textContent = windowStyle;
    doc.head.append(styling);

    // This template is static. Apple Music strings are assigned via textContent.
    doc.body.innerHTML = '<main id="music-island-player">' +
      '<div class="track-row"><div class="cover"><span aria-hidden="true">♫</span><img id="art" alt="" referrerpolicy="no-referrer" hidden></div>' +
      '<div class="track-info"><p id="track"></p><p id="artist"></p></div></div>' +
      '<div class="transport">' +
      '<button id="previous" type="button"><i class="icon" aria-hidden="true"></i></button>' +
      '<button id="toggle" type="button"><i class="icon" aria-hidden="true"></i></button>' +
      '<button id="next" type="button"><i class="icon" aria-hidden="true"></i></button></div>' +
      '<p id="status" role="status"></p></main>';

    const track = doc.getElementById("track");
    const artist = doc.getElementById("artist");
    const art = doc.getElementById("art");
    const status = doc.getElementById("status");
    const buttons = {
      previous: doc.getElementById("previous"),
      toggle: doc.getElementById("toggle"),
      next: doc.getElementById("next"),
    };
    const label = (button, name) => {
      button.title = name;
      button.setAttribute("aria-label", name);
    };
    label(buttons.previous, t("上一首", "Previous track"));
    label(buttons.next, t("下一首", "Next track"));
    art.addEventListener("error", () => { art.hidden = true; });

    let pending = null;
    let feedback = "";
    let artwork = "";

    function sync() {
      const player = readPlayer();
      if (pending) {
        const before = pending.before;
        const confirmed = pending.action === "toggle"
          ? player.toggle && player.playing !== before.playing
          : player.title && (player.track !== before.track ||
            (pending.action === "previous" && before.position > 3 &&
              player.position !== null && player.position <= 3));
        if (confirmed) {
          pending = null;
        } else if (performance.now() >= pending.deadline) {
          pending = null;
          feedback = t("网页未确认操作", "Apple Music did not confirm");
        }
      }

      const title = player.title || t("暂无曲目", "Nothing playing");
      const subtitle = player.artist || "Apple Music";
      if (track.textContent !== title) track.textContent = track.title = title;
      if (artist.textContent !== subtitle) artist.textContent = artist.title = subtitle;
      const url = coverUrl(player.artwork);
      if (artwork !== url) {
        artwork = url;
        art.hidden = !url;
        if (url) art.src = url;
        else art.removeAttribute("src");
      }

      buttons.toggle.dataset.playing = String(player.playing);
      label(buttons.toggle, player.playing ? t("暂停", "Pause") : t("播放", "Play"));
      for (const [action, button] of Object.entries(buttons)) {
        button.disabled = Boolean(pending) || !player[action];
      }
      const message = pending ? t("等待网页响应…", "Waiting for Apple Music…")
        : feedback || (player.title
          ? (player.playing ? t("播放中", "Playing") : t("已暂停", "Paused"))
          : t("先在 Apple Music 网页播放一首歌", "Start a track on Apple Music"));
      if (status.textContent !== message) status.textContent = message;
    }

    for (const [action, button] of Object.entries(buttons)) {
      button.addEventListener("click", event => {
        if (!event.isTrusted || pending) return;
        const before = readPlayer();
        feedback = "";
        if (before[action]) {
          pending = { action, before, deadline: performance.now() + 4000 };
          before[action].click();
        }
        sync();
      });
    }

    sync();
    const timer = pip.setInterval(sync, 350);
    pip.addEventListener("pagehide", () => {
      pip.clearInterval(timer);
      launcherStatus.textContent = "";
    }, { once: true });
  }

  const windowStyle = `
    :root {
      color-scheme: dark;
      font: 14px "Segoe UI", system-ui, sans-serif;
      background: #121821;
      color: #f7f8fa;
    }
    * { box-sizing: border-box; }
    body { margin: 0; }
    p { margin: 0; }

    #music-island-player {
      min-height: 100vh;
      display: grid;
      align-content: center;
      gap: 12px;
      padding: 14px 18px;
      background: radial-gradient(ellipse at top left, #2b3743 0, transparent 70%), #121821;
    }
    .track-row { display: flex; align-items: center; gap: 13px; min-width: 0; }
    .cover {
      flex: 0 0 54px;
      height: 54px;
      position: relative;
      overflow: hidden;
      display: grid;
      place-items: center;
      border-radius: 11px;
      background: #313e4e;
      color: #ffd0c2;
      font: 29px system-ui;
    }
    .cover img {
      position: absolute;
      inset: 0;
      width: 100%;
      height: 100%;
      object-fit: cover;
    }
    .track-info { min-width: 0; }
    #track, #artist { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    #track { font-size: 16px; font-weight: 650; line-height: 1.4; }
    #artist { margin-top: 3px; font-size: 12px; color: #b9c3ce; }

    .transport { display: flex; align-items: center; justify-content: center; gap: 10px; }
    .transport button {
      display: grid;
      place-items: center;
      width: 42px;
      height: 36px;
      border: 1px solid #465363;
      border-radius: 12px;
      background: #202936;
      color: #f7f8fa;
      cursor: pointer;
    }
    .transport button:hover:not(:disabled) { background: #344354; }
    .transport button:focus-visible { outline: 2px solid #fff; outline-offset: 2px; }
    .transport button:disabled { opacity: .44; cursor: default; }
    #toggle {
      width: 57px;
      height: 39px;
      border-color: transparent;
      background: #ffb7a5;
      color: #22202a;
    }
    #toggle:hover:not(:disabled) { background: #ffd1c6; }

    .icon { display: block; position: relative; width: 16px; height: 16px; }
    .icon::before {
      content: "";
      position: absolute;
      top: 2px;
      left: 4px;
      border: 6px solid transparent;
      border-left: 9px solid currentColor;
      border-right: 0;
    }
    #toggle[data-playing="true"] .icon::before {
      left: 3px;
      width: 4px;
      height: 12px;
      border: 0;
      border-inline: 3px solid currentColor;
    }
    #previous .icon { transform: scaleX(-1); }
    #previous .icon::before, #next .icon::before { left: 2px; }
    #previous .icon::after, #next .icon::after {
      content: "";
      position: absolute;
      top: 2px;
      right: 2px;
      width: 2px;
      height: 12px;
      background: currentColor;
    }
    #status { min-height: 15px; color: #b9c3ce; font-size: 11px; text-align: center; }

    @media (max-height: 150px) {
      #music-island-player { gap: 6px; padding: 8px 12px; }
      .cover { flex-basis: 40px; height: 40px; }
    }
  `;

  const api = window.documentPictureInPicture;
  if (!api || document.getElementById("music-island-launcher")) return;

  const host = document.createElement("div");
  host.id = "music-island-launcher";
  const shadow = host.attachShadow({ mode: "open" });
  const style = document.createElement("style");
  style.textContent = `
    :host {
      all: initial;
      position: fixed;
      z-index: 2147483646;
      right: 20px;
      bottom: 24px;
      display: flex;
      flex-direction: column;
      align-items: flex-end;
      gap: 6px;
      font: 13px system-ui, sans-serif;
    }
    button {
      padding: 8px 13px;
      border: 1px solid #657181;
      border-radius: 999px;
      background: #181f29;
      color: #fff;
      box-shadow: 0 3px 14px #0004;
      font: inherit;
      cursor: pointer;
    }
    button:hover { background: #2b3643; }
    button:focus-visible { outline: 2px solid #ce5740; outline-offset: 2px; }
    span { padding: 6px 9px; border-radius: 6px; background: #181f29; color: #fff; }
    span:empty { display: none; }
  `;
  const launcher = document.createElement("button");
  launcher.type = "button";
  launcher.textContent = t("打开悬浮窗", "Open Mini Player");
  const launcherStatus = document.createElement("span");
  launcherStatus.setAttribute("role", "status");
  shadow.append(style, launcherStatus, launcher);
  document.body.append(host);

  launcher.addEventListener("click", async event => {
    if (!event.isTrusted) return;
    launcherStatus.textContent = "";
    if (api.window) {
      api.window.focus();
      return;
    }

    launcher.disabled = true;
    let pip;
    try {
      pip = await api.requestWindow({ width: 335, height: 165 });
      populate(pip, launcherStatus);
    } catch {
      pip?.close();
      launcherStatus.textContent = t("无法打开悬浮窗，请重试", "Could not open the mini player. Try again.");
    } finally {
      launcher.disabled = false;
    }
  });
})();
