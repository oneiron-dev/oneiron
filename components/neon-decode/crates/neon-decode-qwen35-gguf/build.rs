// SPDX-License-Identifier: Apache-2.0
//! Build script: on macOS, compile the Metal shaders to a metallib
//! (pinned by SHA-256 via /usr/bin/shasum) and the ObjC++ graph
//! encoder to a static archive.  The metallib is embedded into the
//! crate by default; set NEON_QWEN35_EMBED_METALLIB=0 at build time to
//! load it as an external qwen35_metal.metallib file at runtime
//! instead (the mounted binary then stays free of the library bytes).
//! On Linux this is a no-op: the metal module is cfg-excluded there.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn run(cmd: &mut Command) {
    let out = cmd.output().expect("failed to spawn native build tool");
    assert!(
        out.status.success(),
        "native build tool failed: {cmd:?}\nstderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    // crates/neon-decode-qwen35-gguf/../../metal == <pkg>/metal
    let metal_dir = manifest.join("../../metal");
    let shader = metal_dir.join("shaders/qwen35_q4k.metal");
    let host_mm = metal_dir.join("qwen35_metal.mm");
    let abi_h = metal_dir.join("qwen35_metal_abi.h");

    println!("cargo:rerun-if-changed={}", shader.display());
    println!("cargo:rerun-if-changed={}", host_mm.display());
    println!("cargo:rerun-if-changed={}", abi_h.display());
    println!("cargo:rerun-if-changed={}", metal_dir.join("qwen35_blocks.h").display());
    println!("cargo:rerun-if-env-changed=NEON_QWEN35_EMBED_METALLIB");
    println!("cargo::rustc-check-cfg=cfg(neon_qwen35_embedded_metallib)");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "macos" {
        println!("cargo:rustc-env=NEON_QWEN35_METALLIB_SHA256=");
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let air = out_dir.join("qwen35_q4k.air");
    let metallib = out_dir.join("qwen35_metal.metallib");
    let blocks_h = metal_dir.join("qwen35_blocks.h");

    let has_tool = |name: &str| {
        Command::new("xcrun")
            .args(["-sdk", "macosx", "--find", name])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if has_tool("metal") && has_tool("metallib") {
        run(Command::new("xcrun")
            .args(["-sdk", "macosx", "metal", "-std=metal3.2", "-O3", "-c"])
            .arg(&shader)
            .arg("-o")
            .arg(&air));
        run(Command::new("xcrun")
            .args(["-sdk", "macosx", "metallib"])
            .arg(&air)
            .arg("-o")
            .arg(&metallib));
    } else {
        // Apple Command Line Tools have no offline `metal`/`metallib` compiler;
        // stage self-contained UTF-8 MSL source (with qwen35_blocks.h inlined)
        // under the same SHA-256-pinned path for runtime newLibraryWithSource.
        let src = std::fs::read_to_string(&shader).expect("read qwen35_q4k.metal");
        let inc = std::fs::read_to_string(&blocks_h).expect("read qwen35_blocks.h");
        let needle = "#include \"../qwen35_blocks.h\"";
        assert_eq!(
            src.matches(needle).count(),
            1,
            "expected exactly one {needle} in qwen35_q4k.metal"
        );
        let inlined = src.replacen(needle, &inc, 1);
        std::fs::write(&metallib, inlined.as_bytes()).expect("write inlined MSL source");
    }

    // Pin the library by hash with the system tool (no hand-rolled
    // SHA-256 anywhere in this build).
    let sum = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(&metallib)
        .output()
        .expect("failed to spawn /usr/bin/shasum");
    assert!(sum.status.success(), "/usr/bin/shasum failed");
    let stdout = String::from_utf8(sum.stdout).expect("shasum output is not UTF-8");
    let digest = stdout
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    assert!(
        digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
        "unexpected shasum output: {stdout:?}"
    );
    let size = std::fs::metadata(&metallib).expect("metallib metadata").len();
    println!("cargo:rustc-env=NEON_QWEN35_METALLIB_SHA256={digest}");
    println!(
        "cargo:warning=qwen35 metallib: {} bytes sha256={digest} (embed NEON_QWEN35_EMBED_METALLIB=0 to ship externally)",
        size
    );

    let embed = env::var("NEON_QWEN35_EMBED_METALLIB").map_or(true, |v| v != "0");
    if embed {
        println!("cargo:rustc-cfg=neon_qwen35_embedded_metallib");
    }

    // ObjC++ graph encoder -> static archive (plain clang++, matching neon-metal-3abc).
    let obj = out_dir.join("qwen35_metal_host.o");
    let mut clang = Command::new("clang++");
    clang.args([
        "-std=c++17",
        "-fobjc-arc",
        "-fblocks",
        "-fno-exceptions",
        "-Wall",
        "-Wextra",
        "-O2",
        "-ffp-contract=off",
        "-fPIC",
    ]);
    // Only the `metal-tuning-env` feature compiles the seven NEON_QWEN35_*
    // tuning and math environment reads into the bridge.
    if env::var_os("CARGO_FEATURE_METAL_TUNING_ENV").is_some() {
        clang.arg("-DNEON_QWEN35_ALLOW_TUNING_ENV=1");
    }
    run(clang
        .arg(format!("-I{}", metal_dir.display()))
        .arg("-c")
        .arg(&host_mm)
        .arg("-o")
        .arg(&obj));
    let archive = out_dir.join("libq35metal.a");
    let _ = std::fs::remove_file(&archive);
    run(Command::new("ar")
        .arg("crs")
        .arg(&archive)
        .arg(&obj));
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=q35metal");
    for lib in ["framework=Foundation", "framework=Metal", "objc", "c++"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
