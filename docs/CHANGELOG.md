# 文档变更记录

## 真机问题修复（2026-12-10，待复测）

来源：Windows 11 真机结果（POC-RESULTS §9，`phase0-desktop` 分支）。原因与修复逐项见 POC-RESULTS §9.3。

| 问题 | 修复 | 位置 |
|---|---|---|
| 全屏不隐藏、托盘左键不隐藏（U05、U07） | Windows 上隐藏改用 `ShowWindow(SW_HIDE)`，与显示方式一致 | `apps/desktop/src/platform` |
| 全屏判定只看窗口矩形 | 加 DWM 可见边框、1px 误差、`QUNS_BUSY`；诊断记录判定依据 | 同上 |
| 无封面（E02） | 封面地址多来源回退；失败后重试；弹窗显示封面状态 | `extensions/music-island/connector` |
| 关闭标签页后仍显示旧歌（E10） | 扩展仍连接时不显示最后状态 | `apps/desktop/src/view.rs` |
| 多个标签页无法手动切换（E07） | 灵动岛 ⇄ 按钮；设置页始终列出全部标签页 | `apps/desktop/ui` |
| 刷新后提示不准确（E09） | 提示改为“没有正在播放的 Apple Music” | 同上 |
| 命令失败无从排查（E04） | 诊断记录最近 20 条命令；网页拒绝原因带回扩展弹窗 | `apps/desktop/src/main.rs`、扩展 |
| 桌面端 e2e 偶发失败 | 首次悬停未展开时移出再移入一次 | `extensions/test/e2e/desktop.test.cjs` |
| 手册预期与 PRD 不一致（E07） | 改为“保持原选择、可手动切换” | PHASE0-RUNBOOK §8 |
| 用户反馈：灵动岛只在桌面上看得到 | 前台有最大化窗口时不再默认收成细条 | PRD §4.1、`mi-core` config、设置页 |
| 用户要求：平时只留一条横杠，随时能切歌 | 新增平时样式 `island.rest`：`strip`（默认，顶边 160×8 横条 + 进度线，鼠标推到顶边 0.3 秒展开）/ `island` / `strip_over_maximized`；横条悬停改由 Rust 按鼠标位置判断。替换了 `shrink_over_maximized` 与 `handle_hover_ms`，旧文件里的这两项被忽略 | PRD §4.1、ADR-007、`apps/desktop/src/island.rs`、`apps/desktop/ui` |

## v0.3（2026-12-10）：自有扩展与桌面应用

来源：Windows 11 Chrome 真机结果（WNP 3.1.0 控制 0/20、YouTube 封面断线循环、MV3 后台不自动重连）与用户决定“自己做插件，并实现灵动岛等原产品”。

| 变更 | 说明 | 位置 |
|---|---|---|
| 自有浏览器扩展连接器 | 取代 WebNowPlaying：MusicKit 方法在实例上调用；只上报 Apple Music；封面 512px；20s 保活、alarms 与启动时重连；固定扩展 ID 加入默认白名单 | `extensions/music-island/connector`；[ADR-006](adr/ADR-006-own-extension.md) |
| adapter：超限封面只丢弃 | 不再断开整条连接（真机 R11 死循环）；新增诊断计数 `oversized_covers`、`accepted_covers` | `mi-wnp` server；WNP-PROTOCOL §5 |
| 桌面应用 `music-island` | Tauri 2：灵动岛（折叠/展开/固定/细条/全屏隐藏）、托盘、3 个全局快捷键、设置页、单实例、开机启动（默认关） | `apps/desktop`；[ADR-007](adr/ADR-007-desktop-shell.md) |
| 配置 | `AppConfig` 增加 `hotkeys`、`island`；旧文件读取时补默认值，schema 仍为 1；配置路径统一为 `mi_core::config::default_path` | `mi-core` config |
| 顺序调整 | 真机门槛通过前先实现 v0.1.0 界面（用户决定）；界面在门槛通过前不发布 | ROADMAP 文首 |
| CI | Windows 产出 `music-island.exe`；新增 `extension` 任务（单元测试 + Playwright e2e，含真实桌面应用与真实按键） | `.github/workflows/ci.yml` |
| 文档 | ADR-004 标题更正；新增 ADR-006、ADR-007；ARCHITECTURE §2/§3/§8；POC-RESULTS §8；PHASE0-RUNBOOK §8；NOTICE（Tauri 依赖许可，含 5 个 MPL-2.0） | 各文件 |

开发中发现并修复：

| 问题 | 修复 |
|---|---|
| 新曲目封面与上一首字节相同时，灵动岛封面消失 | 隐藏图片时清除缓存的哈希 |
| Linux 上 GTK 把灵动岛窗口锁在约 200px 高 | Linux 版窗口设为可调整大小并设最小尺寸 |
| 无曲目时灵动岛仍显示播放动画 | 无曲目时隐藏 |
| 设置页显示内部原因代码 `waiting_for_extension` | 改为中文说明或不显示 |

## v0.2（2026-12-10）

来源：对 v0.1 文档的评审（结合 PRD）+ WNP 官方库与扩展源码核实（RESEARCH §8）。

