# Phase 0 POC 结果

| 项 | 内容 |
|---|---|
| 更新日期 | 2026-12-10 |
| 结论 | **2026-12-10 更新**：WebNowPlaying 不再作为默认数据源，改用自有扩展（ADR-006），并已实现桌面端灵动岛/托盘/快捷键（ADR-007）。本次已执行 Windows 真机验证（§9）。自有扩展 T02 确认 20/20，桌面窗口与交互仍有失败项，Phase 0 Gate 未通过。以下为此前 WNP 真机结论。<br>自动化测试：101/101 PASS（Linux 及 CI `windows-latest`）。Windows 11 真机（Chrome）：**WNP 侧 Phase 0 Gate 未通过（FAIL）**——Origin、连接、状态读取、能力矩阵、刷新恢复、端口冲突、GSMTC 单会话假设均验证通过；但存在 **2 个阻塞性问题**：① WebNowPlaying `v3.1.0` 对 Apple Music Web 的 4 类控制命令全部失效（T02 20/20，成功率 0%）；② 同时打开 YouTube 时封面帧超 2 MiB 触发 `oversized_messages`，导致每秒断连重连死循环。Edge 列、R10/R15/R16/R18/R19 与 U01–U05 为 `NOT RUN`。 |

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
| Rust：mi-desktop（桌面端） | 15（§9.3 修复后 17） | PASS | 灵动岛模式优先级（全屏、空闲、固定、细条）、尺寸与位置（含 150% 缩放、过小工作区）、快捷键解析（非法键、缺修饰键、重复）、View 状态映射（真实 Engine）；修复后新增：关闭标签页不显示旧歌、扩展断开才显示最后状态、第二个标签页可切换 |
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

## 9. Windows 11 真机验证：自有扩展与桌面应用（2026-12-10）

按 [PHASE0-RUNBOOK §8](PHASE0-RUNBOOK.md) 执行。使用 Apple Music 官方网页公开试听，未登录订阅账户。浏览器使用隔离配置。原有 Chrome 中的 WebNowPlaying 未停用，默认端口的桌面测试可能同时看到无活动媒体的 WNP 连接。T02 改用临时回环端口 17391，探针只接收到自有扩展的一个连接。产品代码与构建产物均原样运行。

