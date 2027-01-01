//! The pack in a vault, through the Gate, against the control apps of two workspaces on loopback ports, in ONE test
//! binary.

mod bench;
#[path = "../../../pack-provider-daytona/tests/gate/calling_pack.rs"]
mod calling_pack;
mod service;

mod boxes;
mod commands;
mod faults;
mod meter;
mod volumes;
mod workspaces;
