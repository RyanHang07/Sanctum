//! The Mac-only modules, compiled for aarch64-apple-darwin with their tests (see Cargo.toml).
#![allow(dead_code)]

/// Stands in for the app's tagged-build name (lib.rs).
pub const INSTANCE: &str = "";

#[path = "../../src-tauri/src/quit_reason.rs"]
pub mod quit_reason;

#[path = "../../src-tauri/src/appid.rs"]
pub mod appid;

#[path = "../../src-tauri/src/macapps.rs"]
pub mod macapps;

pub mod gcal {
    #[path = "../../../src-tauri/src/gcal/secret.rs"]
    pub mod secret;
}

#[path = "../../src-tauri/src/winutil.rs"]
pub mod winutil;
