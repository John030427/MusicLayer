// Island front end. Renders the View pushed by the Rust side (the only source of truth) and turns
// hover and clicks into requests; the Rust side decides the actual mode and window size.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const body = document.body;

let view = null;
let mode = "collapsed";
let cfg = { hover_expand: true, hover_expand_ms: 180, hover_collapse_ms: 450, strip_hover_ms: 300 };
let coverBase = "micover://localhost/";
let pinned = false;
let hovering = false;
let hoverTimer = 0;
let leaveTimer = 0;
// Progress interpolation between the page's once-a-second updates.
let posBase = 0;
let posAt = 0;
let lastCommandKey = null;
let transient = "";
let transientTimer = 0;

const NOTICES = {
  starting: ["正在启动", "正在打开本机连接端口……"],
  error: ["无法连接浏览器", "本机端口 {port} 无法监听，可能被其他程序占用。可在设置中换一个端口，并在浏览器扩展中同步修改。"],
  stopped: ["连接已停止", "本机连接端口已关闭。"],
  listening: ["等待浏览器扩展", "在 Chrome 或 Edge 中安装 MusicIsland 扩展，并打开 Apple Music 网页。端口 {port}。"],
  // Also shown for an open tab with nothing loaded (e.g. right after a reload): MusicKit has no
  // current item to report then (real device E09).
  no_source: ["没有正在播放的 Apple Music", "扩展已连接。在 music.apple.com 上播放一首歌；刷新网页后需要在网页上重新播放。"],
  choose_source: ["选择要控制的标签页", "检测到多个 Apple Music 标签页，选择一个："],
};

const COMMAND_TEXT = {
  timeout: "结果未知",
  failed: { provider_failed: "网页未执行该操作", source_changed: "来源已变化，未执行", send_failed: "发送失败" },
  rejected: {
    not_connected: "未连接浏览器",
    connection_degraded: "连接不稳定，稍后再试",
    no_source: "没有可控制的 Apple Music",
    ambiguous_source: "请先选择标签页",
    stale_generation: "状态已变化，请重试",
    source_not_allowed: "该来源不允许控制",
    unsupported: "网页不支持此操作",
    busy: "上一个操作还在进行",
    state_unknown: "播放状态未知",
    invalid_argument: "参数无效",
  },
};

