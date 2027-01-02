//! A checkout outside the vault, seen whole or not at all.
//!
//! What a folder's watcher says is only that something may have changed: it says it late, twice, or not at all. So a
//! word from it carries nothing; it makes the next look due, and a look reads everything again. Where the checkout
//! moved while it was read, what was read belongs to no one state, and is read again.

use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::ranges::Stretch;
use crate::code_weave::git_object::git;

/// What watchers said since the last look: that something did, and whether they may have missed some of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Due {
    /// The watcher lost events, or was not there for a while.
    pub gap: bool,
}

/// One slot for any number of events: what a look finds does not depend on how many there were.
#[derive(Default)]
pub struct Invalidations {
    slot: Mutex<Option<Due>>,
    came: Condvar,
}

impl Invalidations {
    /// Something may have changed.
    pub fn mark(&self, gap: bool) {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        *slot = Some(Due {
            gap: gap || slot.is_some_and(|due| due.gap),
        });
        self.came.notify_one();
    }

    /// Takes what is due, waiting for it at most so long.
    pub fn take(&self, at_most: Duration) -> Option<Due> {
        let slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut slot, _) = self
            .came
            .wait_timeout_while(slot, at_most, |slot| slot.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        slot.take()
    }
}

/// What a checkout stands on. Git replaces its index whole, so a new one is another file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutState {
    pub head: Option<String>,
    /// The branch; `None` when the head stands on none.
    pub ref_name: Option<String>,
    pub index_dev_ino: Option<(u64, u64)>,
}

/// A run of changed lines against the head, and the bytes that stand there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// Lines of the head's text.
    pub base: Stretch,
    /// The `+` lines.
    pub added: Vec<u8>,
}

/// Every changed file of a checkout.
pub type Scan = BTreeMap<String, Vec<Hunk>>;

/// A checkout that can be looked at.
pub trait Checkout {
    fn state(&mut self) -> io::Result<CheckoutState>;
    fn scan(&mut self, state: &CheckoutState) -> io::Result<Scan>;
}

/// The hash of a hunk's bytes, by a key this process made up. It says that the same lines hold other bytes than
/// before, to the observer that made it and to nobody else: it is never kept, sent or compared with another's.
#[derive(Clone, Copy, PartialEq, Eq)]
struct HunkFingerprint(u64);

/// What a look found: where each changed file is changed, and on what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub state: CheckoutState,
    pub files: BTreeMap<String, Vec<Stretch>>,
}

/// How often a checkout that moves under the reader is read before the look is given up.
pub const MOST_TRIES: usize = 5;

#[derive(Debug)]
pub enum LookError {
    /// The checkout moved under each of [`MOST_TRIES`] reads. The next event makes another look due.
    Moved,
    Io(io::Error),
}

impl From<io::Error> for LookError {
    fn from(error: io::Error) -> LookError {
        LookError::Io(error)
    }
}

/// Looks at one checkout and says when it changed.
#[derive(Default)]
pub struct Observer {
    keys: RandomState,
    last: Option<Seen>,
    prints: BTreeMap<(String, Stretch), HunkFingerprint>,
}

impl Observer {
    /// Reads the checkout whole. `None`: it stands as it stood at the last look, byte for byte. After a gap nothing is
    /// known of what was there before, so the look is always news.
    pub fn look(
        &mut self,
        checkout: &mut impl Checkout,
        due: Due,
    ) -> Result<Option<Seen>, LookError> {
        if due.gap {
            self.last = None;
            self.prints.clear();
        }
        let (state, scan) = whole(checkout)?;
        let mut prints = BTreeMap::new();
        for (path, hunks) in &scan {
            for hunk in hunks {
                prints.insert(
                    (path.clone(), hunk.base),
                    HunkFingerprint(self.keys.hash_one(&hunk.added)),
                );
            }
        }
        let files = scan
            .into_iter()
            .map(|(path, hunks)| (path, hunks.into_iter().map(|hunk| hunk.base).collect()))
            .collect();
        let seen = Seen { state, files };
        let same = self.last.as_ref() == Some(&seen) && self.prints == prints;
        self.prints = prints;
        self.last = Some(seen.clone());
        Ok((!same).then_some(seen))
    }
}

