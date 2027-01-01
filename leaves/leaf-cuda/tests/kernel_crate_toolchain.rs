use std::process::Command;

#[test]
fn incomplete_toolchains_are_refused_before_building() {
    const SETTING: &str = "ONEIRON_CUDA_RUST_HOME";
    let scratch = tempfile::tempdir().unwrap();
    let target = scratch.path().join("target");
    let home = scratch.path().join("toolchain");
    for (existing, missing) in [
        ("", "repo/cuda-core"),
        ("repo/cuda-core", "repo/cuda-oxide/crates/cuda-device"),
        (
            "repo/cuda-oxide/crates/cuda-device",
            "repo/cuda-oxide/crates/cuda-host",
        ),
    ] {
        std::fs::create_dir_all(home.join(existing)).unwrap();
        let build = Command::new("bash")
            .arg("../../components/cuda-kernels/build.sh")
            .env(SETTING, &home)
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("CUDA_OXIDE_TARGET_DIR")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&build.stderr);
        assert_eq!(build.status.code(), Some(2), "{stderr}");
        let message = format!("the folder {} holds no {missing}", home.display());
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(
            stderr.contains(SETTING) && stderr.trim_end().ends_with(&message),
            "{stderr}"
        );
        assert!(!target.exists());
    }
}
