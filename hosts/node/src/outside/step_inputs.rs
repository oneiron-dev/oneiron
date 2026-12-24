//! What the inputs of a build cache step hold now (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): each a
//! file or a folder of a run's worktree, written down whole and hashed. An unchanged input gives the digest it gave
//! before; one changed byte, name or right to run gives another.
//!
//! What is written down of a folder is every entry beneath it, by name in order, but git's own (`.git`): those change
//! while nothing of the tree does. A link inside it is written down as where it leads and never followed, so what lies
//! behind it is not looked at; an input that is itself a link, or is reached through one, is refused.

use ring::digest::{Context, SHA256};
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, fstat, openat, readlinkat};
use rustix::io::Errno;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

/// The vault waits while a step's inputs are read, so there is an end to them: the bytes and the entries of all of them
/// together, and how deep a folder goes.
const MOST_BYTES: u64 = 256 << 20;
const MOST_ENTRIES: u32 = 50_000;
const DEEPEST: usize = 64;

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// The SHA-256 and the length of what is written down of each input, a path in `worktree`; or why one is not read.
/// Nothing in or around a folder of `hidden` is read.
pub(super) fn digests(
    worktree: &Path,
    inputs: &[String],
    hidden: &[PathBuf],
) -> Result<Vec<([u8; 32], u64)>, String> {
    let mut left = (MOST_BYTES, MOST_ENTRIES);
    let mut read = |input: &String| -> io::Result<([u8; 32], u64)> {
        let root = std::fs::canonicalize(worktree)?;
        let mut parts = parts_of(input).ok_or_else(|| other("it is no path in the worktree"))?;
        let at = root.join(input).components().collect::<PathBuf>();
        if hidden
            .iter()
            .any(|h| at.starts_with(h) || h.starts_with(&at))
        {
            return Err(other("no run reads there"));
        }
        let name = parts.pop().unwrap_or_else(|| c".".to_owned());
        let mut folder = openat(CWD, &root, FOLDER, Mode::empty())?;
        for part in parts {
            folder = openat(&folder, &part, FOLDER, Mode::empty())?;
        }
        let mut written = Written {
            to: Context::new(&SHA256),
            len: 0,
            left,
        };
        written.entry(&folder, &name, b"", 0)?;
        left = written.left;
        let hash = written.to.finish();
        Ok((hash.as_ref().try_into().expect("32 bytes"), written.len))
    };
    inputs
        .iter()
        .map(|input| {
            read(input).map_err(|e| format!("the input {input:?} of the step is not read: {e}"))
        })
        .collect()
}

