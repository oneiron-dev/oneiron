//! day_stamp locks this target across scratch checkouts. A fresh target per
//! checkout would rebuild every dependency for each declaration measurement.
use std::path::Path;
use std::process::Command;

pub fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    let target = std::env::var_os("CARGO_TARGET_DIR");
    if !target
        .as_deref()
        .is_some_and(|dir| Path::new(dir).is_absolute())
    {
        cmd.env(
            "CARGO_TARGET_DIR",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("lane-stamp"),
        );
    }
    cmd
}
