//! WHERE A RUN IS BUILT (row p0-pack-program-clippy-target-cache-and-mem-class-routing): the target folder a run
//! compiles into and the memory it needs, read from its command, its environment and its inputs before anything starts.
//! The step's key, the request to the host and that request's `placement` hold the same answer.
//!
//! THE LANE: `cargo clippy` in the folder that builds and tests share makes their crates compile again, so it gets one
//! of its own beside it. A seat's fence admits that folder only by its own name (`program.run.admit`).
//! THE SELECTION (row p0-pack-program-clippy-nodeps-selection-key-isolation): `cargo clippy --no-deps` compiles what
//! its packages stand on without linting it, and cargo keeps no note of that. Asked for one of those crates next, in
//! the same folder, it finds the crate fresh and passes without one lint. So each selection (`ClippySelection`) has a
//! folder of its own below the clippy folder. A command that makes several, or whose words do not say for certain what
//! it selects, gets one that no selection has, and its placement says that it must be empty at the start.
//! THE FORM OF ITS ANSWER (row p0-clippy-toml-and-message-format-cache-isolation) is a part of the selection: a fresh
//! crate's warnings are not made again but repeated, in the form of the run that made them and not in the one asked for.
//! THE MEMORY CLASS: a run that touches a heavy crate asks for [`HEAVY_RAM_GIB`] at its first try.
//!
//! Only the command's own words are read. What a script calls is not seen. A target folder the command itself names
//! (`--target-dir`, an assignment) stands, and its selection counts as uncertain. A `cargo clippy` that names no
//! package lints what the folder it starts in selects, and no key says which folder that was: asked from two folders
//! of one workspace, it needs two target folders.

use crate::body::out;
use core_pack_api::ContentHash;
use core_pack_api::base::hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TARGET_DIR: &str = "CARGO_TARGET_DIR";
/// Where `cargo clippy` compiles when its run names no target folder.
const CLIPPY_DIR: &str = "target-clippy";
/// The variables that change what clippy says of a crate.
const LINT_ENV: &[&str] = &[
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CLIPPY_ARGS",
    "CLIPPY_CONF_DIR",
];
/// The options of `cargo` before its subcommand whose value is the next word.
const VALUED_OPTIONS: &[&str] = &["--color", "--config", "--explain", "-C", "-Z"];
/// What may stand before `cargo`, beside assignments and numbers (`timeout -k 5 600`), and leaves its arguments, its
/// folder and its environment as they are. Another word there (`xargs`, `sudo`, the `-i` of `env`) may change them.
const BEFORE_CARGO: &[&str] = &[
    "!", "-k", "-n", "command", "do", "elif", "else", "env", "exec", "if", "nice", "nohup", "then",
    "time", "timeout", "until", "while", "{",
];
/// Stands among a command's words where the shell puts what another command prints.
const SUBSTITUTED: &str = "`";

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
    /// `cargo clippy`: a folder of its own for each selection.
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
            match clippy_lane(after) {
                Some(TargetCacheLane::Clippy) => return TargetCacheLane::Clippy,
                Some(blink) => lane = blink,
                None => {}
            }
        }
    }
    lane
}

/// The lane of a clippy that the words after a `cargo` call.
fn clippy_lane(after: &[String]) -> Option<TargetCacheLane> {
    let mut called = subcommands(after);
    match (called.next(), called.next()) {
        (Some("clippy"), _) => Some(TargetCacheLane::Clippy),
        (Some("blink"), Some("clippy")) => Some(TargetCacheLane::BlinkClippy),
        _ => None,
    }
}

/// Where among a command's words the `cargo` stands that calls clippy, by itself or through blink.
fn clippy_call(words: &[String]) -> Option<usize> {
    let calls =
        |at: &usize| program(&words[*at]) == "cargo" && clippy_lane(&words[at + 1..]).is_some();
    (0..words.len()).find(calls)
}

