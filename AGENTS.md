# Coding agent instructions

本文件适用于 Codex、Claude Code、Antigravity 等编码工具。

1. 先读 README、docs/RESEARCH.md、docs/PRD.md、docs/ARCHITECTURE.md、docs/ROADMAP.md、docs/adr/、docs/WNP-PROTOCOL.md、docs/POC-RESULTS.md。文档优先级：明确用户指令 > PRD 验收与安全约束 > 技术提案；冲突写 ADR，不擅自扩范围。
2. 当前状态：Rust 核心、adapter、自有浏览器扩展（ADR-006）和桌面应用（灵动岛、托盘、快捷键，ADR-007）已实现并通过 Linux 自动化测试；Windows 真机验证未完成（见 docs/POC-RESULTS.md）。2026-12-10 用户决定界面与真机验证并行开发，但 Phase 0 Gate 通过前不发布。不虚构实测，不将 mock 当作真实数据。若环境非 Windows 或未登录官方网页，只做可自动化测试的部分，并清楚标记真机验证未完成。
3. 不重新实现 Apple Music 音频播放、下载、DRM、账号或支付；不读取凭据、Cookie、令牌。不调用未经许可的歌词抓取接口。
4. 桌面端由 ADR-001 决定：Rust 原生实现 WNP rev3 协议（crates/mi-wnp），以官方库与扩展源码为规范，记录在 docs/WNP-PROTOCOL.md；浏览器端由 ADR-006 决定：自有扩展（extensions/music-island）说同一协议，WebNowPlaying 扩展仅作备选。协议有变化时先核实源码并更新该文档与 ADR。GSMTC 不作 MVP 的控制降级，不误控其他来源。不要臆造 WNP 协议字段。
5. 真实源状态为唯一真相。命令需 ID、来源和 generation；不支持、断开、超时均明确处理；扩展回执只代表“已接受”，确认要看状态变化（PRD §4.5）。Mock 只能在开发/测试环境使用，只放在 crates/mi-devtools，正式 crate 不得依赖它。
6. 任何第三方源码复用须记录仓库、commit、文件、许可、修改及 NOTICE；未审计不得直接复制。Cider 1/2 不直接复用源码。
7. 依赖版本锁定，最小权限，所有本地通信默认 loopback。记录安全风险；不要求关闭系统安全组件。
8. 所有 UI 模块可独立开关，共享 Rust Core 状态。窗口变化不影响浏览器播放。支持 Win11、双屏和 DPI。其他 OS 暂非目标。
9. 提交前运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`，并报告通过/失败/未运行，记录具体环境。未经过 Windows 真机验证的功能必须标注未验证。
10. 开始工作时给出实施计划、将改动的文件与验收标准；结束时提供变更摘要、测试结果、阻塞与下一阶段建议。不要自行公开仓库或发布 release。

## 下一个任务提示词

> 阅读仓库文档与 docs/POC-RESULTS.md。若在 Windows 11 上且已登录 Apple Music Web：按 docs/PHASE0-RUNBOOK.md 执行真机验证，把每一项结果（含环境、扩展版本、报告 JSON）填进 POC-RESULTS，失败项写明现象，不要改写成通过。若不在 Windows：只做 PH0-08 Tauri 窗口技术验证中可在本机构建的部分，真机项标记 NOT RUN。不要进入 Phase 1，不要伪造控制成功。结束时报告变更、测试结果、阻塞与下一步。
