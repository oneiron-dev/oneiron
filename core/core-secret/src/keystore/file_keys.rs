//! The file key found before the store opens (second pass, gate-g6-2), and the seals of an image
//! and an archive beside the seal of a store file (replica-copies-7).
//!
//! The first pass kept a file key by "the store's id". The storage id is a row inside the store the
//! key opens, so the key could not be found before the store was open; the Gate keyed it by the
//! folder's absolute path instead, and a store moved to another folder no longer opened. Here a
//! file key is made with a NAME of its own ([`FileKeyName`], random, not secret), and the name is
//! kept beside the store's files, outside its sealed journal, in the file
//! [`FILE_KEY_NAME_FILE`]. The name travels with the folder; the key stays in this machine's
//! keystore, so a copy of the folder opens only where its key is.

use super::{FileKey, Keystore, io_refusal};
use crate::envelope::{Secret32, open_with, seal_with};
use crate::{FileKeyName, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;

/// The file in a store's folder that holds its file key's name (hex text, one line). Not secret.
pub const FILE_KEY_NAME_FILE: &str = "secret.file_key_name";
const FILE_KEY_NAME_NEXT: &str = "secret.file_key_name.next";

/// The purpose a store's image is sealed for.
pub const PURPOSE_IMAGE_SEAL: Purpose = Purpose::new("secret.image_seal");
/// The purpose an archive's part is sealed for.
pub const PURPOSE_ARCHIVE_SEAL: Purpose = Purpose::new("secret.archive_seal");

/// What a seal beside the store file's own is for. Each has a purpose of its own, so an image can
/// never be opened as a piece of a store file, nor an archive's part as an image (replica-copies-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealPurpose {
    /// An image of a store (Replica: a saved image, a legal copy, the image a new home opens).
    Image,
    /// A part of an archive taken out of the vault.
    Archive,
}

impl SealPurpose {
    pub fn purpose(self) -> Purpose {
        match self {
            SealPurpose::Image => PURPOSE_IMAGE_SEAL,
            SealPurpose::Archive => PURPOSE_ARCHIVE_SEAL,
        }
    }
}

impl FileKey {
    /// Seals `plain` for `purpose`, bound to `binding` (the image's or the archive part's own id);
    /// the same binding must be given to [`FileKey::open_for`].
    pub fn seal_for(&self, purpose: SealPurpose, binding: &[u8], plain: &[u8]) -> Vec<u8> {
        seal_with(&self.key, purpose.purpose(), binding, plain).into_bytes()
    }

    /// Opens what [`FileKey::seal_for`] sealed. `None` for another purpose, binding or key, a piece
    /// of a store file, changed bytes, or an unknown format.
    pub fn open_for(&self, purpose: SealPurpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        open_with(&self.key, purpose.purpose(), binding, sealed)
    }
}

impl FileKeyName {
    /// The text kept in [`FILE_KEY_NAME_FILE`].
    pub fn to_text(&self) -> String {
        self.0.to_hex()
    }
    /// Reads the text of [`FileKeyName::to_text`].
    pub fn from_text(text: &str) -> Option<FileKeyName> {
        let t = text.trim();
        if t.len() != 66 || !t.is_ascii() {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..33)
            .map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok())
            .collect();
        let id = Id::from_stored(&bytes?)?;
        (id.to_hex() == t).then_some(FileKeyName(id))
    }
}

impl Keystore {
    /// Makes a new file key with a name of its own, and keeps it (saved before the name is given
    /// out, so a name never points at a key that is not kept).
    pub fn new_file_key(&mut self) -> Result<(FileKeyName, FileKey), Refusal> {
        let name = FileKeyName::of(&[&crate::envelope::fresh_bytes32()]);
        let key = Secret32::fresh();
        let out = FileKey { key: key.0 };
        self.file_keys.insert(name.id(), key);
        self.changed()?;
        Ok((name, out))
    }

    /// The file key of this name. Refused with `secret.file_key_unknown` when this keystore does
    /// not keep it (the folder came from another machine, or the key was never made here).
    pub fn file_key_named(&self, name: &FileKeyName) -> Result<FileKey, Refusal> {
        self.file_keys
            .get(&name.id())
            .map(|k| FileKey { key: k.0 })
            .ok_or_else(|| {
                Refusal::new(
                    words::FILE_KEY_UNKNOWN,
                    format!(
                        "no file key named {} is kept on this machine",
                        name.0.short()
                    ),
                )
            })
    }

    /// The names of every file key kept in this keystore, in key order.
    /// A [`FileKeyName`] is a random public identifier, never key material.
    pub fn file_key_names(&self) -> Vec<FileKeyName> {
        self.file_keys.keys().copied().map(FileKeyName).collect()
    }

    /// The file key of the store in `folder`, found BEFORE the store opens (step 2, 4.5: "Secret
    /// gets or makes the key for the files. The Store opens"). The name is read from
    /// [`FILE_KEY_NAME_FILE`] in the folder; an empty or absent folder gets a new key, and its name
    /// is written there (after the key is saved). A folder that holds files but no name is refused
    /// with `secret.file_key_name_missing`: a new key would never open them.
    // TRIAL[secret-19]: Secret writes one file into the store's folder, which is otherwise the Store's; a store made under the first pass's key by path has no name and is refused.
    pub fn file_key_for_folder(
        &mut self,
        folder: &Path,
    ) -> Result<(FileKeyName, FileKey), Refusal> {
        let path = folder.join(FILE_KEY_NAME_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => {
                let name = FileKeyName::from_text(&text).ok_or_else(|| {
                    Refusal::new(
                        words::FILE_KEY_NAME_UNREADABLE,
                        "the file key's name beside the store does not read",
                    )
                })?;
                let key = self.file_key_named(&name)?;
                Ok((name, key))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if folder_holds_files(folder)? {
                    return Err(Refusal::new(
                        words::FILE_KEY_NAME_MISSING,
                        "the store's folder holds files and no file key's name; a new key would not open them",
                    ));
                }
                fs::create_dir_all(folder).map_err(|e| io_refusal("make the store's folder", e))?;
                let (name, key) = self.new_file_key()?;
                write_name(folder, &name)?;
                Ok((name, key))
            }
            Err(e) => Err(io_refusal("read the file key's name", e)),
        }
    }
}

fn folder_holds_files(folder: &Path) -> Result<bool, Refusal> {
    match fs::read_dir(folder) {
        Ok(mut entries) => {
            Ok(entries.any(|e| e.is_ok_and(|e| e.file_name() != FILE_KEY_NAME_NEXT)))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_refusal("list the store's folder", e)),
    }
}

/// Writes the name beside the old one, then renames it over: the name is there whole, or not.
fn write_name(folder: &Path, name: &FileKeyName) -> Result<(), Refusal> {
    let next = folder.join(FILE_KEY_NAME_NEXT);
    let mut f = File::create(&next).map_err(|e| io_refusal("write the file key's name", e))?;
    f.write_all(format!("{}\n", name.to_text()).as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| io_refusal("write the file key's name", e))?;
    fs::rename(&next, folder.join(FILE_KEY_NAME_FILE))
        .map_err(|e| io_refusal("place the file key's name", e))?;
    super::sync_folder(folder).map_err(|e| {
        io_refusal(
            "flush the store's folder after placing the file key's name",
            e,
        )
    })
}
