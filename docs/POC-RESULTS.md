# Phase 0 POC 结果

| 项 | 内容 |
|---|---|
| 更新日期 | 2026-12-10 |
| 结论 | **2026-12-10 更新**：WebNowPlaying 不再作为默认数据源，改用自有扩展（ADR-006），并已实现桌面端灵动岛/托盘/快捷键（ADR-007）。两者只在 Linux + 模拟页面上自动化测试通过（§8），**Windows 真机尚未验证**。以下为此前 WNP 真机结论。<br>自动化测试：101/101 PASS（Linux 及 CI `windows-latest`）。Windows 11 真机（Chrome）：**WNP 侧 Phase 0 Gate 未通过（FAIL）**——Origin、连接、状态读取、能力矩阵、刷新恢复、端口冲突、GSMTC 单会话假设均验证通过；但存在 **2 个阻塞性问题**：① WebNowPlaying `v3.1.0` 对 Apple Music Web 的 4 类控制命令全部失效（T02 20/20，成功率 0%）；② 同时打开 YouTube 时封面帧超 2 MiB 触发 `oversized_messages`，导致每秒断连重连死循环。Edge 列、R10/R15/R16/R18/R19 与 U01–U05 为 `NOT RUN`。 |

## 1. 本次运行环境

| 项 | 值 |
|---|---|
| Windows 真机系统 | Windows 11 26H2（Build `26300.9974`，x86_64） |
| 浏览器 | Chrome `159.0.8154.58`（本次实测）；Edge `158.0.4370.61`（本次未测） |
| WebNowPlaying 扩展 | `v3.1.0`（Chrome Web Store 安装，ID `jfakgfcdgpghbbefmdfjkbdlibjgnbli`） |
| 显示器与缩放 | 1 块主屏，`2560×1440`，缩放 `150%` |
| PowerShell（R19/R20） | Windows PowerShell `5.1.26100.9818` |
| 验证二进制来源 | GitHub Actions CI run `48472170940` 产物 `mi-probe-windows-x64`（`mi-probe.exe`，SHA256 `0DD3F811866D3F1F0D2F0F419AA230CC739ED726CF369C6980B0DECE44714DD2`，本机无 Rust/MSVC 编译工具，未修改或重新编译代码） |
| 自动化测试环境（非真机） | Linux x86_64 开发容器（rustc 1.97.0）及 GitHub Actions `windows-latest`（Windows Server 2025，rustc 1.100.1 MSVC，run `48470228030`）上 fmt、clippy 与 101 个测试全部通过。这仅证明可在 Windows 上编译运行测试，**不是真机验证** |

## 2. 自动化测试（已运行）

