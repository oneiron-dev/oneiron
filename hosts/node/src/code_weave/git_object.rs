//! Git objects as real stock Git keeps them: the SHA-1 name of a blob, a tree and a commit, the loose file that holds
//! one, and the few stock `git` commands that read a repository back. Nothing here knows a document or a row.
//!
//! A loose object is a zlib stream. This build carries no deflate crate, and none is needed: RFC 1951 has a stored
//! block, so an object is written as stored blocks under a zlib header and its Adler-32, which every Git reads (a later
//! `git repack` packs them as it packs any other).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

/// A regular file.
pub const MODE_FILE: u32 = 0o100644;
/// An executable file.
pub const MODE_EXEC: u32 = 0o100755;
/// A symbolic link: its bytes are the target.
pub const MODE_LINK: u32 = 0o120000;
const MODE_TREE: u32 = 0o040000;

/// The name of a Git object in a SHA-1 repository.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GitOid(pub [u8; 20]);

impl GitOid {
    /// Reads 40 lower-case hex digits. The all-zero name (no object) reads as `None`.
    pub fn parse(text: &str) -> Option<GitOid> {
        let digits = text.as_bytes();
        if digits.len() != 40 {
            return None;
        }
        let mut oid = [0u8; 20];
        for (byte, pair) in oid.iter_mut().zip(digits.chunks(2)) {
            let digit = |at: u8| match at {
                b'0'..=b'9' => Some(at - b'0'),
                b'a'..=b'f' => Some(at - b'a' + 10),
                _ => None,
            };
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        (oid != [0; 20]).then_some(GitOid(oid))
    }
}

impl fmt::Display for GitOid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for GitOid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GitOid({self})")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Blob,
    Tree,
    Commit,
}

impl ObjectKind {
    fn word(self) -> &'static str {
        match self {
            ObjectKind::Blob => "blob",
            ObjectKind::Tree => "tree",
            ObjectKind::Commit => "commit",
        }
    }
}

/// The name stock Git gives an object of this kind and body.
pub fn oid_of(kind: ObjectKind, body: &[u8]) -> GitOid {
    let mut sha = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    sha.update(format!("{} {}\0", kind.word(), body.len()).as_bytes());
    sha.update(body);
    let mut oid = [0u8; 20];
    oid.copy_from_slice(sha.finish().as_ref());
    GitOid(oid)
}

/// A zlib stream of stored blocks that inflates to `bytes`.
fn zlib_stored(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 65_535 * 5 + 16);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut blocks = bytes.chunks(65_535).peekable();
    if blocks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(block) = blocks.next() {
        let len = block.len() as u16;
        out.push(u8::from(blocks.peek().is_none()));
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    // 5,552 bytes is the longest run whose sums stay inside a u32 before the remainder is taken.
    for run in bytes.chunks(5_552) {
        for byte in run {
            a += u32::from(*byte);
            b += a;
        }
        (a, b) = (a % 65_521, b % 65_521);
    }
    out.extend_from_slice(&(b << 16 | a).to_be_bytes());
    out
}

/// Writes loose objects into one bare repository.
pub struct ObjectWriter {
    objects: PathBuf,
    /// How many objects this writer put there; one that stood already is not written again.
    pub written: usize,
}

impl ObjectWriter {
    pub fn new(bare: &Path) -> ObjectWriter {
        ObjectWriter {
            objects: bare.join("objects"),
            written: 0,
        }
    }

    /// Puts one object there whole or not at all: a reader never sees a half-written one.
    pub fn write(&mut self, kind: ObjectKind, body: &[u8]) -> io::Result<GitOid> {
        let oid = oid_of(kind, body);
        let name = oid.to_string();
        let folder = self.objects.join(&name[..2]);
        let path = folder.join(&name[2..]);
        if path.exists() {
            return Ok(oid);
        }
        let mut whole = format!("{} {}\0", kind.word(), body.len()).into_bytes();
        whole.extend_from_slice(body);
        fs::create_dir_all(&folder)?;
        let staged = folder.join(format!("tmp_obj_{}_{}", std::process::id(), &name[2..]));
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o444)
            .open(&staged)?;
        let wrote = file
            .write_all(&zlib_stored(&whole))
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(refused) = wrote.and_then(|()| fs::rename(&staged, &path)) {
            let _ = fs::remove_file(&staged);
            return Err(refused);
        }
        self.written += 1;
        Ok(oid)
    }

    /// Writes the trees of `files` (path to mode and blob), the deepest first, and answers the root's name.
    /// Refused: a path that is a file and a folder at once.
    pub fn write_trees(&mut self, files: &BTreeMap<String, (u32, GitOid)>) -> io::Result<GitOid> {
        let all: Vec<(&str, u32, GitOid)> = files
            .iter()
            .map(|(path, (mode, oid))| (path.as_str(), *mode, *oid))
            .collect();
        self.write_folder(&all)
    }

    fn write_folder(&mut self, files: &[(&str, u32, GitOid)]) -> io::Result<GitOid> {
        let mut entries: Vec<(Vec<u8>, u32, GitOid)> = Vec::new();
        let mut folders: BTreeMap<&str, Vec<(&str, u32, GitOid)>> = BTreeMap::new();
        for (path, mode, oid) in files {
            match path.split_once('/') {
                Some((folder, rest)) => {
                    folders.entry(folder).or_default().push((rest, *mode, *oid))
                }
                None => entries.push((path.as_bytes().to_vec(), *mode, *oid)),
            }
        }
        for (folder, inside) in folders {
            if entries.iter().any(|(name, ..)| name == folder.as_bytes()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a path is both a file and a folder",
                ));
            }
            let oid = self.write_folder(&inside)?;
            entries.push((folder.as_bytes().to_vec(), MODE_TREE, oid));
        }
        self.write(ObjectKind::Tree, &tree_body(entries))
    }
}

