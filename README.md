# MusicIsland

> A modular desktop companion for Apple Music Web on Windows.

MusicIsland 是一个面向 Windows 11 的非官方 Apple Music 网页桌面伴侣。保留浏览器中的官方播放器，把状态、控制和窗口交互拆分成桌面模块。无需重新登录 Apple ID，无需自行实现音频播放或 DRM。

**当前状态（2026-12-10）：开发版，Windows 真机尚未验证。**

- **桌面应用** `music-island`：屏幕顶部的灵动岛、托盘、全局快捷键、设置页（[ADR-007](docs/adr/ADR-007-desktop-shell.md)）。
- **浏览器扩展** [`extensions/music-island`](extensions/music-island/README.md)：把 Apple Music 网页连到桌面应用，另带一个不需要桌面应用的画中画悬浮窗（[ADR-004](docs/adr/ADR-004-pip-prototype.md)）。扩展取代了 WebNowPlaying，后者在真机上控制 Apple Music 全部失败（[ADR-006](docs/adr/ADR-006-own-extension.md)）。

两者都只在 Linux + 模拟页面上通过了自动化测试，真机步骤见 [PHASE0-RUNBOOK §8](docs/PHASE0-RUNBOOK.md)，结果见 [POC-RESULTS](docs/POC-RESULTS.md)。

## 产品方向

- 顶部灵动岛：平时是顶边一条细横条（带进度线），鼠标推到顶边就展开出歌曲、封面和控制键；也可以改成常驻的小岛。
- 悬浮迷你播放器：可拖动、置顶、可在副屏独立使用。
- 系统级自定义快捷键：切歌、播放暂停、显示/隐藏。
- 托盘后台、连接状态、位置与配置记忆。
- 后续按能力验证增加歌词、收藏、任务栏邻接组件和游戏模式。

## 文档索引

| 文件 | 内容 |
| --- | --- |
| [调研报告](docs/RESEARCH.md) | 竞品、架构路线、开源复用、风险与源码核实 |
| [产品需求文档](docs/PRD.md) | 用户故事、模块、状态机、命令语义、优先级、验收 |
| [技术设计](docs/ARCHITECTURE.md) | 适配器、领域模型、同步、安全和测试策略 |
| [开发路线图](docs/ROADMAP.md) | 阶段任务、交付门槛和待验证事项 |
| [ADR-001](docs/adr/ADR-001-wnp-integration.md) | WNP 接入方式决策（Rust 原生实现 rev3） |
| [ADR-004](docs/adr/ADR-004-pip-prototype.md) | 浏览器画中画悬浮窗原型 |
| [ADR-006](docs/adr/ADR-006-own-extension.md) | 自有浏览器扩展作为数据源 |
| [ADR-007](docs/adr/ADR-007-desktop-shell.md) | 桌面端外壳：Tauri 2、灵动岛窗口、快捷键 |
| [WNP 协议笔记](docs/WNP-PROTOCOL.md) | rev3 协议格式（据源码核实）与本项目的加固差异 |
| [Phase 0 真机步骤](docs/PHASE0-RUNBOOK.md) | 在 Windows 上执行验证的操作步骤 |
| [Phase 0 结果](docs/POC-RESULTS.md) | 自动化测试结果与真机验证矩阵 |
| [变更记录](docs/CHANGELOG.md) | 文档版本与评审问题对照 |
| [NOTICE](NOTICE.md) | 第三方源码参考与依赖许可证 |
| [AGENTS.md](AGENTS.md) | Codex / Claude / Antigravity 开发约束 |

## 代码结构

| 目录 | 内容 |
| --- | --- |
| `apps/desktop` | 桌面应用 `music-island`（Tauri 2）：灵动岛、托盘、全局快捷键、设置页。 |
| `extensions/music-island` | 浏览器扩展（Chrome/Edge MV3）：桌面端连接器 + 画中画悬浮窗。 |
| `extensions/test` | 扩展单元测试与 Playwright 端到端测试（模拟页面，仅测试）。 |
| `crates/mi-core` | 领域模型、来源选择、命令确认、引擎与运行时、配置。不依赖任何平台或网络。 |
| `crates/mi-wnp` | WNP rev3 适配器：只监听 127.0.0.1 的 WebSocket 服务端，带 Origin 白名单、消息上限、心跳。 |
| `crates/mi-probe` | Phase 0 命令行验证工具：交互控制、自动化 T02 测试、JSON 报告。 |
| `crates/mi-devtools` | **仅开发/测试**：模拟扩展与播放器（mock），端到端测试。不会进入正式产物。 |

## 快速开始

**只想试用（Windows）**：从 GitHub Actions 最近一次成功的 `ci` 运行下载 `music-island-windows-x64`（`music-island.exe`）和 `music-island-extension`，按 [PHASE0-RUNBOOK §8.0](docs/PHASE0-RUNBOOK.md) 加载扩展、运行 exe。

**开发**：需要 Rust 1.92+；Windows 需要 Visual Studio Build Tools（C++ 桌面开发）；Linux 需要 `libwebkit2gtk-4.1-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev`。

```bash
cargo test --workspace
```

```bash
cargo run -p mi-desktop
```

扩展测试（需要 Node 22）：

```bash
cd extensions/test && npm ci && npm test
```

没有 Windows 时，可以用模拟扩展看流程（输出全部是 MOCK 数据，不代表真机结果）：

```bash
cargo run -p mi-devtools --bin fake-extension -- 7391
```

```bash
cargo run -p mi-probe -- --config /tmp/mi-probe-demo.json run
```

## 下一步

1. 在 Windows 11 + Chrome/Edge 上按 [PHASE0-RUNBOOK §8](docs/PHASE0-RUNBOOK.md) 测试桌面应用和扩展，结果填进 [POC-RESULTS](docs/POC-RESULTS.md)。
2. 根据真机结果修复；Phase 0 Gate 通过后整理 v0.1.0（安装包、许可证审计）。
3. v0.2.0：桌面悬浮播放器。

## 声明

MusicIsland 是非官方项目，与 Apple Inc. 无隶属或授权关系。仅控制用户已经授权访问的官方网页播放会话，不提供音源、下载、DRM 绕过、账号共享或歌词分发。当前未选定项目许可证（`Cargo.toml` 标为 `UNLICENSED`）。WNP 协议的两端实现参考了官方 MIT 库与扩展的源码，但没有复制代码，见 [NOTICE](NOTICE.md)。“灵动岛”是 Apple 产品功能的中文名，公开发布前需要另定产品名与宣传用语。公开发布前完成依赖与许可证审计。
