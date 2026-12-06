// PORTED FROM crates/oneiron-server/src/oneironer/bundle/archive/ustar.rs (lines 1-278; the file reads and the
// hasher left out) @ fc850abbb26
//! THE BUNDLE'S ARCHIVE. A tagger bundle comes as one POSIX ustar archive, pinned by length and SHA-256. Each header
//! is checked as it is read: the ustar magic and version, the checksum (its own field counted as eight spaces), a
//! file or a directory (a hard link, a symbolic link and every other type are refused, each by name), an octal size
//! (a base-256 size is refused), a directory with no size, a UTF-8 name of plain relative parts (no root, no `..`, no
//! leading `.`, not empty). Each path is new, and comes after the directory that holds it. The archive ends with two
//! zero blocks, and only zeros follow them. The mode an entry is extracted with is normalized: 0o755 for a directory
//! or an executable file, 0o644 for any other file.
//! Not kept: the file reads, the hash of the stream (the spine fingerprints the archive's bytes), the extraction (the
//! organ's files). The walk keeps its sets in ordered maps, as the old one did.

use std::collections::BTreeSet;
use std::path::{Component, Path};

/// A header block's length.
pub const BLOCK: usize = 512;
const DIR_MODE: u32 = 0o755;
const EXEC_MODE: u32 = 0o755;
const FILE_MODE: u32 = 0o644;

/// One entry, its header checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UstarEntry {
    /// Relative, of plain names only, joined by `/`.
    pub path: String,
    pub directory: bool,
    pub size: u64,
    /// The normalized mode it is extracted with.
    pub mode: u32,
}

/// Why an archive is refused (old `ArchiveError`, the archive's own words without the offsets' formatting).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UstarRefusal {
    Malformed { at: u64, reason: &'static str },
    Hardlink { path: String },
    Symlink { path: String },
    UnsupportedEntry { path: String, flag: char, kind: &'static str },
    UnsupportedHeader { path: String, what: &'static str },
    AbsolutePath { path: String },
    ParentComponent { path: String },
    DuplicatePath { path: String },
}

/// What a block read in its turn is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UstarBlock {
    /// A header: its data (`size` bytes, then padding to the block) follows.
    Entry(UstarEntry),
    /// The first zero block: the next block must be zero too ([`UstarWalk::second_end_block`]).
    End,
}

/// An archive's walk, header by header: every path so far, and the directories among them.
#[derive(Clone, Debug, Default)]
pub struct UstarWalk {
    paths: BTreeSet<String>,
    dirs: BTreeSet<String>,
}

impl UstarWalk {
    /// The block at `at` read where a header is due: an entry, checked and new, under a directory the archive made;
    /// or the first end block.
    pub fn header_block(&mut self, block: &[u8; BLOCK], at: u64) -> Result<UstarBlock, UstarRefusal> {
        if block.iter().all(|&byte| byte == 0) {
            return Ok(UstarBlock::End);
        }
        let entry = header(block, at)?;
        if self.paths.contains(&entry.path) {
            return Err(UstarRefusal::DuplicatePath { path: entry.path });
        }
        if let Some((parent, _)) = entry.path.rsplit_once('/')
            && !self.dirs.contains(parent)
        {
            return Err(UstarRefusal::Malformed { at, reason: "an entry comes before its directory" });
        }
        self.paths.insert(entry.path.clone());
        if entry.directory {
            self.dirs.insert(entry.path.clone());
        }
        Ok(UstarBlock::Entry(entry))
    }

    /// The block after the first end block must be zero.
    pub fn second_end_block(block: &[u8; BLOCK], at: u64) -> Result<(), UstarRefusal> {
        if block.iter().any(|&byte| byte != 0) {
            return Err(UstarRefusal::Malformed { at, reason: "a header follows a zero block" });
        }
        Ok(())
    }

    /// Every entry's path, at the end.
    pub fn paths(self) -> BTreeSet<String> {
        self.paths
    }
}

/// The padding after an entry's data, to the next block.
pub fn padding(size: u64) -> usize {
    (BLOCK - (size % BLOCK as u64) as usize) % BLOCK
}

/// What follows the end blocks must be zeros only.
pub fn trailer_is_zeros(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == 0)
}