/// The body of a tree object. Git orders a folder as if its name ended in `/`, so `a.b` stands before the folder `a`
/// and `a0` after it; `git fsck --strict` refuses any other order.
fn tree_body(mut entries: Vec<(Vec<u8>, u32, GitOid)>) -> Vec<u8> {
    let key = |(name, mode, _): &(Vec<u8>, u32, GitOid)| {
        let mut key = name.clone();
        if *mode == MODE_TREE {
            key.push(b'/');
        }
        key
    };
    entries.sort_by_key(key);
    let mut body = Vec::new();
    for (name, mode, oid) in entries {
        body.extend_from_slice(format!("{mode:o} ").as_bytes());
        body.extend_from_slice(&name);
        body.push(0);
        body.extend_from_slice(&oid.0);
    }
    body
}

/// Stock Git in `repo`, closed to the machine's and the person's configuration: no helper, no replace object, no lazy
/// fetch, no prompt.
pub fn git(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    for (key, value) in [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("HOME", "/nonexistent"),
        ("LC_ALL", "C"),
    ] {
        command.env(key, value);
    }
    command.current_dir(repo).stdin(Stdio::null());
    command
}

/// Runs stock Git and answers what it wrote, or its own words when it refused.
pub fn run<S: AsRef<OsStr>>(repo: &Path, args: impl IntoIterator<Item = S>) -> io::Result<Vec<u8>> {
    let out = git(repo).args(args).output()?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    Err(io::Error::other(format!(
        "git {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    )))
}

/// A bare SHA-1 repository at `path`, made where none stands. One of another hash is refused: its names would not be
/// the names this module computes.
pub fn open_bare(path: &Path, branch: &str) -> io::Result<()> {
    if !path.join("objects").is_dir() {
        fs::create_dir_all(path)?;
        run(
            path,
            [
                "init",
                "-q",
                "--bare",
                "--object-format=sha1",
                "-b",
                branch,
                ".",
            ],
        )?;
    }
    let format = run(path, ["rev-parse", "--show-object-format"])?;
    if format.trim_ascii() != b"sha1" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the repository is not a SHA-1 repository",
        ));
    }
    Ok(())
}

/// What a ref names in `repo`; `None` where it is not there.
pub fn ref_oid(repo: &Path, name: &str) -> io::Result<Option<GitOid>> {
    let out = git(repo)
        .args(["rev-parse", "--verify", "--quiet", "--end-of-options", name])
        .output()?;
    Ok(GitOid::parse(String::from_utf8_lossy(&out.stdout).trim()))
}

/// One entry of a commit's tree, every folder walked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub mode: u32,
    pub oid: GitOid,
}

/// Every file of a commit's tree by its raw path.
pub fn list_tree(repo: &Path, commit: GitOid) -> io::Result<BTreeMap<Vec<u8>, TreeEntry>> {
    let listed = run(
        repo,
        ["ls-tree", "-r", "-z", "--full-tree", &commit.to_string()],
    )?;
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "ls-tree wrote a line of another form",
        )
    };
    let mut files = BTreeMap::new();
    for line in listed
        .split(|byte| *byte == 0)
        .filter(|line| !line.is_empty())
    {
        let tab = line
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(bad)?;
        let head = std::str::from_utf8(&line[..tab]).map_err(|_| bad())?;
        let mut parts = head.split(' ');
        let mode = parts
            .next()
            .and_then(|mode| u32::from_str_radix(mode, 8).ok())
            .ok_or_else(bad)?;
        let oid = parts.nth(1).and_then(GitOid::parse).ok_or_else(bad)?;
        files.insert(line[tab + 1..].to_vec(), TreeEntry { mode, oid });
    }
    Ok(files)
}

