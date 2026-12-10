# NOTICE

MusicIsland 是非官方项目，与 Apple Inc. 无隶属或授权关系。项目许可证尚未选定。

## 参考的第三方源码（只读，未复制代码）

以下源码仅用于理解 WebNowPlaying rev3 协议行为，本仓库**没有复制其中任何代码**。`crates/mi-wnp` 是独立实现。

| 项目 | 仓库 | Commit | 阅读的文件 | 许可 |
|---|---|---|---|---|
| WebNowPlaying Library（libwnp，VERSION 3.0.0-alpha.7） | https://github.com/keifufu/WebNowPlaying-Library | `e9ae036dd164934bf1335ec50b28cfee15bb2074` | `include/wnp.h`、`src/web.c`、`src/wnp.c`、`src/cws.c`、`src/internal.h` | MIT，Copyright 2024 keifufu |
| WebNowPlaying 浏览器扩展 | https://github.com/keifufu/WebNowPlaying | `764878b6c2be76ebeb9b24a06d7c5da1845b6472` | `src/extension/sw/socket.ts`、`sw/port.ts`、`content/content.ts`、`content/injected/injected.ts`、`content/injected/utils.ts`、`content/injected/sites/AppleMusic.ts`、`extension/types.ts`、`utils/settings.ts`、`README.md` | MIT |

若今后复制任何片段，须按 AGENTS.md 第 6 条记录文件、修改内容，并附上 MIT 许可声明。

## Rust 依赖

依赖版本由 `Cargo.lock` 锁定。2026-12-10 统计：96 个第三方 crate（含各平台条件依赖），许可证均为 MIT、Apache-2.0、BSD-2-Clause、Unlicense、Unicode-3.0 或其组合，无 copyleft 独占许可（2 个 crate 为 `MIT OR Apache-2.0 OR LGPL-2.1-or-later`，按 MIT/Apache 选择使用）。正式发布前需用 `cargo deny` 或同类工具复核，并生成完整第三方声明。