/// The names a path in the worktree goes through; none for one that leaves it.
fn parts_of(input: &str) -> Option<Vec<CString>> {
    let mut parts = Vec::new();
    for part in Path::new(input).components() {
        match part {
            Component::Normal(name) => parts.push(CString::new(name.as_encoded_bytes()).ok()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!input.is_empty()).then_some(parts)
}

fn other(why: &str) -> io::Error {
    io::Error::other(why.to_owned())
}

struct Written {
    to: Context,
    len: u64,
    /// The bytes and the entries that may still be read.
    left: (u64, u32),
}

impl Written {
    /// One entry: its kind, its path in the input and what it holds, each after its length.
    fn write(&mut self, kind: u8, path: &[u8], holds: &[u8]) {
        for part in [&[kind], path, holds] {
            let len = part.len() as u64;
            self.to.update(&len.to_le_bytes());
            self.to.update(part);
            self.len += 8 + len;
        }
    }

    fn entry(&mut self, dir: &OwnedFd, name: &CStr, path: &[u8], deep: usize) -> io::Result<()> {
        let most = || other("the inputs of a step are too many for the door to wait for");
        self.left.1 = self.left.1.checked_sub(1).ok_or_else(most)?;
        let how = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let open = match openat(dir, name, how, Mode::empty()) {
            Err(Errno::LOOP) if deep > 0 => {
                let to = readlinkat(dir, name, Vec::new())?;
                self.write(b'l', path, to.as_bytes());
                return Ok(());
            }
            open => open?,
        };
        let stat = fstat(&open)?;
        match FileType::from_raw_mode(stat.st_mode as _) {
            FileType::RegularFile => {
                let (mut file, mut of) = (File::from(open), Context::new(&SHA256));
                let mut piece = vec![0; 1 << 16];
                loop {
                    let n = file.read(&mut piece)?;
                    if n == 0 {
                        break;
                    }
                    self.left.0 = self.left.0.checked_sub(n as u64).ok_or_else(most)?;
                    of.update(&piece[..n]);
                }
                let kind = if stat.st_mode & 0o111 == 0 {
                    b'f'
                } else {
                    b'x'
                };
                self.write(kind, path, of.finish().as_ref());
            }
            FileType::Directory if deep < DEEPEST => {
                self.write(b'd', path, b"");
                let mut names = Vec::new();
                for entry in Dir::read_from(&open)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    if name != c"." && name != c".." && name != c".git" {
                        names.push(name.to_owned());
                    }
                    if names.len() > self.left.1 as usize {
                        return Err(most());
                    }
                }
                names.sort();
                for name in names {
                    let below = [path, b"/", name.to_bytes()].concat();
                    self.entry(&open, &name, &below, deep + 1)?;
                }
            }
            FileType::Directory => return Err(other("its folders go too deep")),
            // A socket, a pipe or a device: what comes out of it is no part of the tree.
            _ => self.write(b'o', path, b""),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::digests;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    fn src(tree: &Path) -> [u8; 32] {
        digests(tree, &["src".into()], &[]).expect("it is read")[0].0
    }

    /// Bytes, a name, the right to run and where a link leads are what an input holds; git's own files and what lies
    /// beside the input are none of it.
    #[test]
    fn an_input_changes_its_digest_and_nothing_else_does() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path();
        let [word, words, link] = ["word", "words", "link"].map(|name| tree.join("src").join(name));
        fs::create_dir_all(tree.join("src/.git")).unwrap();
        fs::write(&word, "walnut").unwrap();
        symlink("word", &link).unwrap();
        let mut seen = vec![src(tree)];
        fs::write(tree.join("src/.git/index"), "git's own").unwrap();
        fs::write(tree.join("beside"), "no input").unwrap();
        assert_eq!(src(tree), seen[0]);
        let changes: [&dyn Fn() -> std::io::Result<()>; 4] = [
            &|| fs::write(&word, "walnuT"),
            &|| fs::rename(&word, &words),
            &|| fs::set_permissions(&words, Permissions::from_mode(0o755)),
            &|| fs::remove_file(&link).and_then(|()| symlink("words", &link)),
        ];
        for change in changes {
            change().unwrap();
            let after = src(tree);
            assert!(!seen.contains(&after), "change {}", seen.len());
            seen.push(after);
        }
    }

    #[test]
    fn an_input_outside_the_worktree_behind_a_link_or_hidden_from_runs_is_not_read() {
        let home = tempfile::tempdir().unwrap();
        let (tree, beyond) = (home.path().join("tree"), home.path().join("beyond"));
        for folder in [tree.join("src"), tree.join("kept/keys"), beyond.clone()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(beyond.join("word"), "hazel").unwrap();
        symlink(&beyond, tree.join("way")).unwrap();
        let hidden = [fs::canonicalize(tree.join("kept/keys")).unwrap()];
        let read = |input: &str| digests(&tree, &[input.into()], &hidden);
        assert!(read("src").is_ok() && read("./src/").is_ok());
        let whole = beyond.display().to_string();
        for input in [
            "../beyond",
            &whole,
            "way",
            "way/word",
            "kept",
            "kept/keys",
            ".",
            "gone",
            "",
        ] {
            assert!(read(input).is_err(), "{input:?} was read");
        }
    }
}
