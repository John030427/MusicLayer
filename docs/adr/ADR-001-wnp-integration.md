# ADR-001：WebNowPlaying 接入方式

- 状态：已提议（Proposed）。真机验证（ROADMAP PH0-06/07）通过后改为 Accepted。
- 日期：2026-12-10
- 关联：PRD F01/F02/F04/F11、ARCHITECTURE §5–6、ADR-003（并入本文 §安全）

## 背景

MusicIsland 需要读取浏览器中 Apple Music Web 的播放状态并发送控制命令。WebNowPlaying（WNP）扩展已支持 Apple Music（“Fully supported”），并允许用户添加自定义 adapter。官方提供 C 库 `libwnp`（MIT），文档称“目前没有语言绑定”。v0.1 计划在 C FFI 与独立 helper 进程之间选择。

## 候选

| 方案 | 说明 | 优点 | 缺点 |
|---|---|---|---|
| A. C 库 + Rust FFI | 用 `cc`/CMake 编译 libwnp，Rust 写绑定 | 跟随官方实现，自带桌面播放器 | 回调跨线程、全局状态、`unsafe`；**无 Origin 校验、无消息大小上限**，要加固必须改 C 代码；Windows 构建链（MSVC + CMake）复杂 |
| B. C 库 + 独立 helper | helper 进程用 libwnp，经本地 IPC 与主程序通信 | 崩溃隔离 | 多一个进程与一套 IPC，安全面更大；同样无法加固握手 |
| C. Rust 原生实现 rev3 | 以官方库与扩展源码为规范，用 `tokio-tungstenite` 实现服务端 | 可控的握手（Origin、User-Agent）、限额、心跳、日志；纯 Rust、无 `unsafe`；易测试 | 需跟随协议变化；不含桌面播放器 |

## 审计发现（源码，见 RESEARCH §8）

1. 库只绑定 `127.0.0.1`（好）。
2. 握手只读 `Sec-WebSocket-Key`，不检查 Origin：任意网页都能连接 adapter 端口，伪造“Apple Music”播放器或接收控制命令。
3. 帧长度来自客户端，直接 `realloc`，无上限：可被用来耗尽内存。
4. 协议简单（5 种入站消息、1 种出站命令格式），文本 + 一种二进制帧，原生实现成本低。
5. 扩展回执只表示“函数调用未抛错”，无论选哪种方案，确认都要靠状态变化。

## 决定

采用 **方案 C：Rust 原生实现 WNP rev3 服务端**（`crates/mi-wnp`），并：

- 仅监听 `127.0.0.1`；
- Origin 允许列表，默认 `chrome-extension://jfakgfcdgpghbbefmdfjkbdlibjgnbli`，缺失或不在列表 → 403；
- 限额：8 连接、每连接 64 播放器、文本 64 KiB、二进制 2 MiB（PNG 签名校验）、每秒 300 条；
- 只实现 rev3；握手中报告 `WNPLIB_REVISION 3`；
- 不实现桌面播放器（GSMTC）。Apple Music Windows 应用如需支持，另立 ADR-002，独立 provider。

许可：两份源码均为 MIT。本项目只参考协议行为，未复制代码；引用记录在 `NOTICE.md`。若未来复制任何片段，须按 AGENTS.md 第 6 条记录并附 MIT 声明。

## 安全（原 ADR-003）

- **威胁**：恶意网页连接本地端口。**缓解**：Origin 允许列表（浏览器保证网页无法伪造 Origin）。
- **威胁**：恶意网页或进程发送超大/畸形消息。**缓解**：限额、解析失败计数、速率限制。
- **残余风险**：本机原生进程可以伪造 Origin 并冒充扩展。影响仅限伪造播放状态、接收控制命令，不能执行任意操作。本地恶意软件不在本应用防御范围内；诊断页显示连接数与对端信息，便于发现异常。
- **待核实**：扩展的真实 Origin（Chrome、Edge 各自安装后）；MV3 service worker 生命周期是否导致周期性断连。

## 后果

- 正面：安全边界可控；纯 Rust，便于测试与 Windows 构建；协议层与 UI 解耦。
- 负面：需人工跟随扩展协议变化。缓解：握手修订号检查、解析失败计数进入 degraded、回归测试使用协议笔记中的样例。
- 若真机发现扩展 Origin 不稳定或协议与源码不符，回到本 ADR 重新评估（包括方案 A 或自建最小权限扩展）。
