//! DEV ONLY: simulates the WebNowPlaying extension with an Apple Music tab and a YouTube tab,
//! so `mi-probe` can be exercised without Windows. Output from this is NOT real-device evidence.
//!
//! Usage: fake-extension [port]   (default 7391)

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use mi_devtools::{FakeExtension, FakePlayer, CHROME_UA, EXTENSION_ORIGIN};

#[tokio::main]
async fn main() {
    let port: u16 = match std::env::args().nth(1).as_deref() {
        None => 7391,
        Some(arg) => match arg.parse() {
            Ok(p) => p,
            Err(_) => {
                eprintln!("用法：fake-extension [端口]（默认 7391）。仅用于开发测试，输出为 MOCK 数据。");
                std::process::exit(if arg == "-h" || arg == "--help" { 0 } else { 2 });
            }
        },
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    println!("[MOCK] 模拟 WebNowPlaying 扩展，连接 ws://{addr}（不是 Apple Music，不能作为真机证据）");
    let ext = loop {
        match FakeExtension::connect(addr, Some(EXTENSION_ORIGIN), CHROME_UA).await {
            Ok(e) => break e,
            Err(e) => {
                println!("[MOCK] 连接失败（{e}），1 秒后重试");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    };
    println!("[MOCK] 已连接，adapter 握手：{}", ext.handshake);
    ext.add_player(1, FakePlayer::named("YouTube")).await;
    ext.add_player(2, FakePlayer::apple_music()).await;
    // Advance the position once per second while playing, like a real page would report.
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Some(p) = ext.player(2) else { break };
        if p.state == 0 {
            ext.update_player(2, |p| {
                p.position += 1;
                let duration = p.tracks.get(p.index).map(|t| t.duration).unwrap_or(0);
                if p.position >= duration {
                    p.index = (p.index + 1) % p.tracks.len();
                    p.position = 0;
                }
            })
            .await;
        }
    }
}
