# MusicIsland 技术设计

版本 v0.2 | 2026-12-10 | Phase 0 协议层与核心已实现（Linux 自动化测试通过），Windows 真机未验证

## 1. 架构总览

```mermaid
flowchart TB
    AM[Apple Music Web in Edge/Chrome] <--> EXT[WebNowPlaying 扩展<br/>MV3 service worker]
    EXT -->|"WebSocket 客户端<br/>ws://127.0.0.1:PORT（WNP rev3）"| WNP[mi-wnp：Rust 原生 adapter 服务端<br/>Origin 允许列表 / 限额 / 心跳]
    WNP -->|ProviderEvent| Core[mi-core Engine<br/>来源选择 / 状态归并 / 命令确认]
    Core -->|watch：AppSnapshot| Probe[mi-probe（Phase 0 验证工具）]
    Core -->|watch：AppSnapshot| UI[Phase 1：Tauri 窗口<br/>灵动岛 / 悬浮窗 / 设置]
    Hotkey[Phase 0.5：全局快捷键 / 托盘] --> Core
    UI --> Core
    Core -->|Dispatch| WNP
```

要点：

- **连接方向**：WNP 扩展是 WebSocket 客户端，主动连接 `ws://127.0.0.1:<port>`；本应用是服务端，只能监听和等待。扩展在连接关闭/出错后立即重试（浏览器会对频繁失败做节流）。因此“重连”和退避都在扩展侧，本应用不实现主动重连。
- 桌面 UI 仅加载本地应用资源。浏览器负责授权、媒体流与 DRM；桌面核心负责连接、选择来源、状态归一化、命令路由和窗口生命周期。
- **GSMTC 不作为 MVP 的控制降级**（浏览器会话无法证明是 Apple Music，见 PRD §1.1）。Apple Music Windows 应用如需支持，作为独立 provider 以应用 ID 识别，P1 条件能力。

## 2. 技术栈与边界

- **Phase 0**：纯 Rust workspace，不引入 Tauri。`tokio` + `tokio-tungstenite` 实现 WNP 服务端；`serde` 做配置与报告。依赖版本由 `Cargo.lock` 锁定。
- **Phase 0.5 / 1**：Tauri 2（多窗口、托盘、全局快捷键、IPC）。UI 为纯 HTML/CSS/JS，无构建步骤（原计划 React + Vite，改动理由见 [ADR-007](adr/ADR-007-desktop-shell.md)）。Rust `Engine` 是跨窗口唯一真相源，窗口只渲染 `View`。
- **浏览器扩展**：自有 MV3 扩展（[ADR-006](adr/ADR-006-own-extension.md)）说 WNP rev3 协议，WebNowPlaying 扩展仍可作为备选来源。
- **WNP 接入**：采用 Rust 原生实现 rev3 协议（[ADR-001](adr/ADR-001-wnp-integration.md)），以官方 C 库和扩展源码为规范，不复制代码，引用记录见 [NOTICE](../NOTICE.md)。协议细节见 [WNP-PROTOCOL](WNP-PROTOCOL.md)。
- **测试**：Rust 单元测试 + 使用模拟扩展的集成测试；模拟扩展只存在于 `mi-devtools`（不随产品发布）；Windows 真机 smoke 见 [PHASE0-RUNBOOK](PHASE0-RUNBOOK.md)。

## 3. 目录

```text
music-island/
  Cargo.toml                   # workspace
  crates/
    mi-core/                   # 领域模型、Engine（来源选择、状态归并、命令确认）、配置、tokio runtime 封装
    mi-wnp/                    # WNP rev3 协议解析/编码、WebSocket 服务端、安全限制
    mi-probe/                  # Phase 0 真机验证 CLI（交互控制、自动回合、能力矩阵报告）
    mi-devtools/               # 仅开发/测试：模拟 WNP 扩展 + 端到端集成测试
  apps/desktop/                # Tauri 2 桌面应用 music-island（灵动岛、托盘、快捷键、设置）
    src/                       # island.rs 模式规则、view.rs 视图、hotkeys.rs、platform/ Win32 窗口与前台检测
    ui/                        # 灵动岛与设置页（纯 HTML/CSS/JS）
  extensions/
    music-island/              # 自有浏览器扩展：桌面端连接器 + 画中画悬浮窗
    test/                      # 扩展单元测试与 Playwright e2e（模拟页面，仅测试）
  docs/                        # PRD、技术设计、ADR、协议、运行手册、POC 结果
  .github/workflows/ci.yml     # rust（Linux + Windows，Windows 上传 exe）与 extension（e2e）两个任务
```

## 4. 领域模型（内部契约，代码见 `crates/mi-core/src/model.rs`）

