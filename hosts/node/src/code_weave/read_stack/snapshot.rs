//! L0: a pinned tree, read without a checkout.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use core_base::fingerprint::file_hash;
use serde::{Deserialize, Serialize};

use crate::code_weave::weave::{
    CodeWeave, Entry, FrontierId, Live, Provenance, WeaveError, Woven, check_path, line_runs,
};

/// The name of a tree: BLAKE3 over its manifest of `(path, mode, content hash)` in the order of the paths, each path
/// after its length. One tree has one name, whoever made it and however it came about.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ForkHash(pub [u8; 32]);

impl ForkHash {
    pub fn of<'a>(manifest: impl IntoIterator<Item = (&'a str, u32, [u8; 32])>) -> ForkHash {
        let sorted: BTreeMap<&str, (u32, [u8; 32])> = manifest
            .into_iter()
            .map(|(path, mode, hash)| (path, (mode, hash)))
            .collect();
        let mut said = Vec::new();
        for (path, (mode, hash)) in sorted {
            said.extend_from_slice(&(path.len() as u64).to_le_bytes());
            said.extend_from_slice(path.as_bytes());
            said.extend_from_slice(&mode.to_le_bytes());
            said.extend_from_slice(&hash);
        }
        ForkHash(file_hash(&said))
    }

    pub fn of_entries(entries: &BTreeMap<String, Entry>) -> ForkHash {
        ForkHash::of(
            entries
                .iter()
                .map(|(path, entry)| (path.as_str(), entry.mode(), entry.hash())),
        )
    }
}

impl fmt::Debug for ForkHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&core_base::hex::encode(&self.0))
    }
}

/// A file written over the snapshot and not saved.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Dirty {
    mode: u32,
    bytes: Vec<u8>,
}

