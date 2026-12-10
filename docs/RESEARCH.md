# MusicIsland 项目调研报告

版本：v0.2 | 日期：2026-12-10 | 状态：桌面研究 + WNP 源码核实（§8），未进行 Windows 真机实测

## 1. 执行摘要

Apple Music Web 已经提供合法的账号授权、曲库和播放能力，用户痛点并非缺少音乐源，而是控制界面被限制在浏览器中。MusicIsland 的机会是把网页播放状态抽象为统一的数据模型，将灵动岛、悬浮窗、快捷键与托盘做成可独立启停的组件。优先支持 Windows 11、Edge/Chrome，尤其适合双屏办公、开发、游戏间隙的音乐控制。

推荐路线：以 WebNowPlaying (WNP) 自定义适配器作为网页精准控制的唯一 MVP 通道，Tauri 2 + Rust + React/TypeScript 提供桌面交互层。WNP 官方适配器库为 C，无语言绑定；源码核实后（§8）决定用 Rust 原生实现其 rev3 协议（ADR-001）。Windows Global System Media Transport Controls (GSMTC) 无法区分浏览器内的标签页，**不作为 MVP 控制降级**；Apple Music Windows 官方应用可经 GSMTC 按应用 ID 识别，列为 P1 条件能力。先验证最小控制闭环再建设 UI。

## 2. 调研方法与证据边界

依据 GitHub 仓库 README、项目官方文档和 Microsoft/Tauri API 文档，查询于 2026-12-10。以下为公开资料声明与设计分析，不代表安装、性能、安全审计或实际兼容性测试。Star 数仅是抓取时的热度参考，不等于可靠性；未查明的许可和能力不作确定判断。后续开发时锁定具体 tag/commit，并记录 LICENSE、依赖、维护状态和实测结果。

## 3. 竞品及参考项目