/// The environment a run starts with. A `cargo clippy` compiles into the folder of its selection
/// ([`PlacementPlan::clippy_selection_key`]), or into one that no selection has, below `<dir>-clippy` beside the target
/// folder `<dir>` it was asked with. Every other pair, and every other run's, is as it was asked.
pub fn isolate_clippy_target_env(command: &str, env: &[(String, String)]) -> Vec<(String, String)> {
    let mut isolated = env.to_vec();
    let Some(isolation) = ClippyCacheIsolation::of(command, env) else {
        return isolated;
    };
    let mut named = false;
    for (_, dir) in isolated.iter_mut().filter(|(name, _)| name == TARGET_DIR) {
        *dir = clippy_dir(dir, isolation.folder());
        named = true;
    }
    if !named {
        isolated.push((TARGET_DIR.into(), clippy_dir("", isolation.folder())));
    }
    isolated
}

/// `folder` below the clippy folder that `dir` is or has beside it; `dir` itself when it is that one already.
fn clippy_dir(dir: &str, folder: &str) -> String {
    let bare = dir.trim_end_matches('/');
    if bare.ends_with(&format!("/{folder}")) {
        bare.into()
    } else if bare.trim().is_empty() {
        format!("{CLIPPY_DIR}/{folder}")
    } else if bare.ends_with("-clippy") || bare.ends_with("/clippy") {
        format!("{bare}/{folder}")
    } else {
        format!("{bare}-clippy/{folder}")
    }
}

/// The folder below the clippy folder that a `cargo clippy` compiles into, by its name.
enum ClippyCacheIsolation {
    /// `s-<key>`: the folder of its [`ClippySelection`], which the runs of that selection share and keep warm.
    Shared(String),
    /// `isolated-<key>`: the command makes several selections, or one that its words do not say for certain. No
    /// selection has this folder, and what an earlier run left in it proves nothing.
    IsolatedClean(String),
}

impl ClippyCacheIsolation {
    /// None: the command is not in the clippy lane.
    fn of(command: &str, env: &[(String, String)]) -> Option<ClippyCacheIsolation> {
        if target_cache_lane(command) != TargetCacheLane::Clippy {
            return None;
        }
        if let Some(selection) = ClippySelection::of(command, env) {
            let key = key_of("clippy selection", &selection);
            return Some(Self::Shared(format!("s-{key}")));
        }
        // The whole environment beside the command, since a `$CRATE` is read from it. The target folder alone is left
        // out: this one goes below it.
        let words: Vec<&str> = command.split_whitespace().collect();
        let mut env: BTreeMap<&str, &str> = env
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        env.remove(TARGET_DIR);
        let key = key_of("clippy command", &(words, env));
        Some(Self::IsolatedClean(format!("isolated-{key}")))
    }

    fn folder(&self) -> &str {
        match self {
            Self::Shared(folder) | Self::IsolatedClean(folder) => folder,
        }
    }
}

/// Sixteen hex digits for a value. `kind` says what it is: two kinds of value with the same bytes have two keys.
fn key_of(kind: &str, value: &impl Serialize) -> String {
    hex::encode(&ContentHash::of(&out(&(kind, value))).0[..8])
}

/// What a `cargo clippy` lints and how: all that two runs must agree in to share a warmed folder. Each part is held as
/// cargo takes it, a set where order and repetition say nothing, so one selection in other words is the same value.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
struct ClippySelection {
    no_deps: bool,
    workspace: bool,
    packages: BTreeSet<String>,
    excludes: BTreeSet<String>,
    /// `--lib`, `--all-targets`, `--test=<name>`.
    targets: BTreeSet<String>,
    features: BTreeSet<String>,
    /// `--all-features`, `--no-default-features`, `--profile=<name>`, `--target=<triple>`.
    build: BTreeSet<String>,
    /// What `--message-format` names, each by itself; empty: the form cargo has when it is not asked for one.
    message_formats: BTreeSet<String>,
    /// What stands after `--`, in its order: of two levels of one lint the later wins.
    lint_args: Vec<String>,
    /// [`LINT_ENV`] as the run was asked with it, and over it whatever is assigned before the `cargo`.
    lint_env: BTreeMap<String, String>,
}