```rust
enum Capability { SetState, Previous, Next, Seek, Volume, Rating, Repeat, Shuffle } // 来源“声明”的能力
enum CommandKind { Play, Pause, TogglePlayPause, Next, Previous, Seek { position_s: u32 } } // 用户意图
enum WireCommand { SetState(Playing | Paused), Next, Previous, SetPosition(u32) }   // 解析后发给 provider
enum Playback { NoMedia, Playing, Paused, Buffering, Unknown }
enum Connection { Disconnected, Connecting, Connected, Degraded, Error }             // 应用级

struct SourceInfo { key, provider, name, platform, browser /*推断*/, origin_trusted }
struct MediaState { title, artist, album, cover, playback, position_s, duration_s, volume, capabilities, ... }
struct AppSnapshot {
    generation,          // 全局单调：选中来源每次变化 +1（含变为无）
    revision,            // 全局单调：快照每次变化 +1
    connection,          // 应用级连接态 + 原因 + 连接数
    selection,           // Selected / Ambiguous(候选) / None
    current,             // 选中来源的完整状态
    last_known,          // 来源消失后的短暂缓存，stale=true，最多保留 30s
    sources,             // 全部来源摘要（含非目标源，仅展示）
    last_command,        // 最近命令记录
}
```

与 v0.1 的区别：`CommandKind` 与 `Capability` 分离（歌词等不再是“命令”）；`generation` 全局单调，跨来源可比较；连接态是应用级字段，不挂在单个来源；mock 不出现在正式类型中，只在 `mi-devtools` 中存在。WNP 不提供曲目 ID，`TrackId` 由标题、艺人、专辑、时长归一化后哈希得到，单曲循环和重复曲目会使其不变，命令确认规则对此做了兜底（PRD §4.5）。

## 5. 状态、命令和多窗口

### 5.1 事件归并

- provider 事件（连接状态、来源新增/更新/移除、命令回执）经单个 tokio 任务串行进入 `Engine::apply`，生成新快照并递增 revision。
- 快照通过 `tokio::sync::watch` 发布。**watch 的接收端天然持有最新值**，窗口启动时先拿接收端（订阅）再读当前值，不存在 v0.1 “先取快照再订阅”丢更新的竞态；窗口按 (generation, revision) 丢弃旧数据。
- 来源被移除或选中来源改变时 generation +1，旧 generation 的命令和事件一律丢弃。

### 5.2 来源选择（US-05、F02）

- 持久化的是**选择规则** `SelectionRule { provider, name, preferred_browser }`，而不是会话内有效的 `sourceId`。
- 匹配：只有目标源（PRD §1.1）参与自动选择；唯一候选 → 选中；多个候选 → 先按 `preferred_browser`，再按“唯一正在播放”，仍不唯一 → `Ambiguous`，等待用户选择，期间拒绝命令（`ambiguous_source`）。
- 稳定窗口：自动选择后 1.5s 内（`SELECTION_SETTLE_MS`），只要符合规则的候选集合发生变化就重新评估，因为扩展连接后逐条上报播放器；候选集合不变时，播放状态变化（包括用户自己的暂停）不会让选择变成歧义。过了窗口选择保持稳定。手动选择不受稳定窗口影响。
- 用户手动选择后，规则更新为所选来源的名称与浏览器，并写入配置。
- 选中来源仍存在（且已过稳定窗口）时不因新来源出现而切换，避免播放中跳源。

### 5.3 命令

- 校验顺序：连接态 → 有无选中源/是否歧义 → generation（UI 带上它渲染时的 generation）→ 是否允许控制该来源 → 能力 → 是否有进行中命令 → 参数/切换解析。任一失败返回 `Rejected(原因)`，不派发。
- 显式播放/暂停：WNP rev3 提供 `TRY_SET_STATE(PLAYING|PAUSED)`，切换类命令在 core 中按当前**新鲜**状态解析为显式命令（停止视同暂停，解析为播放，与官方库一致）；缓冲中或状态未知时拒绝。
- 状态机：`Pending → Accepted（WNP 回执成功）→ Confirmed（关联状态变化）`；回执失败 → `Failed`；3s 未确认 → `Timeout`（结果未知）。确认条件见 PRD §4.5，代码见 `crates/mi-core/src/command.rs`。
- 同一时刻只允许一个进行中命令；来源变化时进行中命令以 `failed(source_changed)` 结束；不跨来源、不自动重发。

### 5.4 连接与心跳（服务端视角）

- 监听 `127.0.0.1:<port>`（仅 IPv4 回环，扩展固定连接 `127.0.0.1`）。端口被占用 → `Error(port_in_use)`。
- 每个连接每 5s 发送 WebSocket ping；15s 未收到 pong → 该连接 degraded；30s → 主动关闭，等待扩展重连。浏览器会自动回复 pong。
- 应用级连接态由所有连接汇总：无连接 → Connecting；有健康连接 → Connected；全部 degraded → Degraded。
- 连续 ≥20 条消息无法解析 → 该连接 degraded（protocol_mismatch）；≥200 条 → 关闭连接。

### 5.5 配置与窗口位置