/// A scan with the same state before and after it.
fn whole(checkout: &mut impl Checkout) -> Result<(CheckoutState, Scan), LookError> {
    let mut before = checkout.state()?;
    for _ in 0..MOST_TRIES {
        let scan = checkout.scan(&before);
        let after = checkout.state()?;
        // What failed while the checkout moved failed because it moved.
        if before == after {
            return Ok((before, scan?));
        }
        before = after;
    }
    Err(LookError::Moved)
}

/// A worktree of stock Git.
pub struct GitCheckout(pub PathBuf);

impl GitCheckout {
    fn ask(&self, args: &[&str]) -> io::Result<Option<String>> {
        let out = git(&self.0).args(args).output()?;
        Ok(out.status.success().then(|| {
            String::from_utf8_lossy(&out.stdout)
                .trim_end_matches('\n')
                .to_owned()
        }))
    }

    fn bytes(&self, args: &[&str]) -> io::Result<Vec<u8>> {
        // No program the repository's own configuration names is started by a look.
        let out = git(&self.0)
            .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
            .args(args)
            .output()?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }
}

impl Checkout for GitCheckout {
    fn state(&mut self) -> io::Result<CheckoutState> {
        let index = self.ask(&["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
        let index_dev_ino = match index.map(|index| std::fs::metadata(Path::new(&index))) {
            Some(Ok(meta)) => Some((meta.dev(), meta.ino())),
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => None,
        };
        Ok(CheckoutState {
            head: self.ask(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?,
            ref_name: self.ask(&["symbolic-ref", "--quiet", "HEAD"])?,
            index_dev_ino,
        })
    }

    fn scan(&mut self, state: &CheckoutState) -> io::Result<Scan> {
        let mut scan = Scan::new();
        if let Some(head) = &state.head {
            let plain = [
                "--no-renames",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
            ];
            let named =
                self.bytes(&[&["diff", "--name-only", "-z"], &plain[..], &[head]].concat())?;
            for path in named
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty())
            {
                let path = String::from_utf8(path.to_vec()).map_err(io::Error::other)?;
                let literal = format!(":(top,literal){path}");
                let diff = self.bytes(
                    &[
                        &["diff", "--unified=0", "--inter-hunk-context=0"],
                        &plain[..],
                        &[head, "--", &literal],
                    ]
                    .concat(),
                )?;
                scan.insert(path, hunks(&diff));
            }
        }
        let fresh = self.bytes(&[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--full-name",
            ":(top)",
        ])?;
        for path in fresh
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            let path = String::from_utf8(path.to_vec()).map_err(io::Error::other)?;
            let root = self
                .ask(&["rev-parse", "--show-toplevel"])?
                .unwrap_or_default();
            let at = Path::new(&root).join(&path);
            let added = if at.is_symlink() {
                std::fs::read_link(&at)?
                    .into_os_string()
                    .into_encoded_bytes()
            } else {
                std::fs::read(&at)?
            };
            scan.insert(
                path,
                vec![Hunk {
                    base: Stretch::new(0, 0),
                    added,
                }],
            );
        }
        Ok(scan)
    }
}

/// The hunks of one file's diff without context. A file whose change has no lines (its mode, its bytes) is one hunk
/// that holds the diff's own words, the object names among them.
fn hunks(diff: &[u8]) -> Vec<Hunk> {
    let (mut found, mut head): (Vec<Hunk>, Vec<u8>) = (Vec::new(), Vec::new());
    for line in diff.split_inclusive(|byte| *byte == b'\n') {
        if let Some(base) = line.strip_prefix(b"@@ -").and_then(hunk_base) {
            found.push(Hunk {
                base,
                added: Vec::new(),
            });
        } else if let Some(hunk) = found.last_mut() {
            if let Some(added) = line.strip_prefix(b"+") {
                hunk.added.extend_from_slice(added);
            }
        } else {
            head.extend_from_slice(line);
        }
    }
    if found.is_empty() {
        found.push(Hunk {
            base: Stretch::new(0, 0),
            added: head,
        });
    }
    found
}

/// The lines `start,count` of a hunk's head, as this house counts: from 0, and a count of 0 stands after its line.
fn hunk_base(rest: &[u8]) -> Option<Stretch> {
    let said = std::str::from_utf8(rest.split(|byte| *byte == b' ').next()?).ok()?;
    let (start, count) = said.split_once(',').unwrap_or((said, "1"));
    let (start, count): (u32, u32) = (start.parse().ok()?, count.parse().ok()?);
    let from = if count == 0 {
        start
    } else {
        start.checked_sub(1)?
    };
    Some(Stretch::new(from, from.checked_add(count)?))
}
