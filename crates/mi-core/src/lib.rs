//! MusicIsland core: domain model, source selection, command confirmation and state merging.
//!
//! Everything here is provider-agnostic and unit-tested without a browser. Real-device behaviour
//! (Windows + Apple Music Web) is verified separately; see `docs/POC-RESULTS.md`.

pub mod command;
pub mod config;
pub mod engine;
pub mod model;
pub mod runtime;
pub mod selection;
pub mod track;

pub use command::{CommandRecord, CommandStatus, FailReason, RejectReason};
pub use engine::{AppSnapshot, CommandTarget, Dispatch, Effect, Engine, SourceSummary};
pub use model::*;
pub use selection::{Selection, SelectionPolicy, SelectionRule};
