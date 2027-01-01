//! The pack in a vault, through the Gate, against its service on a loopback port, in ONE test binary.

mod bench;
mod calling_pack;
#[path = "../service/mod.rs"]
mod service;

mod boxes;
mod faults;
mod reads;