/// One header block, checked.
pub fn header(block: &[u8; BLOCK], at: u64) -> Result<UstarEntry, UstarRefusal> {
    let malformed = |reason: &'static str| UstarRefusal::Malformed { at, reason };
    if block[257..263] != *b"ustar\0" || block[263..265] != *b"00" {
        return Err(malformed("not a POSIX ustar header"));
    }
    let stated = octal(&block[148..156]).ok_or_else(|| malformed("an unreadable checksum"))?;
    // The checksum counts its own field as eight spaces.
    let sum: u64 = block[..148].iter().chain(&[b' '; 8]).chain(&block[156..]).map(|&byte| u64::from(byte)).sum();
    if sum != stated {
        return Err(malformed("a header checksum that does not match"));
    }
    let (Some(name), Some(prefix)) = (text(&block[..100]), text(&block[345..500])) else {
        return Err(malformed("an entry name that is not UTF-8"));
    };
    let name = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
    let directory = match block[156] {
        b'0' | b'\0' => false,
        b'5' => true,
        b'1' => return Err(UstarRefusal::Hardlink { path: name }),
        b'2' => return Err(UstarRefusal::Symlink { path: name }),
        flag => return Err(UstarRefusal::UnsupportedEntry { path: name, flag: char::from(flag), kind: entry_kind(flag) }),
    };
    if block[124] & 0x80 != 0 {
        return Err(UstarRefusal::UnsupportedHeader { path: name, what: "a base-256 size" });
    }
    let size = octal(&block[124..136]).ok_or_else(|| malformed("an unreadable size"))?;
    let mode = octal(&block[100..108]).ok_or_else(|| malformed("an unreadable mode"))?;
    if directory && size != 0 {
        return Err(malformed("a directory with a size"));
    }
    let mode = match (directory, mode & 0o111 != 0) {
        (true, _) => DIR_MODE,
        (false, true) => EXEC_MODE,
        (false, false) => FILE_MODE,
    };
    Ok(UstarEntry { path: entry_path(&name, at)?, directory, size, mode })
}

fn entry_kind(flag: u8) -> &'static str {
    match flag {
        b'3' => "character device",
        b'4' => "block device",
        b'6' => "fifo",
        b'7' => "contiguous file",
        b'x' => "PAX extended header",
        b'g' => "PAX global header",
        b'L' => "GNU long name",
        b'K' => "GNU long link name",
        _ => "entry of another type",
    }
}

/// An entry's name as a path of plain names only (the old reading by path components, kept as it was).
fn entry_path(name: &str, at: u64) -> Result<String, UstarRefusal> {
    let mut parts: Vec<&str> = Vec::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str().unwrap_or_default()),
            Component::RootDir | Component::Prefix(_) => return Err(UstarRefusal::AbsolutePath { path: name.to_owned() }),
            Component::ParentDir => return Err(UstarRefusal::ParentComponent { path: name.to_owned() }),
            Component::CurDir => return Err(UstarRefusal::Malformed { at, reason: "a name with a `.` component" }),
        }
    }
    if parts.is_empty() {
        return Err(UstarRefusal::Malformed { at, reason: "an empty entry name" });
    }
    Ok(parts.join("/"))
}

/// A NUL-ended header field as text.
fn text(field: &[u8]) -> Option<&str> {
    let end = field.iter().position(|&byte| byte == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).ok()
}

