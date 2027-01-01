// PORTED FROM crates/oneiron/src/code_sandbox/microvm/overlay.rs @ fc850abbb26
//! What a foreign guest wrote, read from the writable overlay's upper layer over the read-only base: each entry the
//! walk meets becomes a typed proposal handed to the caller (a write, a delete, a folder made opaque). The walk reads
//! the folder (the host's); it hands this module each entry's name and kind, in any order, and the result is the same.

use crate::guest_path::{GuestMount, GuestPath, MAX_GUEST_PATH_BYTES, parse_guest_path};
use crate::proposed_change::ProposedChange;
use std::collections::{BTreeMap, btree_map::Entry};

/// The kind of an entry as the walk saw it, without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Symlink,
    File {
        len: u64,
    },
    Dir,
    /// A character device; device number 0 is the overlay's whiteout.
    CharDevice {
        rdev: u64,
    },
    Other,
}

/// What the walk does after an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryStep {
    /// Walk into this folder (its path below the mount).
    Descend(String),
    /// Spool this file's bytes as the body of its write, then call [`OverlayChanges::spool_closed`]: the write is kept
    /// only then. A spool that fails ends the walk.
    SpoolFile(GuestPath),
    /// Nothing more for this entry.
    Recorded,
}

/// A folder's effects stay apart from a file's, even for a real file named `.opaque`. Opaque markers sort first, so
/// a reviewer applying the list in order hides the base's children before the writes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum OverlayKey {
    Opaque(String),
    File(String),
}

/// Whether a folder is opaque, from its two overlay attributes (`trusted.overlay.opaque`, `user.overlay.opaque`, in
/// that order; `None` where the folder has none or the host may not read it). The first present one decides.
///
/// # Errors
/// `invalid overlay opaque xattr` when it is anything but `y`.
pub fn opaque_from_attributes(values: [Option<&[u8]>; 2]) -> Result<bool, &'static str> {
    match values.into_iter().flatten().next() {
        None => Ok(false),
        Some(b"y") => Ok(true),
        Some(_) => Err("invalid overlay opaque xattr"),
    }
}

/// The proposals of one mount's upper layer, gathered entry by entry.
#[derive(Debug, Clone)]
pub struct OverlayChanges {
    mount: GuestMount,
    // An open spool reserves its path against conflicts but publishes no change yet.
    changes: BTreeMap<OverlayKey, Option<ProposedChange>>,
}

impl OverlayChanges {
    #[must_use]
    pub const fn new(mount: GuestMount) -> Self {
        Self {
            mount,
            changes: BTreeMap::new(),
        }
    }

