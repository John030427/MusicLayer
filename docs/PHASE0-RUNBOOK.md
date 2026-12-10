# Phase 0 真机验证手册（Windows 11）

目的：用真实的 Edge/Chrome + WebNowPlaying 扩展 + Apple Music Web 完成 ROADMAP 的 PH0-06、PH0-07、PH0-09，并把结果填进 [POC-RESULTS](POC-RESULTS.md)。所有结论以本手册的实际操作为准；模拟扩展（`fake-extension`）的结果不能当作证据。

## 0. 准备

1. 获取 `mi-probe.exe`，二选一：
   - **不装开发工具（推荐用于只做验证）**：在 GitHub 仓库的 Actions 页面打开最近一次成功的 `ci` 运行，下载构建产物 `mi-probe-windows-x64`（zip，内含 `mi-probe.exe`，静态链接，无需 VC++ 运行库）。运行日志的 “sha256 of mi-probe.exe” 步骤给出了校验值，可用 `Get-FileHash mi-probe.exe` 核对。程序未签名，首次运行可能出现 SmartScreen 提示。下文命令中的 `.\target\release\mi-probe.exe` 换成你解压后的路径。这种方式下发现 bug 只能记录，不能在本机修改后重新编译。
   - **自己编译**：安装 Rust（<https://rustup.rs>，需要 Visual Studio Build Tools 的 “Desktop development with C++”），在仓库根目录运行：

     ```powershell
     cargo build --release -p mi-probe
     ```

     产物：`target\release\mi-probe.exe`。
2. 窗口技术验证（第 6 节）需要编译 Tauri 原型，必须走“自己编译”。
3. 在 Edge 和 Chrome 中分别安装 WebNowPlaying 扩展（Chrome 应用商店，Edge 也从该商店安装），记录扩展版本。
4. 在扩展设置的 Adapters 页面点击 “Add custom adapter”，端口填 `7391`（或你用 `--port` 指定的端口），确保已启用。
5. 打开 <https://music.apple.com> 并登录自己的账号。本工具不读取、不需要任何账号信息。

记录到 POC-RESULTS：Windows 版本号、浏览器及版本、扩展版本、显示器/DPI（PH0-08 用）。

## 1. 连接与状态读取（PH0-06）

```powershell
.\target\release\mi-probe.exe --report poc-edge-run.json run
```

- 预期依次看到：`[连接] 监听中` → `[连接] 已连接` → `[来源] 已选择 Apple Music（自动…）` → `[状态] Apple Music · 标题 — 艺人 [播放中/已暂停]`。
- 输入 `status`，记录 `[能力]` 列表（预期含 set_state / previous / next / seek；收藏 rating 预期**不**出现）。
- 输入 `diag`，记录 `connections[].origin` 与 `browser`。**这一步核实扩展的真实 Origin**。若连接被拒（一直“监听中”），`diag` 的 `rejected_origins` 会显示实际 Origin：先确认它确实是 WebNowPlaying 扩展（`edge://extensions` / `chrome://extensions` 中的 ID），再用 `--allow-origin <它>` 重试，并把这一情况写进 POC-RESULTS。
- 依次输入 `toggle`、`toggle`、`next`、`prev`、`seek 60`，每条记录结果行（已确认 / 网页已执行等待确认 / 超时 / 失败）。
- 在网页里手动暂停、切歌，观察 `[状态]` 是否在约 1 秒内跟上。

## 2. 基础命令自动回合（T02）

确保 Apple Music 正在一个播放列表或专辑中（队列里有上一首/下一首），然后：

```powershell
.\target\release\mi-probe.exe --report t02-edge.json auto --rounds 5 --yes
```

5 轮 = 20 条命令（切换 ×2、下一首、上一首）。会真实控制你的音乐。结束时打印每类命令的成功率与确认延迟 p50/p95。在 Chrome 中重复一次（`t02-chrome.json`）。加 `--include-seek` 可同时测试跳转。

