"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const ACTIONS = [
  ["toggle_play_pause", "播放/暂停"],
  ["previous", "上一首"],
  ["next", "下一首"],
  ["toggle_island", "显示/隐藏灵动岛"],
];
const DEFAULT_KEYS = {
  toggle_play_pause: "Ctrl+Alt+Shift+Space",
  previous: "Ctrl+Alt+Shift+PageUp",
  next: "Ctrl+Alt+Shift+PageDown",
  toggle_island: null,
};
const STATUS_TEXT = {
  error: ["端口无法监听", "bad"],
  stopped: ["已停止", "bad"],
  listening: ["正在监听，等待浏览器扩展连接", "warn"],
  no_source: ["扩展已连接，没有正在播放的 Apple Music 标签页", "warn"],
  choose_source: ["有多个 Apple Music 标签页，请选择", "warn"],
  ready: ["已连接 Apple Music", "ok"],
};
// Machine-readable reasons from the core; unknown ones are not shown raw.
const REASON_TEXT = {
  port_in_use: "端口被占用",
  listen_failed: "监听失败",
  starting: "正在启动",
  waiting_for_extension: "",
  heartbeat_timeout: "心跳超时",
  protocol_mismatch: "收到无法识别的消息，扩展版本可能不兼容",
};

let settings = null;
let keys = {};

function renderView(v) {
  const [text, cls] = STATUS_TEXT[v.status] ?? ["未知", ""];
  const reasonText = v.reason ? REASON_TEXT[v.reason] ?? "" : "";
  const reason = reasonText ? `（${reasonText}）` : "";
  const degraded = v.connection === "degraded" ? " · 连接不稳定" : "";
  $("conn-state").textContent = text + reason + degraded;
  $("conn-dot").className = `dot ${cls}`;
  $("conn-port").textContent = `127.0.0.1:${v.port}`;
  $("conn-clients").textContent = String(v.clients);
  $("conn-source").textContent = v.source
    ? `Apple Music · ${v.source.browser ?? "浏览器（未识别）"}（由 User-Agent 推断）`
    : v.stale ? "已断开（显示最后状态）" : "无";
  $("retry").hidden = v.status !== "error";
  // Ambiguous: the candidates. Otherwise every Apple Music tab, so the user can switch (PRD F02).
  const list = v.candidates.length ? v.candidates.map((c) => ({ ...c, current: false })) : v.sources ?? [];
  $("choose").hidden = list.length < 2 && v.candidates.length === 0;
  $("choose-title").textContent = v.candidates.length ? "选择要控制的标签页：" : "Apple Music 标签页（点击切换）：";
  $("choose-list").replaceChildren(
    ...list.map((c, i) => {
      const b = document.createElement("button");
      const state = c.playback === "playing" ? " · 播放中" : c.playback === "paused" ? " · 已暂停" : "";
      b.textContent = `${c.browser ?? "浏览器"} ${i + 1}${state}${c.current ? "（当前）" : ""}`;
      b.disabled = c.current;
      b.addEventListener("click", () => invoke("select_source", { key: c.key }).catch((e) => alert(String(e))));
      return b;
    }),
  );
}

function prettyKey(code) {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (code.startsWith("Arrow")) return code.slice(5);
  return code;
}

function renderKeys(statuses) {
  const byAction = Object.fromEntries((statuses ?? []).map((s) => [s.action, s]));
  $("keys").replaceChildren(
    ...ACTIONS.map(([action, label]) => {
      const tr = document.createElement("tr");
      const name = document.createElement("td");
      name.textContent = label;
      const cell = document.createElement("td");
      const input = document.createElement("input");
      input.value = keys[action] ?? "";
      input.placeholder = "未绑定";
      input.setAttribute("aria-label", `${label}的快捷键`);
      input.readOnly = true;
      input.addEventListener("focus", () => input.classList.add("recording"));
      input.addEventListener("blur", () => input.classList.remove("recording"));
      input.addEventListener("keydown", (e) => {
        e.preventDefault();
        if (["Backspace", "Delete", "Escape"].includes(e.code) && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
          keys[action] = null;
          input.value = "";
          return;
        }
        if (["Control", "Alt", "Shift", "Meta", "OS"].some((m) => e.key === m)) return;
        const mods = [];
        if (e.ctrlKey) mods.push("Ctrl");
        if (e.altKey) mods.push("Alt");
        if (e.shiftKey) mods.push("Shift");
        if (e.metaKey) mods.push("Super");
        const combo = [...mods, prettyKey(e.code)].join("+");
        keys[action] = combo;
        input.value = combo;
      });
      cell.append(input);
      const st = document.createElement("td");
      const badge = document.createElement("span");
      const s = byAction[action];
      if (!s || !s.accelerator) {
        badge.className = "badge off";
        badge.textContent = "未绑定";
      } else if (s.registered) {
        badge.className = "badge ok";
        badge.textContent = "已注册";
      } else {
        badge.className = "badge bad";
        badge.textContent = s.error ?? "未注册";
      }
      st.append(badge);
      tr.append(name, cell, st);
      return tr;
    }),
  );
}

