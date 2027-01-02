//! Breezedesk's engine: everything about a widget except the window it is in.
//! Used by the app (main.rs) and by the editor's live preview.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

pub mod actions;
pub mod audio;
pub mod config;
pub mod desk;
pub mod expr;
pub mod input;
pub mod lhm;
pub mod locale;
pub mod log;
pub mod media;
pub mod metrics;
pub mod package;
pub mod path;
pub mod ping;
pub mod probe;
pub mod render;
pub mod script;
pub mod snap;
pub mod store;
pub mod sysfont;
pub mod web;
pub mod widget;