| 项目 | 环境 |
|---|---|
| 系统 | Windows 11 26H2 x64，Build 26300.9974 |
| 显示器 | 单屏 2560×1440，144 DPI（150%） |
| 浏览器 | Google Chrome 159.0.8154.58，Microsoft Edge 158.0.437.0.61，另用 Chromium 149.0.7827.55 交叉检查 |
| 扩展 | MusicIsland 0.2.0，ID `kcoejfcmhdjaogmgecodpfdcmojmmplp`，来自同一 CI 产物；与检出源码比对通过（统一换行符后） |
| 桌面应用 | [GitHub Actions 48512979083](https://github.com/John030427/MusicLayer/actions/runs/48512979083)，提交 `4f2341b3232298fd09437a9e1283586759c74dd9`，`music-island.exe` SHA256 `446D4D97C4C2663A1A19A110CB70C2BB5DBE80ADD994CE02DBF2DF92BCF4B7DC` |
| 探针 | 同一 CI 的 `mi-probe.exe`，SHA256 `2F5A9A4F40898C83ABF56F3A721AFFAF897F7CFBB9BDF642AD9DF6579F40C5D9`。两项 exe 哈希均与 CI Windows 日志相符 |
| 本机 Rust 校验 | fmt、Clippy、workspace 单测均未在真机重跑。本机没有 Rust/编译工具，本轮未安装。同一提交的上游 CI 成功。独立运行扩展 rev3 Node 单测，8/8 通过 |

### 9.1 连接与控制

| 编号 | 结果 | 实测记录 |
|---|---|---|
| E01 | PASS | 正式版 Chrome 和 Edge 的扩展弹窗页面显示连接 `127.0.0.1:7391`，真实试听时各自上报 1 个标签页。弹窗作为扩展页面打开。T02 另核实自有扩展 Origin 与握手。 |
| E02 | FAIL | 两个正式浏览器均能同步歌名和艺人，进度随试听推进。灵动岛反复显示空封面。Chrome T02 的诊断为 `accepted_covers: 0`，无超限或格式错误；缺失发生在封面入库前，具体环节未判定。 |
| E03 | PASS | Chrome 原生窗口展开约 203 ms、收回约 453 ms，Edge 约 203/500 ms；折叠横居中，尺寸 360×63 物理像素（240×42 DIP）。 |
| E04 | FAIL | 正式 Chrome 点击暂停、上下首、半程跳转成功，首次连续点暂停后继续未生效，网页在 5 秒内仍暂停。Chromium 对照与正式 Edge 均观察到暂停、继续、上下首、跳至约 15/30 秒。 |
| E05 | NOT RUN | 正式 Chrome 复测 3/3（暂停、下一首、上一首），前台保持测试记事本。首轮按键驱动没有提供正确的扩展扫描码。复测后测试文件连基准输入也未写入，无法核实「无多余字符」子项。 |
| E06 | PASS | Chrome 测试窗口前后均为最小化，3 个系统快捷键均改变真实网页状态；记事本保持前台。正文无多余字符的子项未独立验证。 |
| E07 | FAIL | Chrome 扩展报告两个标签页，两页都暂停，灵动岛仍显示已选曲目，没有出现选择来源提示。未完成手动选择后的路由验证。 |
| E08 | PASS | Chrome 实际播放 YouTube 公共视频，点击岛暂停 Apple Music，YouTube 仍在播放同一视频且进度前进；扩展仍连着，Apple Music 标签页计数 1。首次采集脚本被 YouTube Trusted Types 拒绝，修正观测方式后通过。 |
| E09 | FAIL | 已暂停的真实 Apple Music 页刷新后，扩展连接仍在；等 10 秒未恢复曲目上报（弹窗 0 个）。公开试听没有自动重启。 |
| E10 | FAIL | 关闭最后一个 Apple Music 标签页后，扩展计数归 0；当时灵动岛仍显示过期曲目与「连接已断开 · 显示的是最后状态」，不同于本项预期提示。 |
| E11 | PASS | 正式 Chrome 的试听暂停后，断开调试客户端并静置 607.02 秒，快捷键从记事本恢复网页播放。扩展仍显示已连接并上报 1 个标签页。静置后段对 Chrome 进程树的 75 次 TCP 采样均观察到同一个连接端口。 |
| E12 | NOT RUN | 正式 Chrome 测试扩展由 DevTools 临时加载，完全重启后扩展页不可用，无法判断正常持久安装的行为。补测 Chromium 按同一启动参数关闭再打开，无额外重载，重新连接后弹窗显示 1 个真实来源，重启和观测脚本整体小于 9 秒。 |
| E13 | PASS | 由设置页退出实际 exe，端口释放。原浏览器和扩展保持开启；重新启动 exe 到弹窗显示连接约 2.86 秒。 |
| E14 | PASS | 同批探针先占用 7391 时，桌面程序仍启动，岛显示「无法连接浏览器」及本机端口无法监听。退出探针后点设置页重试，桌面宿主重新占有 7391。 |
| E15 | FAIL | 正式 Edge E01、E03、E04 通过；记事本前台三键也都改变网页状态且保持焦点，正文子项未核实。E02 缺封面。 |
| E16 | PASS | 关闭桌面进程，用同批 CI 探针在正式 Chrome 执行 5 轮，20/20 确认，0 失败、0 超时。确认延迟 p50/p95：播放/暂停 45/263 ms、下一首 69/117 ms、上一首 80/112 ms。[探针 JSON](poc-evidence/t02-own-windows-desktop-2026-12-10.json) |

### 9.2 窗口行为

| 编号 | 结果 | 实测记录 |
|---|---|---|
| U01 | NOT RUN | 记事本前台快捷键焦点已核验。此项单独测试在前台切换后未能稳定打开用于点击的展开态，未取得点击后的前台采样和续打证据。 |
| U02 | PASS | 正常前台窗口下重复 3 次展开／收起（203–218 / 469–484 ms），稳态采样未见黑框或残影，未逐帧记录。折叠态四个圆角外缘各取一个像素，Windows 命中测试仍落在岛窗口，不能点穿。 |
| U03 | NOT RUN | 单显示器，无法检验混合 DPI、副屏定位和拔屏回退。 |
| U04 | PASS | 设置页与灵动岛两窗打开，桌面宿主及 7 个 WebView2 子进程，Windows 性能计数器 `WorkingSetPrivate` 合计 **120.01 MB**（专用驻留内存，对照 ≤200 MB）。同样进程的总工作集约 486 MB，私有提交约 265 MB，供排查时区分共享页和提交量。 |
| U05 | FAIL | 前台 Edge 进入原生全屏（2560×1440）后，观察 4 秒，顶部 180×9 物理像素细条仍可见，未按预期隐藏。 |
| U06 | FAIL | 最大化前台 Edge 时可见 180×9 物理像素细条；两次移入，均在 3 秒内未展开，无法继续固定检查。 |
| U07 | FAIL | 托盘溢出区内左键试两次，岛仍可见。右键菜单可打开设置和退出；退出后进程终止且 7391 释放。菜单列出的三个播放项未逐项实测。 |
| U08 | PASS | 运行中再次启动同一 exe，第二个进程退出，原 PID 保持 7391 监听，原实例呈现设置页；只保留一个桌面宿主。 |
| U09 | PASS | 下一首改为 Ctrl+Alt+Shift+Right 后已注册，并实际切歌；另一个测试进程占用 Ctrl+Alt+Shift+F9 后，设置显示已被占用并保留 Right。已恢复默认键。首轮注入扫描码不正确，修正后成功复测。 |
| U10 | NOT RUN | 本次没有修改启动项或重启这台正在使用的系统。 |

结论：自有扩展在真实网页上的基础命令链已跑通。桌面端仍有封面、来源选择、刷新和窗口行为问题，本次 Phase 0 Gate 未通过。

### 9.3 原因分析与修复（2026-12-10，**待真机复测**）

以下修复只在 Linux 自动化测试与 Windows 交叉编译检查中验证过，真机结果仍以上表为准。

| 编号 | 原因 | 修复 |
|---|---|---|
| U05、U07 | 灵动岛用 Win32 `ShowWindow` 显示，却用 Tauri 的 `hide()` 隐藏。Tauri 内部仍记着窗口“未显示”，`hide()` 什么也不做。U05 看到的 180×9 细条就是全屏前（最大化）留下的样子 | Windows 上隐藏也改用 `ShowWindow(SW_HIDE)` |
| U05（加固） | 只比较 `GetWindowRect` 与显示器矩形 | 另比较 DWM 可见边框，允许 1px 误差；`SHQueryUserNotificationState` 报 `QUNS_BUSY` 时也算全屏。“复制诊断信息”新增 `foreground_sample`（窗口类名、矩形、是否最大化、系统通知状态、判定依据），不含窗口标题 |
| U06 | 未能确定。可能是 U05 的隐藏问题留下的状态混乱，也可能是鼠标进入事件丢失 | 灵动岛在 `mousemove` 时补记悬停；诊断新增 `island.request/visible/monitor`。需复测 |
| E02 | 页面脚本只用 `MusicKit.formatArtworkURL` 取封面地址，真实页面上大概率没有这个函数（诊断无任何封面帧，也无错误计数）；下载失败的地址永久不再重试 | 依次尝试 `formatArtworkURL`、`artwork.url` 模板（替换 `{w}{h}{c}{f}`）、`artworkURL`、页面 Media Session 封面；失败 30 秒后重试；扩展弹窗显示“封面：已发送 N 张”或失败原因。e2e 新增无 `formatArtworkURL` 的模拟页面 |
| E07 | 行为符合 PRD F02（已稳定的选择不因新标签页出现而切换），手册预期写错了；但界面没有手动切换入口 | 灵动岛展开后，有多个 Apple Music 标签页时显示 ⇄ 切换按钮（“1/2”）；设置页始终列出全部标签页并可切换 |
| E09 | 公开试听刷新后网页里没有当前曲目，MusicKit 无可上报内容；岛上的“没有 Apple Music 标签页”不准确 | 提示改为“没有正在播放的 Apple Music”，并说明刷新后需在网页上重新播放；弹窗显示“另有 N 个未在播放” |
| E10 | 标签页关闭后，界面仍显示最后状态并标“连接已断开”。“最后状态”本应只用于扩展断开的情况 | 扩展仍连接时，来源消失即显示“没有正在播放的 Apple Music”；扩展断开时才显示最后状态 |
| E04 | 无法从记录判断：可能是第一条命令未完成时第二次点击被拒绝（“上一个操作还在进行”），也可能是网页拒绝了 `play()` | 诊断新增 `recent_commands`（最近 20 条命令的结果与耗时）；网页拒绝时把错误名（如 `NotAllowedError`）带回扩展，弹窗显示“上次失败” |
| CI | `phase0-desktop` 的 CI 失败是桌面端 e2e 偶发：首次悬停未展开（该提交只改了文档） | 测试在 5 秒内未展开时移出再移入一次，并打印提示；本地连续 3 次运行均未触发 |