function fill(s) {
  settings = s;
  const c = s.config;
  keys = { ...c.hotkeys };
  $("config-note").hidden = !s.config_note;
  $("config-note").textContent = s.config_note ?? "";
  $("island-enabled").checked = c.island.enabled;
  $("hover-expand").checked = c.island.hover_expand;
  $("handle-max").checked = c.island.shrink_over_maximized;
  $("hide-full").checked = c.island.hide_in_fullscreen;
  $("when-idle").value = c.island.when_idle;
  const mon = $("monitor");
  mon.replaceChildren(new Option("主显示器", ""), ...s.monitors.map((m) => new Option(m, m)));
  mon.value = c.island.monitor ?? "";
  $("top-margin").value = c.island.top_margin;
  $("port").value = c.adapter.port;
  $("autostart").checked = s.autostart === true;
  $("autostart").disabled = s.autostart == null;
  $("config-path").textContent = s.config_path;
  $("version").textContent = s.version;
  $("origins").textContent = s.allowed_origins.join("、");
  $("save").disabled = !s.can_save;
  renderKeys(s.hotkeys);
}

function collect() {
  const c = structuredClone(settings.config);
  c.hotkeys = { ...keys };
  c.island.enabled = $("island-enabled").checked;
  c.island.hover_expand = $("hover-expand").checked;
  c.island.shrink_over_maximized = $("handle-max").checked;
  c.island.hide_in_fullscreen = $("hide-full").checked;
  c.island.when_idle = $("when-idle").value;
  c.island.monitor = $("monitor").value || null;
  c.island.top_margin = Math.max(0, Math.min(200, Number($("top-margin").value) || 0));
  const port = Number($("port").value);
  if (Number.isInteger(port) && port >= 1024 && port <= 65535) c.adapter.port = port;
  return c;
}

$("save").addEventListener("click", async () => {
  const out = $("save-result");
  try {
    const r = await invoke("save_settings", { config: collect() });
    const msgs = [];
    msgs.push(r.saved ? "已保存" : `未保存：${r.error}`);
    for (const k of r.reverted) {
      const label = ACTIONS.find(([a]) => a === k.action)?.[1] ?? k.action;
      msgs.push(`「${label}」的 ${k.accelerator} 无法注册（${k.error}），已保留原快捷键`);
    }
    if (r.restart_needed) msgs.push("端口修改在重启应用后生效");
    out.textContent = msgs.join("；");
    out.className = r.saved && r.reverted.length === 0 ? "ok" : "bad";
    fill(await invoke("get_settings"));
    renderKeys(r.hotkeys);
  } catch (e) {
    out.textContent = String(e);
    out.className = "bad";
  }
});

$("keys-default").addEventListener("click", () => {
  keys = { ...DEFAULT_KEYS };
  renderKeys(settings?.hotkeys);
});

$("autostart").addEventListener("change", async (e) => {
  try {
    e.target.checked = await invoke("set_autostart", { enabled: e.target.checked });
  } catch (err) {
    e.target.checked = !e.target.checked;
    $("save-result").textContent = `开机启动设置失败：${err}`;
    $("save-result").className = "bad";
  }
});

$("copy-diag").addEventListener("click", async () => {
  const d = await invoke("diagnostics");
  const text = JSON.stringify(d, null, 2);
  try {
    await navigator.clipboard.writeText(text);
    $("copy-result").textContent = "已复制（不含曲目信息）";
  } catch {
    $("copy-result").textContent = "无法写入剪贴板";
  }
});

$("retry").addEventListener("click", () =>
  invoke("retry_adapter").catch((e) => {
    $("copy-result").textContent = `仍无法监听：${REASON_TEXT[e] || e}`;
  }));

$("quit").addEventListener("click", () => invoke("quit"));

(async () => {
  await listen("view", (e) => renderView(e.payload));
  fill(await invoke("get_settings"));
  renderView((await invoke("get_state")).view);
})();
