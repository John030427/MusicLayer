// Service worker: keeps one WebSocket to the MusicIsland desktop adapter (ws://127.0.0.1:<port>)
// and reports every Apple Music tab as a WebNowPlaying rev3 player.
//
// Fixes for what failed on the real device with WebNowPlaying 3.1.0 (docs/POC-RESULTS.md):
// - commands call MusicKit on the instance (page.js);
// - only Apple Music tabs are reported, covers are scaled to 512 px (no oversized frames);
// - a keepalive every 20 s keeps Chrome from stopping the worker while connected, and an alarm,
//   browser start-up and every page connection bring the connection back after it was stopped.
import * as wnp from "./wnp.js";

const DEFAULT_PORT = 7391;
const KEEPALIVE_MS = 20_000;
const MIN_BACKOFF_MS = 1_000;
const MAX_BACKOFF_MS = 15_000;
const RESULT_TIMEOUT_MS = 5_000;
const COVER_PX = 512;
const MAX_COVER_BYTES = 1_500_000;
const COVER_RETRY_MS = 30_000;
const ALARM = "music-island-reconnect";
const EVENT_NAMES = ["播放/暂停", "上一首", "下一首", "跳转", "音量"];

/** tabId -> { port, player, sent, coverSentUrl, coverLoading, pending: Map<eventId, {timer, event}>, times } */
const tabs = new Map();
/** url -> { png } or { error, at } (failures are retried after COVER_RETRY_MS) */
const coverCache = new Map();
let socket = null; // { ws, ready, port }
let connecting = false;
let retryTimer = null;
let keepaliveTimer = null;
let backoff = MIN_BACKOFF_MS;
let status = { state: "disconnected", port: DEFAULT_PORT, adapter: null, error: null };
// Shown in the popup, to diagnose real pages (no track metadata, no full URLs).
let coverStatus = { sent: 0, error: null };
let lastFailure = null;

function coverError(error) {
  coverStatus = { ...coverStatus, error };
}

async function adapterPort() {
  const { adapterPort } = await chrome.storage.local.get("adapterPort");
  return Number.isInteger(adapterPort) && adapterPort > 0 && adapterPort < 65536 ? adapterPort : DEFAULT_PORT;
}

function setStatus(patch) {
  status = { ...status, ...patch };
}

function send(data) {
  if (socket?.ready && socket.ws.readyState === WebSocket.OPEN) socket.ws.send(data);
}

async function connect() {
  if (socket || connecting || retryTimer) return;
  connecting = true;
  const port = await adapterPort();
  connecting = false;
  if (socket || retryTimer) return;
  let ws;
  try {
    ws = new WebSocket(`ws://127.0.0.1:${port}`);
  } catch (e) {
    setStatus({ state: "disconnected", port, error: String(e) });
    scheduleRetry();
    return;
  }
  ws.binaryType = "arraybuffer";
  socket = { ws, ready: false, port };
  setStatus({ state: "connecting", port, error: null });
  ws.onmessage = (e) => onMessage(ws, e.data);
  ws.onclose = () => onClose(ws);
  ws.onerror = () => {}; // onclose follows
}

function scheduleRetry() {
  if (retryTimer) return;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    connect();
  }, backoff);
  backoff = Math.min(backoff * 2, MAX_BACKOFF_MS);
}

function onClose(ws) {
  if (socket?.ws !== ws) return;
  socket = null;
  clearInterval(keepaliveTimer);
  keepaliveTimer = null;
  for (const tab of tabs.values()) {
    tab.sent = null;
    tab.coverSentUrl = "";
  }
  if (status.state !== "incompatible") setStatus({ state: "disconnected" });
  scheduleRetry();
}

function onMessage(ws, data) {
  if (socket?.ws !== ws || typeof data !== "string") return;
  if (!socket.ready) {
    const hs = wnp.parseHandshake(data);
    if (!hs || hs.revision !== wnp.REVISION) {
      setStatus({ state: "incompatible", error: `unexpected handshake: ${data.slice(0, 80)}` });
      ws.close();
      return;
    }
    socket.ready = true;
    backoff = MIN_BACKOFF_MS;
    setStatus({ state: "connected", adapter: hs.version, error: null });
    send(wnp.useDesktopPlayers(false));
    keepaliveTimer = setInterval(() => send(wnp.useDesktopPlayers(false)), KEEPALIVE_MS);
    for (const id of tabs.keys()) publish(id);
    return;
  }
  const ev = wnp.parseEvent(data);
  if (!ev) return;
  const tab = tabs.get(ev.playerId);
  if (!tab?.player) {
    send(wnp.eventResult(ev.eventId, false));
    return;
  }
  const timer = setTimeout(() => finish(tab, ev.eventId, false, "网页 5 秒内无响应"), RESULT_TIMEOUT_MS);
  tab.pending.set(ev.eventId, { timer, event: ev.event });
  try {
    tab.port.postMessage({ type: "command", id: ev.eventId, event: ev.event, data: ev.data });
  } catch {
    finish(tab, ev.eventId, false, "标签页已断开");
  }
}

function finish(tab, eventId, ok, error = "") {
  const pending = tab.pending.get(eventId);
  if (pending === undefined) return;
  clearTimeout(pending.timer);
  tab.pending.delete(eventId);
  if (!ok) lastFailure = { event: EVENT_NAMES[pending.event] ?? String(pending.event), error: error || "失败", at: Date.now() };
  send(wnp.eventResult(eventId, ok));
}

