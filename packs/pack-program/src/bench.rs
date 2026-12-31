//! WHERE A RUN IS BUILT (row p0-pack-program-clippy-target-cache-and-mem-class-routing): the target folder a run
//! compiles into and the memory it needs, read from its command and its inputs before anything starts. The step's key,
//! the request to the host and that request's `placement` hold the same answer.
//!
//! THE LANE: `cargo clippy` in the folder that builds and tests share makes their crates compile again, so it gets one
//! of its own beside it. A seat's fence admits that folder only by its own name (`program.run.admit`).
//! THE MEMORY CLASS: a run that touches a heavy crate asks for [`HEAVY_RAM_GIB`] at its first try.
//!
//! Only the command's own words are read: what a script calls is not seen, and a target folder the command itself names
//! (`--target-dir`, an assignment) stands.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const TARGET_DIR: &str = "CARGO_TARGET_DIR";
/// Where `cargo clippy` compiles when its run names no target folder.
const CLIPPY_DIR: &str = "target-clippy";
/// The options of `cargo` before its subcommand whose value is the next word.
const VALUED_OPTIONS: &[&str] = &["--color", "--config", "--explain", "-C", "-Z"];

pub const STANDARD_RAM_GIB: u32 = 12;
pub const HEAVY_RAM_GIB: u32 = 24;
/// The crates whose build does not fit in [`STANDARD_RAM_GIB`], and their folders in the worktree.
pub const HEAVY_CRATES: &[&str] = &["host-node", "host-home", "core-pack", "core-pack-api"];
pub const HEAVY_PATH_PREFIXES: &[&str] = &[
    "hosts/node/",
    "hosts/home/",
    "core/core-pack/",
    "core/core-pack-api/",
];

/// The target cache a command compiles into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetCacheLane {
    /// The folder the run names, shared by builds, tests and whatever else runs no clippy.
    Default,
    /// `cargo clippy`: a folder of its own.
    Clippy,
    /// `cargo blink clippy`: the folder the run names, in a lane that blink keeps.
    BlinkClippy,
}

impl TargetCacheLane {
    pub const fn as_str(self) -> &'static str {
        match self {
            TargetCacheLane::Default => "default",
            TargetCacheLane::Clippy => "clippy",
            TargetCacheLane::BlinkClippy => "blink-clippy",
        }
    }
}

/// The lane of a whole command line. One `cargo clippy` in it decides for all of it: a run has one environment, and
/// it is the shared folder that is kept clean.
pub fn target_cache_lane(command: &str) -> TargetCacheLane {
    let mut lane = TargetCacheLane::Default;
    for words in segments(command) {
        for after in words.split(|word| program(word) == "cargo").skip(1) {
            let mut called = subcommands(after);
            match (called.next(), called.next()) {
                (Some("clippy"), _) => return TargetCacheLane::Clippy,
                (Some("blink"), Some("clippy")) => lane = TargetCacheLane::BlinkClippy,
                _ => {}
            }
        }
    }
    lane
}

/// The environment a run starts with. A `cargo clippy` is given `<dir>-clippy` beside the target folder `<dir>` it was
/// asked with, unless that is a clippy folder already; every other pair, and every other run's, is as it was asked.
pub fn isolate_clippy_target_env(command: &str, env: &[(String, String)]) -> Vec<(String, String)> {
    let mut env = env.to_vec();
    if target_cache_lane(command) != TargetCacheLane::Clippy {
        return env;
    }
    let mut named = false;
    for (_, dir) in env.iter_mut().filter(|(name, _)| name == TARGET_DIR) {
        *dir = clippy_dir(dir);
        named = true;
    }
    if !named {
        env.push((TARGET_DIR.into(), CLIPPY_DIR.into()));
    }
    env
}

fn clippy_dir(dir: &str) -> String {
    let bare = dir.trim_end_matches('/');
    if bare.trim().is_empty() {
        CLIPPY_DIR.into()
    } else if bare.ends_with("-clippy") || bare.ends_with("/clippy") {
        dir.into()
    } else {
        format!("{bare}-clippy")
    }
}

/// How much memory a run needs of the machine it is placed on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryClass {
    Standard,
    Heavy,
}

impl MemoryClass {
    /// The word it is written as, in a step's key and in JSON.
    pub const fn as_str(&self) -> &'static str {
        match self {
            MemoryClass::Standard => "standard",
            MemoryClass::Heavy => "heavy",
        }
    }

    pub const fn min_ram_gib(&self) -> u32 {
        match self {
            MemoryClass::Standard => STANDARD_RAM_GIB,
            MemoryClass::Heavy => HEAVY_RAM_GIB,
        }
    }
}

