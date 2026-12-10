# NOTICE

MusicIsland 是非官方项目，与 Apple Inc. 无隶属或授权关系。项目许可证尚未选定。

## 参考的第三方源码（只读，未复制代码）

以下源码仅用于理解 WebNowPlaying rev3 协议行为，本仓库**没有复制其中任何代码**。`crates/mi-wnp`（桌面端）与 `extensions/music-island/connector`（浏览器端）都是按 [WNP-PROTOCOL](docs/WNP-PROTOCOL.md) 独立实现的。扩展的页面脚本直接调用 Apple 网页公开的 MusicKit 对象，没有参考 WNP 的 `AppleMusic.ts` 写法（其写法正是真机控制失败的原因）。

| 项目 | 仓库 | Commit | 阅读的文件 | 许可 |
|---|---|---|---|---|
| WebNowPlaying Library（libwnp，VERSION 3.0.0-alpha.7） | https://github.com/keifufu/WebNowPlaying-Library | `e9ae036dd164934bf1335ec50b28cfee15bb2074` | `include/wnp.h`、`src/web.c`、`src/wnp.c`、`src/cws.c`、`src/internal.h` | MIT，Copyright 2024 keifufu |
| WebNowPlaying 浏览器扩展 | https://github.com/keifufu/WebNowPlaying | `764878b6c2be76ebeb9b24a06d7c5da1845b6472` | `src/extension/sw/socket.ts`、`sw/port.ts`、`content/content.ts`、`content/injected/injected.ts`、`content/injected/utils.ts`、`content/injected/sites/AppleMusic.ts`、`extension/types.ts`、`utils/settings.ts`、`README.md` | MIT |

若今后复制任何片段，须按 AGENTS.md 第 6 条记录文件、修改内容，并附上 MIT 许可声明。

## Rust 依赖

依赖版本由 `Cargo.lock` 锁定。2026-12-10（加入 Tauri 桌面端后）统计：506 个第三方 crate（含各平台条件依赖，实际编进 Windows 版的更少）。

- 绝大多数为 MIT、Apache-2.0、BSD、ISC、Zlib、Unlicense、Unicode-3.0、CC0 或其组合。
- 5 个为 **MPL-2.0**（`cssparser`、`cssparser-macros`、`dtoa-short`、`selectors`，经 Tauri 引入；`option-ext`，经 `dirs` 引入）。MPL 是文件级弱 copyleft：不修改这些 crate 就不影响本项目许可，但分发二进制时须告知其源码获取方式。
- 2 个 `r-efi` 为 `MIT OR Apache-2.0 OR LGPL-2.1-or-later`，按 MIT/Apache 使用（仅 UEFI 目标）。

正式发布前需用 `cargo deny` 或同类工具复核，并生成完整第三方声明随安装包分发。

## 前端与扩展

- 桌面端界面（`apps/desktop/ui`）与浏览器扩展（`extensions/music-island`）没有第三方运行时依赖，全部为本项目代码。
- 测试依赖 Playwright 1.63.0（Apache-2.0，仅 `extensions/test` 开发用，不随产品分发）。
- 图标（`apps/desktop/icons`）为本项目用脚本生成的简单图形，未使用第三方素材。
