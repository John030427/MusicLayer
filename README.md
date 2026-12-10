# MusicIsland

> A modular desktop companion for Apple Music Web on Windows.

MusicIsland 是一个面向 Windows 11 的非官方 Apple Music 网页桌面伴侣。保留浏览器中的官方播放器，把状态、控制和窗口交互拆分成桌面模块。无需重新登录 Apple ID，无需自行实现音频播放或 DRM。

**当前阶段：Phase 0 技术验证。** Windows 真机验证发现 WebNowPlaying 能读取曲目，但基础控制未通过。详见 [Phase 0 结果](docs/POC-RESULTS.md)。

可以在 Chrome 或 Edge 加载 [浏览器悬浮窗原型](extensions/music-island-pip/README.md)，直接控制 Apple Music 网页的播放、暂停和上下首。原型采用浏览器自带的画中画窗口，见 [ADR-004](docs/adr/ADR-004-pip-prototype.md)。

## 产品方向

- 顶部灵动岛：歌曲、封面、播放状态；悬停或点击展开。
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
| [WNP 协议笔记](docs/WNP-PROTOCOL.md) | rev3 协议格式（据源码核实）与本项目的加固差异 |
| [Phase 0 真机步骤](docs/PHASE0-RUNBOOK.md) | 在 Windows 上执行验证的操作步骤 |
| [Phase 0 结果](docs/POC-RESULTS.md) | 自动化测试结果与真机验证矩阵 |
| [变更记录](docs/CHANGELOG.md) | 文档版本与评审问题对照 |
| [NOTICE](NOTICE.md) | 第三方源码参考与依赖许可证 |
| [AGENTS.md](AGENTS.md) | Codex / Claude / Antigravity 开发约束 |

## 代码结构

| crate | 内容 |
| --- | --- |
| `crates/mi-core` | 领域模型、来源选择、命令确认、引擎与运行时、配置。不依赖任何平台或网络。 |
| `crates/mi-wnp` | WNP rev3 适配器：只监听 127.0.0.1 的 WebSocket 服务端，带 Origin 白名单、消息上限、心跳。 |
| `crates/mi-probe` | Phase 0 命令行验证工具：交互控制、自动化 T02 测试、JSON 报告。 |
| `crates/mi-devtools` | **仅开发/测试**：模拟扩展与播放器（mock），端到端测试。不会进入正式产物。 |

## 快速开始

需要 Rust 1.82+。

```bash
cargo test --workspace
```

```bash
cargo build --release -p mi-probe
```

真机验证（Windows）：按 [Phase 0 真机步骤](docs/PHASE0-RUNBOOK.md) 安装 WebNowPlaying 扩展、添加自定义 adapter 端口 7391，然后：

```bash
cargo run --release -p mi-probe -- run
```

没有 Windows 时，可以用模拟扩展看流程（输出全部是 MOCK 数据，不代表真机结果）：

```bash
cargo run -p mi-devtools --bin fake-extension -- 7391
```

```bash
cargo run -p mi-probe -- --config /tmp/mi-probe-demo.json run
```

## 下一步

1. 在 Windows 11 + Edge/Chrome 上按 [Phase 0 真机步骤](docs/PHASE0-RUNBOOK.md) 执行，把结果填进 [POC-RESULTS](docs/POC-RESULTS.md)。
2. PH0-08：Tauri 窗口技术验证（不激活窗口、点击穿透、混合 DPI、全屏避让）。
3. 两项都通过后进入 Phase 0.5（托盘 + 快捷键，无界面版）。

## 声明

MusicIsland 是非官方项目，与 Apple Inc. 无隶属或授权关系。仅控制用户已经授权访问的官方网页播放会话，不提供音源、下载、DRM 绕过、账号共享或歌词分发。当前未选定项目许可证（`Cargo.toml` 标为 `UNLICENSED`）。WNP 协议实现参考了官方 MIT 库与扩展的源码，但没有复制代码，见 [NOTICE](NOTICE.md)。“灵动岛”是 Apple 产品功能的中文名，公开发布前需要另定产品名与宣传用语。公开发布前完成依赖与许可证审计。
