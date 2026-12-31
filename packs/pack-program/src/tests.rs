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

/// A `cargo clippy` compiles into the folder of its selection below a clippy folder; any other command keeps the target
/// folder it was asked with, and its placement says nothing of a selection.
#[test]
fn bench_cache_mem_clippy_gets_isolated_target_dir_and_lane_while_test_and_blink_stay_untouched() {
    use crate::bench::{TargetCacheLane as Lane, isolate_clippy_target_env, target_cache_lane};
    use crate::bench::{plan_placement, plan_placement_with_env};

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
    let key = plan_placement(clippy, &[]).clippy_selection_key;
    let key = key.expect("one selection");
    let below = |dir: &str| format!("{dir}/{key}");
    for (asked, isolated) in [
        ("/tmp/t", "/tmp/t-clippy"),
        ("/tmp/t/", "/tmp/t-clippy"),
        ("/tmp/t-clippy", "/tmp/t-clippy"),
        ("/tmp/t-clippy/", "/tmp/t-clippy"),
        ("/tmp/clippy", "/tmp/clippy"),
        (" ", "target-clippy"),
        (&below("/tmp/t-clippy"), "/tmp/t-clippy"),
    ] {
        let env = isolate_clippy_target_env(clippy, &set(asked));
        assert_eq!(env, set(&below(isolated)), "{asked:?}");
    }
    let mut added = unset.clone();
    added.push(pair("CARGO_TARGET_DIR", &below("target-clippy")));
    assert_eq!(isolate_clippy_target_env(clippy, &unset), added);
    for command in ["cargo test -p host-node", "cargo blink clippy -p host-node"] {
        for env in [set("/tmp/t"), unset.clone()] {
            assert_eq!(isolate_clippy_target_env(command, &env), env, "{command}");
            let plan = plan_placement_with_env(command, &[], &env);
            assert_eq!(plan.clippy_selection_key, None, "{command}");
            assert!(!plan.clippy_clean_target_required, "{command}");
        }
    }
}

/// The folder a run compiles into that is asked with one warmed clippy folder for all, and what its placement says of
/// its selection: the key, and whether it needs a clean folder.
fn clippy_run(command: &str, env: &[(&str, &str)]) -> (String, Option<String>, bool) {
    use crate::bench::{isolate_clippy_target_env, plan_placement_with_env};

    let asked = [("CARGO_TARGET_DIR", "/tmp/t-clippy")];
    let asked = asked.iter().chain(env);
    let asked: Vec<(String, String)> = asked.map(|(n, v)| (n.to_string(), v.to_string())).collect();
    let started = isolate_clippy_target_env(command, &asked);
    assert_eq!(started[1..], asked[1..], "{command}");
    let again = isolate_clippy_target_env(command, &started);
    assert_eq!(again, started, "{command}");
    let plan = plan_placement_with_env(command, &[], &asked);
    let dir = started[0].1.clone();
    (
        dir,
        plan.clippy_selection_key,
        plan.clippy_clean_target_required,
    )
}

/// Each of these lints another set of crates or lints them in another way. In one folder cargo would call a crate fresh
/// that the run before had compiled and not linted.
#[test]
fn bench_cache_clippy_runs_that_select_differently_never_share_a_target_dir_or_key() {
    use core_pack_api::base::hex;
    use std::collections::BTreeMap;

    let one_package = "cargo clippy --no-deps -p pack-a";
    let commands = [
        one_package,
        "cargo clippy --no-deps -p pack-b",
        "cargo clippy --no-deps -p pack-a -p pack-b",
        "cargo clippy --no-deps --workspace",
        "cargo clippy --no-deps --workspace --exclude pack-a",
        "cargo clippy -p pack-a",
        "cargo clippy --no-deps -p pack-a --lib",
        "cargo clippy --no-deps -p pack-a --all-targets",
        "cargo clippy --no-deps -p pack-a --test foo",
        "cargo clippy --no-deps -p pack-a --bin foo",
        "cargo clippy --no-deps -p pack-a --features foo",
        "cargo clippy --no-deps -p pack-a --all-features",
        "cargo clippy --no-deps -p pack-a --release",
        "cargo clippy --no-deps -p pack-a --target wasm32-wasip2",
        "cargo clippy --no-deps -p pack-a -- -D warnings",
        "cargo clippy --no-deps -p pack-a -- --cap-lints warn",
        "cargo clippy --no-deps -p pack-a -- -W clippy::all -A clippy::pedantic",
        "cargo clippy --no-deps -p pack-a -- -A clippy::pedantic -W clippy::all",
    ];
    let variables = ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CLIPPY_ARGS"];
    let commands = commands.map(|command| (command, None));
    let variables = variables.map(|name| (one_package, Some((name, "-Dwarnings"))));
    let mut runs = BTreeMap::new();
    for run in commands.into_iter().chain(variables) {
        let (dir, key, clean) = clippy_run(run.0, run.1.as_slice());
        let key = key.unwrap_or_else(|| panic!("{run:?} has no key"));
        let digits = key.strip_prefix("s-").expect("a selection's key");
        assert!(hex::is_lower_hex(digits, Some(16)), "{key}");
        assert_eq!(dir, format!("/tmp/t-clippy/{key}"), "{run:?}");
        assert!(!clean, "{run:?}");
        assert_eq!(runs.insert(key, run), None, "{run:?}");
    }
}