impl ClippySelection {
    /// What every clippy call of a command selects. None: one of them does not say it for certain, or two differ.
    fn of(command: &str, env: &[(String, String)]) -> Option<ClippySelection> {
        // The text of a here-document reads like commands, and no word says which of them run, nor under what.
        if command.contains("<<") {
            return None;
        }
        let commands = segments(command);
        let (calls, others): (Vec<_>, Vec<_>) = commands
            .iter()
            .partition(|words| clippy_call(words).is_some());
        // The words before a shell are read with each command of its line.
        let others = others
            .into_iter()
            .filter(|words| shell_line(words).is_none());
        let left: Vec<&str> = others.flat_map(|words| leaves(words)).collect();
        let sets = |word: &&str| {
            let mut names = LINT_ENV.iter().chain([&TARGET_DIR]);
            names.any(|name| word.starts_with(name))
        };
        if left.iter().any(sets) {
            return None;
        }
        let moves = left
            .iter()
            .any(|word| matches!(*word, "cd" | "pushd" | "popd"));
        let mut selections = calls.into_iter().map(|words| Self::read(words, moves, env));
        let first = selections.next()??;
        let all_the_same = selections.all(|next| next.as_ref() == Some(&first));
        all_the_same.then_some(first)
    }

    /// What one clippy call selects; `moves`: its command goes to another folder. None when a word of it is not known,
    /// or is one that the shell replaces.
    fn read(words: &[String], moves: bool, env: &[(String, String)]) -> Option<ClippySelection> {
        if words
            .iter()
            .any(|word| word.contains(['$', '`', '*', '?', '[']))
        {
            return None;
        }
        let cargo = clippy_call(words)?;
        let (before, after) = (&words[..cargo], &words[cargo + 1..]);
        // Of its own options cargo hands clippy none, but it goes to the folder of a `-C` first.
        let clippy = after.iter().position(|word| word == "clippy")?;
        let moves = moves || after[..clippy].iter().any(|word| word.starts_with("-C"));
        let mut read = ClippySelection {
            lint_env: lint_env(before, env)?,
            ..ClippySelection::default()
        };
        let mut args = after[clippy + 1..].iter().map(String::as_str);
        while let Some(word) = args.next() {
            if word == "--" {
                read.lint_args = args.by_ref().map(str::to_owned).collect();
            } else if !read.switch(word) {
                let (flag, given) = flag_and_value(word);
                let value = given.or_else(|| args.next())?;
                if value.starts_with('-') || !read.option(flag, value) {
                    return None;
                }
            }
        }
        // With no package named, the folder it is in chooses one.
        let named = read.workspace || !read.packages.is_empty();
        (named || !moves).then_some(read)
    }

    /// Reads a flag that has no value; false: it is none that is known.
    fn switch(&mut self, flag: &str) -> bool {
        match flag {
            "--no-deps" => self.no_deps = true,
            "--workspace" | "--all" => self.workspace = true,
            "--lib" | "--bins" | "--examples" | "--tests" | "--benches" | "--all-targets" => {
                self.targets.insert(flag.into());
            }
            "--all-features" | "--no-default-features" => {
                self.build.insert(flag.into());
            }
            "--release" | "-r" => {
                self.build.insert("--profile=release".into());
            }
            // These change neither what is linted nor how.
            "--frozen" | "--keep-going" | "--locked" | "--offline" | "--quiet" | "--verbose"
            | "-q" | "-v" | "-vv" => {}
            _ => return false,
        }
        true
    }

