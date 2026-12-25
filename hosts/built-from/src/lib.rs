//! What the program `oneiron` of a tree is built from, told as one stamp.
//!
//! The program is given its stamp as it is built (`hosts/home/build.rs`) and tells it: `oneiron built-from`, and
//! `built_from` in the door's `status`. A proof that nobody told which program to start makes the stamp of the tree
//! under test when it runs, and starts no program that tells another (`proofs_host::program::program`).
//!
//! The stamp is of content: the SHA-256 over every file the program is built from, each by its path in the tree and
//! the digest of its bytes. No commit's name is in it and no file's time. What the program is not built from is not in
//! it either, so a changed test or note moves no stamp and builds nothing again. The files are therefore found as the
//! compiler finds them, by reading the sources:
//!
//! - the packages that the program's own leads to by a path, through any dependency but a dev-dependency, each with
//!   its manifest; and the workspace's manifest, lock and toolchain;
//! - from the `src/lib.rs` of each, and from the program's `src/main.rs`: every module, where its `#[path]` or its
//!   name puts it, but one that a `cfg` keeps out of the program on its system. What only a feature or a processor
//!   decides counts as in the program;
//! - what `include!`, `include_str!`, `include_bytes!` and `bindgen!` name;
//! - a package's `build.rs`, and each file that its words name below the package or below a folder they name.
//!
//! A name that leads to no file is an error and never a gap: the build stops, and a proof starts nothing.
//! `proofs/proofs-host/tests/a_proof_starts_the_trees_program_or_refuses.rs` holds the list against cargo's own.

use ring::digest::{Context, Digest, SHA256, digest};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The program's own package, and its root there beside the package's library.
const HOME: &str = "hosts/home";
const PROGRAM: &str = "src/main.rs";

/// What every package of the tree is built by.
const WORKSPACE: [&str; 3] = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"];

/// The files a tree's program is built from, each by its path in the tree, with the digest of its bytes.
pub struct Sources(BTreeMap<PathBuf, Digest>);

impl Sources {
    /// Reads the tree at `tree`, for a program of the system `os` (named as `std::env::consts::OS` names it).
    pub fn of(tree: &Path, os: &str) -> Result<Sources, String> {
        let reader = || Reader {
            tree,
            os,
            package: PathBuf::new(),
            found: BTreeMap::new(),
        };
        let mut whole = reader();
        for file in WORKSPACE {
            whole.read(Path::new(file))?;
        }
        // The packages are read side by side: a proof waits for all of them before it starts its program.
        let packages = packages(tree)?;
        let next = AtomicUsize::new(0);
        let work = || {
            let mut reader = reader();
            while let Some(package) = packages.get(next.fetch_add(1, Ordering::Relaxed)) {
                reader.package(package)?;
            }
            Ok(reader.found)
        };
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let found: Vec<Result<_, String>> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            let ends = workers.into_iter().map(|worker| worker.join());
            ends.map(|end| end.expect("a reader ends")).collect()
        });
        for found in found {
            whole.found.extend(found?);
        }
        Ok(Sources(whole.found))
    }

    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.0.keys().map(PathBuf::as_path)
    }

    /// The one stamp of them all, in hex.
    pub fn stamp(&self) -> String {
        let mut all = Context::new(&SHA256);
        for (file, digest) in &self.0 {
            all.update(file.as_os_str().as_encoded_bytes());
            all.update(&[0]);
            all.update(digest.as_ref());
        }
        let all = all.finish();
        all.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The folders of the packages the program is built from: its own, and each that one of them names by a path.
fn packages(tree: &Path) -> Result<Vec<PathBuf>, String> {
    let manifest = |package: &Path| {
        let file = package.join("Cargo.toml");
        std::fs::read_to_string(tree.join(&file))
            .map_err(|why| format!("{}: {why}", file.display()))
    };
    // Where a package says `workspace = true`, the root's manifest says where the dependency lies.
    let root = manifest(Path::new(""))?;
    let shared: BTreeMap<_, _> = dependencies(&root).into_iter().collect();
    let mut packages = vec![PathBuf::from(HOME)];
    let mut next = 0;
    while let Some(package) = packages.get(next).cloned() {
        for (name, path) in dependencies(&manifest(&package)?) {
            let named = match (path, shared.get(name)) {
                (Some(path), _) => lead(&package, path)?,
                (None, Some(Some(path))) => lead(Path::new(""), path)?,
                _ => continue,
            };
            if !packages.contains(&named) {
                packages.push(named);
            }
        }
        next += 1;
    }
    Ok(packages)
}

/// What a manifest's tables of dependencies name, but for the dev-dependencies: each name, with its path where the line
/// tells one. A table of one dependency (`[dependencies.core-gate]`) gives its name with each of its lines.
fn dependencies(manifest: &str) -> Vec<(&str, Option<&str>)> {
    let mut found = Vec::new();
    let mut table = None;
    for line in manifest.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[') {
            // `[dependencies]`, `[target.'cfg(unix)'.build-dependencies]`, `[workspace.dependencies]`.
            let head = head.split(']').next().unwrap_or(head);
            table = head
                .rsplit_once("dependencies")
                .filter(|(kind, _)| !kind.ends_with("dev-"))
                .map(|(_, one)| one.strip_prefix('.'));
        } else if let Some(one) = table
            && !line.starts_with('#')
        {
            let first = line.split([' ', '.', '=']).next().unwrap_or(line);
            let path = lex(line).windows(3).find_map(|three| match three {
                [Word("path"), Mark(b'='), Text(path)] => Some(*path),
                _ => None,
            });
            found.push((one.unwrap_or(first), path));
        }
    }
    found
}

