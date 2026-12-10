//! Rust-native WebNowPlaying (rev3) adapter server. See ADR-001 and docs/WNP-PROTOCOL.md.
//!
//! The browser extension is the WebSocket client; this crate is the server on 127.0.0.1.

pub mod player;
pub mod protocol;
pub mod server;

pub use server::{
    start, AdapterConfig, ConnectionDiag, Diagnostics, Limits, StartError, WnpHandle, DEFAULT_ALLOWED_ORIGINS,
    MUSIC_ISLAND_EXTENSION_ORIGIN, WNP_EXTENSION_ORIGIN,
};
