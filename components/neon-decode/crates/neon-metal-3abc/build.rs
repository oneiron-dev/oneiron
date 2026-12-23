// SPDX-License-Identifier: Apache-2.0
use std::{env, path::PathBuf, process::Command};

fn run(c: &mut Command) {
    assert!(c.status().expect("native tool").success(), "{c:?}");
}

fn main() {
    println!("cargo:rerun-if-changed=../../metal");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let live = env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos"
        && cfg!(feature = "metal-live")
        && !cfg!(feature = "cpu-oracle");
    let mut ar = Command::new("ar");
    ar.arg("crs").arg(out.join("libneon_3abc_bridge.a"));
    let flags = [
        "-Wall",
        "-Wextra",
        "-Werror",
        "-O2",
        "-ffp-contract=off",
        "-fPIC",
        "-c",
    ];
    for file in [
        "neon_metal_v21_oracle",
        "nm3b_oracle",
        "nm3c_oracle",
        "neon_3abc_cpu_oracle",
    ] {
        let o = out.join(format!("{file}.o"));
        let mut cc = Command::new("cc");
        if live {
            cc.arg("-DNM_LIVE");
        }
        run(cc
            .args(["-std=c99", "-pedantic"])
            .args(flags)
            .arg(format!("../../metal/{file}.c"))
            .arg("-o")
            .arg(&o));
        ar.arg(o);
    }
    if live {
        let o = out.join("host.o");
        run(Command::new("clang++")
            .args(["-std=c++17", "-fobjc-arc", "-fno-exceptions"])
            .args(flags)
            .arg("../../metal/neon_3abc_host.mm")
            .arg("-o")
            .arg(&o));
        ar.arg(o);
    }
    run(&mut ar);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=neon_3abc_bridge");
    if live {
        for lib in ["framework=Foundation", "framework=Metal", "objc", "c++"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