通过标准：每个浏览器成功率 ≥95%（20 条中最多 1 条未确认），且无误控。

## 3. 多来源与误控（PH0-07、T03）

1. **Apple Music + 其他网页**：另开 YouTube 播放视频。`sources` 应显示两个来源，YouTube 标注“不可控制”。执行 10 次 `toggle`/`next`，确认 YouTube 从未被控制。
2. **两个 Apple Music 标签页**：在同一浏览器或 Edge + Chrome 各开一个。预期：都暂停时提示“无法自动确定”，命令被拒绝（AmbiguousSource）；只有一个在播放时自动选它。用 `select <序号>` 手动选择后，退出再启动 `mi-probe`，确认按保存的规则自动选回（US-05）。
3. 记录每次切换后命令是否只作用于选中的标签页。

## 4. 断线与恢复（PH0-07、T05）

逐项操作并记录 `[连接]` / `[来源]` 的变化和恢复耗时：

| 操作 | 预期 |
|---|---|
| 刷新 Apple Music 页面 | 来源消失（显示“已过期”）→ 重新出现并自动选中，generation 增加 |
| 关闭 Apple Music 标签页 | 来源消失，命令被拒绝（NoSource） |
| 关闭浏览器 | 连接数归零，状态回到“监听中” |
| 重新打开浏览器 | 扩展自动重连（记录耗时） |
| 系统睡眠 30 秒后唤醒 | 可能出现 degraded（heartbeat_timeout），随后恢复；记录耗时 |
| 端口冲突：另开一个 `mi-probe --port 7391` | 第二个进程报“端口被占用”并退出 |
| 长时间放置（≥10 分钟，暂停状态） | 连接不应周期性断开；若断开，记录间隔（MV3 service worker 生命周期问题） |

## 5. Apple Music Windows 应用（PH0-09，仅记录）

如已安装官方 Apple Music 应用，播放一首歌，然后在 **Windows PowerShell 5.1**（不是 PowerShell 7）中列出系统媒体会话：

```powershell
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(-1) | Out-Null; $t.Result }
[Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime] | Out-Null
$mgr = Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
$mgr.GetSessions() | ForEach-Object { $_.SourceAppUserModelId }
```

该脚本只读取会话列表（未在本仓库的开发环境中验证）。记录：Apple Music 应用的 `SourceAppUserModelId`；同时在 Chrome 两个标签页都播放媒体时，Chrome 出现几个会话（用于核实“浏览器只暴露一个会话”的判断）。

## 6. UI 技术验证（PH0-08）

> 2026-12-10：不再需要单独的 Tauri 原型，直接用桌面应用 `music-island.exe` 测，步骤见第 8 节（U01–U05）。

验证项：

1. 无边框置顶小窗：点击其中按钮后，原前台窗口（如 IDE）仍保持键盘焦点。
2. 窗口在 240×42 与 360×152 之间切换尺寸时无明显闪烁；透明区域不拦截点击。
3. 100%/150% 混合缩放的双屏：窗口按“显示器 + 锚点 + 偏移”恢复到正确位置；拔掉副屏后回到主屏。
4. 3 个 WebView2 窗口时应用进程树内存（任务管理器“详细信息”中合计 msedgewebview2.exe）。
5. 浏览器全屏播放视频时能检测到并隐藏小窗。

## 7. 提交结果

- 把 `*.json` 报告放到 `docs/poc-evidence/`（报告默认不含曲目信息；若加了 `--include-metadata`，提交前删掉 `metadata_samples`）。
- 按 POC-RESULTS 的表格逐项填写 PASS / FAIL / NOT RUN，失败项附现象与日志。

## 8. 自有扩展 + 桌面应用（`music-island.exe`）

这一节取代第 0 节的 WebNowPlaying 安装步骤：WNP 3.1.0 在 Apple Music 上控制失败（第 7 节），改用本项目自己的扩展（[ADR-006](adr/ADR-006-own-extension.md)）。`mi-probe.exe` 仍可用来跑 T02 自动回合（第 2 节），但**它和桌面应用都监听 7391，不能同时运行**。

