# ADR-006：自有浏览器扩展作为数据源

- 状态：已实现；Linux 自动化测试通过，**Windows 真机未验证**
- 日期：2026-12-10
- 相关：[ADR-001](ADR-001-wnp-integration.md)、[ADR-004](ADR-004-pip-prototype.md)、[POC-RESULTS](../POC-RESULTS.md)、[WNP 协议笔记](../WNP-PROTOCOL.md)

## 背景

Phase 0 真机（Windows 11 + Chrome，WebNowPlaying 3.1.0）结果：

- 能读取曲目和状态，但播放、暂停、上下首、跳转 **0/20**。根因在扩展：`sites/AppleMusic.ts` 把 MusicKit 方法从实例上取下来再调用，丢了 `this`。上游最新提交（`764878b`，2025-07）仍是这样，等扩展更新解决不了。
- 开着 YouTube 时，扩展把原尺寸封面转成 PNG（超过 2 MiB）发过来，adapter 断开连接，扩展立刻重连再发，循环（R11）。
- 扩展后台（MV3 service worker）空闲 30 秒被浏览器停掉，重开浏览器后不会自动重连（R14、R16）。

用户决定自己做插件（2026-12-10）。

## 决定

`extensions/music-island` 同时包含两部分：

1. **连接器**（新增）：替代 WebNowPlaying，向桌面端说 **WNP rev3 协议**。桌面端 `mi-wnp` 不需要改协议，WNP 扩展仍可作为备选数据源。
2. **画中画悬浮窗**（ADR-004 原型，保留）：不依赖桌面端。

连接器结构：

| 文件 | 运行环境 | 职责 |
|---|---|---|
| `connector/page.js` | 页面主世界（`"world": "MAIN"`） | 每 500ms 读 `MusicKit.getInstance()`；命令**在实例上调用**（`kit.pause()`）；结果回给 bridge |
| `connector/bridge.js` | 内容脚本隔离世界 | `window.postMessage` ↔ `chrome.runtime` 端口，校验 `source` 与 `origin` |
| `connector/sw.js` | 扩展后台（module service worker） | 一条 WebSocket 连 `ws://127.0.0.1:<端口>`；每个 Apple Music 标签页一个 rev3 player；封面下载、缩放、发送；命令路由与 5 秒结果超时 |
| `connector/wnp.js` | 纯函数 | rev3 编码/解码、页面数据校验；Node 单元测试覆盖 |

针对真机问题的处理：

| 真机问题 | 处理 |
|---|---|
| 控制 0/20 | `page.js` 只在实例上调用 MusicKit 方法。e2e 测试的模拟页面在 `this` 不对时直接抛错，把问题重新引入会让测试失败（已验证） |
| 封面超限死循环（R11） | 只上报 Apple Music 标签页；封面只从 `*.mzstatic.com` 取，缩到 512px、上限 1.5MB。adapter 侧也改为只丢弃超限封面、不断开连接 |
| 后台被停、不自动重连（R14、R16） | 连上后每 20 秒发一次 `4 0`（Chrome 116+ 收发 WebSocket 消息会重置空闲计时）；`chrome.alarms` 每 30 秒、浏览器启动、每次页面连接都会尝试重连；断线退避 1→15 秒 |

安全：

- manifest 的 `key` 固定扩展 ID（`kcoejfcmhdjaogmgecodpfdcmojmmplp`），Chrome 和 Edge 解压加载时 ID 相同。`chrome-extension://kcoejfcmhdjaogmgecodpfdcmojmmplp` 加入 `mi-wnp` 默认 Origin 白名单。私钥未入库；**上架商店前要去掉 `key`**，改用商店分配的 ID。
- 公钥公开意味着别的扩展也能用同一 ID。白名单防的是网页冒充（网页无法伪造 `chrome-extension://` Origin），不防用户自己装的恶意扩展。这与 WNP 扩展的情况相同。
- 权限：`alarms`、`storage`、`https://*.mzstatic.com/*`（下载封面）。内容脚本只匹配 `https://music.apple.com/*`。不读 Cookie、账号或令牌。

## 后果

- 用户需要以“开发者模式 → 加载已解压的扩展程序”安装，直到上架商店。
- Apple 改动 MusicKit 网页接口时连接器会失效，需要自己维护。页面脚本只用了 `getInstance`、`nowPlayingItem`、`isPlaying`/`playbackState`、`currentPlaybackTime/Duration`、`volume`、`capabilities`、五个控制方法，以及封面地址的几个来源（`formatArtworkURL`、`artwork.url` 模板、`artworkURL`、页面的 Media Session 封面，见 POC-RESULTS §9.3）。
- 不复制 WNP 扩展代码；协议按 [WNP-PROTOCOL](../WNP-PROTOCOL.md) 独立实现（见 NOTICE）。

## 验证

已运行（Linux，Chromium 1.63 headless，**模拟页面**）：

- `extensions/test` 单元测试 8 个；
- e2e：扩展 + 模拟页面 + 真实 `mi-probe auto`，14 条命令全部确认；另一网站上的同款模拟页面不被上报、不被调用；adapter 重启后扩展自动重连；
- e2e：真实桌面应用 + 真实全局快捷键 + 点击灵动岛（见 ADR-007）。

**未运行**：真实 Apple Music 页面、Edge、Windows、登录后的订阅播放、MV3 空闲 30 秒后的保活（Playwright 附加调试器时浏览器不会停掉 service worker，无法在自动化中验证）。步骤见 [PHASE0-RUNBOOK §8](../PHASE0-RUNBOOK.md)。
