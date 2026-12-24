//! The kernel crate finds the toolchain it is built with by ONE setting, `ONEIRON_CUDA_RUST_HOME`,
//! which its one entry `components/cuda-kernels/build.sh` reads. Plain text reads of the kernel
//! crate's files, and runs of the script that end before any cargo call: no toolchain, no card,
//! no network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The setting.
const SETTING: &str = "ONEIRON_CUDA_RUST_HOME";
/// The folder of the house's fork of NVIDIA's CUDA Rust at 42786cc8aaf8: the setting's default.
const DEFAULT_HOME: &str = "/opt/cuda-rust-42786cc8aaf8";
/// What stands in the kernel crate's folder and is not one of its own files: what a build makes or
/// keeps, the lock, and the link to the toolchain that `build.sh` makes.
const NOT_ITS_OWN: [&str; 5] = ["target", "built", "hand", "Cargo.lock", ".cuda-rust"];

/// The tree's root, where the kernel crate stands at `components/cuda-kernels`.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `bash components/cuda-kernels/build.sh` from the tree's root with the setting naming `home`
/// and cargo's target folder at `target` (which a cargo call makes), and asserts that it refused:
/// the line of its stderr that names the setting.
fn refusal_naming_the_setting(home: &Path, target: &Path) -> String {
    let ran = Command::new("bash")
        .arg("components/cuda-kernels/build.sh")
        .current_dir(root())
        .env(SETTING, home)
        .env("CARGO_TARGET_DIR", target)
        .env_remove("CUDA_OXIDE_TARGET_DIR")
        .output()
        .expect("bash runs build.sh");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(
        !ran.status.success(),
        "build.sh went on with {}: {stderr}",
        home.display()
    );
    let line = stderr.lines().find(|line| line.contains(SETTING));
    line.unwrap_or_else(|| panic!("no line of stderr names {SETTING}: {stderr}"))
        .to_owned()
}

#[test]
fn the_kernel_crates_manifest_names_no_absolute_path() {
    let manifest = fs::read_to_string(root().join("components/cuda-kernels/Cargo.toml"))
        .expect("the kernel crate's manifest");
    let mut paths = Vec::new();
    for (index, line) in manifest.lines().enumerate() {
        let at = index + 1;
        let (code, comment) = line.split_once('#').unwrap_or((line, ""));
        // The value of every `path = "..."` of the line, in an inline table or not.
        for after in code.split("path").skip(1) {
            if let Some(value) = after.trim_start().strip_prefix('=') {
                let value = value.trim_start().trim_start_matches(['"', '\'']);
                paths.push((at, value.split(['"', '\'']).next().unwrap_or(value)));
            }
        }
        for word in comment.split_whitespace() {
            let word = word.trim_start_matches(['`', '"', '\'', '(', '[', '<']);
            assert!(
                !word.starts_with('/'),
                "Cargo.toml:{at}: a comment names {word}"
            );
        }
    }
    assert!(
        !paths.is_empty(),
        "the manifest names its toolchain's crates by path: {manifest}"
    );
    for (at, path) in paths {
        assert!(
            !path.starts_with('/'),
            "Cargo.toml:{at}: a dependency's path is {path}"
        );
    }
}

#[test]
fn the_toolchain_folder_is_named_once_as_the_default_of_one_setting() {
    let kernel_crate = root().join("components/cuda-kernels");
    // Each line of the crate's own files that names the folder, once for each time it does.
    let mut named = Vec::new();
    let mut folders = vec![kernel_crate.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("a folder of the kernel crate") {
            let entry = entry.expect("an entry of the kernel crate's folder");
            if NOT_ITS_OWN.contains(&&*entry.file_name().to_string_lossy()) {
                continue;
            }
            // Not followed: a link (the kind of the entry itself, not of what it points at).
            let kind = entry.file_type().expect("the kind of an entry");
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                let bytes = fs::read(entry.path()).expect("a file of the kernel crate");
                for line in String::from_utf8_lossy(&bytes).lines() {
                    for _ in line.matches(DEFAULT_HOME) {
                        named.push((entry.path(), line.to_owned()));
                    }
                }
            }
        }
    }
    assert_eq!(
        named.len(),
        1,
        "{DEFAULT_HOME} stands once in the kernel crate: {named:?}"
    );
    let (file, line) = &named[0];
    assert_eq!(
        file,
        &kernel_crate.join("build.sh"),
        "the one place is build.sh: {line}"
    );
    assert!(
        line.contains(SETTING),
        "build.sh names it as the default of {SETTING}: {line}"
    );
}

#[test]
fn the_build_script_refuses_a_setting_that_names_no_toolchain_and_says_which_setting() {
    let scratch = tempfile::tempdir().expect("a temporary folder");
    let target = scratch.path().join("target");

    let empty = scratch.path().join("empty");
    fs::create_dir(&empty).expect("a fresh empty folder");
    let said = refusal_naming_the_setting(&empty, &target);
    assert!(
        said.contains(&*empty.to_string_lossy()),
        "it names the folder: {said}"
    );

    let only_core = scratch.path().join("only-cuda-core");
    fs::create_dir_all(only_core.join("repo/cuda-core")).expect("a folder with repo/cuda-core");
    let said = refusal_naming_the_setting(&only_core, &target);
    assert!(
        said.contains(&*only_core.to_string_lossy()),
        "it names the folder: {said}"
    );
    let missing = [
        "repo/cuda-oxide/crates/cuda-device",
        "repo/cuda-oxide/crates/cuda-host",
    ];
    let named = missing
        .iter()
        .filter(|crate_folder| said.contains(*crate_folder));
    assert_eq!(named.count(), 1, "it names one missing crate: {said}");
    assert!(
        !said.contains("repo/cuda-core"),
        "the crate that stands is not missing: {said}"
    );

    assert!(
        !target.exists(),
        "no cargo ran, yet {} was made",
        target.display()
    );
}