命令：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`

| 套件 | 数量 | 结果 | 覆盖 |
|---|---|---|---|
| mi-core 单元测试 | 58 | PASS | 来源选择（单源、多源歧义、偏好浏览器、播放中优先、启动稳定窗口、稳定窗口内自己暂停不触发重选、手动选择不被覆盖、非目标源）、停止状态下切换解析为播放、命令确认（ACK 不等于确认、状态先于 ACK、无变化确认、失败、下一首/上一首/跳转、超时与迟到确认、来源变化）、TrackId、配置（原子写入、损坏备份、高版本不覆盖）、runtime（晚订阅拿到最新状态、发送失败） |
| mi-wnp 单元测试 | 17 | PASS | rev3 解析（转义、空值、部分更新、浮点、超长截断、非法输入、额外字段）、封面帧、编码、User-Agent 推断 |
| mi-devtools 端到端 | 24 | PASS | 握手 rev3；非法/缺失 Origin 拒绝；状态流入引擎；切换解析为显式播放并经状态确认；下一首/上一首确认；无变化确认；失败回执；**只有回执没有状态变化 → 超时而非成功**；不支持能力不发送；**其他网站 0 次命令**；Apple Music 与 YouTube 并存只控制 Apple Music；两个 Apple Music 标签页需显式选择并持久化规则；断线重连 generation 递增且不重放；过期 generation 拒绝；封面先到/非 PNG 拒绝；超大消息断开；乱码 → degraded → 恢复；洪泛限速；心跳超时 → degraded → 断开；正常心跳保持连接；端口占用；关闭；未完成握手的连接计入上限；连接关闭后命令立即失败（不排进无人读取的队列） |
| mi-probe 单元测试 | 2 | PASS | 分位数；报告不被乱序的中间记录覆盖 |
| 合计 | 101 | PASS | 连续运行 3 次端到端套件均通过 |

## 3. 模拟演示（MOCK，非证据）

`mi-probe auto --rounds 2 --include-seek` 对接 `fake-extension`（模拟 Apple Music + YouTube 两个标签页）：10 条命令全部“已确认”，YouTube 收到 0 条命令，报告默认不含曲目信息。延迟数字（约 20–40ms）来自模拟器，**不代表真实网页**。

## 4. 真机验证

按 [PHASE0-RUNBOOK](PHASE0-RUNBOOK.md) 执行。Chrome 已执行核心验证；Edge 本次未安装扩展未测（标 `NOT RUN`）。JSON 报告见 `docs/poc-evidence/`（均未开启 `--include-metadata`）。

| 编号 | 项目 | Edge | Chrome | 备注 |
|---|---|---|---|---|
| R01 | 扩展连接自定义 adapter，握手成功 | NOT RUN | PASS | Chrome 连接 `ws://127.0.0.1:7391`，rev3 握手成功，`handshake_failures: 0`（`poc-chrome-run.json`）；注意：安装扩展前已打开的 Apple Music 标签页需刷新后才注入内容脚本并上报来源 |
| R02 | 扩展实际 Origin 与允许列表一致 | NOT RUN | PASS | `diag` 显示 `connections[].origin = "chrome-extension://jfakgfcdgpghbbefmdfjkbdlibjgnbli"`，`browser = "Chrome"`，与 `crates/mi-wnp/src/server.rs` 默认允许列表完全一致，`rejected_origins: {}` |
| R03 | 读取标题/艺人/专辑/封面/播放态/进度 | NOT RUN | PASS | `mi-probe` 终端实测成功读取真实标题、艺人、播放态（`播放中`/`已暂停`/`无媒体`）与实时进度/时长；`invalid_covers: 0`（注：默认不开启 `--include-metadata`，终端不单独打印专辑与封面数据，但无封面校验错误） |
| R04 | 能力列表（预期：无 rating） | NOT RUN | PASS | 稳定播放时上报 `{SetState, Previous, Next, Seek, Volume}`，不含 `Rating`；页面刚加载时曾短暂上报含 `repeat`/`shuffle`（见 `poc-chrome-run.json` `sources_seen`） |
| R05 | 播放/暂停（切换解析为显式命令）确认 | NOT RUN | FAIL | `poc-chrome-run.json`：`cmd-1 TogglePlayPause`（wire `set_state: paused`）回执 2ms，`timeout` 3016ms，网页未暂停、进度继续推进（R09 中重试 10 次同样 10/10 超时） |
| R06 | 下一首确认 | NOT RUN | FAIL | `poc-chrome-run.json`：`cmd-2`、`cmd-5 Next` 连续 2 次均 1ms 返回 `ProviderFailed`（R09 中重试 5 次同样 5/5 失败） |
| R07 | 上一首确认（含第一首/播放超过 3 秒） | NOT RUN | FAIL | `poc-chrome-run.json`：`cmd-3 Previous` 3ms 返回 `ProviderFailed`（R09 中重试 5 次同样 5/5 失败） |
| R08 | 跳转确认 | NOT RUN | FAIL | `poc-chrome-run.json`：`cmd-4 Seek { position_s: 60 }` 回执 1ms，`timeout` 3061ms，网页进度未跳转 |
| R09 | T02：20 条命令成功率 ≥95%，p50/p95 | NOT RUN | FAIL | `t02-chrome.json`：5 轮共 20 条，成功率 **0%**（`toggle_play_pause` 10/10 超时，回执 1–2ms、结束 3001–3099ms；`next` 5/5 `ProviderFailed`，1–2ms；`previous` 5/5 `ProviderFailed`，2–4ms；confirm p50/p95 均为 `-`） |
| R10 | 后台/最小化浏览器时命令仍有效 | NOT RUN | NOT RUN | 前台控制（R05–R09）已 0% 失效，未单独测后台/最小化 |
| R11 | Apple Music + YouTube：误控 0 | NOT RUN | FAIL | `poc-chrome-r11.json`：打开 YouTube 视频后，26 秒内发生 26 次断连重连循环（`accepted_total: 26`, `oversized_messages: 26`，`generation` 升至 51），导致 Apple Music 无法稳定在线、无法执行 10 次防误控命令 |
| R12 | 两个 Apple Music 标签页：歧义提示、手动选择、重启后按规则恢复 | NOT RUN | PASS（部分） | `poc-chrome-r12.json` & `poc-chrome-r12-restart.json`：双标签一播一停时自动选中播放中来源；`select 0` 手动切换成功并持久化规则；重启后读取规则并按“唯一播放中”自动选回。双标签全暂停后因 MV3 service worker 重启丢源（`players: 0`，见 `poc-chrome-r12-ambiguous.json`），发 `toggle` 返回 `NoSource` 而非 `AmbiguousSource`（故歧义分支未能稳定复现） |
| R13 | 刷新页面后自动重新选中 | NOT RUN | PASS | `poc-chrome-run.json`：刷新 Apple Music 页面后来源消失（显示“已过期”），随后自动重新选中 Apple Music，`generation` 从 1 增至 3 |
| R14 | 关闭/重开浏览器，重连耗时 | NOT RUN | FAIL | `poc-chrome-r12-ambiguous.json`：关闭 Chrome 后连接数立即归零并回到 `connecting [waiting_for_extension]`（t=224228ms）；重开 Chrome 后等待 >38s（含新开 `music.apple.com` 页面），扩展未自动重连 |
| R15 | 睡眠唤醒后恢复，耗时 | NOT RUN | NOT RUN | 未执行系统睡眠操作 |
| R16 | 10 分钟以上无周期性断连（MV3 service worker） | NOT RUN | NOT RUN | 未做完整 10 分钟静置测试；但已有直接断连证据：`poc-chrome-run.json` 中 `players: 0` 时于连接 30.0s 后断连（t=2994ms → t=33003ms），且暂停约 1 分钟后重启 `mi-probe` 观察到扩展丢源 |
| R17 | 端口冲突提示 | PASS | — | 双开 `mi-probe.exe --port 7391 run`，第二个进程立即输出 `[错误] adapter 启动失败：port 7391 is already in use` 及换端口提示，退出码 `1` |
| R18 | 循环命令（预期因扩展缺陷失败） | NOT RUN | NOT RUN | `mi-probe` 交互模式未提供 `repeat` 命令，且播放稳定后 Apple Music 未上报 `can_set_repeat` |
| R19 | Apple Music Windows 应用的 AUMID 与能力 | NOT RUN | — | 本机未安装官方 Apple Music Windows 应用（`Get-AppxPackage *Apple*` 为空）；已在 Windows PowerShell `5.1.26100.9818` 验证手册第 5 节脚本本身可无报错运行 |
| R20 | 浏览器向系统暴露的媒体会话数量（两个标签页都播放） | NOT RUN | PASS | Chrome 同时播放 Apple Music + YouTube 时，Windows PowerShell 5.1 脚本返回 `SessionCount=1`、`AUMID=Chrome`，核实“浏览器只暴露一个 GSMTC 会话” |
| U01–U05 | UI 技术验证（非激活、透明点击穿透、尺寸切换、混合 DPI、内存、全屏检测） | NOT RUN | — | 本机无编译工具（未安装 Rust / Visual Studio Build Tools） |

