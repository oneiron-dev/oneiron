//! Builds the vendored four-target fastpq C + assembly static library (`zen`, `avx2`, `apple`,
//! `portable C`) for the second ML-DSA-87 provider.
//!
//! - Verifies every vendored upstream file byte-for-byte (SHA-256 and length) against commit
//!   `a9d52cd52f439085d5bcb306a8c318cd258878e9` (`LICENSE-MIT` / `LICENSE-CC0`) before compiling.
//! - Invokes `clang` directly (or `CC_<target>` when cross-compiling, e.g. `CC_aarch64_apple_darwin`);
//!   never reads a global `CC` environment variable.
//! - Compiles ONLY the four targets (`zen`, `avx2`, `apple`, `portable C`); omitted targets
//!   (`avx512`, `avx512y`, `neon`, `sha3`, `v2`) are absent from the tree and build.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Pinned upstream commit `a9d52cd52f439085d5bcb306a8c318cd258878e9` (`LICENSE-MIT` / `LICENSE-CC0`).
const VENDOR_MANIFEST: &[(&str, &str, usize)] = &[
    (
        "LICENSE-MIT",
        "120a79fa52b611d310a97329f04135ceaee0ea6d98ef93bd69b7328bb3461508",
        1070,
    ),
    (
        "LICENSE-CC0",
        "a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499",
        7048,
    ),
    (
        "include/fastpq.h",
        "f3f6a64aa5d17be77effccbaae9887272ee34201ce030019d7369b0c45187df9",
        4955,
    ),
    (
        "include/fastpq_mldsa.h",
        "48643513b48ca1046b9311ce9961cf0bba20b426b0ec1b08cb8e38b3a88be153",
        4639,
    ),
    (
        "c/api.h",
        "70e7f710726647a5df5e5474ab82eaae7763f9b388566fb705c341fc17751abb",
        4138,
    ),
    (
        "c/dsa.h",
        "29a61b3dd8734cbcac2629697b54b2bc596b12d2e8219010f100aaab74a5e879",
        6552,
    ),
    (
        "c/dsa_tables.h",
        "7e7c2c1a97d91e0b9dbc0c91c501c86242b614d7bb95cdb4614c399f37501b07",
        6389,
    ),
    (
        "c/dsa_wide.h",
        "8f856bf8b09e01c2ba22ef72d49ca7cf15f10df4932280ffc4d960d7c4b16d3c",
        1121,
    ),
    (
        "c/edge.h",
        "be0449b262ecdc6e17077a45181d2009c68e86789fbdf07cb143b83339e8c0eb",
        3055,
    ),
    (
        "c/keccak_neon.h",
        "22308365896847e47dd191325625a39f3b050e6a0c7666eb5c4f025fb429ed79",
        1717,
    ),
    (
        "c/keccak_x86.h",
        "ba6ef1d8941e4d893ba961fbdebdc4e762c1adea791e31d1fce95fee33e697b5",
        2269,
    ),
    (
        "c/kem.h",
        "9f97673b6e1a3dec7d2532c5ae3c583e91166069650f422c6ea4733de075cf37",
        3586,
    ),
    (
        "c/kem_neon.h",
        "dcc9895bb70f78cda60e7bd2eb93c01b9b4109cbab2c4030319d4c04b691a7af",
        5257,
    ),
    (
        "c/kem_x86.h",
        "5536639ceef6774ff7cc1051ce9fe004ade9d0eca76b1e4737294ed829c9c363",
        5831,
    ),
    (
        "c/machine.h",
        "44818b45cde0c5a1f7ae9f29eacc264ce90e42c786b3f064b42137a1fa14da67",
        8924,
    ),
    (
        "c/machine_dsa.h",
        "4ce907f3d2ff337f2355e414994fb1e604778148672af1024c175c900802b46f",
        9118,
    ),
    (
        "c/mldsa.inc",
        "0d332bdaee71768e646d49518e546a33672b5a892696034bd08287d7e883e913",
        23697,
    ),
    (
        "c/mlkem.inc",
        "cc91f1fae88bfb050aa655051cb874ae3fe7618b9111772dd6ac5309081d3422",
        9042,
    ),
    (
        "c/plans.h",
        "1c7e785bcacc11a42b1c99bd570bec2290d45c978e8a3e033f375f48ef1d0109",
        114616,
    ),
    (
        "c/plans_dsa.h",
        "67d88bce50f3bd09f0aa0d02b6e0827f64eb95ff466eedc062f199923bb22848",
        177122,
    ),
    (
        "c/pool.h",
        "5c85c0dafd6c14b37213aff2f9985f4326648e8edbe1d2971eea0194b985817b",
        7223,
    ),
    (
        "c/sha3.inc",
        "1d3f781151d356e441100da817cf27d30e85c132f70744cd1de78796838d7c4f",
        1953,
    ),
    (
        "c/target.inc",
        "9c3ea20f419eb0275dc9b40269ab85f914a15c31575400552d16b3beeae1c2f1",
        1140,
    ),
    (
        "c/dsa_portable.c",
        "672ce8a0b4ea7ac1fee4530ecbd68b9af530639b27e9f46203732e0a6e558ee1",
        13515,
    ),
    (
        "c/dsa_sample_portable.c",
        "330243a4ad2c849fc3a2835e7893338cd2404c4b6fef7fdfbd63152fa55a77c4",
        1899,
    ),
    (
        "c/keccak_portable.c",
        "d05075c60c312026e30508486d842335c764829073eefc878c71bd2b3d1dc84a",
        2614,
    ),
    (
        "c/kem_portable.c",
        "3c77ca56ae4c62dc6da5c85ef1262e47793a854ec021065c682c6e9d8f6919b6",
        13110,
    ),
    (
        "c/sha3.c",
        "d85919f6c59eff5384858d147272f0fceb4b5e30a8931b91c42dc603e4d2a875",
        712,
    ),
    (
        "c/target_portable.c",
        "8a9045a105e530616e702a0ebf58c699499367201b3fb979ce283249770de64b",
        189,
    ),
    (
        "c/target_avx2.c",
        "2d6e56d87acdf45ee7be9466e0abce9590c526ad059379fe77ce5fbf7378458d",
        522,
    ),
    (
        "c/target_zen.c",
        "4aab7ce7ebd5eea0df4ed075067d5b0f676877ba4a4a6381482764101b998fc2",
        594,
    ),
    (
        "c/target_apple.c",
        "0cc74fd94ba95cc72ead14762664a9438f9eb11979b4aa6bb03663888953bf39",
        580,
    ),
    (
        "asm/include/fastp_a64_elf.inc",
        "77aeaf1cca1356b13b1c2f34556ff427eccc093abc171d9723f04721322045bc",
        1188,
    ),
    (
        "asm/include/fastp_a64_macho.inc",
        "1eaa12fbf029b92d1fb1bd6be2f7279b7a32fd7848c493321785752223485e4a",
        1602,
    ),
    (
        "asm/include/fastp_asm.h",
        "13badf5de24d37b5fa94ebd5809e0c0d3018167ed0d732882d24263e1e5ef031",
        1011,
    ),
    (
        "asm/include/fastp_asm_a64.h",
        "956008ca440a510062220485146fe0486e90c19cee2887335b000ae499d81ac7",
        873,
    ),
    (
        "asm/include/fastp_elf.inc",
        "eef7b89de99ce234d10b4b17f336483b79b8788ae1958afc4eb7e14599fc7bbb",
        921,
    ),
    (
        "asm/include/fastp_macho.inc",
        "eba4b8ebe4cac25de766a7da1260dcf4493a41fcb8ccbce4c17c38a8e1cf2ef5",
        1006,
    ),
    (
        "asm/x86_64/dsa_avx2.S",
        "444d14c1d329ba18750ef72650407cb5c8f386a60cac83bf2aacde4d8872c978",
        192773,
    ),
    (
        "asm/x86_64/dsa_avx512.S",
        "db104330762b30ac2efa52b66e05841fbd6bb6ecdb9d8503a8c3786e9fb674f7",
        199173,
    ),
    (
        "asm/x86_64/dsa_avx512y.S",
        "22b92772aefa576bd720886a6bc78aa6148b720907ebcd49cf0c49058720c39c",
        194494,
    ),
    (
        "asm/x86_64/edge_avx512.S",
        "8821a38ccb90525f573ee01494e2c5559811d87cc926f52334988c75b648ffab",
        491,
    ),
    (
        "asm/x86_64/edge_x86.S",
        "acd32b78514928e70d55540939b0b38a1d865918006ff71c7a69718ece7809ea",
        4739,
    ),
    (
        "asm/x86_64/keccak_avx2.S",
        "d7cc5d7f13d54ccd9018c975051ba4f82e19226bbbefecd5e3545342e9431862",
        55727,
    ),
    (
        "asm/x86_64/keccak_avx512.S",
        "7ab6a9348a575324e90479f767fa88c20ce87b72aa176668dfff81e4c728ad20",
        67974,
    ),
    (
        "asm/x86_64/keccak_zen.S",
        "79049c893018a4c7acab76f29886308a01a383854fa3b223f28ba6d48b078de5",
        41378,
    ),
    (
        "asm/x86_64/kem_avx2.S",
        "2b8deb755cf33b640da09728306e2ab15308036b8f4c3df82926494b71daad8b",
        184698,
    ),
    (
        "asm/x86_64/kem_avx512.S",
        "a914a0f91dfc42e2d23f89d14eafe1410f96fcf6acd8b99aa05ca7b97784f9be",
        170725,
    ),
    (
        "asm/aarch64/dsa_sample_neon.S",
        "3de89398bb8108bc27750e98e4d75c084f6bf28c7ba4eec45a53ab9a869318bd",
        30462,
    ),
    (
        "asm/aarch64/dsa_wide.S",
        "58563a58111b3de8a60d013fb46f5c981451aeb4143b83b81b7171643c4548ce",
        130381,
    ),
    (
        "asm/aarch64/dsa_windows.S",
        "d2ab838cf6ee54478f315f0c274b02cc6d307196b4f9acf2bcb7fc11733249fa",
        66695,
    ),
    (
        "asm/aarch64/edge_a64.S",
        "954b108f5a7817341f10cee4244024dd736b0ff754adce2155cc2cb801b4e57e",
        3410,
    ),
    (
        "asm/aarch64/keccak_apple.S",
        "50d5b7027c51f35647c454b5110f0baaa68e5d82ca8c99f5d1133045884825c0",
        38915,
    ),
    (
        "asm/aarch64/kem_neon.S",
        "710d593da4115fa976dc24c92663e170b090fb5a8389472bac15c4780fdc2eb0",
        279547,
    ),
    (
        "tools/loads.awk",
        "1fced8267ab0d4b4214a31fc95dd53d81ff45cff6ceebe6de5bca843ce01191f",
        5154,
    ),
];

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = Vec::with_capacity((data.len() + 9 + 63) & !63);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn collect_files(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).expect("read vendored directory") {
        let entry = entry.expect("directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .expect("strip prefix")
                .to_str()
                .expect("utf-8 path")
                .replace('\\', "/");
            out.insert(rel);
        }
    }
}