/// An octal header number: digits after any spaces, ended by a NUL, a space or the field's end.
fn octal(field: &[u8]) -> Option<u64> {
    let mut value = None;
    for &byte in field.iter().skip_while(|&&byte| byte == b' ') {
        if byte == 0 || byte == b' ' {
            break;
        }
        if !(b'0'..=b'7').contains(&byte) {
            return None;
        }
        let digit = u64::from(byte - b'0');
        value = Some(value.unwrap_or(0_u64).checked_mul(8)?.checked_add(digit)?);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A ustar header for `name` of `flag` and `size`, its checksum right.
    fn block(name: &str, flag: u8, size: u64, mode: u32) -> [u8; BLOCK] {
        let mut b = [0u8; BLOCK];
        b[..name.len()].copy_from_slice(name.as_bytes());
        b[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
        b[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        b[156] = flag;
        b[257..263].copy_from_slice(b"ustar\0");
        b[263..265].copy_from_slice(b"00");
        reseal(&mut b);
        b
    }

    /// Writes the block's checksum again after a change.
    fn reseal(b: &mut [u8; BLOCK]) {
        let sum: u64 = b[..148].iter().chain(&[b' '; 8]).chain(&b[156..]).map(|&x| u64::from(x)).sum();
        b[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    }

    #[test]
    fn a_plain_archive_walks_and_modes_are_normalized() {
        let mut walk = UstarWalk::default();
        assert_eq!(walk.header_block(&block("bundle", b'5', 0, 0o700), 0), Ok(UstarBlock::Entry(UstarEntry { path: "bundle".into(), directory: true, size: 0, mode: 0o755 })));
        assert_eq!(walk.header_block(&block("bundle/run", b'0', 3, 0o700), 512), Ok(UstarBlock::Entry(UstarEntry { path: "bundle/run".into(), directory: false, size: 3, mode: 0o755 })));
        assert_eq!(walk.header_block(&block("bundle/w.safetensors", b'0', 9, 0o600), 2048).map(|b| matches!(b, UstarBlock::Entry(e) if e.mode == 0o644)), Ok(true));
        assert_eq!(walk.header_block(&[0u8; BLOCK], 4096), Ok(UstarBlock::End));
        assert_eq!(UstarWalk::second_end_block(&[0u8; BLOCK], 4608), Ok(()));
        assert_eq!(padding(3), 509);
        assert_eq!(padding(512), 0);
    }

    #[test]
    fn every_old_refusal_holds() {
        let mut walk = UstarWalk::default();
        assert!(matches!(walk.header_block(&block("a/b", b'0', 1, 0o644), 0), Err(UstarRefusal::Malformed { reason: "an entry comes before its directory", .. })));
        assert!(matches!(header(&block("l", b'1', 0, 0o644), 0), Err(UstarRefusal::Hardlink { .. })));
        assert!(matches!(header(&block("s", b'2', 0, 0o644), 0), Err(UstarRefusal::Symlink { .. })));
        assert!(matches!(header(&block("p", b'x', 0, 0o644), 0), Err(UstarRefusal::UnsupportedEntry { kind: "PAX extended header", .. })));
        assert!(matches!(header(&block("/abs", b'0', 0, 0o644), 0), Err(UstarRefusal::AbsolutePath { .. })));
        assert!(matches!(header(&block("a/../b", b'0', 0, 0o644), 0), Err(UstarRefusal::ParentComponent { .. })));
        assert!(matches!(header(&block("./a", b'0', 0, 0o644), 0), Err(UstarRefusal::Malformed { reason: "a name with a `.` component", .. })));
        assert!(matches!(header(&block("d", b'5', 1, 0o755), 0), Err(UstarRefusal::Malformed { reason: "a directory with a size", .. })));
        let mut big = block("f", b'0', 0, 0o644);
        big[124] = 0x80;
        assert!(matches!(header(&big, 0), Err(UstarRefusal::Malformed { reason: "a header checksum that does not match", .. })));
        reseal(&mut big);
        assert_eq!(header(&big, 0), Err(UstarRefusal::UnsupportedHeader { path: "f".into(), what: "a base-256 size" }));
        let mut not_ustar = block("f", b'0', 0, 0o644);
        not_ustar[257] = b'x';
        assert!(matches!(header(&not_ustar, 0), Err(UstarRefusal::Malformed { reason: "not a POSIX ustar header", .. })));
        let mut walk = UstarWalk::default();
        walk.header_block(&block("f", b'0', 0, 0o644), 0).unwrap();
        assert_eq!(walk.header_block(&block("f", b'0', 0, 0o644), 512), Err(UstarRefusal::DuplicatePath { path: "f".into() }));
        assert!(UstarWalk::second_end_block(&block("f", b'0', 0, 0o644), 0).is_err());
        assert!(!trailer_is_zeros(&[0, 0, 1]));
    }

    proptest! {
        /// Hostile bytes: any block is read without a panic, and whatever it reads as names a plain relative path.
        #[test]
        fn any_block_reads_without_a_panic_and_a_read_path_is_plain(bytes in proptest::collection::vec(any::<u8>(), BLOCK)) {
            let block: [u8; BLOCK] = bytes.try_into().unwrap();
            if let Ok(entry) = header(&block, 0) {
                prop_assert!(!entry.path.is_empty() && !entry.path.starts_with('/'));
                prop_assert!(entry.path.split('/').all(|part| !part.is_empty() && part != ".." && part != "."));
            }
        }

        /// A changed byte anywhere in a good header (but a byte the checksum does not see) is caught by the checksum.
        #[test]
        fn one_changed_byte_breaks_the_checksum(index in 0usize..BLOCK, delta in 1u8..=255) {
            prop_assume!(!(148..156).contains(&index));
            let mut changed = block("bundle/w.safetensors", b'0', 9, 0o644);
            changed[index] = changed[index].wrapping_add(delta);
            prop_assert!(header(&changed, 0).is_err());
        }
    }
}
