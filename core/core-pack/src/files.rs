// PORTED FROM crates/oneiron/src/skill/pack_load.rs, crates/oneiron/src/skill_hub/pack_catalog/hooks.rs @ fc850abbb26
//! The door that serves one pack's file to a reader (brief 19, PACK-FILES). A file is named by its pack and its
//! declared path, never by a path of a repository (PK14); what is served is the file the pin in force declares, with
//! that pin, so a reader knows which version it read (PK12); bytes that are not the declared ones are never served,
//! and bytes that are not here are a visible absence, not an empty file. The core does not read the file: the Gate
//! fetches the bytes by hash and checks the reader's Grant; Pack says which file, at which pin, and whether the bytes
//! are the ones pinned, and the version of the catalogue row it was read from for the reader's read set (PK15).

use crate::catalogue::{CatalogueRow, PackState, row_key};
use crate::declaration::{ContentHash, FileDecl, Pin};
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::store::{Expected, Row, RowKey};

/// A file of a pack at the pin in force: the pin it was read at, the declared file, and the version of the catalogue
/// row it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackFile {
    pub pin: Pin,
    pub file: FileDecl,
    /// The catalogue row's version as the reader observed it (PK15): the entry of the read set.
    pub observed: Id,
}

impl PackFile {
    /// The entry an act that read this file puts in its read set: its batch commits only while the catalogue row is
    /// the one it was read from, so a hook's or a body's output never rests on a file of a pin no longer in force.
    pub fn read_set(&self) -> (RowKey, Expected) {
        (row_key(&self.pin.name), Expected::Version(self.observed))
    }
}

/// The file `path` of the pack `pack`, as the pin in force declares it, judged on the catalogue row the Gate read
/// (`read_row`, in the reader's view). A pack that is not active, a path its declaration does not list, or a catalogue
/// row with no pin in force is refused, each with its own word.
pub fn file_in_force(pack: &Name, read: Option<&(Row, CatalogueRow)>, path: &str) -> Result<PackFile, Refusal> {
    let (found, row) = read.ok_or_else(|| Refusal::new(words::NOT_INSTALLED, format!("the pack {pack} is not installed in this vault")))?;
    if row.name() != pack {
        return Err(Refusal::new(words::NOT_INSTALLED, format!("the catalogue row read is of the pack {}, not of {pack}", row.name())));
    }
    if row.state != PackState::Active {
        return Err(Refusal::new(words::NOT_INSTALLED, format!("the pack {pack} is not active here ({:?}), so its files are not served", row.state)));
    }
    let pin = row.pin_in_force().ok_or_else(|| {
        Refusal::new(words::NOT_INSTALLED, format!("the machines of this vault have no version of {pack} in common yet"))
    })?;
    let decl = row.declaration(&pin.hash)?;
    let file = decl.files.into_iter().find(|f| f.path == path).ok_or_else(|| {
        Refusal::new(words::FILE_NOT_DECLARED, format!("the pack {pack} at {} declares no file {path:?}", pin.version))
    })?;
    Ok(PackFile { pin, file, observed: found.version() })
}

/// The bytes to serve for a file, given what the Gate found under its hash: the declared bytes, or a refusal. No
/// bytes here is its own word (the body or the file has not arrived on this machine); bytes of another hash or length
/// are never served as the file.
pub fn serve<'a>(file: &PackFile, bytes: Option<&'a [u8]>) -> Result<&'a [u8], Refusal> {
    let Some(bytes) = bytes else {
        return Err(Refusal::new(
            words::FILE_BYTES_MISSING,
            format!("the bytes of {} of {} are not on this machine", file.file.path, file.pin.name),
        ));
    };
    if bytes.len() as u64 != file.file.len || ContentHash::of(bytes) != file.file.hash {
        return Err(Refusal::new(
            words::FILE_BYTES_NOT_PINNED,
            format!("the bytes found for {} of {} are not the ones its pin declares", file.file.path, file.pin.name),
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