### 8.0 准备

1. 下载两个构建产物（GitHub 仓库 → Actions → 该分支最近一次成功的 `ci` 运行）：
   - `music-island-windows-x64`：内含 `music-island.exe`（静态链接，未签名，首次运行可能出现 SmartScreen 提示）。Windows 任务日志的 `sha256` 步骤有校验值，用 `Get-FileHash music-island.exe` 核对。
   - `music-island-extension`：浏览器扩展文件夹（也可以直接用仓库里的 `extensions/music-island`）。
2. **先停用 WebNowPlaying 扩展**（包括日常使用的浏览器配置里的那个），或删掉它的 7391 自定义 adapter，否则它也会连上桌面端，干扰连接状态与来源判断。
3. 在 Chrome（`chrome://extensions`）和 Edge（`edge://extensions`）里打开开发者模式 →「加载已解压的扩展程序」→ 选含 `manifest.json` 的文件夹。记录扩展 ID，应为 `kcoejfcmhdjaogmgecodpfdcmojmmplp`。
4. 运行 `music-island.exe`。它没有主窗口：屏幕顶边正中出现一条深色横条（默认样式），任务栏通知区出现托盘图标。把鼠标推到屏幕顶边正中，横条展开成灵动岛。
5. 打开 <https://music.apple.com>，自己登录（或用公开试听），播放一张有多首歌的专辑。

记录到 POC-RESULTS：exe 来源（CI run 编号与 SHA256）、Windows 版本、浏览器版本、显示器与缩放。release 版没有控制台输出：排查问题时用 托盘 → 设置… →「复制诊断信息」，诊断不含曲目信息。

### 8.1 连接与控制

| 编号 | 步骤 | 通过标准 |
|---|---|---|
| E01 | 点浏览器工具栏的 MusicIsland 扩展图标 | 显示“已连接桌面端（127.0.0.1:7391）”，上报标签页 1 |
| E02 | 看横条底部的进度线；把鼠标推到顶边横条上展开；再点扩展图标 | 进度线随播放变长（暂停时变灰）；展开后封面、歌名、艺人与网页一致；弹窗显示“封面：已发送 N 张”。没有封面时，记下弹窗里的封面失败原因 |
| E03 | 把鼠标推到屏幕顶边正中（横条上或旁边一点），停住；再移开 | 约 0.3 秒后展开出控制键；移开约 0.5 秒后收回横条。在浏览器最大化、编辑器最大化时各试一次 |
| E04 | 展开后点 ⏯ / ⏭ / ⏮，点进度条中间 | 网页随之暂停/播放/切歌/跳转，岛上状态随之更新；不出现“结果未知”或“网页未执行该操作” |
| E05 | 先点进记事本打字，再按 `Ctrl+Alt+Shift+Space`、`Ctrl+Alt+Shift+PageDown`、`Ctrl+Alt+Shift+PageUp` | 网页暂停/下一首/上一首；记事本里**没有**多出字符，焦点仍在记事本 |
| E06 | 浏览器最小化后重复 E05 | 同上（R18） |
| E07 | 再开一个 Apple Music 标签页并播放另一首歌，然后暂停 | 岛上保持原来的标签页（PRD F02：已稳定的选择不切换）；展开后出现 ⇄“1/2”按钮，点击后切到另一个标签页，之后的命令只作用于它；设置页也能切换（T03） |
| E08 | 打开 YouTube 播放视频，同时操作 Apple Music | YouTube 不受影响；扩展弹窗的标签页数不包含 YouTube；连接不断开（R11） |
| E09 | 刷新 Apple Music 网页，再在网页上点播放 | 刷新后若网页没有恢复曲目（公开试听如此），岛上显示“没有正在播放的 Apple Music”，弹窗显示“另有 1 个未在播放”；在网页上开始播放后几秒内恢复显示和控制（R13） |
| E10 | 关闭 Apple Music 标签页 | 岛上不再显示旧歌，显示“没有正在播放的 Apple Music”；按快捷键提示“没有可控制的 Apple Music” |
| E11 | 不碰浏览器放置 10 分钟以上（音乐暂停），再按快捷键 | 仍能控制；扩展弹窗仍为“已连接”（R16，MV3 后台保活） |
| E12 | 完全退出浏览器再打开 Apple Music，不手动重载扩展 | 1 分钟内自动重连（R14） |
| E13 | 退出 music-island 再启动 | 扩展在 15 秒内自动重连 |
| E14 | 先用 `mi-probe.exe run` 占住 7391，再启动 music-island | 岛上显示“无法连接浏览器”（端口无法监听）；关掉 mi-probe 后在设置页点“重试”恢复（T06） |
| E15 | 在 Edge 上重复 E01–E05 | 同上 |
| E16 | 关闭 music-island 后运行 `mi-probe.exe --report t02-own.json auto --rounds 5 --yes` | 20 条命令全部“已确认”（T02，自有扩展） |