/// One pinned tree and the unsaved writes of one reader over it. The snapshot is borrowed for reading alone: no verb
/// here and no write into the overlay changes a row.
pub struct GraphFs<'a> {
    weave: &'a CodeWeave,
    frontier: FrontierId,
    fork: ForkHash,
    entries: BTreeMap<String, Entry>,
    overlay: BTreeMap<String, Option<Dirty>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stat {
    File {
        mode: u32,
        len: u64,
        hash: [u8; 32],
        dirty: bool,
    },
    /// A folder, and how many files stand under it.
    Folder { files: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Named {
    pub name: String,
    pub folder: bool,
}

/// Some lines of a file, with what the reader needs to ask for the next ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    /// The lines read, from 1, both ends in; `from > to` when the file has none there.
    pub from: usize,
    pub to: usize,
    pub total: usize,
    pub text: String,
}

/// What `grep` looks for: a text, as it stands.
#[derive(Clone, Debug, Default)]
pub struct Grep {
    pub text: String,
    pub any_case: bool,
    pub whole_word: bool,
    /// Only files whose path matches.
    pub glob: Option<String>,
    /// At most this many; 0: every one.
    pub most: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    /// From 1.
    pub line: usize,
    /// The byte of the line the text starts at.
    pub column: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hits {
    pub hits: Vec<Hit>,
    /// There were more than `most`.
    pub cut: bool,
}

/// One commit in which a file changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    pub frontier: FrontierId,
    /// The path the file had in it.
    pub path: String,
    pub message: String,
    pub by: Provenance,
}

/// A run of changed lines: `base` lines of the older text gave way to `new` lines of the newer one. Lines from 0, the
/// end out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub base: (usize, usize),
    pub new: (usize, usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    Added,
    Removed,
    /// `moved_from`: the same document stood at another path. `hunks`: `None` when a side is no text.
    Changed {
        moved_from: Option<String>,
        mode: Option<(u32, u32)>,
        hunks: Option<Vec<Hunk>>,
    },
}

impl<'a> GraphFs<'a> {
    /// The tree of a frontier.
    pub fn of_frontier(weave: &'a CodeWeave, frontier: FrontierId) -> Woven<GraphFs<'a>> {
        let entries = weave.frontier(frontier)?.entries;
        Ok(GraphFs {
            weave,
            frontier,
            fork: ForkHash::of_entries(&entries),
            entries,
            overlay: BTreeMap::new(),
        })
    }

    /// The tree with this name, as the first frontier that held it.
    pub fn pinned(weave: &'a CodeWeave, fork: ForkHash) -> Woven<GraphFs<'a>> {
        let frontier = weave
            .frontier_with(fork)
            .ok_or(WeaveError::NoSuchFork(fork))?;
        GraphFs::of_frontier(weave, frontier)
    }

    /// The name of the snapshot, whatever is written over it.
    pub fn fork_hash(&self) -> ForkHash {
        self.fork
    }

    pub fn frontier(&self) -> FrontierId {
        self.frontier
    }

    /// The name of the tree as this reader sees it, its unsaved writes among it.
    pub fn dirty_hash(&self) -> ForkHash {
        let seen = self.paths().into_iter().filter_map(|path| {
            let (mode, hash) = self.named(path)?;
            Some((path, mode, hash))
        });
        ForkHash::of(seen)
    }

    // The overlay.

    /// Writes a file over the snapshot, for this reader alone.
    pub fn overlay_write(&mut self, path: &str, mode: u32, bytes: &[u8]) -> Woven<()> {
        check_path(path)?;
        let above = path
            .match_indices('/')
            .map(|(at, _)| &path[..at])
            .find(|folder| self.named(folder).is_some());
        if let Some(clash) = above.or_else(|| (!self.under(path).is_empty()).then_some(path)) {
            return Err(WeaveError::PathTaken(clash.to_owned()));
        }
        self.overlay.insert(
            path.to_owned(),
            Some(Dirty {
                mode,
                bytes: bytes.to_vec(),
            }),
        );
        Ok(())
    }

    pub fn overlay_remove(&mut self, path: &str) -> Woven<()> {
        self.named(path)
            .ok_or_else(|| WeaveError::NoSuchPath(path.to_owned()))?;
        self.overlay.insert(path.to_owned(), None);
        Ok(())
    }

    /// Forgets every unsaved write.
    pub fn overlay_clear(&mut self) {
        self.overlay.clear();
    }

    fn named(&self, path: &str) -> Option<(u32, [u8; 32])> {
        match self.overlay.get(path) {
            Some(dirty) => dirty
                .as_ref()
                .map(|dirty| (dirty.mode, file_hash(&dirty.bytes))),
            None => self
                .entries
                .get(path)
                .map(|entry| (entry.mode(), entry.hash())),
        }
    }

    /// Every path that stands, in order.
    pub fn paths(&self) -> BTreeSet<&str> {
        let gone = |path: &str| matches!(self.overlay.get(path), Some(None));
        let written = self
            .overlay
            .iter()
            .filter(|(_, dirty)| dirty.is_some())
            .map(|(path, _)| path.as_str());
        self.entries
            .keys()
            .map(String::as_str)
            .filter(|path| !gone(path))
            .chain(written)
            .collect()
    }

    /// The content hash of a file, without reading it.
    pub fn content_hash(&self, path: &str) -> Option<[u8; 32]> {
        self.named(path).map(|(_, hash)| hash)
    }

    fn under(&self, folder: &str) -> Vec<&str> {
        self.paths()
            .into_iter()
            .filter(|path| inside(folder, path).is_some())
            .collect()
    }

    // The nine verbs.

    pub fn stat(&self, path: &str) -> Woven<Stat> {
        if let Some(Some(dirty)) = self.overlay.get(path) {
            return Ok(Stat::File {
                mode: dirty.mode,
                len: dirty.bytes.len() as u64,
                hash: file_hash(&dirty.bytes),
                dirty: true,
            });
        }
        if let (None, Some(entry)) = (self.overlay.get(path), self.entries.get(path)) {
            let (Entry::Document { len, .. } | Entry::Bytes { len, .. }) = entry;
            return Ok(Stat::File {
                mode: entry.mode(),
                len: *len,
                hash: entry.hash(),
                dirty: false,
            });
        }
        match self.under(path).len() {
            0 if !path.is_empty() => Err(WeaveError::NoSuchPath(path.to_owned())),
            files => Ok(Stat::Folder { files }),
        }
    }

    /// What stands directly in a folder; `""` is the root.
    pub fn list_dir(&self, folder: &str) -> Woven<Vec<Named>> {
        if let Stat::File { .. } = self.stat(folder)? {
            return Err(WeaveError::NoSuchPath(format!("{folder}/")));
        }
        let names = self.under(folder).into_iter().filter_map(|path| {
            let rest = inside(folder, path)?;
            Some(match rest.split_once('/') {
                Some((name, _)) => Named {
                    name: name.to_owned(),
                    folder: true,
                },
                None => Named {
                    name: rest.to_owned(),
                    folder: false,
                },
            })
        });
        Ok(names.collect::<BTreeSet<Named>>().into_iter().collect())
    }

    pub fn read_file(&self, path: &str) -> Woven<Vec<u8>> {
        match (self.overlay.get(path), self.entries.get(path)) {
            (Some(Some(dirty)), _) => Ok(dirty.bytes.clone()),
            (None, Some(entry)) => self.weave.bytes_of(entry),
            _ => Err(WeaveError::NoSuchPath(path.to_owned())),
        }
    }

    /// Lines `from..=to` of a text, from 1, each with the line end it has.
    pub fn read_range(&self, path: &str, from: usize, to: usize) -> Woven<Lines> {
        let text = self.text(path)?.ok_or_else(|| WeaveError::Unsupported {
            path: path.to_owned(),
            why: "no text: its lines cannot be counted",
        })?;
        let total = text.split_inclusive('\n').count();
        let (from, to) = (from.max(1), to.min(total));
        let text = text
            .split_inclusive('\n')
            .skip(from - 1)
            .take((to + 1).saturating_sub(from))
            .collect();
        Ok(Lines {
            from,
            to,
            total,
            text,
        })
    }

    /// Every path a glob matches: `*` within a name, `**` across folders, `?` one character, `{a,b}` either.
    pub fn find_glob(&self, glob: &str) -> Vec<String> {
        let globs = spread(glob);
        self.paths()
            .into_iter()
            .filter(|path| globs.iter().any(|glob| matches(glob, path)))
            .map(str::to_owned)
            .collect()
    }

    /// Every place a text stands, in the order of paths and lines. A file that is no text is passed over.
    pub fn grep(&self, query: &Grep) -> Woven<Hits> {
        let mut found = Hits::default();
        if query.text.is_empty() {
            return Ok(found);
        }
        let folded = |text: &str| {
            if query.any_case {
                text.to_ascii_lowercase()
            } else {
                text.to_owned()
            }
        };
        let (wanted, globs) = (folded(&query.text), query.glob.as_deref().map(spread));
        for path in self.paths() {
            if globs
                .as_ref()
                .is_some_and(|globs| !globs.iter().any(|glob| matches(glob, path)))
            {
                continue;
            }
            let Some(text) = self.text(path)? else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                let seen = folded(line);
                let apart =
                    |at: usize| !query.whole_word || stands_apart(&seen, at, at + wanted.len());
                let Some((column, _)) = seen.match_indices(&wanted).find(|(at, _)| apart(*at))
                else {
                    continue;
                };
                if query.most != 0 && found.hits.len() == query.most {
                    found.cut = true;
                    return Ok(found);
                }
                found.hits.push(Hit {
                    path: path.to_owned(),
                    line: number + 1,
                    column,
                    text: line.to_owned(),
                });
            }
        }
        Ok(found)
    }

    /// The folders and files under a folder down to `depth` levels, a folder before what it holds.
    pub fn tree(&self, folder: &str, depth: usize) -> Woven<Vec<Named>> {
        let mut found = Vec::new();
        let mut waits = vec![(folder.to_owned(), depth)];
        while let Some((at, left)) = waits.pop() {
            if at != folder {
                found.push(Named {
                    name: at.clone(),
                    folder: matches!(self.stat(&at)?, Stat::Folder { .. }),
                });
            }
            if left == 0 || (at != folder && !found[found.len() - 1].folder) {
                continue;
            }
            for entry in self.list_dir(&at)?.into_iter().rev() {
                let path = if at.is_empty() {
                    entry.name
                } else {
                    format!("{at}/{}", entry.name)
                };
                waits.push((path, left - 1));
            }
        }
        Ok(found)
    }

    /// The commits in which the file changed, newest first, across every rename of its document. An unsaved write is
    /// no commit and has no row here.
    pub fn file_history(&self, path: &str) -> Woven<Vec<Past>> {
        if !self.entries.contains_key(path) {
            return Err(WeaveError::NoSuchPath(path.to_owned()));
        }
        let past = self.weave.history(self.frontier, path)?;
        Ok(past
            .into_iter()
            .map(|(path, frontier)| Past {
                frontier: frontier.id,
                path,
                message: frontier.message,
                by: frontier.by,
            })
            .collect())
    }

    /// What the other tree holds otherwise than this one. A file is the same file where its document is, so a rename
    /// is one change and no pair of an addition and a removal.
    pub fn diff_snapshots(&self, newer: &GraphFs<'_>) -> Woven<Vec<(String, Difference)>> {
        let (was, now) = (self.paths(), newer.paths());
        let file = |fs: &GraphFs<'_>, path: &str| fs.entries.get(path).and_then(Entry::file);
        // A document that left its path and stands at a new one.
        let left: BTreeMap<_, &str> = was
            .iter()
            .filter(|path| !now.contains(**path))
            .filter_map(|path| Some((file(self, path)?, *path)))
            .collect();
        let mut moved = BTreeSet::new();
        let mut found = BTreeMap::new();
        for path in &now {
            let from = if was.contains(path) {
                Some(*path)
            } else {
                file(newer, path).and_then(|file| left.get(&file).copied())
            };
            let Some(from) = from else {
                found.insert((*path).to_owned(), Difference::Added);
                continue;
            };
            moved.insert(from);
            let (Some((old_mode, old)), Some((new_mode, new))) =
                (self.named(from), newer.named(path))
            else {
                continue;
            };
            if (old_mode, old, from) == (new_mode, new, path) {
                continue;
            }
            let hunks = if old == new {
                Some(Vec::new())
            } else {
                self.text(from)?.zip(newer.text(path)?).map(|(old, new)| {
                    line_runs(&old, &new)
                        .into_iter()
                        .map(|run| Hunk {
                            base: run.base,
                            new: run.text,
                        })
                        .collect()
                })
            };
            let change = Difference::Changed {
                moved_from: (from != *path).then(|| from.to_owned()),
                mode: (old_mode != new_mode).then_some((old_mode, new_mode)),
                hunks,
            };
            found.insert((*path).to_owned(), change);
        }
        found.extend(
            was.iter()
                .filter(|path| !now.contains(**path) && !moved.contains(**path))
                .map(|path| ((*path).to_owned(), Difference::Removed)),
        );
        Ok(found.into_iter().collect())
    }

    /// A file as text, or `None` when it is none: a NUL in it, or bytes that are not UTF-8.
    pub fn text(&self, path: &str) -> Woven<Option<String>> {
        let bytes = self.read_file(path)?;
        Ok(String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.contains('\0')))
    }
}

/// The tree as it stands, uncommitted edits among it, by name.
pub fn live_hash(weave: &CodeWeave) -> Woven<ForkHash> {
    let mut manifest = Vec::new();
    for (path, live) in weave.live() {
        let (mode, hash) = match live {
            Live::Bytes { hash, mode, .. } => (*mode, *hash),
            Live::Document { file, mode } => {
                let read = weave
                    .read(*file, None)
                    .ok_or(WeaveError::Unreadable("a file's document"))?;
                (*mode, file_hash(read.text.as_bytes()))
            }
        };
        manifest.push((path.as_str(), mode, hash));
    }
    Ok(ForkHash::of(manifest))
}

/// The rest of a path under a folder.
fn inside<'p>(folder: &str, path: &'p str) -> Option<&'p str> {
    if folder.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(folder)?.strip_prefix('/')
    }
}