    /// The folder at `prefix` (empty for the mount's root) carries the opaque attribute.
    ///
    /// # Errors
    /// The path's refusal.
    pub fn folder_is_opaque(&mut self, prefix: &str) -> Result<(), &'static str> {
        let path = parse_guest_path(&self.full_path(prefix))?;
        self.changes.insert(
            OverlayKey::Opaque(path.as_str().to_owned()),
            Some(ProposedChange::DirectoryOpaque(path)),
        );
        Ok(())
    }

    /// One entry of the folder at `prefix`, in the old order of checks.
    ///
    /// # Errors
    /// The old reason: a link, a name that is not UTF-8, a bad marker, a device that is no whiteout, an entry that
    /// is no plain file, two effects on one path; or the path's refusal.
    pub fn entry(
        &mut self,
        prefix: &str,
        name: &[u8],
        kind: EntryKind,
    ) -> Result<EntryStep, &'static str> {
        let name = std::str::from_utf8(name).map_err(|_| "overlay entry name is not utf-8")?;
        if kind == EntryKind::Symlink {
            return Err("overlay entry is a symlink");
        }
        let below = |name: &str| if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let relative = below(name);
        if relative.len() > MAX_GUEST_PATH_BYTES {
            return Err("overlay path exceeds 4096 bytes");
        }
        let empty_file = kind == EntryKind::File { len: 0 };
        if name == ".wh..wh..opq" {
            if !empty_file {
                return Err("invalid opaque directory marker");
            }
            self.folder_is_opaque(prefix)?;
            return Ok(EntryStep::Recorded);
        }
        if let Some(target) = name.strip_prefix(".wh.") {
            if target.is_empty() || !empty_file {
                return Err("invalid whiteout marker");
            }
            self.whiteout(&below(target))?;
            return Ok(EntryStep::Recorded);
        }
        match kind {
            EntryKind::CharDevice { rdev: 0 } => {
                self.whiteout(&relative)?;
                Ok(EntryStep::Recorded)
            }
            EntryKind::CharDevice { .. } => Err("overlay entry is not a whiteout"),
            EntryKind::Dir => Ok(EntryStep::Descend(relative)),
            EntryKind::File { .. } => {
                let (path, _) = self.reserve(&relative)?;
                Ok(EntryStep::SpoolFile(path))
            }
            EntryKind::Symlink | EntryKind::Other => Err("overlay entry is not a plain file"),
        }
    }

    /// The caller's spool of the file at `path` closed: its write is kept.
    ///
    /// # Errors
    /// `overlay file is not spooling` when no spool of that path is open.
    pub fn spool_closed(&mut self, path: &GuestPath) -> Result<(), &'static str> {
        let key = OverlayKey::File(path.as_str().to_owned());
        match self.changes.get_mut(&key) {
            Some(slot @ None) => {
                *slot = Some(ProposedChange::Write(path.clone()));
                Ok(())
            }
            _ => Err("overlay file is not spooling"),
        }
    }

    /// Opaque folders first, then completed changes in path order.
    #[must_use]
    pub fn into_changes(self) -> Vec<ProposedChange> {
        self.changes.into_values().flatten().collect()
    }

    fn full_path(&self, relative: &str) -> String {
        if relative.is_empty() {
            format!("/mnt/{}", self.mount.name())
        } else {
            format!("/mnt/{}/{relative}", self.mount.name())
        }
    }

    fn whiteout(&mut self, relative: &str) -> Result<(), &'static str> {
        let (path, slot) = self.reserve(relative)?;
        *slot = Some(ProposedChange::Delete(path));
        Ok(())
    }

    fn reserve(&mut self, relative: &str) -> Result<(GuestPath, &mut Option<ProposedChange>), &'static str> {
        let path = parse_guest_path(&self.full_path(relative))?;
        let key = OverlayKey::File(path.as_str().to_owned());
        match self.changes.entry(key) {
            Entry::Occupied(_) => Err("overlay path has conflicting entries"),
            Entry::Vacant(slot) => Ok((path, slot.insert(None))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> GuestPath {
        parse_guest_path(text).unwrap()
    }

    #[test]
    fn a_link_a_bad_marker_a_device_or_a_special_file_is_refused() {
        let mut overlay = OverlayChanges::new(GuestMount::Workspace);
        assert_eq!(
            overlay.entry("", b"l", EntryKind::Symlink),
            Err("overlay entry is a symlink")
        );
        assert_eq!(
            overlay.entry("", &[0xff], EntryKind::Dir),
            Err("overlay entry name is not utf-8")
        );
        assert_eq!(
            overlay.entry("", b".wh..wh..opq", EntryKind::File { len: 1 }),
            Err("invalid opaque directory marker")
        );
        assert_eq!(
            overlay.entry("", b".wh.", EntryKind::File { len: 0 }),
            Err("invalid whiteout marker")
        );
        assert_eq!(
            overlay.entry("", b".wh.x", EntryKind::Dir),
            Err("invalid whiteout marker")
        );
        assert_eq!(
            overlay.entry("", b"tty", EntryKind::CharDevice { rdev: 5 }),
            Err("overlay entry is not a whiteout")
        );
        assert_eq!(
            overlay.entry("", b"fifo", EntryKind::Other),
            Err("overlay entry is not a plain file")
        );
        assert_eq!(
            overlay.entry("", b"a:b", EntryKind::File { len: 1 }),
            Err("sandbox virtual path contains drive or stream separator")
        );
    }

    /// The twin of SECOND-READING MED `guest_frame.rs:326` (old `overlay.rs` spooled a file before its write was
    /// kept): a file whose spool the caller never closed is a write of no list of changes.
    #[test]
    fn a_file_is_a_write_only_after_its_spool_closed() {
        let mut overlay = OverlayChanges::new(GuestMount::Workspace);
        let Ok(EntryStep::SpoolFile(new)) = overlay.entry("", b"new.rs", EntryKind::File { len: 9 }) else {
            panic!()
        };
        assert_eq!(overlay.clone().into_changes(), [], "the spool did not close: nothing is kept");
        assert_eq!(overlay.spool_closed(&path("/mnt/workspace/other.rs")), Err("overlay file is not spooling"));
        assert_eq!(overlay.spool_closed(&new), Ok(()));
        assert_eq!(overlay.spool_closed(&new), Err("overlay file is not spooling"), "once");
        assert_eq!(overlay.into_changes(), [ProposedChange::Write(new)]);
    }

    #[test]
    fn the_first_present_opaque_attribute_decides_and_only_y_reads_opaque() {
        assert_eq!(opaque_from_attributes([None, None]), Ok(false));
        assert_eq!(opaque_from_attributes([None, Some(b"y")]), Ok(true));
        assert_eq!(
            opaque_from_attributes([Some(b"n"), Some(b"y")]),
            Err("invalid overlay opaque xattr")
        );
        assert_eq!(
            opaque_from_attributes([Some(b"yy"), None]),
            Err("invalid overlay opaque xattr")
        );
    }
}
