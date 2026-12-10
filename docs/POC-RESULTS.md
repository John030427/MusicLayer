# Phase 0 POC 结果

| 项 | 内容 |
|---|---|
| 更新日期 | 2026-12-10 |
| 结论 | 协议层与核心逻辑：**自动化测试通过（Linux）**。Windows 真机：**NOT RUN**。Phase 0 Gate：**未通过（待真机）** |

## 1. 本次运行环境

| 项 | 值 |
|---|---|
| 系统 | Linux x86_64（云端开发容器），**不是 Windows** |
| 工具链 | rustc 1.97.0 / cargo 1.97.0 |
| 浏览器 / 扩展 / Apple Music | 无。端到端测试使用 `mi-devtools` 中的**模拟扩展** |
| Windows 目标 | 开发容器中仅 `cargo check --target x86_64-pc-windows-msvc` 通过。GitHub Actions `windows-latest`（Windows Server 2025，rustc 1.100.1 MSVC）上 fmt、clippy 与 101 个测试全部通过（run 48470228030）。这证明能在 Windows 上编译和运行测试，**不是真机验证**（无浏览器、扩展、Apple Music，也不是 Windows 11） |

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

## 4. 真机验证（全部 NOT RUN）

按 [PHASE0-RUNBOOK](PHASE0-RUNBOOK.md) 执行后填写。

| 编号 | 项目 | Edge | Chrome | 备注 |
|---|---|---|---|---|
| R01 | 扩展连接自定义 adapter，握手成功 | NOT RUN | NOT RUN | |
| R02 | 扩展实际 Origin 与允许列表一致 | NOT RUN | NOT RUN | 填实际 Origin |
| R03 | 读取标题/艺人/专辑/封面/播放态/进度 | NOT RUN | NOT RUN | |
| R04 | 能力列表（预期：无 rating） | NOT RUN | NOT RUN | |
| R05 | 播放/暂停（切换解析为显式命令）确认 | NOT RUN | NOT RUN | |
| R06 | 下一首确认 | NOT RUN | NOT RUN | |
| R07 | 上一首确认（含第一首/播放超过 3 秒） | NOT RUN | NOT RUN | |
| R08 | 跳转确认 | NOT RUN | NOT RUN | |
| R09 | T02：20 条命令成功率 ≥95%，p50/p95 | NOT RUN | NOT RUN | 附 JSON |
| R10 | 后台/最小化浏览器时命令仍有效 | NOT RUN | NOT RUN | |
| R11 | Apple Music + YouTube：误控 0 | NOT RUN | NOT RUN | |
| R12 | 两个 Apple Music 标签页：歧义提示、手动选择、重启后按规则恢复 | NOT RUN | NOT RUN | |
| R13 | 刷新页面后自动重新选中 | NOT RUN | NOT RUN | |
| R14 | 关闭/重开浏览器，重连耗时 | NOT RUN | NOT RUN | |
| R15 | 睡眠唤醒后恢复，耗时 | NOT RUN | NOT RUN | |
| R16 | 10 分钟以上无周期性断连（MV3 service worker） | NOT RUN | NOT RUN | |
| R17 | 端口冲突提示 | NOT RUN | — | |
| R18 | 循环命令（预期因扩展缺陷失败） | NOT RUN | NOT RUN | 仅记录 |
| R19 | Apple Music Windows 应用的 AUMID 与能力 | NOT RUN | — | PH0-09 |
| R20 | 浏览器向系统暴露的媒体会话数量（两个标签页都播放） | NOT RUN | NOT RUN | 核实 GSMTC 判断 |
| U01–U05 | UI 技术验证（非激活、透明点击穿透、尺寸切换、混合 DPI、内存、全屏检测） | NOT RUN | — | 需 Tauri 原型 |

## 5. 已知风险与待决

1. 扩展真实 Origin 未核实；若与默认允许列表不同，连接会被拒绝（有诊断，可配置）。
2. MV3 service worker 生命周期可能导致周期性断连，影响“状态与网页一致”。
3. 扩展在暂停时约 1 秒节流上报，曲目同步 P95 ≤1s 可能处于边界。
4. 同一来源只允许一个进行中命令：连续快速切歌时第二次会被拒绝（busy），需真机评估体验。
5. 以上协议细节来自源码阅读（RESEARCH §8），扩展自动更新后可能变化。

## 6. 下一步

1. 在 Windows 上按手册完成 R01–R20，回填本表；若 R02 不一致，先修正允许列表再继续。
2. PH0-08：最小 Tauri 原型验证 U01–U05。
3. Gate 通过后进入 Phase 0.5（托盘 + 快捷键）。
