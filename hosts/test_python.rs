#![cfg(test)]

/// Apple's compiler and system Python can be hard links to one Xcode launcher.
/// Sealing the executable loses the command name used to select a tool.
#[cfg(target_os = "macos")]
pub fn apple_launcher(executable: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let file_id = |path: &str| {
        let file = std::fs::metadata(path).unwrap();
        (file.dev(), file.ino())
    };
    file_id(executable) == file_id("/usr/bin/clang")
}

#[cfg(not(target_os = "macos"))]
pub fn apple_launcher(_: &str) -> bool {
    false
}
