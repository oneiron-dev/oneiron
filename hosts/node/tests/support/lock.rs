//! Linux reports waiting processes in /proc/locks. Without procfs the command's
//! result must demonstrate contention, after giving it time to reach the lock.
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};

pub fn waiter(file: &File, grace: Duration) -> impl Fn() -> Option<()> {
    let inode = format!(":{} ", file.metadata().unwrap().ino());
    let start = Instant::now();
    move || {
        let waiting = match fs::read_to_string("/proc/locks") {
            Ok(locks) => locks
                .lines()
                .any(|line| line.contains("-> FLOCK") && line.contains(&inode)),
            Err(error) if error.kind() == ErrorKind::NotFound => start.elapsed() >= grace,
            Err(error) => panic!("checking flock waiters: {error}"),
        };
        waiting.then_some(())
    }
}
