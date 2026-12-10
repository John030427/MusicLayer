"use strict";

const LABELS = {
  connected: "已连接桌面端",
  connecting: "正在连接桌面端…",
  disconnected: "未连接桌面端（请启动 MusicIsland）",
  incompatible: "桌面端版本不兼容",
};

async function refresh() {
  let s;
  try {
    s = await chrome.runtime.sendMessage({ type: "status" });
  } catch {
    s = null;
  }
  const state = document.getElementById("state");
  state.dataset.state = s?.state ?? "disconnected";
  state.textContent = `${LABELS[s?.state] ?? LABELS.disconnected}（127.0.0.1:${s?.port ?? "?"}）`;
  const idle = (s?.pages ?? 0) - (s?.tabs ?? 0);
  document.getElementById("tabs").textContent =
    `正在上报的 Apple Music 标签页：${s?.tabs ?? 0}` + (idle > 0 ? `（另有 ${idle} 个未在播放）` : "");
  const cover = s?.cover;
  document.getElementById("cover").textContent = cover?.error
    ? `封面：${cover.error}`
    : cover?.sent ? `封面：已发送 ${cover.sent} 张` : "";
  const f = s?.lastFailure;
  document.getElementById("failure").textContent = f
    ? `上次失败：${f.event}（${f.error}，${new Date(f.at).toLocaleTimeString()}）`
    : "";
  document.getElementById("error").textContent = s?.error ?? "";
}

async function init() {
  const { adapterPort } = await chrome.storage.local.get("adapterPort");
  const input = document.getElementById("port");
  input.value = adapterPort ?? 7391;
  document.getElementById("form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const port = Number(input.value);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return;
    await chrome.storage.local.set({ adapterPort: port });
    setTimeout(refresh, 500);
  });
  refresh();
  setInterval(refresh, 1000);
}

init();
