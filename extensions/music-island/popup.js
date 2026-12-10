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
  document.getElementById("tabs").textContent = `正在上报的 Apple Music 标签页：${s?.tabs ?? 0}`;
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