/// Where `path` leads from `folder`, a folder of the tree.
fn lead(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let mut at = folder.to_path_buf();
    for part in Path::new(path).components() {
        let inside = match part {
            Component::Normal(name) => {
                at.push(name);
                true
            }
            Component::ParentDir => at.pop(),
            Component::CurDir => true,
            Component::RootDir | Component::Prefix(_) => false,
        };
        if !inside {
            return Err(format!(
                "{}: `{path}` leads out of the tree",
                folder.display()
            ));
        }
    }
    Ok(at)
}

/// A source to read: its file, the folder a `#[path]` in it is told from, and the folder its modules' names lie in.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Source {
    file: PathBuf,
    folder: PathBuf,
    modules: PathBuf,
}

impl Source {
    /// A crate's root, a `mod.rs` or a file told by its path: its modules lie beside it.
    fn at(file: PathBuf) -> Source {
        let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();
        Source {
            file,
            modules: folder.clone(),
            folder,
        }
    }
}

/// Reads one package after another, and keeps the digest of every file it read.
struct Reader<'a> {
    tree: &'a Path,
    os: &'a str,
    /// The folder of the package it reads now.
    package: PathBuf,
    found: BTreeMap<PathBuf, Digest>,
}

impl Reader<'_> {
    fn has(&self, file: &Path) -> bool {
        self.tree.join(file).is_file()
    }

    fn read(&mut self, file: &Path) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(self.tree.join(file));
        let bytes = bytes.map_err(|why| format!("{}: {why}", file.display()))?;
        self.found
            .insert(file.to_path_buf(), digest(&SHA256, &bytes));
        Ok(bytes)
    }

    fn source(&mut self, file: &Path) -> Result<String, String> {
        String::from_utf8(self.read(file)?).map_err(|why| format!("{}: {why}", file.display()))
    }

    /// Reads all that the program is built from in one package.
    fn package(&mut self, package: &Path) -> Result<(), String> {
        self.package = package.to_path_buf();
        self.read(&package.join("Cargo.toml"))?;
        self.whole_crate(package.join("src/lib.rs"))?;
        if package == Path::new(HOME) {
            self.whole_crate(package.join(PROGRAM))?;
        }
        let script = package.join("build.rs");
        if !self.has(&script) {
            return Ok(());
        }
        let mut words = BTreeSet::new();
        for file in self.whole_crate(script)? {
            let source = self.source(&file)?;
            words.extend(lex(&source).into_iter().filter_map(|token| match token {
                Text(word) => Some(word.to_string()),
                _ => None,
            }));
        }
        let named = |folder: &Path| -> Vec<PathBuf> {
            let named = words.iter().map(|word| lead(folder, word));
            named.filter_map(Result::ok).collect()
        };
        let mut folders = named(package);
        folders.retain(|folder| self.tree.join(folder).is_dir());
        folders.push(package.to_path_buf());
        for file in folders.iter().flat_map(|folder| named(folder)) {
            if self.has(&file) {
                self.read(&file)?;
            }
        }
        Ok(())
    }

    /// Reads a crate from its root on, each source its modules lead to and what they include. It gives the sources.
    fn whole_crate(&mut self, root: PathBuf) -> Result<Vec<PathBuf>, String> {
        let (mut todo, mut done) = (vec![Source::at(root)], BTreeSet::new());
        while let Some(at) = todo.pop() {
            if done.contains(&at) {
                continue;
            }
            let source = self.source(&at.file)?;
            self.follow(&lex(&source), &at, &mut todo)?;
            done.insert(at);
        }
        Ok(done.into_iter().map(|source| source.file).collect())
    }

    /// Reads what a stretch of a source includes, and puts the sources of its modules into `todo`.
    fn follow(
        &mut self,
        tokens: &[Token],
        at: &Source,
        todo: &mut Vec<Source>,
    ) -> Result<(), String> {
        let unclosed = || format!("{}: a bracket never closes", at.file.display());
        let beside = |file: &str| lead(at.file.parent().unwrap_or(Path::new("")), file);
        let (mut next, mut path, mut out) = (0, None, false);
        while next < tokens.len() {
            let rest = &tokens[next..];
            // An attribute: of what follows it, or (`#![..]`) of the whole stretch.
            if let [Mark(b'#'), Mark(b'['), ..] | [Mark(b'#'), Mark(b'!'), Mark(b'['), ..] = rest {
                let whole = rest[1] == Mark(b'!');
                let start = 1 + usize::from(whole);
                let end = start + group(&rest[start..]).ok_or_else(unclosed)?;
                match &rest[start + 1..end - 1] {
                    [Word("cfg"), Mark(_), when @ .., Mark(_)]
                        if self.holds(when) == Some(false) =>
                    {
                        if whole {
                            return Ok(());
                        }
                        out = true;
                    }
                    [Word("path"), Mark(b'='), Text(file)] => path = Some(*file),
                    told => self.follow(told, at, todo)?,
                }
                next += end;
                continue;
            }
            if out {
                next += kept_out(rest).ok_or_else(unclosed)?;
                (out, path) = (false, None);
                continue;
            }
            next += match rest {
                [Word("mod"), Word(name), Mark(b';'), ..] => {
                    let module = match path.take() {
                        Some(path) => Some(Source::at(lead(&at.folder, path)?)),
                        None => self.module(at, name),
                    };
                    let lost = || format!("{}: no file for `mod {name};`", at.file.display());
                    todo.push(module.ok_or_else(lost)?);
                    3
                }
                [Word("mod"), Word(name), Mark(b'{'), ..] => {
                    let block = group(&rest[2..]).ok_or_else(unclosed)?;
                    let folder = match path.take() {
                        Some(path) => lead(&at.folder, path)?,
                        None => at.modules.join(name),
                    };
                    let inside = Source {
                        file: at.file.clone(),
                        modules: folder.clone(),
                        folder,
                    };
                    self.follow(&rest[3..1 + block], &inside, todo)?;
                    2 + block
                }
                // Of a macro: the names it is given are words of the same source.
                [Word("mod"), Mark(b'$'), ..] => {
                    let words = tokens.iter().filter_map(|token| match token {
                        Word(word) => Some(*word),
                        _ => None,
                    });
                    let words: BTreeSet<_> = words.collect();
                    todo.extend(words.iter().filter_map(|word| self.module(at, word)));
                    2
                }
                [Word("include"), Mark(b'!'), Mark(_), Text(file), ..] => {
                    todo.push(Source::at(beside(file)?));
                    4
                }
                [
                    Word("include_str" | "include_bytes"),
                    Mark(b'!'),
                    Mark(_),
                    Text(file),
                    ..,
                ] => {
                    self.read(&beside(file)?)?;
                    4
                }
                // The interface of a component, `bindgen!({ path: "..", .. })`: told from the package.
                [Word("bindgen"), Mark(b'!'), rest @ ..] => {
                    let told = &rest[..group(rest).ok_or_else(unclosed)?];
                    for three in told.windows(3) {
                        if let [Word("path"), Mark(b':'), Text(file)] = three {
                            self.read(&lead(&self.package, file)?)?;
                        }
                    }
                    2 + told.len()
                }
                // `pub(crate) mod x;`: the `#[path]` above it still counts.
                [Word("pub"), rest @ ..] if rest.first() == Some(&Mark(b'(')) => {
                    1 + group(rest).ok_or_else(unclosed)?
                }
                [Word("pub") | Mark(_), ..] => 1,
                _ => {
                    path = None;
                    1
                }
            };
        }
        Ok(())
    }

    /// The source of `mod <name>;`, where the compiler looks for it.
    fn module(&self, at: &Source, name: &str) -> Option<Source> {
        let modules = at.modules.join(name);
        let file = modules.with_extension("rs");
        if self.has(&file) {
            let folder = at.modules.clone();
            return Some(Source {
                file,
                folder,
                modules,
            });
        }
        Some(Source::at(modules.join("mod.rs"))).filter(|source| self.has(&source.file))
    }

    /// Whether a `cfg` holds for the program: `None` where only a feature or a processor says.
    fn holds(&self, when: &[Token]) -> Option<bool> {
        match when {
            [Word("test")] => Some(false),
            [Word("unix")] => Some(self.os != "windows"),
            [Word("windows")] => Some(self.os == "windows"),
            [Word("target_os"), Mark(b'='), Text(os)] => Some(*os == self.os),
            [Word("target_vendor"), Mark(b'='), Text("apple")] => Some(self.os == "macos"),
            [Word("not"), Mark(_), one @ .., Mark(_)] => self.holds(one).map(|holds| !holds),
            [Word(how @ ("all" | "any")), Mark(_), all @ .., Mark(_)] => {
                // One that holds settles `any`, one that does not settles `all`.
                let settles = *how == "any";
                let (mut whole, mut next) = (Some(!settles), 0);
                while next < all.len() {
                    let mut end = next;
                    while end < all.len() && all[end] != Mark(b',') {
                        end += group(&all[end..])?;
                    }
                    match self.holds(&all[next..end]) {
                        Some(holds) if holds == settles => return Some(settles),
                        None => whole = None,
                        _ => {}
                    }
                    next = end + 1;
                }
                whole
            }
            _ => None,
        }
    }
}