## 5. 真机发现的问题与风险

按严重程度排序：

1. **[P0 阻塞 · 外部扩展缺陷] WebNowPlaying `v3.1.0` 对 Apple Music Web 的全部播放控制失效（R05–R09）**
   - **现象**：状态读取正常，但 `toggle` / `seek` 均 1–2ms 返回 `SUCCEEDED` 回执后 3s 超时（网页无变化），`next` / `prev` 均 1–4ms 直接返回 `ProviderFailed`；T02 20 条命令成功率 **0%**（`t02-chrome.json`）。
   - **复现步骤**：Chrome `159.0.8154.58` + WebNowPlaying `v3.1.0`（端口 7391）+ 已登录并播放歌单的 `music.apple.com` → 运行 `mi-probe.exe --report t02-chrome.json auto --rounds 5 --yes`。
   - **根因定位**：检查本机安装的 WebNowPlaying `v3.1.0` `injected.js`，其 Apple Music 站点处理器使用了 `d(P().pause)()`、`d(P().play)()`、`d(P()?.skipToNextItem)()`、`d(P()?.skipToPreviousItem)()`、`d(P()?.seekToTime)(e)`（其中 `P = () => window.MusicKit?.getInstance()`，`d(t)` 返回裸函数），把 `MusicKit` 实例方法**解绑了 `this` 上下文**后直接调用，导致严格模式下 `this === undefined` 同步抛错（`ProviderFailed`）或 Promise reject 被忽略（回执 `SUCCEEDED` 但网页无动作）。
   - **附带验证价值**：本项目 `PRD §4.5` 的“回执不等于确认、必须看真实状态变化”在真机上成功拦截了全部假成功。

