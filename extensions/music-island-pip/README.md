# MusicIsland 浏览器悬浮窗

在 Windows 的 Chrome 或 Edge 上，以置顶小窗显示 Apple Music 网页当前曲目的封面、歌名、艺人和播放状态。小窗可以暂停、继续、上一首和下一首。

## 安装

1. 在 Chrome 地址栏打开 `chrome://extensions`，或在 Edge 打开 `edge://extensions`。
2. 打开「开发者模式」，点击「加载已解压的扩展程序」。选择本说明所在的 `extensions/music-island-pip` 文件夹，该文件夹直接包含 `manifest.json`。
3. 打开或刷新 [Apple Music 网页播放器](https://music.apple.com/)，从网页播放一首歌，再点击右下角的「打开悬浮窗」。可以拖动小窗顶部移动位置。

扩展直接从文件夹加载，无需编译。加载后如更新了代码，在扩展管理页重新加载 MusicIsland，再刷新 Apple Music 网页。

## 使用

- 悬浮窗控制打开它的那一个 Apple Music 标签页。切到其他标签页时可继续操作。
- 关闭小窗后歌曲继续播放。刷新或关闭来源标签页会结束小窗，重新打开网页后可再次点击「打开悬浮窗」。
- 如果播放器暂无曲目，先从网页选一首歌。如果显示「网页未确认操作」，检查网页播放器是否仍能正常播放或切歌。

本原型使用浏览器的 [Document Picture-in-Picture API](https://developer.chrome.com/docs/web-platform/document-picture-in-picture)，Chrome 和 Edge 116 以上支持此 API。扩展仅在 `https://music.apple.com/` 页面运行，不需要 WebNowPlaying、Rust 或后台服务。
