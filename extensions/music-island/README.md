# MusicIsland 浏览器扩展

一个扩展，两项功能：

1. **桌面端连接器**：把 Apple Music 网页的曲目、封面、播放状态发给 MusicIsland 桌面应用（灵动岛、托盘、全局快捷键），并在网页上执行桌面端发来的播放、暂停、切歌、跳转命令。取代 WebNowPlaying 扩展，见 [ADR-006](../../docs/adr/ADR-006-own-extension.md)。
2. **画中画悬浮窗**：不需要桌面应用，在网页右下角点「打开悬浮窗」，用浏览器自带的画中画小窗控制播放，见 [ADR-004](../../docs/adr/ADR-004-pip-prototype.md)。

## 安装

1. 在 Chrome 地址栏打开 `chrome://extensions`，或在 Edge 打开 `edge://extensions`。
2. 打开「开发者模式」，点击「加载已解压的扩展程序」，选择本说明所在的 `extensions/music-island` 文件夹（直接包含 `manifest.json`）。
3. 确认扩展 ID 是 `kcoejfcmhdjaogmgecodpfdcmojmmplp`。桌面端只接受这个 ID 和 WebNowPlaying 扩展的连接。
4. 打开或刷新 [Apple Music 网页播放器](https://music.apple.com/)。

扩展直接从文件夹加载，无需编译。更新代码后，在扩展管理页重新加载 MusicIsland，再刷新 Apple Music 网页。

如果之前为 MusicIsland 装过 WebNowPlaying 并添加了 7391 端口的自定义 adapter，请删掉那个 adapter 或停用 WebNowPlaying，否则两个扩展会同时上报同一个标签页。

## 连接桌面端

- 启动 MusicIsland 桌面应用（`music-island.exe`）。扩展会自动连接 `ws://127.0.0.1:7391`，无需设置。
- 点浏览器工具栏里的 MusicIsland 图标可以看到连接状态和正在上报的标签页数量；桌面端改了端口时，在这里填同一个端口。
- 桌面端没启动时，扩展每隔几秒重试，不会弹窗或报错。
- 只上报 `https://music.apple.com/` 标签页，其他网站（包括 YouTube）不会被读取或控制。

## 画中画悬浮窗

- 悬浮窗控制打开它的那一个 Apple Music 标签页。切到其他标签页时可继续操作。
- 关闭小窗后歌曲继续播放。刷新或关闭来源标签页会结束小窗，重新打开网页后可再次点击「打开悬浮窗」。
- 如果播放器暂无曲目，先从网页选一首歌。如果显示「网页未确认操作」，检查网页播放器是否仍能正常播放或切歌。
- 需要 Chrome 或 Edge 116 以上（[Document Picture-in-Picture API](https://developer.chrome.com/docs/web-platform/document-picture-in-picture)）。

## 权限与隐私

| 权限 | 用途 |
|---|---|
| 在 `https://music.apple.com/*` 上运行 | 读取播放器状态、执行控制命令 |
| `https://*.mzstatic.com/*` | 下载当前曲目封面（Apple 的封面服务器），缩到 512px 后发给本机桌面端 |
| `alarms` | 浏览器停掉扩展后台后定时唤醒，重新连接桌面端 |
| `storage` | 保存桌面端端口 |

- 数据只发往本机 `127.0.0.1`，不发往任何外部服务器。
- 不读取 Cookie、Apple ID、登录令牌或媒体文件；只读取播放器公开的曲目信息和播放状态。

## 文件

| 路径 | 内容 |
|---|---|
| `manifest.json` | MV3 清单。`key` 字段固定扩展 ID，上架商店前需去掉 |
| `connector/page.js` | 页面脚本：读取 MusicKit 状态、执行命令 |
| `connector/bridge.js` | 内容脚本：页面脚本与扩展后台之间的消息转发 |
| `connector/sw.js` | 扩展后台：与桌面端的 WebSocket 连接、封面、命令路由、重连 |
| `connector/wnp.js` | 协议编码（WebNowPlaying rev3） |
| `player.js` | 画中画悬浮窗 |
| `popup.html` / `popup.js` | 工具栏弹窗：连接状态与端口 |

测试在 [`extensions/test`](../test)：单元测试 `npm test`；端到端测试 `npm run e2e`（需要先 `cargo build -p mi-probe -p mi-desktop`，桌面端测试还需要 X 显示和 `MI_DESKTOP` 环境变量）。端到端测试使用**模拟的** Apple Music 页面，不代表真机结果。
