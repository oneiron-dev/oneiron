//! Tests run under their file stem. Files listed in tests/own_process.txt run separately.

mod code;
mod far;
#[path = "../../src/inference.rs"]
mod inference;
mod kept;
#[cfg(target_os = "macos")]
mod mac_session;
#[allow(dead_code)]
#[path = "../../src/native/mod.rs"]
mod native;
mod project;
mod quickjs;
mod recall;
mod sandbox;
#[path = "../seat_window_support/mod.rs"]
mod seat_window_support;
#[path = "../support_lab/mod.rs"]
mod support_lab;

proofs_home_all::modules!();