| 项目 | 类型 | 已有能力（资料声明） | 可借鉴方向 | 边界 |
|---|---|---|---|---|
| [WebNowPlaying](https://github.com/keifufu/WebNowPlaying) | 浏览器扩展及适配器生态 | 网站播放信息与控制，官方支持列表含 Apple Music | 首选通信层、自定义 adapter、capabilities | C 库集成待验证；歌词、收藏等不能由“完整支持”直接推定 |
| [Glance](https://github.com/AksharS07/glance) | 浏览器增强 | 灵动岛、同步歌词、PiP、封面取色 | 折叠/展开动画、信息层级、PiP | 小型项目；系统级自定义全局快捷键需实测 |
| [SynQ](https://github.com/SynQApp/Extension) | 网页音乐扩展 | 跨网站 mini player、播放控制与链接转换 | 便携播放器、跨页面控制 | 并非针对 Windows 桌面；实际快捷键作用域待验 |
| [WinIslands](https://github.com/JudeKwong/WinIslands) | Windows 灵动岛 | 系统媒体状态、模块化桌面交互、快捷键 | 原生窗口、托盘、模块开关 | 系统媒体会话未必能精确区分浏览器中的 Apple Music |
| [NowPlaying](https://github.com/quentinperou/NowPlaying) | Windows 媒体组件 | 任务栏、悬浮组件、OBS overlay | 任务栏邻接设计、多窗口布局 | 任务栏集成依赖系统版本及实现方式，非 MVP |
| [MusicFloat](https://github.com/Adudumax/MusicFloat) | Windows overlay | SMTC、快捷键、手柄控制 | 游戏环境、快捷键设置 | 网页收藏能力未证实；独占全屏不可保证覆盖 |
| [windows-media-widget](https://github.com/GerardoFC8/windows-media-widget) | Tauri 媒体组件 | Tauri、SMTC、Core Audio、置顶卡片 | Rust Windows API、轻量窗口、音量路径 | 代码成熟度与可靠性需审查；MIT 声明需锁定版本核对 |
| [Cider 1](https://github.com/ciderapp/Cider) | 独立 Apple Music 客户端 | Electron/Vue，完整音乐客户端体验 | 音乐产品交互参考 | AGPL-3.0，旧版生命周期风险；不作为基础代码 |
| [Cider 2](https://github.com/ciderapp/Cider-2) | 独立音乐客户端 | Apple Music 客户端体验 | 视觉和信息架构参考 | 专有许可证，不复用代码或资产 |
| Apple Music Windows 官方应用（Microsoft Store） | 官方桌面客户端 | 完整播放；以独立应用注册系统媒体会话（待真机核实） | 可作为第二个“可验证”来源（按应用 ID） | 不是 Web；需求范围待定（PRD §8） |
| Rainmeter + [WebNowPlaying-Rainmeter](https://github.com/keifufu/WebNowPlaying-Rainmeter) 皮肤生态 | 桌面小部件 | 与本项目**同一数据源**，已有大量 now-playing 皮肤 | 最接近的现成方案；差异化需说明 | 无灵动岛/多窗口交互、无命令确认与来源选择语义 |
| [FluentFlyout](https://github.com/unchihugo/FluentFlyout) 等系统媒体浮窗 | Windows 媒体浮窗 | 基于 GSMTC 的媒体控制浮窗 | 浮窗动效、系统风格 | 同样受限于浏览器只暴露一个会话 |

调研时可见的 GitHub 热度快照：Glance 8 Stars、SynQ 167、WinIslands 84、WebNowPlaying 126、MusicFloat 4；不同页面抓取时间并非一致，不进行星数排名决策。

**差异化**（相对 Rainmeter + WNP 与 GSMTC 浮窗）：只控制经扩展认证的目标源、命令有“已执行/已确认/结果未知”的真实反馈、来源选择规则可持久化、窗口不抢焦点并主动避让全屏与顶部标签栏。

## 4. 技术路线比较

| 路线 | 精确定位 Apple Music Web | 系统级悬浮/快捷键 | 集成成本 | 结论 |
|---|---|---|---|---|
| 仅浏览器扩展 + Document PiP | 高（有站点适配器时） | 部分；快捷键受浏览器机制限制 | 低 | 可快速原型，不作为最终桌面架构 |
| 仅 GSMTC | 低；Chrome/Edge 通常只暴露一个随标签切换的会话 | 高 | 低到中 | 不作 MVP 控制降级；仅可用于 Apple Music Windows 应用（按应用 ID） |
| WNP 自定义适配器 + Tauri | 高：扩展按站点上报播放器名称，Origin 可校验 | 高 | 中 | 首选；Rust 原生实现 rev3（ADR-001） |
| 自建 MV3 扩展 + Tauri | 高，需维护网站选择器/接口 | 高 | 高 | WNP 无法满足关键需求时再做 |
| Electron 封装 Apple Music Web | 高（同一容器） | 高 | 中到高 | 可能涉及登录、网页兼容、DRM 运行环境；非首选 |
| MusicKit 自建播放器 | 不再沿用既有网页会话 | 高 | 高 | 另一个产品方向，需要授权、开发者配置和播放验证 |

Tauri 不是音频播放引擎，原生 WebView2 只渲染本项目的本地 UI。浏览器继续处理 Apple Music；避免将远程站点加载进具有本地系统权限的 WebView。

## 5. 可行性验证设计（Phase 0）

1. 在 Windows 11 分别以 Edge、Chrome 打开官方网页并登录用户自己的有效账号；同时播放一个非 Apple Music 媒体源，测试来源识别。
2. 安装官方 WNP 扩展，通过设置添加自定义 adapter；核对 adapter library 文档、ABI、版本协商、本地监听和安全行为。
3. 建立真实的只读状态快照，再测试 play、pause、previous、next、seek；记录是否支持及 ACK/状态确认路径。收藏、随机、循环、音量、歌词逐个记录，不把缺失能力伪装成成功。
4. 测试浏览器后台、最小化、多个标签页、刷新、睡眠恢复、关闭网页、关闭浏览器和网络波动；验证断开状态不滞留为正常播放。
5. 两个 Apple Music 标签页并存时的来源区分与选择；核实扩展握手的实际 Origin 与 User-Agent。
6. Apple Music Windows 应用：是否出现在系统媒体会话、应用 ID 与可用能力，仅记录，不实现。
7. ~~比较 C library FFI 与独立 helper~~ 已由源码审计完成，见 ADR-001（Rust 原生实现）。若真机证明 WNP 不能提供安全、准确的接入，才启动最小权限自建扩展的 ADR。
8. UI 技术验证：Tauri/WebView2 非激活窗口、透明区域点击穿透、混合 DPI 定位、前台全屏检测（见 ROADMAP PH0-08）。

通过门槛：真实网页标题/艺人/播放状态可同步；前后台播放暂停及切歌可验证；源冲突不会误控；刷新后恢复；断开可感知。进度拖拽和高级功能单独记录，不影响基础控制立项。

## 6. 风险与合规

- 网页改版/扩展升级：隔离 provider；记录适配器能力，回归测试。用户从应用商店安装的扩展会自动更新，**无法固定版本**：依赖握手中的协议修订号（当前 rev3）判断兼容，不兼容时进入 degraded 并提示，而不是假设版本不变。
- 单一第三方依赖：WNP 扩展由个人维护（MIT）。若下架或协议变化，本产品的数据通道失效；备选是最小权限自建扩展（需单独 ADR）。
- 账号与 DRM：永不读取 Apple ID 密码、Cookie、订阅令牌或音频流；不破解、不下载歌曲。
- 本地通信：仅 loopback；验证 peer、来源及消息结构；WNP 原生协议鉴权能力需审计，无法安全加固时限制部署或改用经过验证的连接方案；不暴露任意执行接口。
- 歌词/封面：显示合法来源提供的当期数据，默认不持久化、不批量采集或分发；无合法可用歌词接口则不上线。
- 开源许可：设计参考不等于源码可随意复制；锁定 commit，检查 LICENSE 和 NOTICE，记录修改与来源，审计传递依赖。Cider 1/2 不直接复用源码。
- Windows：独占全屏、HDR、DPI、多屏、快捷键冲突、系统任务栏变更均有风险；不注入游戏或 Explorer，不绕过反作弊。

## 7. 参考资料

- WNP 官方支持列表：https://wnp.keifufu.dev/supported-sites
- WNP 自定义适配器：https://wnp.keifufu.dev/creating-adapters/getting-started
- WNP 简介：https://wnp.keifufu.dev/what-is-webnowplaying
- Microsoft GSMTC：https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager
- Tauri 全局快捷键：https://v2.tauri.app/plugin/global-shortcut/
- Tauri 窗口 API：https://v2.tauri.app/reference/javascript/api/namespacewindow/
- Tauri 窗口状态：https://v2.tauri.app/plugin/window-state/
- 各竞品 GitHub 仓库：见第 3 节链接。

结论：应先构建可观测、可验证、只针对目标网页的控制层，再打造具有独立窗口状态和模块化配置的产品。真正差异化在桌面交互与可靠性，不在重新播放音频。

## 8. 源码核实（2026-12-10）

阅读了以下源码（只读，未复制代码；许可均为 MIT）：

- `keifufu/WebNowPlaying-Library` @ `e9ae036dd164934bf1335ec50b28cfee15bb2074`（VERSION `3.0.0-alpha.7`）：`include/wnp.h`、`src/web.c`、`src/wnp.c`、`src/cws.c`、`src/internal.h`。
- `keifufu/WebNowPlaying`（扩展）@ `764878b6c2be76ebeb9b24a06d7c5da1845b6472`：`src/extension/sw/socket.ts`、`src/extension/sw/port.ts`、`src/extension/content/content.ts`、`src/extension/content/injected/injected.ts`、`src/extension/content/injected/utils.ts`、`src/extension/content/injected/sites/AppleMusic.ts`、`src/extension/types.ts`、`src/utils/settings.ts`。

结论（协议细节见 [WNP-PROTOCOL](WNP-PROTOCOL.md)）：

| 问题 | 核实结果 | 对需求的影响 |
|---|---|---|
| 谁是服务端 | 扩展以客户端连接 `ws://127.0.0.1:<port>`；adapter 是服务端；连接关闭/出错后扩展立即重试 | 应用不能主动重连；恢复时间取决于扩展与浏览器节流 |
| 监听地址 | C 库绑定 `INADDR_LOOPBACK` | 符合 loopback 要求 |
| 鉴权 / Origin | C 库握手只读 `Sec-WebSocket-Key`，不校验 Origin | 任何网页都能连上并伪造状态 → 需自行做 Origin 允许列表 |
| 消息大小 | C 库按帧长度直接 `realloc`，无上限 | 存在内存耗尽风险 → 需限额 |
| 命令回执 | 有：`3 <event_id> <1|2>`；SUCCEEDED 只表示网页函数调用未抛错 | 回执 = accepted，确认需靠状态变化（PRD §4.5） |
| 显式播放/暂停 | 有：`TRY_SET_STATE` 带 PLAYING/PAUSED | 切换类命令可在 core 中解析为显式命令 |
| 上一首 | 扩展先 seek 到 0，再调用“上一首” | 确认条件包含“回到开头” |
| 播放器标识 | 扩展内的播放器 id 与名称（`Apple Music` 由站点适配器给出）；**无曲目 ID** | TrackId 需自行派生 |
| 数值精度 | 扩展对所有数值 `Math.round`，位置/时长单位为秒 | 进度精度 1s |
| Apple Music 能力 | 播放/暂停、上下首、seek、音量、随机、循环取自 MusicKit capabilities；`canSetRating=false`、`ratingSystem=NONE` | 收藏（F15）当前不可用 |
| 循环命令 | 扩展 rev3 的 `TRY_SET_REPEAT` 检查的是 `canSetRating`，且按字符串解析参数，而库发送整数 | Apple Music 上循环命令预计总是失败，需真机确认 |
| 桌面播放器 | 由 C 库在 Windows 上通过系统媒体会话实现，扩展只发送开关 `4 <0|1>`；浏览器被排除 | 本项目原生实现不包含桌面播放器；Apple Music Windows 应用如需支持，另写 provider |
| Chrome 商店 ID | README 链接：`jfakgfcdgpghbbefmdfjkbdlibjgnbli`；Edge 等也从 Chrome 商店安装 | Origin 允许列表默认值；需真机核实 |
| 内置 adapter 端口 | 8974、6534、5468、8698 | 本项目默认端口选 7391，避免冲突 |