2. **[P0 阻塞 · `mi-wnp` 策略问题] 同时打开 YouTube 时封面帧触发 `oversized_messages`，导致每秒断连重连死循环（R11）**
   - **现象**：Chrome 同时打开 Apple Music 与 YouTube 视频时，26 秒内连接被踢 26 次（`accepted_total: 26`, `oversized_messages: 26`，`generation` 升至 51），Apple Music 来源持续闪烁过期，彻底无法使用（`poc-chrome-r11.json`）。
   - **复现步骤**：Chrome 同时打开 Apple Music 播放与任意 YouTube 视频播放 → 运行 `mi-probe.exe run`。
   - **原因**：WNP 扩展将 YouTube 高分辨率封面转为 PNG 二进制帧后超过 `mi-wnp` 的 `max_cover_bytes`（2 MiB），`mi-wnp` 直接断开整条 WebSocket 连接；扩展立即重连并全量重发播放器与封面，形成死循环。建议后续修复：单帧超限时丢弃该封面或调大上限/隔离非目标源，而非直接踢断整条扩展连接。

3. **[P1 稳定性 · MV3 生命周期] MV3 service worker 空闲断连、丢源及重开浏览器不自动重连（R12/R14/R16）**
   - **现象**：① `players: 0` 时连接建立 30.0s 后断开（`poc-chrome-run.json`）；② 两个 Apple Music 标签页暂停约 1 分钟后重启 `mi-probe`，扩展虽连上但 `players: 0`（`poc-chrome-r12-ambiguous.json`）；③ 关闭 Chrome 后重开，等待 >38s（含打开 `music.apple.com`）未自动重连（`poc-chrome-r12-ambiguous.json`）。

4. **[P2 协议观察差异] 与 `docs/WNP-PROTOCOL.md` 的实测补充**
   - Chrome 扩展还会上报空名称来源（`name: ""`, `capabilities: []`, `target: false`），`mi-core` 已正确将其过滤为不可控制。
   - Apple Music 页面刚加载时短暂上报 `repeat`/`shuffle` 能力，进入稳定播放后能力集合收缩为 `{SetState, Previous, Next, Seek, Volume}`（与 `MusicKit` 实例动态 `capabilities` 一致）。
   - 安装 WNP 扩展前已经打开的 Apple Music 标签页不会自动上报播放器，需要刷新页面注入内容脚本。

## 6. 下一步

> 2026-12-10：第 1、2 项已处理——改用自有扩展（[ADR-006](adr/ADR-006-own-extension.md)），adapter 改为丢弃超限封面、不断开连接。第 3 项改为用 `music-island.exe` 按 [PHASE0-RUNBOOK §8](PHASE0-RUNBOOK.md) 执行。

1. **回到 ADR-001 重新评估接入方案**（当前 Gate 未通过，不得进入 Phase 1）：针对 WebNowPlaying `v3.1.0` 对 Apple Music 控制全失效及 MV3 稳定性问题，评估：① 向 WNP 上游提交修复 / 核查新版扩展；或 ② 自建最小权限专用浏览器扩展（直接正确调用 `MusicKit.getInstance().pause()` 等并按需只传目标源封面）。
2. 修复 `crates/mi-wnp` 收到超大封面帧（>2 MiB）时直接断开整条连接导致重连死循环的问题，并补充回归测试。
3. 在具备 Rust/MSVC 的 Windows 11 环境中补跑 Edge 列、R15/R16、R19（如安装官方应用）及 PH0-08（U01–U05）。


## 7. WebNowPlaying 3.1.0 复测

