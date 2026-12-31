//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.17.0 176782e5d454f50754ca94cacb115a76447bca0a57866c9b7db7655122ba8970",
    );
}

/// `program.file_read`'s selector check: a plain alias and a path of plain components, and a commit either
/// absent or forty hex digits.
#[test]
fn a_file_read_selector_is_plain_components_and_maybe_forty_hex_digits() {
    use crate::files::FileRead;

    let read = |alias: &str, path: &str, commit: Option<String>| FileRead {
        alias: alias.to_string(),
        path: path.to_string(),
        commit,
    };
    let forty = |ch: char| ch.to_string().repeat(40);
    for valid in [
        read("repo", "src/main.rs", None),
        read("repo", "a", Some(forty('0'))),
        read("repo-1", "a/b-c_d.txt", Some("AbC9".repeat(10))),
    ] {
        assert!(valid.valid(), "{} {}", valid.alias, valid.path);
    }
    let invalid = [
        read("", "a", None),
        read("  ", "a", None),
        read(".", "a", None),
        read("..", "a", None),
        read("a/b", "a", None),
        read("a\\b", "a", None),
        read("a\u{7}b", "a", None),
        read("repo", "", None),
        read("repo", "/a", None),
        read("repo", "a/", None),
        read("repo", "a//b", None),
        read("repo", "./a", None),
        read("repo", "a/../b", None),
        read("repo", "a\\b", None),
        read("repo", "a\u{1}b", None),
        read("repo", "a", Some(String::new())),
        read("repo", "a", Some("0".repeat(39))),
        read("repo", "a", Some("0".repeat(41))),
        read("repo", "a", Some(forty('g'))),
        read("repo", "a", Some(format!("{}-", "0".repeat(39)))),
    ];
    for invalid in invalid {
        assert!(!invalid.valid(), "{} {}", invalid.alias, invalid.path);
    }
}

/// A `cargo clippy` compiles into a target folder of its own; any other command keeps the one it was asked with.
#[test]
fn bench_cache_mem_clippy_gets_isolated_target_dir_and_lane_while_test_and_blink_stay_untouched() {
    use crate::bench::{TargetCacheLane as Lane, isolate_clippy_target_env, target_cache_lane};

    let in_lane = |lane: Lane, commands: &[&str]| {
        for command in commands {
            assert_eq!(target_cache_lane(command), lane, "{command}");
        }
    };
    in_lane(
        Lane::Clippy,
        &[
            "cargo clippy --no-deps -p host-node",
            "cargo +nightly --config build.jobs=2 clippy",
            "env RUSTFLAGS=-Dwarnings ~/.cargo/bin/cargo clippy",
            "(cd core; cargo \\\n clippy) 2>&1 | tee log",
            "cargo test && cargo blink clippy || cargo clippy",
            "bash -lc 'cd core && cargo clippy'",
        ],
    );
    in_lane(
        Lane::BlinkClippy,
        &[
            "cargo blink clippy -p host-node",
            "cargo test\ncargo +nightly blink clippy",
        ],
    );
    in_lane(
        Lane::Default,
        &[
            "cargo test -p host-node",
            "cargo test --test clippy",
            "cargo test # not cargo clippy",
            "echo 'not cargo clippy' && cargo test",
            "echo not cargo clippy; cargo test",
            "cat docs/cargo clippy.toml cargo-clippy",
        ],
    );

    let pair = |name: &str, value: &str| (name.to_string(), value.to_string());
    let unset = vec![pair("MY_TARGET_DIR", "/tmp/t"), pair("CARGO_HOME", "/c")];
    let set = |dir: &str| {
        let mut env = unset.clone();
        env.insert(1, pair("CARGO_TARGET_DIR", dir));
        env
    };
    let clippy = "cargo clippy --no-deps -p host-node";
    for (asked, isolated) in [
        ("/tmp/t", "/tmp/t-clippy"),
        ("/tmp/t/", "/tmp/t-clippy"),
        ("/tmp/t-clippy", "/tmp/t-clippy"),
        ("/tmp/clippy", "/tmp/clippy"),
        (" ", "target-clippy"),
    ] {
        let env = isolate_clippy_target_env(clippy, &set(asked));
        assert_eq!(env, set(isolated), "{asked:?}");
    }
    let mut added = unset.clone();
    added.push(pair("CARGO_TARGET_DIR", "target-clippy"));
    assert_eq!(isolate_clippy_target_env(clippy, &unset), added);
    for command in ["cargo test -p host-node", "cargo blink clippy -p host-node"] {
        for env in [set("/tmp/t"), unset.clone()] {
            assert_eq!(isolate_clippy_target_env(command, &env), env, "{command}");
        }
    }
}

/// A run that touches a heavy crate asks for 24 GiB before it starts and says what made it heavy; a single pack's run
/// asks for 12.
#[test]
fn bench_cache_mem_routes_heavy_crates_to_24gib_and_single_packs_to_12gib() {
    use crate::bench::{MemoryClass, plan_placement};

    let plan = |command: &str, inputs: &[&str]| {
        let plan = plan_placement(command, inputs);
        (plan.memory_class, plan.min_ram_gib, plan.matched_heavy)
    };
    let heavy = |matched: &[&str]| {
        let matched: Vec<String> = matched.iter().map(|m| m.to_string()).collect();
        (MemoryClass::Heavy, 24, matched)
    };
    for (input, folder) in [
        ("hosts/node/src/lib.rs", "hosts/node/"),
        ("./hosts/home/tests/all.rs", "hosts/home/"),
        ("core/core-pack/src/validate.rs", "core/core-pack/"),
        (
            "core/core-pack-api/src/declaration.rs",
            "core/core-pack-api/",
        ),
        ("hosts/node", "hosts/node/"),
    ] {
        let seen = plan("make", &["README.md", input]);
        assert_eq!(seen, heavy(&[folder]), "{input}");
    }
    for (command, package) in [
        ("cargo test -p host-node", "host-node"),
        ("cargo test --package host-home", "host-home"),
        ("cargo test --package=core-pack", "core-pack"),
        ("sh -c 'cargo test -p \"core-pack-api\"'", "core-pack-api"),
        ("cargo test --workspace", "workspace"),
    ] {
        assert_eq!(plan(command, &[]), heavy(&[package]), "{command}");
    }
    let command = "cargo test --workspace -p host-node; cargo clippy -p host-node -p core-pack";
    let inputs = ["hosts/node/src/lib.rs", "hosts/node", "core/core-pack-api"];
    let sorted_once = [
        "core-pack",
        "core/core-pack-api/",
        "host-node",
        "hosts/node/",
        "workspace",
    ];
    assert_eq!(plan(command, &inputs), heavy(&sorted_once));

    for (command, input) in [
        ("cargo test -p pack-notes", "packs/pack-notes/src/lib.rs"),
        ("cargo test -p core-pack-extra", "hosts/node-extra/a.rs"),
        ("cargo test # not -p host-node", "docs/hosts/node/a.md"),
    ] {
        let standard = (MemoryClass::Standard, 12, Vec::new());
        assert_eq!(plan(command, &[input]), standard, "{command}");
    }
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