function fmt(s) {
  if (!Number.isFinite(s) || s < 0) return "0:00";
  s = Math.floor(s);
  const m = Math.floor(s / 60);
  const h = Math.floor(m / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m % 60).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

function commandText(st) {
  if (!st) return "";
  if (st.status === "timeout") return COMMAND_TEXT.timeout;
  if (st.status === "failed") return COMMAND_TEXT.failed[st.reason] ?? "操作失败";
  if (st.status === "rejected") return COMMAND_TEXT.rejected[st.reason] ?? "操作未执行";
  return "";
}

function showTransient(text) {
  transient = text;
  clearTimeout(transientTimer);
  transientTimer = setTimeout(() => {
    transient = "";
    render();
  }, 2500);
  render();
}

function position() {
  const m = view?.media;
  if (!m || m.position_s == null) return null;
  const live = m.playback === "playing" && !view.stale;
  const p = live ? posBase + (Date.now() - posAt) / 1000 : posBase;
  return m.duration_s ? Math.min(p, m.duration_s) : p;
}

function setCover(img, hash) {
  const url = hash ? coverBase + hash : "";
  if (!url) {
    img.hidden = true;
    img.removeAttribute("src");
    // Forget the key too: the next cover may have identical bytes (same hash) and must still show.
    delete img.dataset.hash;
  } else if (img.dataset.hash !== hash) {
    img.dataset.hash = hash;
    img.src = url;
    img.hidden = false;
  }
}

function renderProgress() {
  const m = view?.media;
  const p = position();
  const has = p != null && m?.duration_s > 0;
  body.classList.toggle("has-progress", has);
  if (!has) return;
  const pct = `${Math.min(100, (p / m.duration_s) * 100)}%`;
  $("fill").style.width = pct;
  $("c-fill").style.width = pct;
  $("s-fill").style.width = pct;
  $("pos").textContent = fmt(p);
  $("dur").textContent = fmt(m.duration_s);
  $("bar").setAttribute("aria-valuemax", String(m.duration_s));
  $("bar").setAttribute("aria-valuenow", String(Math.floor(p)));
}

function render() {
  if (!view) return;
  const v = view;
  const m = v.media;
  const statusKey = v.reason === "starting" ? "starting" : v.status;
  for (const c of [...body.classList]) if (c.startsWith("status-")) body.classList.remove(c);
  body.classList.add(`status-${v.status}`);
  body.classList.toggle("no-media", !m);
  body.classList.toggle("stale", v.stale);
  body.classList.toggle("playing", m?.playback === "playing" && !v.stale);
  body.classList.toggle("paused", !!m && m.playback !== "playing");
  body.classList.toggle("has-cover", !!m?.cover);
  body.classList.toggle("transient", !!transient);
  const showNotice = !m || (v.status === "choose_source");
  body.classList.toggle("show-media", !showNotice);
  body.classList.toggle("show-notice", showNotice);

  // Collapsed line.
  const notice = NOTICES[statusKey] ?? NOTICES.listening;
  let line = m ? (m.title || "未知曲目") : notice[0];
  if (transient) line = transient;
  else if (m && v.stale) line = `${m.title || "未知曲目"} · 已断开`;
  $("c-line").textContent = line;
  for (const img of document.querySelectorAll(".art-small, .art-big")) setCover(img, m?.cover ?? "");

  // Expanded media pane.
  $("title").textContent = m?.title || "未知曲目";
  $("artist").textContent = m?.artist ?? "";
  $("album").textContent = m?.album ?? "";
  $("toggle").title = m?.playback === "playing" ? "暂停" : "播放";
  $("toggle").setAttribute("aria-label", $("toggle").title);
  $("toggle").disabled = !v.can.toggle;
  $("previous").disabled = !v.can.previous;
  $("next").disabled = !v.can.next;
  $("bar").classList.toggle("seekable", v.can.seek);
  let status = "";
  let warn = false;
  if (transient) {
    status = transient;
    warn = true;
  } else if (v.stale) {
    status = "连接已断开 · 显示的是最后状态";
    warn = true;
  } else if (v.connection === "degraded") {
    status = v.reason === "protocol_mismatch" ? "扩展版本可能不兼容" : "连接不稳定";
    warn = true;
  } else if (m) {
    status = m.playback === "playing" ? "正在播放" : m.playback === "paused" ? "已暂停" : "";
    if (v.source?.browser) status += `${status ? " · " : ""}${v.source.browser}`;
  }
  // Several Apple Music tabs: the settled selection stays (PRD F02), but the user can switch.
  const sources = v.sources ?? [];
  const at = sources.findIndex((s) => s.current);
  $("switch").hidden = sources.length < 2 || !m || v.stale;
  $("switch-n").textContent = sources.length > 1 ? `${at + 1}/${sources.length}` : "";
  $("status").textContent = status;
  $("status").classList.toggle("warn", warn);
  renderProgress();

  // Notice pane.
  $("notice-title").textContent = notice[0];
  $("notice-text").textContent = notice[1].replace("{port}", String(v.port));
  $("retry").hidden = v.status !== "error" || v.reason === "starting";
  const choices = $("choices");
  choices.replaceChildren(
    ...v.candidates.map((c, i) => {
      const b = document.createElement("button");
      b.className = "chip";
      b.textContent = `${c.browser ?? "浏览器"} ${i + 1}${c.playback === "playing" ? " · 播放中" : ""}`;
      b.addEventListener("click", (e) => {
        e.stopPropagation();
        invoke("select_source", { key: c.key }).catch((err) => showTransient(String(err)));
      });
      return b;
    }),
  );
  $("pin").hidden = !pinned || mode !== "expanded";
}

function applyView(v, initial = false) {
  const m = v.media;
  if (m?.position_s != null) {
    posBase = m.position_s;
    posAt = Date.now();
  }
  // Each command result is shown once, including a later final state of the same command
  // (accepted -> timeout). Hotkey commands show up here too.
  const lc = v.last_command;
  const key = lc ? `${lc.id}:${lc.status.status}` : null;
  if (key !== lastCommandKey) {
    lastCommandKey = key;
    const text = initial ? "" : commandText(lc?.status);
    if (text) {
      view = v;
      showTransient(text);
      return;
    }
  }
  view = v;
  render();
}

// ---- hover, click, pin ----------------------------------------------------------------------

function request(r) {
  invoke("island_request", { request: r, pinned }).catch(() => {});
}

function scheduleHover() {
  clearTimeout(hoverTimer);
  if (!hovering || pinned) return;
  // The strip opens the controls directly (the Rust side also watches the pointer there).
  if (mode === "strip") hoverTimer = setTimeout(() => request("expanded"), cfg.strip_hover_ms);
  else if (mode === "collapsed" && cfg.hover_expand) hoverTimer = setTimeout(() => request("expanded"), cfg.hover_expand_ms);
}

const island = $("island");
island.addEventListener("mouseenter", () => {
  hovering = true;
  clearTimeout(leaveTimer);
  scheduleHover();
});
// Fallback for a missed mouseenter, e.g. when the window grew or appeared under the pointer.
island.addEventListener("mousemove", () => {
  if (hovering) return;
  hovering = true;
  clearTimeout(leaveTimer);
  scheduleHover();
});
island.addEventListener("mouseleave", () => {
  hovering = false;
  clearTimeout(hoverTimer);
  clearTimeout(leaveTimer);
  if (!pinned) leaveTimer = setTimeout(() => request("rest"), cfg.hover_collapse_ms);
});
// Clicking the island (not a control) pins it open; clicking again releases it (PRD §4.1).
island.addEventListener("click", (e) => {
  if (e.target.closest("button, .bar")) return;
  pinned = !pinned;
  request(pinned ? "expanded" : hovering ? "expanded" : "rest");
  render();
});

async function send(action, extra = {}) {
  const v = view;
  if (!v) return;
  const btn = action === "seek" ? null : document.querySelector(`[data-action="${action}"]`);
  btn?.classList.add("busy");
  try {
    const r = await invoke("control", {
      action,
      source: v.source?.key ?? null,
      generation: v.source?.generation ?? null,
      positionS: extra.positionS ?? null,
    });
    const text = commandText(r.status);
    if (text) showTransient(text);
  } catch (err) {
    showTransient(String(err));
  } finally {
    btn?.classList.remove("busy");
  }
}

for (const btn of document.querySelectorAll("[data-action]")) {
  btn.addEventListener("click", (e) => {
    e.stopPropagation();
    send(btn.dataset.action);
  });
}

$("bar").addEventListener("click", (e) => {
  e.stopPropagation();
  const d = view?.media?.duration_s;
  if (!view?.can.seek || !d) return;
  const r = $("bar").getBoundingClientRect();
  const frac = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  send("seek", { positionS: Math.round(frac * d) });
});

$("switch").addEventListener("click", (e) => {
  e.stopPropagation();
  const sources = view?.sources ?? [];
  if (sources.length < 2) return;
  const next = sources[(sources.findIndex((s) => s.current) + 1) % sources.length];
  invoke("select_source", { key: next.key })
    .then(() => showTransient(`已切换到${next.browser ?? "另一个"}标签页`))
    .catch((err) => showTransient(String(err)));
});

$("open-settings").addEventListener("click", (e) => {
  e.stopPropagation();
  invoke("open_settings");
});
$("retry").addEventListener("click", (e) => {
  e.stopPropagation();
  invoke("retry_adapter").catch((err) => showTransient(String(err)));
});

// ---- wiring -----------------------------------------------------------------------------------

function setMode(layout) {
  const m = layout.mode;
  mode = m;
  body.dataset.mode = m === "hidden" ? "collapsed" : m;
  // Grown out of the strip: hangs from the top edge of the screen.
  body.classList.toggle("flush", !!layout.flush);
  if (m !== "expanded" && pinned && m !== "hidden") pinned = false;
  render();
  scheduleHover();
}

setInterval(() => {
  if (body.classList.contains("playing") && mode !== "hidden") renderProgress();
}, 1000);

(async () => {
  await listen("view", (e) => applyView(e.payload));
  await listen("island-mode", (e) => setMode(e.payload));
  await listen("island-config", (e) => { cfg = e.payload; });
  const init = await invoke("get_state");
  cfg = init.island;
  coverBase = init.platform === "windows" ? "http://micover.localhost/" : "micover://localhost/";
  applyView(init.view, true);
  setMode(init.mode);
})();
