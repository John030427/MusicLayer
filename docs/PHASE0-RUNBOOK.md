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

需要最小 Tauri 原型，尚未实现（下一步任务）。验证项：

1. 无边框置顶小窗：点击其中按钮后，原前台窗口（如 IDE）仍保持键盘焦点。
2. 窗口在 240×42 与 360×152 之间切换尺寸时无明显闪烁；透明区域不拦截点击。
3. 100%/150% 混合缩放的双屏：窗口按“显示器 + 锚点 + 偏移”恢复到正确位置；拔掉副屏后回到主屏。
4. 3 个 WebView2 窗口时应用进程树内存（任务管理器“详细信息”中合计 msedgewebview2.exe）。
5. 浏览器全屏播放视频时能检测到并隐藏小窗。

## 7. 提交结果

- 把 `*.json` 报告放到 `docs/poc-evidence/`（报告默认不含曲目信息；若加了 `--include-metadata`，提交前删掉 `metadata_samples`）。
- 按 POC-RESULTS 的表格逐项填写 PASS / FAIL / NOT RUN，失败项附现象与日志。