| # | 评审问题 | 修改 | 位置 |
|---|---|---|---|
| 1 | 默认快捷键与 JetBrains / VS Code 冲突，`RegisterHotKey` 无法发现 | 默认只启用 3 个 Ctrl+Alt+Shift 组合，其余不绑定；增加冲突清单测试 | PRD §5、F08、T07 |
| 2 | 灵动岛与最大化窗口标题栏/标签栏重叠，全屏遮挡 | 新增顶部重叠策略；窗口尺寸随状态变化；新增 F20 全屏避让（P0）与 T12 | PRD §4.1、F06、F20 |
| 3 | “不抢焦点”与“Esc / 键盘可访问”矛盾 | 默认不激活；经“聚焦灵动岛”快捷键后才支持键盘；技术验证放入 Phase 0 | PRD F06、§4.1、§6；ROADMAP PH0-08 |
| 4 | GSMTC 降级无法保证“误控 0 次”；遗漏 Apple Music Windows 应用 | GSMTC 不作 MVP 控制降级；Windows 应用列为 P1 条件能力 | PRD §1.1；ARCHITECTURE §1；RESEARCH §1、§3、§4 |
| 5 | 恢复“已选播放源”但不持久化来源 | 持久化选择规则而非 sourceId | PRD US-05、F02；ARCHITECTURE §5.2 |
| 6 | 命令确认语义不完整 | ACK=accepted；逐命令确认条件；切换类命令解析为显式命令；单一进行中命令；超时与迟到确认 | PRD §4.5；ARCHITECTURE §5.3 |
| 7 | 路线图编号与优先级撞名；F13 阶段不一致 | 改用 `PH<阶段>-<序号>`，新增功能→阶段对照表 | ROADMAP §0 |
| 8 | 连接方向写反；“固定兼容版本”做不到 | 本应用是服务端，不主动重连；用协议修订号判断兼容 | PRD §4.4、F11；ARCHITECTURE §1、§5.4；RESEARCH §6 |
| 9 | 状态机缺转移 | 补全转移和“事件→状态”对照表 | PRD §4.4 |
| 10 | 先取快照再订阅有竞态；generation 不可跨源比较 | watch 通道；generation 全局单调 | ARCHITECTURE §5.1 |
| 11 | 领域模型混用 Capability 与命令；mock 在正式类型中 | 拆分 CommandKind / WireCommand；mock 只在 mi-devtools | ARCHITECTURE §4 |
| 12 | 远程封面与 CSP 冲突 | 扩展发送 PNG 二进制，UI 走本地协议 | ARCHITECTURE §6 |
| 13 | 多屏位置存全局逻辑坐标不可靠 | 显示器特征 + 锚点 + 相对偏移 | ARCHITECTURE §5.5；PRD §4.2 |
| 14 | “目标源”定义有歧义；缺两个 Apple Music 标签页用例 | 新增目标源定义；T03 增加用例 | PRD §1.1、T03 |
| 15 | MVP 范围过大 | 拆为 v0.1.0（托盘+快捷键+灵动岛）与 v0.2.0（+悬浮窗）；新增 Phase 0.5 | PRD §8；ROADMAP |
| 16 | Phase 0 不需要 Tauri；FFI/helper 之外缺原生实现选项 | ADR-001：Rust 原生实现 rev3 | ADR-001；ROADMAP PH0-01 |
| 17 | 风险最高的窗口技术未进 Phase 0 | 新增 PH0-08 UI 技术验证 | ROADMAP |
| 18 | 性能指标口径不清 | 内存含 WebView2；空闲 CPU 分两种场景 | PRD §6 |
| 19 | 歌词无合规来源 | 明确“默认不排期” | PRD F14、US-06 |
| — | 源码核实新增：收藏不可用、循环命令有扩展缺陷、上一首先 seek 到 0、C 库无 Origin 校验与消息上限 | 更新 F15、§4.5、ADR-001 | PRD；RESEARCH §8；ADR-001 |
| — | 实现中发现：扩展逐条上报播放器，先到的会被自动选中 | 新增 1.5s 稳定窗口与“唯一正在播放”规则 | PRD F02；ARCHITECTURE §5.2 |

## 代码评审修复（2026-12-10）

对 Phase 0 代码自查后修复 9 处问题，测试从 95 个增至 101 个：

| 问题 | 修复 | 位置 |
|---|---|---|
| 页面报告“已停止”（如队列播完）时播放/暂停快捷键被拒绝 | 停止视同暂停，切换解析为播放 | `mi-core` engine；PRD §4.5；ARCHITECTURE §5.3 |
| 稳定窗口内用户自己暂停会让选择变成歧义 | 窗口内只在候选集合变化时重选 | `mi-core` engine；PRD F02；ARCHITECTURE §5.2 |
| 连接关闭时发出的命令要等 3s 超时才报错 | 先注销连接再上报移除，命令立即失败 | `mi-wnp` server |
| accept 出错时空转占满 CPU | 出错后退避 100ms | `mi-wnp` server |
| 未完成握手的连接不受连接数上限约束 | 握手中的连接单独计数并限制 | `mi-wnp` server |
| 心跳异常状态在收到普通消息时来回跳变 | 任何入站帧都视为存活 | `mi-wnp` server |
| auto 模式两条命令间隔中按 Ctrl+C 无效 | 间隔等待也响应 Ctrl+C | `mi-probe` |
| 汇总可能漏掉最后一条命令的最终结果 | 直接写入最终记录，并防止被乱序的中间记录覆盖 | `mi-probe` |
| `select <序号>` 可能选中列表变化后的另一个来源 | 序号按最近一次 `sources` 的输出解析 | `mi-probe` |

## v0.1（2026-12-10）

初始规划文档：README、RESEARCH、PRD、ARCHITECTURE、ROADMAP、AGENTS。
