//! Copies and the cold unit in a test's vault (objective 52, piece A3: copies and the cold unit of a moved thing):
//! every copy of a large file and of the body of a row as the open vault's Store keeps it, each with its file, its
//! bytes there, when it was last read good and whether it counts as missing ([`Vault::file_copies`],
//! [`Vault::text_copies`]); and one byte of a file of the closed vault's folder changed, or the file taken away,
//! as a disk that went bad leaves a copy ([`Machine::change_one_byte_of`], [`Machine::take_away`]), or set aside and
//! put back ([`Machine::set_aside`], [`Machine::put_back`]) so that each copy is read alone.

use crate::{Machine, Vault};
use core_gate::tier_of::pair_kept;
use core_pack_api::rows::store::{BlobHash, RowKey};
use core_pack_api::tier_of::Pair;

/// One copy of a thing, as the open vault's Store keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopySeen {
    /// The packing and the place of the copy.
    pub pair: Pair,
    /// The name of its file in the Store's folder; `None` for a copy in memory, and for bytes as they were staged.
    pub file: Option<String>,
    /// The bytes of the copy at its place.
    pub bytes: u64,
    /// The moment it was last read good (its content hashed), on the vault's clock; 0: not since it was staged.
    pub last_read_good: u64,
    /// True while it counts as missing: it did not open, or a piece of it did not, at a read since the open.
    pub missing: bool,
}

impl Vault {
    /// Every copy of the large bytes `hash`, in the order a read takes them. Empty when no row uses them.
    pub fn file_copies(&mut self, hash: &BlobHash) -> Vec<CopySeen> {
        let store = &self.host().gate().store;
        let Some(kept) = store.large_kept(hash) else {
            return Vec::new();
        };
        let listed = store.large_list_in_memory().unwrap_or_default();
        let entry = listed.iter().find(|entry| entry.hash == *hash);
        let file = |at: usize| -> Option<String> {
            let copy = entry.and_then(|entry| entry.copies.get(at));
            copy.and_then(|copy| copy.file.clone())
        };
        let copies = kept.copies.iter().enumerate();
        let seen = copies.map(|(at, copy)| CopySeen {
            pair: pair_kept(&copy.pair),
            file: file(at),
            bytes: copy.bytes,
            last_read_good: copy.last_read_good,
            missing: copy.missing,
        });
        seen.collect()
    }

    /// Every copy of the body of the row at `key`, in the order a read takes them: each a file of bodies of its
    /// own. Empty for a body that lies in the page of its row, and where there is no such row.
    pub fn text_copies(&mut self, key: &RowKey) -> Vec<CopySeen> {
        let Some(kept) = self.host().gate().store.text_kept(key) else {
            return Vec::new();
        };
        let copies = kept.copies.iter().zip(&kept.files);
        let seen = copies.map(|(copy, file)| CopySeen {
            pair: pair_kept(&copy.pair),
            file: Some(file.clone()),
            bytes: copy.bytes,
            last_read_good: copy.last_read_good,
            missing: copy.missing,
        });
        seen.collect()
    }
}

impl Machine {
    /// Changes ONE BYTE in the middle of the file `name` of the CLOSED vault's Store folder: what a disk that went
    /// bad does to a copy. The file keeps its name and its length.
    pub fn change_one_byte_of(&self, name: &str) {
        let file = self.data().join(name);
        let mut bytes = std::fs::read(&file).expect("the copy's file lies in the folder");
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x55;
        std::fs::write(&file, bytes).expect("the folder is written");
    }

    /// Takes the file `name` out of the CLOSED vault's Store folder: a copy that is not there any more.
    pub fn take_away(&self, name: &str) {
        std::fs::remove_file(self.data().join(name)).expect("the copy's file lies in the folder");
    }

    /// Sets the file `name` of the CLOSED vault's Store folder aside, out of that folder, as it is: the Store
    /// opened next finds no such copy. [`Machine::put_back`] brings it back.
    pub fn set_aside(&self, name: &str) {
        let aside = self.folder().join(format!("aside.{name}"));
        std::fs::rename(self.data().join(name), aside).expect("the copy's file lies in the folder");
    }

    /// Puts the file `name` that was set aside back into the CLOSED vault's Store folder.
    pub fn put_back(&self, name: &str) {
        let aside = self.folder().join(format!("aside.{name}"));
        std::fs::rename(aside, self.data().join(name)).expect("the copy's file was set aside");
    }
}
