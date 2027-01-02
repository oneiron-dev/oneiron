//! The pack in a vault, through the Gate, against the control apps of two workspaces on loopback ports, in ONE test
//! binary.

mod bench;
#[path = "../../../pack-provider-daytona/tests/gate/calling_pack.rs"]
mod calling_pack;
#[path = "../../../pack-provider-daytona/tests/gate/effects.rs"]
mod effects;
mod service;

mod boxes;
mod commands;
mod control_app;
mod faults;
mod meter;
mod volumes;
mod workspaces;
