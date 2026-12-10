# ADR-007：桌面端外壳（Tauri 2 + 无构建前端）

- 状态：已实现 v0.1.0 范围（灵动岛、托盘、全局快捷键、设置）；Linux 自动化测试通过，**Windows 真机未验证**
- 日期：2026-12-10
- 相关：[PRD](../PRD.md) F06、F08、F09、F10、F12、F20，§4.1、§5；[ARCHITECTURE](../ARCHITECTURE.md)

## 背景

路线图原计划在 Phase 0 真机门槛通过后再做界面。用户 2026-12-10 决定先实现原产品（灵动岛、托盘、快捷键），真机验证并行进行。这里记录外壳的技术选择。

## 决定

1. **Tauri 2**（`apps/desktop`，crate `mi-desktop`，可执行文件 `music-island.exe`）。复用 `mi-core` 引擎与 `mi-wnp` adapter，不复制逻辑。
2. **前端不用 React/Vite**（原 ARCHITECTURE §2 计划）。灵动岛和设置页是纯 HTML/CSS/JS（`apps/desktop/ui`），无构建步骤、无 npm 运行时依赖，编译时嵌入 exe。界面小，单一数据源在 Rust 侧，不需要前端状态库。日后界面变复杂再评估。
3. **单一数据源**（F12）：Rust 侧把 `AppSnapshot` 转成 `View`（`apps/desktop/src/view.rs`），通过 `view` 事件推给所有窗口。窗口只渲染，不自行推断状态。
4. **灵动岛窗口**：
   - 无边框、透明、置顶、不进任务栏；`focusable(false)` 在 Windows 上就是 `WS_EX_NOACTIVATE`，另加 `WS_EX_TOOLWINDOW`，显示用 `SW_SHOWNOACTIVATE`，移动用 `SetWindowPos(SWP_NOACTIVATE)`。
   - 兜底：点击后若灵动岛仍成了前台窗口，把焦点还给之前的窗口（WebView2 可能自己抢焦点，这正是 U01 要验证的）。
   - 窗口尺寸就是岛的尺寸（横条 160×8 / 折叠 240×42 / 展开 360×152 DIP），没有大块透明边距；只有圆角外的几个像素仍属于窗口。横条和从横条展开的岛紧贴工作区顶边（`flush`），灵动岛样式离顶边 `top_margin`。
   - 模式由 Rust 侧的纯函数决定（`island.rs`，有单元测试）：用户隐藏 > 全屏避让 > 空闲隐藏 > 固定/展开 > 平时样式（`rest`：`strip` 默认 / `island` / `strip_over_maximized`）。
   - 横条的悬停由 Rust 判断（`PointerWatch`）：每 80ms 取一次鼠标位置，停在横条上（左右各放宽 24 DIP）300ms 展开，离开展开的岛 450ms 收回。不依赖网页视图在不激活的几像素高窗口里收到鼠标事件（真机 U06 失败的原因之一）。灵动岛样式的悬停计时仍在前端（180/450ms，可配置）。
5. **前台检测**（F20、§4.1）：Windows 上每 400ms 查一次前台窗口：覆盖整个显示器（或 `SHQueryUserNotificationState` 报告 D3D 全屏/演示模式）时隐藏；最大化窗口只影响“仅在最大化时用横条”这一样式。只看灵动岛所在显示器。
6. **封面**：不经 IPC 传字节。自定义协议 `micover`（Windows 上为 `http://micover.localhost/<hash>`）按哈希从当前快照取 PNG；CSP 只允许 `'self'`、IPC 与 `micover`，不允许远程资源。
7. **快捷键**：`tauri-plugin-global-shortcut`（底层 `RegisterHotKey`，带 `MOD_NOREPEAT`）。只在“按下”时执行。保存设置时新组合注册失败，保留原组合并提示（F08）。
8. **其他插件**：`single-instance`（第二次启动打开设置，避免两个进程争端口）、`autostart`（默认关闭）。
9. **配置**：快捷键与灵动岛选项加入 `mi-core` 的 `AppConfig`，mi-probe 与桌面端读写同一文件时不会丢字段。

## 后果

- Linux 上 GTK 会把 WebKitGTK 窗口锁在约 200px 高，除非窗口可调整大小并设最小尺寸。所以 Linux 版灵动岛设为可调整（无边框，用户拖不了）。Windows 不受影响。
- Linux 无合成器时透明区域显示为黑色，仅影响开发截图。
- 未实现：点击岛外解除固定（窗口不激活就收不到失焦事件，需要全局鼠标钩子，暂不做）；“聚焦灵动岛”快捷键与 Esc；托盘通知；悬浮播放器（v0.2.0）。

## 验证

已运行（Linux + Xvfb，真实 `music-island` 二进制，扩展 + 模拟页面）：

- 15 个单元测试：模式规则、几何（含 150% 副屏、过小工作区）、快捷键解析、View 状态映射。
- e2e：默认横条位于顶边正中、160×8、y=0；鼠标移到顶边横条上展开为紧贴顶边的 360×152、离开收回横条；`Ctrl+Alt+Shift+Space` 暂停、`Ctrl+Alt+Shift+PageDown` 下一首；点击岛上的播放键恢复播放；关闭标签页后显示 NoSource。把快捷键解绑后测试会失败（已验证）。
- Windows 交叉编译类型检查与 clippy 通过；CI 在 Windows 上编译 `music-island.exe` 并上传。

**未运行（须 Windows 真机）**：不抢焦点（U01）、尺寸切换闪烁与圆角点击（U02）、混合 DPI 与多显示器（U03）、内存（U04）、全屏避让与最大化细条（U05）、托盘、开机启动。步骤见 [PHASE0-RUNBOOK §8](../PHASE0-RUNBOOK.md)。