- 配置 `schemaVersion`、adapter 端口与允许 Origin、来源选择规则、`allow_non_apple_sources`；Phase 1 起加入模块启停、快捷键、主题、窗口位置。原子写入（同目录临时文件 + fsync + rename）。配置损坏时备份为 `*.corrupt-<时间戳>` 并使用默认值；遇到更高 `schemaVersion` 时不覆盖文件。禁止持久化账号或播放历史。
- 窗口位置不存全局逻辑坐标（混合 DPI 下有歧义）。保存为 `显示器特征（设备路径 + 分辨率 + 缩放）+ 锚点（如 top-center）+ 相对工作区的物理像素偏移`；恢复时按特征匹配显示器，找不到则回落主屏并夹紧到工作区内。（Phase 1 实现）

## 6. 安全设计

- **监听范围**：只绑定 `127.0.0.1`，不监听 `0.0.0.0`/公网。
- **Origin 允许列表**：任何网页都能尝试连接 `ws://127.0.0.1:<port>`，浏览器会附带不可伪造的 Origin。默认只允许 `chrome-extension://jfakgfcdgpghbbefmdfjkbdlibjgnbli`（WNP 在 Chrome 应用商店的 ID，按 WNP README，Edge 也从该商店安装；需真机核实实际 Origin）。无 Origin 或不在列表中 → 握手阶段拒绝（HTTP 403），并在诊断中记录被拒 Origin。开发用的未打包扩展可通过配置追加 Origin。
- **残余风险**：本机原生进程可以伪造 Origin。本地恶意进程不在本应用防御范围内，但其能做的仅限于伪造播放状态/接收控制命令，不能借本应用执行任意操作。已在 ADR-001 记录。
- **限额**：最多 8 个并发连接；每连接最多 64 个播放器；文本消息 ≤64 KiB；二进制（封面）消息 ≤2 MiB 且必须以 PNG 签名开头；每连接每秒 ≤300 条消息，超出即关闭；未知消息类型丢弃并计数。官方 C 库没有 Origin 校验和消息大小上限（帧长度直接 realloc），这是选择原生实现的主要原因之一。
- **命令面**：只有 `WireCommand` 四类可下发；参数做范围校验；禁止任意脚本、文件访问和命令执行。拒绝过期 generation 和未知来源。
- **封面**：扩展把封面转成 PNG 二进制发来，不需要从应用加载远程图片。UI 通过本地协议读取内存中的封面，CSP 可禁止所有远程资源；封面取色在 Rust 侧或本地数据上进行，不受跨域限制。
- **日志**：记录时间、连接阶段、匿名请求 ID、错误码；默认不记标题、URL、Cookie、令牌、歌词或歌曲历史。`mi-probe` 报告默认不含曲目元数据，需显式 `--include-metadata`。
- 发布前验证依赖许可、签名/更新机制；未签名开发包需如实注明，不要求关闭 Defender、浏览器安全机制或反作弊。

## 7. 测试策略

- **单元**（已实现）：协议解析（转义、空值、部分更新、非法输入）、来源选择、命令确认/超时/拒绝、Track ID、配置原子写入与损坏恢复、连接态汇总。
- **集成**（已实现，`mi-devtools/tests`）：模拟扩展经真实 WebSocket 连接服务端：握手、Origin 拒绝、超大消息、播放器增删改、封面、命令往返与确认、断线、两个 Apple Music 来源歧义、非目标源拒绝。模拟扩展不能替代真机。
- **E2E**（NOT RUN）：Windows 11 Edge/Chrome 真实 Apple Music、多个媒体网页、睡眠恢复，按 [PHASE0-RUNBOOK](PHASE0-RUNBOOK.md) 执行。
- **UI 技术验证**（Phase 0 新增，NOT RUN）：非激活窗口（点击不抢焦点）、透明区域点击穿透与随状态调整窗口尺寸、混合 DPI 定位、WebView2 多窗口内存、前台全屏检测。
- **性能**：应用进程树（含 WebView2）CPU/RSS、同步与确认延迟分位数（`mi-probe auto` 输出）、8 小时 soak。

## 8. ADR 决策点

| ADR | 主题 | 状态 |
|---|---|---|
| [ADR-001](adr/ADR-001-wnp-integration.md) | WNP 接入：C FFI / helper / Rust 原生 | Rust 原生实现 rev3；Chrome 真机 Origin 已核实。WNP 扩展控制失败，数据源改由 ADR-006 承担 |
| ADR-002 | Apple Music Windows 应用的识别与支持 | 待写（P1） |
| ADR-003 | 连接安全：Origin 允许列表与残余风险 | 并入 ADR-001 §安全与 ADR-006 §安全 |
| [ADR-004](adr/ADR-004-pip-prototype.md) | 浏览器画中画悬浮窗原型 | 已实现（Antigravity 提交，Windows Chrome 试听已测） |
| ADR-005 | 许可证和第三方代码使用策略 | 待写；当前未复制第三方代码，见 NOTICE |
| [ADR-006](adr/ADR-006-own-extension.md) | 自有浏览器扩展作为数据源 | 已实现，真机未验证 |
| [ADR-007](adr/ADR-007-desktop-shell.md) | 桌面端外壳：Tauri 2 + 无构建前端，多窗口一致性 | 已实现，真机未验证 |
