# 开发路线图与任务清单

2026-12-10 | v0.2 | 规划；勾选项表示代码已完成并通过 Linux 自动化测试，**不代表 Windows 真机已验证**

## 0. 编号与优先级对照

任务编号用 `PH<阶段>-<序号>`，与 PRD 的优先级 P0/P1/P2 区分。

| PRD 功能 | 优先级 | 阶段 |
|---|---|---|
| F01 接入引导（诊断部分）、F02 来源选择、F04 播放控制、F05 进度、F11 异常恢复 | P0 | Phase 0（协议/核心）→ Phase 0.5/1（界面） |
| F08 全局快捷键、F09 托盘 | P0 | Phase 0.5 |
| F03 播放状态、F06 灵动岛、F10 设置、F12 模块同步、F20 全屏避让 | P0 | Phase 1 → v0.1.0 |
| F07 悬浮播放器 | P0 | Phase 1b → v0.2.0 |
| F13 主题、F16 游戏模式、F17 音量、F15 收藏/随机/循环、F14 歌词 | P1 | Phase 2（逐项能力门槛；F14 默认不排期） |
| F18 任务栏邻接、F19 插件/手柄/OBS | P2 | Phase 3 |

## Phase 0 — 真实播放控制技术验证

- [x] PH0-01 Rust workspace、依赖锁定、CI（Linux + Windows：fmt / clippy / test）。不引入 Tauri。
- [x] PH0-02 研读 WNP 官方 C 库与扩展源码，审计许可、构建与安全，输出 [ADR-001](adr/ADR-001-wnp-integration.md) 与 [WNP-PROTOCOL](WNP-PROTOCOL.md)。
- [x] PH0-03 Rust 原生 WNP rev3 adapter：127.0.0.1 监听、Origin 允许列表、限额、心跳、封面、命令回执。
- [x] PH0-04 mi-core：来源选择规则、命令确认语义、全局 generation/revision、watch 发布、配置原子写入。
- [x] PH0-05 mi-probe 验证工具：交互控制、`auto` 自动回合（成功率与延迟分位数）、能力矩阵 JSON 报告。
- [ ] PH0-06 **真机**：Edge/Chrome + 真实 Apple Music，读取状态与四项基础控制闭环，记录能力矩阵（**FAIL**：Chrome 状态与能力通过，但 WNP `v3.1.0` 四项控制 0/20 全败；Edge NOT RUN；见 [POC-RESULTS](POC-RESULTS.md)）。
- [ ] PH0-07 **真机**：多来源（Apple Music + 其他网页、两个 Apple Music 标签页）、刷新、关闭浏览器、睡眠恢复、端口冲突；核实扩展实际 Origin（**FAIL**：Chrome 真实 Origin、刷新恢复、端口冲突已验证通过；但 R11 YouTube 封面超 2 MiB 导致断连死循环、R14 重开浏览器未自动重连；R15/R16 与 Edge NOT RUN）。
- [ ] PH0-08 **真机 UI 技术验证**：Tauri/WebView2 非激活窗口、透明区域点击穿透、随状态调整尺寸、混合 DPI 定位、多窗口内存、前台全屏检测（NOT RUN：本机无编译工具）。
- [ ] PH0-09 Apple Music Windows 应用可行性记录（是否出现在系统媒体会话、应用 ID、能力）（NOT RUN：本机未安装官方 Apple Music Windows 应用；已用 PS 5.1 核实 Chrome 双媒体标签页仅暴露 1 个 GSMTC 会话）。
- [ ] PH0-10 完成 [POC-RESULTS](POC-RESULTS.md) 真机部分并定稿 ADR-001。

Gate：真实 Apple Music 状态和四项基础控制闭环通过，来源准确、断线可知、Origin 校验在真机上生效、PH0-08 无阻断性问题。未通过则先修复或切换方案，不开始大规模 UI 建设。

## Phase 0.5 — 无界面日用版（托盘 + 快捷键）

最早可日常使用的版本，直接满足 US-01。

- [ ] PH05-01 Tauri 2 壳（无可见窗口），托盘：连接状态、来源选择、退出。
- [ ] PH05-02 全局快捷键：默认 3 个组合（PRD §5），注册失败提示，按住不重复，退出释放。
- [ ] PH05-03 托盘通知显示命令结果（确认/失败/结果未知），不伪造成功。
- [ ] PH05-04 T07 快捷键冲突清单真机核对（JetBrains、VS Code、Chrome、Office）。

## Phase 1 — 灵动岛（v0.1.0）

- [ ] PH1-01 typed IPC：窗口订阅 AppSnapshot（watch），命令带 generation。
- [ ] PH1-02 灵动岛：compact/expanded/hidden/pinned，非激活窗口，尺寸随状态变化，顶部重叠策略（PRD §4.1）。
- [ ] PH1-03 F20 全屏避让。
- [ ] PH1-04 设置页：连接诊断（F01 四种状态）、来源选择、快捷键、端口与 Origin。
- [ ] PH1-05 封面经本地协议提供，CSP 禁止远程资源。
- [ ] PH1-06 单元/集成测试、真机 smoke、打包与安装/卸载测试、许可证审计。

Gate：PRD 的 P0 验收（除 F07）通过；发布 v0.1.0 前确认可复现构建与安装/卸载。

## Phase 1b — 悬浮播放器（v0.2.0）

- [ ] PH1B-01 悬浮窗：置顶、拖动、进度（能力可用时）。
- [ ] PH1B-02 窗口位置：显示器特征 + 锚点 + 相对偏移，拔屏回落（ARCHITECTURE §5.5）。
- [ ] PH1B-03 双窗口状态同步测试（T04）。

## Phase 2 — 体验提升

- [ ] PH2-01 主题、封面取色、动效、低动态效果模式（F13）。
- [ ] PH2-02 收藏、音量、随机、循环逐项能力检测与真实控制确认（F15/F17）。当前已知：Apple Music 收藏不可用，循环受扩展缺陷影响。
- [ ] PH2-03 游戏模式、可恢复鼠标穿透（F16）。
- [ ] PH2-04 性能优化，8h 稳定性与端口冲突/断线压力测试。
- [ ] PH2-05 歌词（F14）：仅在找到合规来源后立项，默认不排期。

Gate：高级能力逐项有证据；不可用时禁用，不将条件功能算作完成。

## Phase 3 — 探索

- [ ] 任务栏邻接组件（不注入 Explorer）；实际任务栏嵌入另行立项。
- [ ] 手柄、OBS 状态输出、模块 API、其他平台与音乐服务（单独评估）。
- [ ] 如计划将 adapter 加入 WNP 官方列表：GitHub 开源、仓库名 `WebNowPlaying-xxx`、固定唯一端口（提交后不可改）、GitHub Releases 发布、版本号主版本与库修订号一致；私有开发阶段不申请上架。

## 工作方式

每阶段先完成设计和验收标准再实现，拆为可审阅 PR，使用小步提交。每个 PR 说明变更、参考项目、测试证据、能力限制及安全影响。不以 mock 截图、测试数量或未经验证的性能数字作为真实闭环证明。
