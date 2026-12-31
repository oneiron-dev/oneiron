//! A version's pinned files: the `SKILL.md` it keeps and the companion tree beside it, read back
//! as the content hash names them.

use super::read::file_bytes;
use super::{Act, Version, content_hash, files_visible_at, no_such_skill, refuse};
use crate::forms::FilePart;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;

/// The files of one version, whole. [`PinnedFiles::read`] is the one way to make it, and it gives
/// only files that make the version's own hash: a part of a tree is never handed out as the tree.
pub(crate) struct PinnedFiles {
    text: String,
    files: Vec<FilePart>,
}

impl PinnedFiles {
    pub fn read(act: &Act, version: &Version) -> Result<PinnedFiles, Refusal> {
        let text = text(act, version)?;
        let mut files = Vec::new();
        // In key order: a file's number is its place in the byte order of the version's paths.
        for (number, file) in files_visible_at(act.view, &act.cx.place, version.id) {
            let bytes = file_bytes(act, version.id, number, &file)?;
            files.push(FilePart {
                path: file.path,
                bytes,
            });
        }
        if content_hash(&text, &files) != version.meta.hash {
            let why = "the files kept of this version do not make its hash";
            return refuse(words::HASH_MOVED, why);
        }
        Ok(PinnedFiles { text, files })
    }

    /// The `SKILL.md`, and the files beside it in the byte order of their paths.
    pub fn into_parts(self) -> (String, Vec<FilePart>) {
        (self.text, self.files)
    }
}

/// The `SKILL.md` a version keeps.
pub(crate) fn text(act: &Act, version: &Version) -> Result<String, Refusal> {
    let kept = act.memory().read_document(act.view, EntityId(version.id));
    kept.ok_or_else(no_such_skill)
}