/// The bodies of `wanted`, each checked against its own name as it arrives.
pub fn read_objects(
    repo: &Path,
    kind: ObjectKind,
    wanted: &BTreeSet<GitOid>,
) -> io::Result<BTreeMap<GitOid, Vec<u8>>> {
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut child = git(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let asked: String = wanted.iter().map(|oid| format!("{oid}\n")).collect();
    let mut to = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("no pipe to git"))?;
    // Asked from a thread of its own: git answers while it is asked, and neither pipe may fill while both wait.
    let asking = std::thread::spawn(move || to.write_all(asked.as_bytes()));
    let mut from = BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no pipe from git"))?,
    );
    let read = (|| {
        let mut bodies = BTreeMap::new();
        for oid in wanted {
            let mut head = String::new();
            from.read_line(&mut head)?;
            let mut parts = head.trim_end().split(' ');
            let named = parts.next().and_then(GitOid::parse) == Some(*oid)
                && parts.next() == Some(kind.word());
            let len: Option<usize> = parts.next().and_then(|len| len.parse().ok());
            let Some(len) = len.filter(|_| named) else {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("git holds no {} {oid}", kind.word()),
                ));
            };
            let mut body = vec![0; len];
            from.read_exact(&mut body)?;
            from.read_exact(&mut [0u8; 1])?;
            if oid_of(kind, &body) != *oid {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("the bytes of {oid} are not its own"),
                ));
            }
            bodies.insert(*oid, body);
        }
        Ok(bodies)
    })();
    drop(from);
    if read.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let _ = asking.join();
    read
}

/// What the header of a raw commit says, and its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRead {
    pub tree: GitOid,
    pub parents: Vec<GitOid>,
    pub message: Vec<u8>,
}

/// Reads a raw commit. `None` for bytes that are no commit.
pub fn parse_commit(raw: &[u8]) -> Option<CommitRead> {
    let end = raw.windows(2).position(|pair| pair == b"\n\n")?;
    let (mut tree, mut parents) = (None, Vec::new());
    for line in raw[..end].split(|byte| *byte == b'\n') {
        let oid = |rest: &[u8]| std::str::from_utf8(rest).ok().and_then(GitOid::parse);
        if let Some(rest) = line.strip_prefix(b"tree ") {
            tree = Some(oid(rest)?);
        } else if let Some(rest) = line.strip_prefix(b"parent ") {
            parents.push(oid(rest)?);
        }
    }
    Some(CommitRead {
        tree: tree?,
        parents,
        message: raw[end + 2..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_weave_objects_have_the_names_stock_git_gives_them() {
        assert_eq!(
            oid_of(ObjectKind::Blob, b"").to_string(),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
        assert_eq!(
            oid_of(ObjectKind::Tree, b"").to_string(),
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
        );
        assert_eq!(
            GitOid::parse(&"0".repeat(40)),
            None,
            "the zero name is no object"
        );
    }

    #[test]
    fn code_weave_stored_zlib_objects_and_folder_order_pass_git_fsck_strict() {
        let tmp = tempfile::tempdir().unwrap();
        open_bare(tmp.path(), "main").unwrap();
        let mut writer = ObjectWriter::new(tmp.path());
        // Longer than one stored block, so the block split and the checksum are both read by stock git.
        let long: Vec<u8> = (0..200_000u32).map(|n| (n * 7 % 251) as u8).collect();
        let bodies = [Vec::new(), long, b"x".to_vec()];
        let mut files = BTreeMap::new();
        // `a.b` < `a/` < `a0` in git's order, and not in the plain order of the names.
        for (path, body) in ["a/inside", "a.b", "a0"].iter().zip(&bodies) {
            files.insert(
                (*path).to_owned(),
                (MODE_FILE, writer.write(ObjectKind::Blob, body).unwrap()),
            );
        }
        let tree = writer.write_trees(&files).unwrap();
        let commit =
            format!("tree {tree}\nauthor a <a@b> 1 +0000\ncommitter a <a@b> 1 +0000\n\nm\n");
        let commit = writer.write(ObjectKind::Commit, commit.as_bytes()).unwrap();
        run(
            tmp.path(),
            ["update-ref", "refs/heads/main", &commit.to_string()],
        )
        .unwrap();
        run(tmp.path(), ["fsck", "--strict", "--full"]).unwrap();
        let listed = list_tree(tmp.path(), commit).unwrap();
        let wanted = listed.values().map(|entry| entry.oid).collect();
        let read = read_objects(tmp.path(), ObjectKind::Blob, &wanted).unwrap();
        for (path, body) in ["a/inside", "a.b", "a0"].iter().zip(&bodies) {
            assert_eq!(&read[&listed[path.as_bytes()].oid], body, "{path}");
        }
        files.insert("a".into(), files["a0"]);
        assert!(
            writer.write_trees(&files).is_err(),
            "a file and a folder of one name"
        );
    }
}