/// How many tokens the first of `tokens` spans: itself, or the whole group whose bracket it opens. `None`: that bracket
/// never closes.
fn group(tokens: &[Token]) -> Option<usize> {
    let mut open = 0;
    let last = tokens.iter().position(|token| {
        match token {
            Mark(b'(' | b'[' | b'{') => open += 1,
            Mark(b')' | b']' | b'}') => open -= 1,
            _ => {}
        }
        open <= 0
    });
    last.map(|last| last + 1)
}

/// How many tokens the thing spans that a `cfg` keeps out: to the end of its block, or its `;` or comma, and never past
/// the bracket around it. Of an item that has a comma before its block, the block then counts as in the program.
fn kept_out(tokens: &[Token]) -> Option<usize> {
    let mut next = 0;
    while let Some(token) = tokens.get(next) {
        if matches!(token, Mark(b')' | b']' | b'}')) {
            break;
        }
        next += group(&tokens[next..])?;
        if matches!(token, Mark(b'{' | b';' | b',')) {
            break;
        }
    }
    Some(next)
}

/// What this reader sees of a source: words, texts as they are written between their quotes, and every other mark.
/// Comments, characters and the quote of a lifetime say nothing here.
#[derive(Clone, Copy, PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Text(&'a str),
    Mark(u8),
}
use Token::{Mark, Text, Word};