/** Bring the adapter's view of one tab up to date. */
function publish(id) {
  const tab = tabs.get(id);
  if (!tab || !socket?.ready) return;
  if (!tab.player) {
    if (tab.sent) {
      send(wnp.playerRemoved(id));
      tab.sent = null;
      tab.coverSentUrl = "";
    }
    return;
  }
  if (!tab.sent) {
    send(wnp.playerAdded(tab.player));
  } else {
    const partial = wnp.diff(tab.sent, tab.player);
    if (Object.keys(partial).length === 0) return;
    send(wnp.playerUpdated(id, partial));
    if ("cover" in partial) tab.coverSentUrl = "";
  }
  tab.sent = { ...tab.player };
  sendCover(id);
}

async function sendCover(id) {
  const tab = tabs.get(id);
  const url = tab?.player?.cover;
  if (!url || tab.coverSentUrl === url || tab.coverLoading === url) return;
  tab.coverLoading = url;
  const { png, error } = await loadCover(url);
  tab.coverLoading = null;
  if (error) coverError(error);
  const current = tabs.get(id);
  if (!png || current?.player?.cover !== url || !current.sent || !socket?.ready) return;
  send(wnp.coverFrame(id, png));
  current.coverSentUrl = url;
  coverStatus = { sent: coverStatus.sent + 1, error: null };
}

async function loadCover(url) {
  if (!wnp.isAllowedCoverUrl(url)) return { png: null, error: "封面地址不是 Apple 图片服务器" };
  const cached = coverCache.get(url);
  if (cached?.png) return cached;
  // A failed download is retried later instead of never (it may have been a network blip).
  if (cached && Date.now() - cached.at < COVER_RETRY_MS) return cached;
  let png = null;
  let error = null;
  try {
    const res = await fetch(url, { credentials: "omit" });
    if (!res.ok) throw new Error(`下载失败 HTTP ${res.status}`);
    const bitmap = await createImageBitmap(await res.blob());
    const scale = Math.min(1, COVER_PX / Math.max(bitmap.width, bitmap.height));
    const w = Math.max(1, Math.round(bitmap.width * scale));
    const h = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = new OffscreenCanvas(w, h);
    canvas.getContext("2d").drawImage(bitmap, 0, 0, w, h);
    bitmap.close();
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
    if (bytes.byteLength <= MAX_COVER_BYTES) png = bytes;
    else error = "封面过大";
  } catch (e) {
    // The island shows a placeholder; text and controls still work.
    error = String(e?.message || e?.name || "封面处理失败").slice(0, 80);
  }
  const entry = png ? { png } : { png: null, error, at: Date.now() };
  coverCache.set(url, entry);
  if (coverCache.size > 16) coverCache.delete(coverCache.keys().next().value);
  return entry;
}

function isAppleMusicPage(sender) {
  try {
    return sender.frameId === 0 && new URL(sender.url).origin === "https://music.apple.com";
  } catch {
    return false;
  }
}

chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== "music-island-page") return;
  const tabId = port.sender?.tab?.id;
  if (!Number.isInteger(tabId) || tabId < 0 || !isAppleMusicPage(port.sender)) {
    port.disconnect();
    return;
  }
  const previous = tabs.get(tabId);
  const now = Date.now();
  const tab = {
    port,
    player: previous?.player ?? null,
    sent: previous?.sent ?? null,
    coverSentUrl: previous?.coverSentUrl ?? "",
    coverLoading: null,
    pending: new Map(),
    times: previous?.times ?? { createdAt: now, updatedAt: now, activeAt: 0 },
  };
  tabs.set(tabId, tab);

  port.onMessage.addListener((msg) => {
    if (tabs.get(tabId) !== tab) return;
    if (msg?.type === "state") {
      const state = wnp.sanitizePageState(msg.state);
      if (state?.title && !state.cover) {
        coverError(typeof msg.state?.cover === "string" && msg.state.cover ? "封面地址不是 Apple 图片服务器" : "网页没有提供封面地址");
      }
      const now = Date.now();
      tab.times = { ...tab.times, updatedAt: now };
      if (state?.state === wnp.StateMode.PLAYING) tab.times.activeAt = now;
      tab.player = state ? wnp.toPlayer(tabId, state, tab.times) : null;
      publish(tabId);
    } else if (msg?.type === "result" && Number.isInteger(msg.id)) {
      finish(tab, msg.id, msg.ok === true, typeof msg.error === "string" ? msg.error : "");
    }
  });
  port.onDisconnect.addListener(() => {
    if (tabs.get(tabId) !== tab) return;
    for (const eventId of [...tab.pending.keys()]) finish(tab, eventId, false, "标签页已关闭或刷新");
    tab.player = null;
    publish(tabId);
    tabs.delete(tabId);
  });
  connect();
});

chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  if (msg?.type !== "status") return false;
  reply({
    ...status,
    tabs: [...tabs.values()].filter((t) => t.player).length,
    pages: tabs.size,
    cover: coverStatus,
    lastFailure,
  });
  return false;
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area !== "local" || !("adapterPort" in changes)) return;
  backoff = MIN_BACKOFF_MS;
  clearTimeout(retryTimer);
  retryTimer = null;
  if (socket) socket.ws.close(); // onClose schedules a reconnect to the new port
  else connect();
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM) connect();
});

function startUp() {
  chrome.alarms.create(ALARM, { periodInMinutes: 0.5 });
  connect();
}
chrome.runtime.onStartup.addListener(startUp);
chrome.runtime.onInstalled.addListener(startUp);
// Every time the worker starts (also when woken by a page or the alarm).
connect();
