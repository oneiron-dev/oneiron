//! Resident memory of a process that holds one `AneDirectRuntime` (macOS aarch64, `--features ane-direct`).
//!
//!     ane_open_rss <mlmodelc>
//!
//! Prints the process resident set size (from `ps`) before the open, after the open, after one call of
//! every function, and after the runtime is dropped.

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
fn main() {
    use fixed_shape_runtime::{AneDirectConfig, AneDirectRuntime, FixedShapeRuntime, TensorBuf};

    /// "rss <MB> footprint <MB>": resident set size, and the physical footprint (dirty and
    /// compressed memory the process is charged for; clean mapped file pages are not in it).
    fn rss_mb() -> String {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .expect("ps");
        let rss = String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(-1.0) / 1024.0;
        let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: proc_pid_rusage writes one rusage_info_v4 into the buffer for flavor RUSAGE_INFO_V4.
        let rc = unsafe {
            libc::proc_pid_rusage(
                std::process::id() as i32,
                libc::RUSAGE_INFO_V4,
                (&raw mut info).cast::<libc::rusage_info_t>(),
            )
        };
        let foot = if rc == 0 { info.ri_phys_footprint as f64 / 1048576.0 } else { -1.0 };
        format!("rss {rss:.1} footprint {foot:.1}")
    }

    let dir = std::env::args().nth(1).expect("usage: ane_open_rss <mlmodelc>");
    println!("mb before_open {}", rss_mb());
    let mut rt = AneDirectRuntime::open(std::path::Path::new(&dir), &AneDirectConfig::default()).expect("open");
    let r = rt.load_report();
    println!("load compile_ms {:.1} load_ms {:.1} cached {:?}", r.compile_ms, r.load_ms, r.cached);
    println!("mb after_open {}", rss_mb());
    let functions = rt.functions().to_vec();
    for f in &functions {
        let inputs: Vec<(String, TensorBuf)> = f.inputs.iter().map(|s| (s.name.clone(), TensorBuf::zeros(s).expect("zeros"))).collect();
        let mut outputs: Vec<(String, TensorBuf)> = f.outputs.iter().map(|s| (s.name.clone(), TensorBuf::zeros(s).expect("zeros"))).collect();
        let views: Vec<_> = inputs.iter().map(|(n, b)| (n.as_str(), b.as_view())).collect();
        let mut muts: Vec<_> = outputs.iter_mut().map(|(n, b)| (n.as_str(), b.as_mut())).collect();
        rt.run(&f.name, &views, &mut muts).expect("run");
    }
    println!("mb after_calls {}", rss_mb());
    drop(rt);
    println!("mb after_drop {}", rss_mb());
}

#[cfg(not(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64")))]
fn main() {
    eprintln!("ane_open_rss requires macOS aarch64 with `--features ane-direct`");
    std::process::exit(2);
}