    /// Reads a flag with its value; false: it is none that is known.
    fn option(&mut self, flag: &str, value: &str) -> bool {
        match flag {
            "--package" | "-p" => {
                self.packages.insert(value.into());
            }
            "--exclude" => {
                self.excludes.insert(value.into());
            }
            "--bin" | "--example" | "--test" | "--bench" => {
                self.targets.insert(format!("{flag}={value}"));
            }
            "--features" | "-F" => {
                let names = value.split(|c: char| c == ',' || c.is_whitespace());
                let names = names.filter(|name| !name.is_empty());
                self.features.extend(names.map(str::to_owned));
            }
            "--profile" | "--target" => {
                self.build.insert(format!("{flag}={value}"));
            }
            "--message-format" => {
                let names = value.split(',').map(str::trim);
                let names: Vec<&str> = names.filter(|name| !name.is_empty()).collect();
                if names.is_empty() {
                    return false;
                }
                let names = names.into_iter().map(str::to_owned);
                self.message_formats.extend(names);
            }
            // These change neither what is linted nor how.
            "--color" | "--jobs" | "-j" => {}
            _ => return false,
        }
        true
    }
}

/// A flag and the value written in one word with it (`--package=a`, `-pa`), when there is one.
fn flag_and_value(word: &str) -> (&str, Option<&str>) {
    let mut short = ["-F", "-j", "-p"].into_iter();
    match short.find(|flag| word.len() > flag.len() && word.starts_with(flag)) {
        Some(flag) => {
            let value = &word[flag.len()..];
            (flag, Some(value.strip_prefix('=').unwrap_or(value)))
        }
        None => match word.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (word, None),
        },
    }
}

/// The variables a clippy call lints with, from the words before its `cargo` and the environment its run is asked
/// with. None when one of those words names the target folder or may do more than assign.
fn lint_env(before: &[String], env: &[(String, String)]) -> Option<BTreeMap<String, String>> {
    let asked = env
        .iter()
        .filter(|(name, _)| LINT_ENV.contains(&name.as_str()));
    let mut lint: BTreeMap<String, String> = asked.cloned().collect();
    for word in before {
        let is_number = word.starts_with(|c: char| c.is_ascii_digit());
        match assignment(word) {
            Some((name, value)) if !name.starts_with(TARGET_DIR) => {
                lint.insert(name.into(), value.into());
            }
            None if is_number || BEFORE_CARGO.contains(&word.as_str()) => {}
            _ => return None,
        }
    }
    Some(lint)
}

/// The variable a word assigns, and its value.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let is_name = |name: &str| name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic());
    word.split_once('=').filter(|(name, _)| is_name(name))
}

/// The words of a command that may hold for those after it: all but what is assigned right before a program, which
/// holds for that program alone.
fn leaves(words: &[String]) -> impl Iterator<Item = &str> {
    let program = words.iter().position(|word| assignment(word).is_none());
    words[program.unwrap_or(0)..].iter().map(String::as_str)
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
    /// The name of the folder its `cargo clippy` compiles into, when every one in the command makes the same selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clippy_selection_key: Option<String>,
    /// What its `cargo clippy` selects is not certain, or it makes several selections: the target folder it is given
    /// must be empty at the start and no other run's, or it may pass over crates that were compiled and not linted.
    #[serde(default)]
    pub clippy_clean_target_required: bool,
}

/// [`plan_placement_with_env`] of a run that is asked with no environment.
pub fn plan_placement(command: &str, input_paths: &[&str]) -> PlacementPlan {
    plan_placement_with_env(command, input_paths, &[])
}

