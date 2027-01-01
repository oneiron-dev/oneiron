//! Use one absolute target outside the scratch checkout. day_stamp locks this
//! target as Cargo could otherwise build over a second checkout's artifacts.
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn target() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("lane-stamp"))
}

pub fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("CARGO_TARGET_DIR", target());
    cmd
}