### 8.2 窗口行为（PH0-08）

| 编号 | 步骤 | 通过标准 |
|---|---|---|
| U01 | 在记事本里打字时，点灵动岛上的按钮，然后继续打字 | 字符仍进入记事本，记事本标题栏保持激活色。若焦点被抢走后又回来，记 FAIL 并注明“闪一下” |
| U02 | 反复悬停/移开，观察展开收起；点圆角外侧紧贴的位置 | 无明显闪烁、黑框或残影；记录圆角外是否能点到下面的窗口 |
| U03 | 双屏且缩放不同时：设置 → 灵动岛 → 显示器选副屏；再拔掉副屏 | 岛移到副屏顶部正中、大小正确；拔屏后回到主屏。只有一块屏标 NOT RUN |
| U04 | 打开设置页（共 2 个窗口）：任务管理器 →“详细信息”，合计 `music-island.exe` 和它的 `msedgewebview2.exe` 子进程内存 | 记录数字，对照 PRD §6 的 ≤200MB |
| U05 | 浏览器全屏播放视频（F11 或视频全屏），再退出全屏 | 全屏时岛隐藏；退出后 0.5 秒内恢复 |
| U06 | 设置 → 灵动岛 →「平时的样子」依次选横条、灵动岛、仅在最大化时用横条，每种都在桌面和最大化窗口下看 | 横条：始终贴顶边，最大化窗口下也可见，顶边停 0.3 秒展开。灵动岛：240×42 离顶边一点，悬停展开。仅最大化时横条：桌面上是灵动岛，最大化窗口在前台时变横条。三种都是点击后固定、再点解除 |
| U07 | 托盘图标：左键；右键菜单各项 | 左键显示/隐藏岛；菜单的播放控制、设置、退出可用；退出后 7391 端口释放 |
| U08 | music-island 运行时再双击一次 exe | 不开第二个进程，只打开设置页 |
| U09 | 设置 → 快捷键：点“下一首”的录制框，按 `Ctrl+Alt+Shift+→` 并保存；再改成已被别的程序占用的组合 | 新组合生效；被占用时提示失败并保留原组合 |
| U10 | 设置 → 开机时启动：打开，重启电脑 | 登录后自动运行；关闭后不再自动运行 |

记录方式同第 7 节。每项写 PASS / FAIL / NOT RUN 和现象；失败过就是 FAIL，重试次数也写上。

U05、U06、E04 失败时，在出问题的那一刻（不要先退出全屏或最大化）用托盘 → 设置 →「复制诊断信息」，把 JSON 贴进记录：`island.foreground_sample` 说明程序把前台窗口判成了什么、依据是什么；`recent_commands` 是最近的命令结果。诊断不含曲目信息和窗口标题。