/// The placement of a run, from its command, the paths it names as its inputs (none: no step of the build cache) and
/// the environment it is asked with.
pub fn plan_placement_with_env(
    command: &str,
    input_paths: &[&str],
    env: &[(String, String)],
) -> PlacementPlan {
    let commands = segments(command);
    let folders = input_paths.iter().filter_map(|path| heavy_folder(path));
    let selected = commands.iter().flat_map(|words| heavy_selected(words));
    let matched: BTreeSet<&str> = folders.chain(selected).collect();
    let memory_class = if matched.is_empty() {
        MemoryClass::Standard
    } else {
        MemoryClass::Heavy
    };
    let (clippy_selection_key, clippy_clean_target_required) =
        match ClippyCacheIsolation::of(command, env) {
            Some(ClippyCacheIsolation::Shared(key)) => (Some(key), false),
            Some(ClippyCacheIsolation::IsolatedClean(_)) => (None, true),
            None => (None, false),
        };
    PlacementPlan {
        min_ram_gib: memory_class.min_ram_gib(),
        memory_class,
        target_cache_lane: target_cache_lane(command).as_str().into(),
        matched_heavy: matched.into_iter().map(str::to_owned).collect(),
        clippy_selection_key,
        clippy_clean_target_required,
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

/// The commands of a shell line, each as its words: no quotes, no comments and no redirections. What `echo` and
/// `printf` only print is left out; the line that a shell among them is given (`bash -lc '...'`) is read too, each of
/// its commands behind the words before that shell, which hold for it as well.
fn segments(line: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut redirects = false;
    let mut substitutes = false;
    let mut chars = line.chars().peekable();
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
            (None, ' ' | '\t') => end_word(&mut words, &mut word, &mut redirects),
            (None, '<' | '>') => {
                // The number right before it (`2>&1`) is the redirection's too.
                word = word.filter(|word| !word.bytes().all(|b| b.is_ascii_digit()));
                end_word(&mut words, &mut word, &mut redirects);
                while chars
                    .next_if(|c| matches!(c, '<' | '>' | '&' | '|'))
                    .is_some()
                {}
                redirects = true;
            }
            (None, '&') if chars.peek() == Some(&'>') => {
                end_word(&mut words, &mut word, &mut redirects);
            }
            (None, ';' | '&' | '|' | '(' | ')' | '`' | '\n') => {
                end_word(&mut words, &mut word, &mut redirects);
                substitutes ^= c == '`';
                // A redirection with no word behind it is a `<(...)`.
                if std::mem::take(&mut redirects) || (c == '`' && substitutes) {
                    words.push(SUBSTITUTED.into());
                }
                commands.push(std::mem::take(&mut words));
            }
            (None, '#') if word.is_none() => {
                chars.find(|c| *c == '\n');
                commands.push(std::mem::take(&mut words));
            }
            _ => word.get_or_insert_default().push(c),
        }
    }
    end_word(&mut words, &mut word, &mut redirects);
    commands.push(words);
    commands.retain(|words| {
        let first = words.first();
        first.is_some_and(|first| !matches!(first.as_str(), "echo" | "printf"))
    });
    let given = commands.iter().filter_map(|words| shell_line(words));
    let inner = given.flat_map(|(before, line)| {
        let behind = move |words: Vec<String>| [before, words.as_slice()].concat();
        segments(line).into_iter().map(behind)
    });
    let inner: Vec<_> = inner.collect();
    commands.extend(inner);
    commands
}

/// Ends the word that is read. The one behind a redirection is where that goes, and no word of the command.
fn end_word(words: &mut Vec<String>, word: &mut Option<String>, redirects: &mut bool) {
    if let Some(word) = word.take()
        && !std::mem::take(redirects)
    {
        words.push(word);
    }
}

/// The words before a shell and the line it is given to run (`bash -lc '...'`), when a command starts one.
fn shell_line(words: &[String]) -> Option<(&[String], &str)> {
    let is_shell = |word: &String| matches!(program(word), "sh" | "bash" | "dash" | "zsh");
    let takes_line = |word: &str| {
        let short = word.strip_prefix('-').filter(|rest| !rest.starts_with('-'));
        short.is_some_and(|flags| flags.contains('c'))
    };
    let shell = words.iter().position(is_shell)?;
    let mut from_flag = words[shell..].iter().skip_while(|word| !takes_line(word));
    Some((&words[..shell], from_flag.nth(1)?.as_str()))
}