Windows 11 + Chromium 149 隔离配置，使用本机 Chrome 已安装的官方 WebNowPlaying 3.1.0 扩展文件、同一份 CI `mi-probe.exe` 和 Apple Music 网页公开试听。先从网页开始试听，待实际进度超过 1 秒后才开始发命令，避免把试听启动误判为命令确认。

| 测试 | 暂停／继续 | 下一首 | 上一首 | 记录 |
|---|---:|---:|---:|---|
| WebNowPlaying 3.1.0 原版 | 0/4，收到回执后超时 | 0/2，`ProviderFailed` | 0/2，`ProviderFailed` | [探针报告](poc-evidence/musiclayer-wnp-stock-2026-12-10.json) |
| 隔离副本保留 MusicKit 实例的方法调用上下文 | 4/4 | 2/2 | 2/2 | [探针报告](poc-evidence/musiclayer-wnp-binding-check-2026-12-10.json) |

两组均成功连接并读取播放状态。对照结果支持 §5 的根因判断。成功结果来自单独修改过调用方式的测试副本，仅覆盖公开试听的四项操作。实际使用选择 [MusicIsland 浏览器悬浮窗](../extensions/music-island/README.md)。

## 8. 自有扩展与桌面端：自动化测试（2026-12-10）

环境：Linux x86_64 开发容器（rustc 1.97.0、Node 22、Playwright 1.63.0 自带 Chromium、Xvfb 1920×1080）。**页面为测试用模拟 Apple Music 页面**（`extensions/test/fixtures/apple-music-mock.html`），不是 Apple 的网页；以下结果不代表真机。

| 套件 | 数量 | 结果 | 覆盖 |
|---|---|---|---|
| Rust：mi-core | 60 | PASS | 原有 58 个 + 旧配置文件补默认快捷键/灵动岛设置、解绑的快捷键保持解绑 |
| Rust：mi-wnp | 17 | PASS | 同前 |
| Rust：mi-devtools 端到端 | 25 | PASS | 原有 24 个 + 超限封面只丢弃、连接保持、之后的正常封面照常接收 |
| Rust：mi-probe | 2 | PASS | 同前 |
| Rust：mi-desktop（桌面端） | 15 | PASS | 灵动岛模式优先级（全屏、空闲、固定、细条）、尺寸与位置（含 150% 缩放、过小工作区）、快捷键解析（非法键、缺修饰键、重复）、View 状态映射（真实 Engine） |
| 扩展单元测试（`npm test`） | 8 | PASS | rev3 编码/解码、空值、转义、页面数据校验 |
| 扩展 e2e：连接器 | 1 | PASS | 真实扩展 + 真实 `mi-probe auto`：10 条命令全部“已确认”；只上报 Apple Music 页，另一网站上的同款页面 0 次调用；封面按 512px 请求且被接收、0 次超限；adapter 重启后扩展自动重连，弹窗显示已连接，再 4 条命令确认 |
| 扩展 e2e：桌面端 | 1 | PASS | 真实 `music-island` + 真实扩展 + Xvfb：灵动岛 240×42 位于顶部正中；悬停展开 360×152，离开收回；`Ctrl+Alt+Shift+Space` 暂停、`Ctrl+Alt+Shift+PageDown` 下一首（X11 真实按键）；点击岛上播放键恢复播放；关闭标签页后显示“无来源” |
| Windows 交叉检查 | — | PASS | `cargo clippy -p mi-desktop --target x86_64-pc-windows-msvc -- -D warnings`（只做类型检查，未运行） |

反向验证（确认测试能抓到问题）：

- 把扩展页面脚本改回“方法脱离实例调用”（WNP 3.1.0 的写法），连接器 e2e 失败，命令结果 `provider_failed`。
- 在测试配置里解绑播放/暂停快捷键，桌面端 e2e 失败（等不到暂停）。

开发中发现并修复：

- 新曲目封面与上一首字节相同时，灵动岛封面消失（隐藏图片时未清除缓存的哈希）。
- Linux 上 GTK 把灵动岛窗口撑到约 200px 高（见 ADR-007 §后果）。

**未运行**（须 Windows 真机，见 [PHASE0-RUNBOOK §8](PHASE0-RUNBOOK.md)）：真实 Apple Music 页面、Edge、登录后订阅播放、MV3 后台空闲保活（R16）、重开浏览器后自动重连（R14）、真实 YouTube 页并存（R11）、U01–U05、最大化细条、托盘、开机启动、单实例。