/// What a run asks of the machine it is placed on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementPlan {
    pub memory_class: MemoryClass,
    pub min_ram_gib: u32,
    /// The word of its [`TargetCacheLane`].
    pub target_cache_lane: String,
    /// What made it heavy, sorted, each once: names of [`HEAVY_CRATES`], prefixes of [`HEAVY_PATH_PREFIXES`], and
    /// `workspace`.
    pub matched_heavy: Vec<String>,
}

/// The placement of a run, from its command and the paths it names as its inputs (none: no step of the build cache).
pub fn plan_placement(command: &str, input_paths: &[&str]) -> PlacementPlan {
    let commands = segments(command);
    let folders = input_paths.iter().filter_map(|path| heavy_folder(path));
    let selected = commands.iter().flat_map(|words| heavy_selected(words));
    let matched: BTreeSet<&str> = folders.chain(selected).collect();
    let memory_class = if matched.is_empty() {
        MemoryClass::Standard
    } else {
        MemoryClass::Heavy
    };
    PlacementPlan {
        min_ram_gib: memory_class.min_ram_gib(),
        memory_class,
        target_cache_lane: target_cache_lane(command).as_str().into(),
        matched_heavy: matched.into_iter().map(str::to_owned).collect(),
    }
}

/// The heavy folder a path of the worktree is, or lies in.
fn heavy_folder(path: &str) -> Option<&'static str> {
    let path = path.trim_start_matches("./");
    let mut folders = HEAVY_PATH_PREFIXES.iter().copied();
    folders.find(|folder| path.starts_with(*folder) || path == folder.trim_end_matches('/'))
}

/// What a command's package flags select that is heavy.
fn heavy_selected(words: &[String]) -> impl Iterator<Item = &'static str> {
    words.iter().enumerate().filter_map(move |(at, word)| {
        let package = match word.as_str() {
            "--workspace" => return Some("workspace"),
            "-p" | "--package" => words.get(at + 1)?.as_str(),
            word => word
                .strip_prefix("--package=")
                .or_else(|| word.strip_prefix("-p"))?,
        };
        HEAVY_CRATES.iter().copied().find(|name| *name == package)
    })
}

/// The words after `cargo` that are neither its options nor their values: its subcommand first.
fn subcommands(words: &[String]) -> impl Iterator<Item = &str> {
    let mut valued = false;
    words.iter().map(String::as_str).filter(move |word| {
        let is_value = std::mem::replace(&mut valued, VALUED_OPTIONS.contains(word));
        !is_value && !word.starts_with(['-', '+'])
    })
}

/// The name of the program a word starts, without its folder.
fn program(word: &str) -> &str {
    word.rsplit_once('/').map_or(word, |(_, name)| name)
}

/// The commands of a shell line, each as its words: no quotes and no comments. What `echo` and `printf` only print is
/// left out; the line that a shell among them is given (`bash -lc '...'`) is read too.
fn segments(line: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (None | Some('"'), '\\') => {
                // A backslash before a line's end joins the two lines and is in no word.
                if let Some(c) = chars.next().filter(|c| *c != '\n') {
                    word.get_or_insert_default().push(c);
                }
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, ' ' | '\t' | '<' | '>') => words.extend(word.take()),
            (None, ';' | '&' | '|' | '(' | ')' | '`' | '\n') => {
                words.extend(word.take());
                commands.push(std::mem::take(&mut words));
            }
            (None, '#') if word.is_none() => {
                chars.find(|c| *c == '\n');
                commands.push(std::mem::take(&mut words));
            }
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    commands.push(words);
    commands.retain(|words| {
        let first = words.first().map(String::as_str);
        !matches!(first, Some("echo" | "printf"))
    });
    let given = commands.iter().filter_map(|words| shell_line(words));
    let inner: Vec<_> = given.flat_map(segments).collect();
    commands.extend(inner);
    commands
}

/// The line a shell is given to run (`bash -lc '...'`), when a command starts one.
fn shell_line(words: &[String]) -> Option<&str> {
    let is_shell = |word: &str| matches!(program(word), "sh" | "bash" | "dash" | "zsh");
    let takes_line = |word: &str| {
        let short = word.strip_prefix('-').filter(|rest| !rest.starts_with('-'));
        short.is_some_and(|flags| flags.contains('c'))
    };
    let from_shell = words.iter().skip_while(|word| !is_shell(word));
    let mut from_flag = from_shell.skip_while(|word| !takes_line(word));
    from_flag.nth(1).map(String::as_str)
}