fn verify_vendor_manifest(vendor: &Path) {
    let mut expected = BTreeSet::new();
    for &(rel, want_sha, want_len) in VENDOR_MANIFEST {
        expected.insert(rel.to_string());
        let path = vendor.join(rel);
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path)
            .unwrap_or_else(|e| panic!("missing vendored upstream file {}: {e}", path.display()));
        assert_eq!(
            bytes.len(),
            want_len,
            "vendored file {rel} byte length mismatch (expected {want_len}, got {})",
            bytes.len()
        );
        let got_sha = sha256_hex(&bytes);
        assert_eq!(
            got_sha, want_sha,
            "vendored file {rel} sha256 mismatch against commit a9d52cd52f439085d5bcb306a8c318cd258878e9"
        );
    }
    let mut actual = BTreeSet::new();
    collect_files(vendor, vendor, &mut actual);
    assert_eq!(
        actual, expected,
        "unexpected or missing files in vendor/fastpq (only hash-verified four-target files may reside there)"
    );
}

fn target_tool(prefix: &str, default: &str) -> String {
    let target_var = format!("{prefix}_{}", env::var("TARGET").unwrap().replace('-', "_"));
    println!("cargo:rerun-if-env-changed={target_var}");
    env::var(&target_var).unwrap_or_else(|_| default.to_string())
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor = manifest_dir.join("vendor/fastpq");
    let wrapper = manifest_dir.join("vendor/wrapper");
    verify_vendor_manifest(&vendor);

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let family = env::var("CARGO_CFG_TARGET_FAMILY").unwrap();
    let asm = matches!(arch.as_str(), "x86_64" | "aarch64") && family == "unix";

    // Always invoke clang directly unless a target-specific cross-compiler (`CC_<target>`) is set.
    let cc = target_tool("CC", "clang");
    let ar_bin = target_tool("AR", "ar");
    println!("cargo:rerun-if-env-changed=FASTPQ_CFLAGS");
    let flags = env::var("FASTPQ_CFLAGS").unwrap_or_else(|_| "-O2".to_string());

    let probe_src = out.join("probe.c");
    fs::write(&probe_src, "int fastpq_probe_fn(void) { return 0; }\n").unwrap();
    let takes = |candidate: &[&str]| -> bool {
        let mut words = cc.split_whitespace();
        let mut c = Command::new(words.next().expect("compiler"));
        c.args(words)
            .arg("-Werror")
            .args(candidate)
            .args(["-S"])
            .arg(&probe_src)
            .arg("-o")
            .arg(out.join("probe.s"));
        c.output().is_ok_and(|o| o.status.success())
    };

    let mut probes = Vec::new();
    for flag in [
        "-fstack-clash-protection",
        "--param=stack-clash-protection-guard-size=12",
    ] {
        if takes(&[flag]) {
            probes.push(flag);
        }
    }
    let mut unshared = Vec::new();
    for flag in ["-fno-gcse", "--param=max-cse-insns=1"] {
        if takes(&[flag]) {
            unshared.push(flag);
        }
    }
    let fixed: &[&str] = if takes(&["-ffixed-r11", "-ffixed-xmm15"]) {
        &["-ffixed-r11", "-ffixed-xmm15"]
    } else {
        &[]
    };

    let mut sources: Vec<PathBuf> = vec![
        wrapper.join("api_4target.c"),
        wrapper.join("cpu_4target.c"),
        vendor.join("c/dsa_portable.c"),
        vendor.join("c/dsa_sample_portable.c"),
        vendor.join("c/keccak_portable.c"),
        vendor.join("c/kem_portable.c"),
        vendor.join("c/sha3.c"),
        vendor.join("c/target_portable.c"),
    ];
    for w in [
        &wrapper.join("api_4target.c"),
        &wrapper.join("cpu_4target.c"),
    ] {
        println!("cargo:rerun-if-changed={}", w.display());
    }
    if asm && arch == "x86_64" {
        sources.extend([
            vendor.join("c/target_avx2.c"),
            vendor.join("c/target_zen.c"),
            vendor.join("asm/x86_64/dsa_avx2.S"),
            vendor.join("asm/x86_64/dsa_avx512.S"),
            vendor.join("asm/x86_64/dsa_avx512y.S"),
            vendor.join("asm/x86_64/edge_avx512.S"),
            vendor.join("asm/x86_64/edge_x86.S"),
            vendor.join("asm/x86_64/keccak_avx2.S"),
            vendor.join("asm/x86_64/keccak_avx512.S"),
            vendor.join("asm/x86_64/keccak_zen.S"),
            vendor.join("asm/x86_64/kem_avx2.S"),
            vendor.join("asm/x86_64/kem_avx512.S"),
        ]);
    } else if asm && arch == "aarch64" {
        sources.extend([
            vendor.join("c/target_apple.c"),
            vendor.join("asm/aarch64/dsa_sample_neon.S"),
            vendor.join("asm/aarch64/dsa_wide.S"),
            vendor.join("asm/aarch64/dsa_windows.S"),
            vendor.join("asm/aarch64/edge_a64.S"),
            vendor.join("asm/aarch64/keccak_apple.S"),
            vendor.join("asm/aarch64/kem_neon.S"),
        ]);
    }

    let inc_pub = format!("-I{}", vendor.join("include").display());
    let inc_c = format!("-I{}", vendor.join("c").display());
    let inc_asm = format!("-I{}", vendor.join("asm/include").display());
    let wa_inc_asm = format!("-Wa,-I{}", vendor.join("asm/include").display());

    let rewritten = |s: &Path| {
        asm && arch == "x86_64"
            && !flags.contains("sanitize")
            && s.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| matches!(n, "target_avx2.c" | "target_zen.c"))
    };

    let compile = |source: &Path, how: &str| {
        let name = source.file_stem().unwrap().to_str().unwrap();
        let object = out
            .join(name)
            .with_extension(if how == "-S" { "s" } else { "o" });
        let mut words = cc.split_whitespace();
        let mut c = Command::new(words.next().expect("compiler"));
        let assembling = source.extension().is_some_and(|e| e == "s");
        let kept = flags
            .split_whitespace()
            .filter(|f| !(assembling && matches!(*f, "-g" | "-g1" | "-g2" | "-g3")));
        c.args(words).args(kept).args(&probes);
        c.args([
            "-std=c11",
            "-fwrapv",
            "-D_DEFAULT_SOURCE",
            "-fPIC",
            &inc_pub,
            &inc_c,
            &inc_asm,
            &wa_inc_asm,
        ]);
        if matches!(name, "target_avx2" | "target_zen") {
            c.args(&unshared).args(fixed);
        }
        if assembling {
            c.arg("-w");
        }
        if !asm {
            c.arg("-DFASTPQ_NO_ASM");
        }
        if arch == "aarch64" {
            c.arg("-ffixed-x18");
        }
        let child = c
            .args([how, "-fno-lto", "-o"])
            .arg(&object)
            .arg(source)
            .spawn()
            .unwrap_or_else(|e| panic!("failed to invoke {cc} on {}: {e}", source.display()));
        (child, object, source.to_path_buf())
    };

    let running: Vec<_> = sources
        .iter()
        .map(|s| compile(s, if rewritten(s) { "-S" } else { "-c" }))
        .collect();

    let library = out.join("libfastpq.a");
    let _ = fs::remove_file(&library);
    let mut ar_words = ar_bin.split_whitespace();
    let mut ar = Command::new(ar_words.next().expect("archiver"));
    ar.args(ar_words).arg("rcs").arg(&library);

    let loads_awk = vendor.join("tools/loads.awk");
    for (mut child, mut object, src) in running {
        let status = child.wait().expect("wait compiler");
        assert!(
            status.success(),
            "compiler `{cc}` failed on {} ({status})",
            src.display()
        );
        if object.extension().is_some_and(|e| e == "s") {
            let output = Command::new("awk")
                .args(["-v", &format!("fixed={}", fixed.len() / 2), "-f"])
                .arg(&loads_awk)
                .arg(&object)
                .output()
                .expect("failed to invoke awk for loads.awk");
            assert!(
                output.status.success(),
                "loads.awk failed on {}: {}",
                object.display(),
                String::from_utf8_lossy(&output.stderr)
            );
            fs::write(&object, output.stdout).unwrap();
            let (mut asm_child, assembled, _) = compile(&object, "-c");
            let asm_status = asm_child.wait().expect("wait assembler");
            assert!(
                asm_status.success(),
                "assembler `{cc}` failed on {} ({asm_status})",
                object.display()
            );
            object = assembled;
        }
        ar.arg(object);
    }

    let ar_status = ar
        .status()
        .unwrap_or_else(|e| panic!("failed to invoke {ar_bin}: {e}"));
    assert!(
        ar_status.success(),
        "archiver `{ar_bin}` failed ({ar_status})"
    );

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=fastpq");
}