/// True when no letter of a word touches `from..to` of a line.
fn stands_apart(line: &str, from: usize, to: usize) -> bool {
    let word = |letter: Option<char>| {
        letter.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
    };
    !word(line[..from].chars().next_back()) && !word(line[to..].chars().next())
}

/// The globs of a glob with `{a,b}` in it. A brace without its end is a letter.
fn spread(glob: &str) -> Vec<Cow<'_, str>> {
    let Some(open) = glob.find('{') else {
        return vec![glob.into()];
    };
    let (mut depth, mut cuts, mut close) = (0, vec![open], None);
    for (at, letter) in glob.char_indices().skip_while(|(at, _)| *at < open) {
        match letter {
            '{' => depth += 1,
            ',' if depth == 1 => cuts.push(at),
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(at);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return vec![glob.into()];
    };
    cuts.push(close);
    let whole = cuts.windows(2).map(|cut| {
        format!(
            "{}{}{}",
            &glob[..open],
            &glob[cut[0] + 1..cut[1]],
            &glob[close + 1..]
        )
    });
    whole
        .flat_map(|glob| {
            spread(&glob)
                .into_iter()
                .map(|glob| Cow::Owned(glob.into_owned()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether a glob without braces matches a whole path.
fn matches(glob: &str, path: &str) -> bool {
    let (globs, names): (Vec<&str>, Vec<&str>) =
        (glob.split('/').collect(), path.split('/').collect());
    // reach[n]: the folders of the glob read so far match the first n names of the path.
    let mut reach = vec![false; names.len() + 1];
    reach[0] = true;
    for glob in globs {
        if glob == "**" {
            let first = reach.iter().position(|held| *held).unwrap_or(reach.len());
            reach.iter_mut().skip(first).for_each(|held| *held = true);
            continue;
        }
        for at in (0..names.len()).rev() {
            reach[at + 1] = reach[at] && name_matches(glob, names[at]);
        }
        reach[0] = false;
    }
    reach[names.len()]
}

fn name_matches(glob: &str, name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let mut reach = vec![false; name.len() + 1];
    reach[0] = true;
    for letter in glob.chars() {
        if letter == '*' {
            let first = reach.iter().position(|held| *held).unwrap_or(reach.len());
            reach.iter_mut().skip(first).for_each(|held| *held = true);
            continue;
        }
        for at in (0..name.len()).rev() {
            reach[at + 1] = reach[at] && (letter == '?' || letter == name[at]);
        }
        reach[0] = false;
    }
    reach[name.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_weave_globs_match_names_within_a_folder_and_stars_across_them() {
        for (glob, path, held) in [
            ("**/*.rs", "lib.rs", true),
            ("**/*.rs", "a/b/lib.rs", true),
            ("src/**", "src/a/b", true),
            ("src/*", "src/a/b", false),
            ("*.rs", "a/lib.rs", false),
            ("src/**/mod.rs", "src/mod.rs", true),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            ("*", "", true),
        ] {
            assert_eq!(matches(glob, path), held, "{glob} over {path}");
        }
        assert_eq!(spread("a.{ts,t{s,sx}}x"), ["a.tsx", "a.tsx", "a.tsxx"]);
        assert_eq!(spread("a{b"), ["a{b"]);
    }
}
