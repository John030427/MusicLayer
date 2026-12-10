# WebNowPlaying rev3 协议笔记

依据源码整理（只读，未复制代码，许可 MIT）：

- 库：`keifufu/WebNowPlaying-Library` @ `e9ae036dd164934bf1335ec50b28cfee15bb2074`（`src/web.c`、`src/cws.c`、`src/internal.h`、`include/wnp.h`）
- 扩展：`keifufu/WebNowPlaying` @ `764878b6c2be76ebeb9b24a06d7c5da1845b6472`（`src/extension/sw/socket.ts`、`sw/port.ts`、`content/content.ts`、`content/injected/*.ts`）

本文件描述的是**观察到的协议**，不是官方规范。扩展自动更新后可能变化；实现以握手中的修订号判断兼容性。Rust 实现见 `crates/mi-wnp/src/protocol.rs`。

## 1. 传输

- 扩展（MV3 service worker）作为 WebSocket 客户端连接 `ws://127.0.0.1:<port>`。端口由用户在扩展设置中“Add custom adapter”时填写，或来自内置 adapter 列表。
- 连接关闭或出错时扩展立即重试（无退避，依赖浏览器节流）。
- 浏览器的 WebSocket 握手带 `Origin: chrome-extension://<扩展 ID>` 和 `User-Agent`。官方 C 库不检查这两个头。

## 2. 握手

1. 连接建立后，adapter **先发**文本：`ADAPTER_VERSION <semver>;WNPLIB_REVISION 3`
2. 扩展据此把该连接标记为 rev3，并回发设置：`4 <0|1>`（是否启用桌面播放器）。
3. 若 1s 内未收到版本消息，扩展按 legacy 协议处理（本项目不支持 legacy）。

## 3. 扩展 → adapter

文本消息，第一个空格前为消息类型：

| 类型 | 格式 | 含义 |
|---|---|---|
| 0 | `0 <id> <fields>` | 新增播放器（全量字段） |
| 1 | `1 <id> <fields>` | 播放器更新（只含变化字段，其余为空） |
| 2 | `2 <id>` | 移除播放器 |
| 3 | `3 <event_id> <result>` | 命令回执：1 = SUCCEEDED，2 = FAILED |
| 4 | `4 <0|1>` | 是否使用桌面播放器（来自扩展设置） |

`<id>` 是扩展内的播放器编号（每个标签页/播放器一个），只在该连接内有意义。

### 3.1 字段编码

`<fields>` 为 26 个字段，以 `|` 分隔，末尾多一个 `|`：

| # | 字段 | 类型 | 说明 |
|---|---|---|---|
| 0 | id | int | 播放器编号（与消息头中的 id 相同） |
| 1 | name | str | 站点名，例如 `Apple Music`、`YouTube` |
| 2 | title | str | |
| 3 | artist | str | |
| 4 | album | str | |
| 5 | cover | str | 封面原始 URL（rev3 中另以二进制帧发送 PNG） |
| 6 | state | int | 0 PLAYING / 1 PAUSED / 2 STOPPED |
| 7 | position | int | 秒（扩展端 `Math.round`） |
| 8 | duration | int | 秒 |
| 9 | volume | int | 0–100 |
| 10 | rating | int | 0–5 |
| 11 | repeat | int | 位标志：1 NONE / 2 ALL / 4 ONE |
| 12 | shuffle | bool | 0/1 |
| 13 | rating_system | int | 0 NONE / 1 LIKE / 2 LIKE_DISLIKE / 3 SCALE |
| 14 | available_repeat | int | repeat 位标志的组合 |
| 15–22 | can_set_state, can_skip_previous, can_skip_next, can_set_position, can_set_volume, can_set_rating, can_set_repeat, can_set_shuffle | bool | 0/1 |
| 23 | created_at | u64 | 毫秒时间戳 |
| 24 | updated_at | u64 | 毫秒时间戳 |
| 25 | active_at | u64 | 毫秒时间戳，用于“活动播放器”计算 |

编码规则：

- 字符串中的 `|` 写作 `\|`；反斜杠本身不转义。
- **空字段**（两个 `|` 之间没有内容）表示“未提供/未变化”，用于部分更新。
- 值为空字符串时写作单个 `\x01` 字符。
- 布尔值为 `1`/`0`。

### 3.2 封面（二进制帧）

`[u32 小端：播放器 id][PNG 数据]`。扩展会把 JPEG/WebP 转成 PNG。封面可能先于对应的“新增播放器”消息到达，需要暂存。

## 4. adapter → 扩展：命令

文本：`<player_id> <event_id> <event> <data>`

| event | 名称 | data |
|---|---|---|
| 0 | TRY_SET_STATE | 0 PLAYING / 1 PAUSED / 2 STOPPED |
| 1 | TRY_SKIP_PREVIOUS | 0（忽略）。扩展实现：先 seek 到 0，再调用“上一首” |
| 2 | TRY_SKIP_NEXT | 0（忽略） |
| 3 | TRY_SET_POSITION | 秒 |
| 4 | TRY_SET_VOLUME | 0–100 |
| 5 | TRY_SET_RATING | 0–5 |
| 6 | TRY_SET_REPEAT | 已知缺陷：扩展检查 `canSetRating`，并按字符串 `ALL`/`ONE` 解析 data |
| 7 | TRY_SET_SHUFFLE | 0/1 |

扩展在执行前检查对应的 `can_*` 能力，不满足则直接回执 FAILED。`event_id` 原样回传，本项目在 `0..2^31` 内单调分配。

**回执语义**：SUCCEEDED 表示扩展在网页中调用了对应函数且没有抛错，不代表播放状态已经变化。

## 5. 本项目的实现差异（安全加固）

| 项 | 官方 C 库 | mi-wnp |
|---|---|---|
| 监听 | 127.0.0.1 | 127.0.0.1 |
| Origin | 不检查 | 允许列表，缺失即拒绝 |
| 消息大小 | 无上限 | 文本 64 KiB（超出关闭连接）；封面 2 MiB 且须为 PNG，超出**只丢弃该封面、不断开**（真机 R11）；单帧硬上限 16 MiB（超出关闭） |
| 连接数 | 64 | 8 |
| 速率 | 无 | 每连接每秒 300 条，超出关闭 |
| 心跳 | 有 ping | 5s ping；15s 无 pong 标记 degraded；30s 关闭 |
| 桌面播放器 | Windows/Linux/macOS 原生 | 不实现（只记录扩展发来的开关） |
| legacy/rev1/rev2 | rev3 | 仅 rev3 |

## 6. 自有扩展的用法（[ADR-006](adr/ADR-006-own-extension.md)）

`extensions/music-island/connector` 按本文实现扩展一侧，另有几点约定：

- 每个 Apple Music 标签页一个 player；页面 URL 以外的网站不上报。
- 连上后每 20 秒发一次 `4 0`（“不使用桌面播放器”，adapter 只记录不处理）。作用是让 Chrome 116+ 重置 MV3 service worker 的空闲计时；adapter 收到任何消息都视为连接存活。
- 封面：只从 `*.mzstatic.com` 下载，按 512×512 请求，缩放后编码为 PNG，超过 1.5 MB 不发。
- 命令结果（`3 <eventId> <1|2>`）在页面执行完毕后才发；5 秒内页面没回应则发失败。
- 握手时的 `ADAPTER_VERSION` 不参与兼容判断；`WNPLIB_REVISION` 不是 3 时扩展断开并显示“桌面端版本不兼容”。