/// One selection in other words is one folder, so it stays warm: the order of the packages, how a flag is written, what
/// changes no lint, and what stands around the call.
#[test]
fn bench_cache_clippy_runs_of_one_selection_share_their_target_dir_and_key_in_any_words() {
    for (one, other) in [
        (
            "cargo clippy --no-deps -p pack-a -p pack-b",
            "cargo clippy --no-deps -p pack-b -p pack-a",
        ),
        (
            "cargo clippy --no-deps -p pack-a -p pack-b",
            "cargo clippy -ppack-b --package=pack-a --package pack-b --no-deps",
        ),
        (
            "cargo clippy --workspace --exclude pack-a --exclude pack-b",
            "cargo clippy --exclude=pack-b --all --exclude pack-a",
        ),
        (
            "cargo clippy -p pack-a --lib --test foo",
            "cargo clippy --test=foo --lib -p pack-a --lib",
        ),
        (
            "cargo clippy -p pack-a --features x,y --release",
            "cargo clippy -p pack-a --profile=release --features 'y x' --features=x",
        ),
        (
            "cargo clippy -p pack-a -- -D warnings",
            "cargo +nightly --config build.jobs=2 clippy --locked -j2 -p pack-a -- -D warnings",
        ),
        (
            "cargo clippy -p pack-a -- -D warnings",
            "cargo clippy 2>&1 -p pack-a -- -D warnings >> log 2>&1",
        ),
        (
            "cargo clippy -p pack-a",
            "(cd core && RUSTFLAGS=-g cargo test; timeout 600 cargo clippy -p pack-a) | tee log",
        ),
        (
            "cargo clippy -p pack-a",
            "cargo clippy -p pack-a && cargo clippy --package pack-a",
        ),
        (
            "RUSTFLAGS=-Dwarnings cargo clippy -p pack-a",
            "RUSTFLAGS=-Dwarnings bash -lc 'cd core && cargo clippy -p pack-a'",
        ),
    ] {
        let run = clippy_run(one, &[]);
        assert!(run.1.is_some(), "{one}");
        assert_eq!(clippy_run(other, &[]), run, "{other}");
    }
    let given = |value| [("RUSTFLAGS", value)];
    assert_eq!(
        clippy_run("RUSTFLAGS=-g cargo clippy -p pack-a", &given("-O")),
        clippy_run("cargo clippy -p pack-a", &given("-g")),
    );
}

/// Cargo repeats the warnings of a fresh crate in the form of the run that made them, so a run that asks for another
/// form, or for none, has a folder of its own. The same forms in other words are one folder.
#[test]
fn bench_cache_clippy_runs_of_two_message_formats_never_share_a_target_dir_or_key() {
    use std::collections::BTreeSet;

    let run = |format: &str| {
        let command = format!("cargo clippy --no-deps -p pack-a {format}");
        clippy_run(&command, &[])
    };
    let runs = [
        "",
        "--message-format=short",
        "--message-format=json",
        "--message-format=json-diagnostic-short",
    ]
    .map(run);
    let dirs: BTreeSet<_> = runs.iter().map(|(dir, _, _)| dir).collect();
    let keys: BTreeSet<_> = runs.iter().filter_map(|(_, key, _)| key.as_ref()).collect();
    assert_eq!((dirs.len(), keys.len()), (4, 4), "{runs:?}");

    assert_eq!(run("--message-format short"), runs[1]);
    let two = run("--message-format=json,json-diagnostic-short");
    assert!(two.1.is_some() && !runs.contains(&two), "{two:?}");
    let turned = "--message-format 'json-diagnostic-short, json'";
    assert_eq!(run(turned), two);
    // It names no form at all.
    let (_, key, clean) = run("--message-format=,");
    assert_eq!((key, clean), (None, true));
}