fn lex(source: &str) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_' || !byte.is_ascii();
    // Where the next `what` stands from `at` on, else the end.
    let find = |at: usize, what: char| {
        let found = source.get(at..).and_then(|rest| rest.find(what));
        found.map_or(bytes.len(), |found| at + found)
    };
    let text = |from: usize, to: usize| Text(source.get(from..to).unwrap_or(""));
    let mut tokens = Vec::with_capacity(bytes.len() / 4);
    let mut at = 0;
    while let Some(rest @ [first, ..]) = bytes.get(at..) {
        if first.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        let word = rest.iter().take_while(|byte| is_word(byte)).count();
        if word > 0 {
            let (word, start) = (&source[at..at + word], at + word);
            at = start;
            let hashes = bytes[at..].iter().take_while(|byte| **byte == b'#').count();
            let raw = matches!(word, "r" | "br" | "cr");
            if raw && bytes.get(at + hashes) == Some(&b'"') {
                let from = at + hashes + 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let length = source[from..].find(&close);
                let to = length.map_or(bytes.len(), |length| from + length);
                tokens.push(text(from, to));
                at = to + close.len();
            } else if raw && hashes == 1 {
                // `r#name`: the name is the next word.
                at += 1;
            } else {
                tokens.push(Word(word));
            }
            continue;
        }
        match rest {
            [b'/', b'/', ..] => at = find(at, '\n'),
            [b'/', b'*', ..] => {
                at += 2;
                let mut open = 1;
                while open > 0 && at < bytes.len() {
                    let (step, opens) = match &bytes[at..] {
                        [b'/', b'*', ..] => (2, 1),
                        [b'*', b'/', ..] => (2, -1),
                        _ => (1, 0),
                    };
                    at += step;
                    open += opens;
                }
            }
            [b'"', ..] => {
                let from = at + 1;
                at = from;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                tokens.push(text(from, at));
                at += 1;
            }
            [b'\'', b'\\', ..] => at = find(at + 3, '\'') + 1,
            [b'\'', ..] => {
                // A character has its own quote right after it; a lifetime has none.
                at += 1;
                let one = source[at..].chars().next().map_or(0, char::len_utf8);
                if bytes.get(at + one) == Some(&b'\'') {
                    at += one + 1;
                }
            }
            _ => {
                tokens.push(Mark(*first));
                at += 1;
            }
        }
    }
    tokens
}