/// Clippy reads its configuration in the folder that `CLIPPY_CONF_DIR` names. Two folders are two ways to lint, however
/// the variable is given.
#[test]
fn bench_cache_clippy_runs_of_two_conf_dirs_never_share_a_target_dir_or_key() {
    let command = "cargo clippy --no-deps -p pack-a";
    let given = |dir| clippy_run(command, &[("CLIPPY_CONF_DIR", dir)]);
    let (none, a, b) = (clippy_run(command, &[]), given("conf/a"), given("conf/b"));
    for (one, other) in [(&none, &a), (&none, &b), (&a, &b)] {
        assert_ne!(one.0, other.0);
        assert_ne!(one.1, other.1);
    }
    for (dir, run) in [("conf/a", a), ("conf/b", b)] {
        let assigned = format!("CLIPPY_CONF_DIR={dir} {command}");
        assert_eq!(clippy_run(&assigned, &[]), run, "{dir}");
    }
}

/// A command that makes several selections, or whose words do not say for certain what it selects, shares no folder
/// with a selection nor with another such command, and asks for a clean one.
#[test]
fn bench_cache_clippy_mixed_or_uncertain_selection_requires_a_clean_target_dir_of_its_own() {
    use core_pack_api::base::hex;
    use std::collections::BTreeSet;

    let mut dirs = BTreeSet::new();
    for command in [
        // Several selections.
        "cargo clippy --no-deps -p pack-a && cargo clippy --no-deps -p pack-b",
        "cargo clippy --no-deps -p pack-a; cargo clippy -p pack-a",
        "cargo clippy -p pack-a || RUSTFLAGS=-g cargo clippy -p pack-a",
        "cargo blink clippy -p pack-b; cargo clippy -p pack-a",
        // The shell puts words in.
        "cargo clippy --no-deps -p $CRATE",
        "cargo clippy --no-deps -p pack-a -- $LINT_FLAGS",
        "bash -lc 'cargo clippy --no-deps -p $CRATE'",
        "cargo clippy --no-deps -p `cat crate`",
        "cargo clippy --no-deps `cat flags`",
        "cargo clippy --no-deps -p 'pack-*'",
        "cargo clippy --no-deps -p pack-?",
        "cargo clippy --no-deps -p pack-[ab]",
        // Flags that name another folder, are not known, or lack their value.
        "cargo clippy --no-deps --manifest-path packs/pack-a/Cargo.toml",
        "cargo clippy --no-deps -p pack-a --target-dir=/tmp/other",
        "cargo clippy --fix -p pack-a",
        "cargo clippy --no-deps -p",
        "cargo clippy --no-deps pack-a",
        // Something else decides its arguments, its folder or its environment.
        "xargs cargo clippy --no-deps < flags",
        "env -i cargo clippy --no-deps -p pack-a",
        "CARGO_TARGET_DIR=/tmp/other cargo clippy --no-deps -p pack-a",
        "export CARGO_TARGET_DIR=/tmp/other; cargo clippy --no-deps -p pack-a",
        "export RUSTFLAGS=-g; cargo clippy --no-deps -p pack-a",
        "RUSTFLAGS=-g bash <<EOF\ncargo clippy --no-deps -p pack-a\nEOF",
        "cd packs/pack-a && cargo clippy --no-deps",
        "cargo -C packs/pack-a clippy --no-deps",
    ] {
        let (dir, key, clean) = clippy_run(command, &[]);
        assert_eq!((key, clean), (None, true), "{command}");
        let digits = dir.strip_prefix("/tmp/t-clippy/isolated-");
        assert!(
            digits.is_some_and(|digits| hex::is_lower_hex(digits, Some(16))),
            "{dir}"
        );
        assert!(dirs.insert(dir), "{command}");
    }
    // The run's environment is where the shell finds `$CRATE`.
    let of = |package| clippy_run("cargo clippy --no-deps -p $CRATE", &[("CRATE", package)]).0;
    assert_ne!(of("pack-a"), of("pack-b"));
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
