//! How one copy of a thing is packed and where it lies (objective 52, row `a-program-names-the-tier-of-a-thing`,
//! piece A1, a large file moves).
//!
//! A *packing* is a codec, its level, a piece size, and whether a thing is packed with its World or project as one
//! unit that wakes whole. A *place* is memory or the store's folder. A pair of the two is ONE COPY, and place and
//! packing do not know each other: a place holds sealed pieces as bytes and never unpacks them.
//!
//! A large file kept as a copy in the folder is one file of pages of its own ([`super::file`]), each page ONE PIECE
//! of the plain bytes: packed as the copy's packing says (what packing does not shrink is kept raw), THEN sealed
//! alone under the file's name and the piece's number, with the hash of its sealed bytes in the file's index. So a
//! copy opens a piece at a time, a piece that is not what was written is never read as content, and an erase that
//! removes the file removes every piece. The content hash is of the plain bytes in every packing.

use super::PART_LARGE;
use super::file::{
    Codec, Entry, FileName, Held, Packing, PageFile, Slot, Unread, Written, write_run,
};
use crate::BlobHash;
use crate::files::StoreFiles;
use core_base::register::{Name, Refusal};
use core_secret::FileKey;
use serde::{Deserialize, Serialize};

/// The table every piece of a large file is filed under, in its own file.
const TABLE_PIECES: Name = Name::new("store.large_piece");
/// A copy that is not cut for its packing ("the thing whole") is still sealed in pieces of this size.
const WHOLE_PIECE: usize = 4 * 1024 * 1024;

/// The codec of a packing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PackCodec {
    /// Not packed.
    Plain,
    Zstd,
}

/// The packing of one copy. Only a packing the Store can keep is built ([`CopyPacking::new`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CopyPacking {
    codec: PackCodec,
    level: i32,
    piece_bytes: u64,
    one_unit: bool,
}

impl CopyPacking {
    /// The smallest and the largest piece a packed copy is cut in.
    pub const SMALLEST_PIECE: u64 = 1024;
    pub const LARGEST_PIECE: u64 = 64 * 1024 * 1024;

    /// The packing with this codec at `level`, in pieces of `piece_bytes`; `one_unit`: with its World or project
    /// as one unit. `None` for a packing the Store keeps no copy in: zstd outside its levels 1 to 22 or with a
    /// piece outside [`Self::SMALLEST_PIECE`] to [`Self::LARGEST_PIECE`]; not packed at a level other than 0 or
    /// with a piece above the largest (0: the thing whole).
    pub fn new(
        codec: PackCodec,
        level: i32,
        piece_bytes: u64,
        one_unit: bool,
    ) -> Option<CopyPacking> {
        let kept = match codec {
            PackCodec::Plain => level == 0 && piece_bytes <= Self::LARGEST_PIECE,
            PackCodec::Zstd => {
                (1..=22).contains(&level)
                    && (Self::SMALLEST_PIECE..=Self::LARGEST_PIECE).contains(&piece_bytes)
            }
        };
        kept.then_some(CopyPacking {
            codec,
            level,
            piece_bytes,
            one_unit,
        })
    }

    pub fn codec(&self) -> PackCodec {
        self.codec
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    /// The size of a piece, in bytes (0: the thing whole).
    pub fn piece_bytes(&self) -> u64 {
        self.piece_bytes
    }

    pub fn one_unit(&self) -> bool {
        self.one_unit
    }

    /// The plain bytes of one piece of a copy packed so.
    fn piece(&self) -> usize {
        match self.piece_bytes {
            0 => WHOLE_PIECE,
            bytes => bytes as usize,
        }
    }

    /// The packing of the file of pages that holds a copy packed so.
    pub(crate) fn of_pages(&self) -> Packing {
        let codec = match self.codec {
            PackCodec::Plain => Codec::Stored,
            PackCodec::Zstd => Codec::Zstd,
        };
        Packing {
            codec,
            level: self.level,
            piece_bytes: self.piece() as u32,
            dictionary: None,
        }
    }
}

/// Where one copy lies: in memory, or in the store's own folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CopyPlace {
    Memory,
    Folder,
}

/// One copy of a thing: how it is packed, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CopyPair {
    pub packing: CopyPacking,
    pub place: CopyPlace,
}

impl CopyPair {
    /// How large bytes lie before their first move: sealed whole and not packed, in the folder, as the commit that
    /// staged them left them.
    pub const AS_STAGED: CopyPair = CopyPair {
        packing: CopyPacking {
            codec: PackCodec::Plain,
            level: 0,
            piece_bytes: 0,
            one_unit: false,
        },
        place: CopyPlace::Folder,
    };
}

/// One copy of a large file, as the Store says it is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyKept {
    pub pair: CopyPair,
    /// The bytes of the copy at its place (in the folder: of its file on the disk).
    pub bytes: u64,
    /// The moment it was last read good (its content hashed): at a move, as whoever moved it said, or at a read
    /// since, at the moment last told the store; 0: not since it was staged. A read marks it in memory and the
    /// marks reach the list's head in batches, so after a stop it may be older than the last good read.
    pub last_read_good: u64,
    /// True while the copy COUNTS AS MISSING: it did not open, or a piece of it did not, at a read since the open.
    /// The next good copy answers and the mover writes this one again; nothing is removed for it.
    pub missing: bool,
}

/// How a large file is kept: its copies, in the order a read takes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LargeKept {
    /// Its bytes, not packed. For bytes that never moved, those of their one sealed file (the seal's few with them).
    pub plain_bytes: u64,
    /// True once a move made it an entry of the list of the journal's head.
    pub listed: bool,
    pub copies: Vec<CopyKept>,
}

/// How the body of one row is kept (piece A2 of `a-program-names-the-tier-of-a-thing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextKept {
    /// The bytes of the body, not packed.
    pub plain_bytes: u64,
    /// `None`: the body lies in the page of its row. Else the file of bodies it left its page for: how that is
    /// packed and where, the bytes of the whole file on the disk (it holds every body moved with this one), and
    /// the moment it was read back good.
    pub away: Option<CopyKept>,
    /// The name of that file in the folder (`oneiron.pages.<hex>`).
    pub file: Option<String>,
    /// EVERY COPY of the file of bodies, in the order a read takes them (`away` is the first), each with the bytes
    /// of its own file, its own last good read and whether it counts as missing; empty for a body in its page.
    pub copies: Vec<CopyKept>,
    /// The names of the copies' files in the folder, in that order.
    pub files: Vec<String>,
}

/// What a move of texts left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextsMoved {
    /// How many bodies moved: out of their pages, into them again, or into a file packed another way.
    pub moved: u64,
    /// The bytes on the disk of the files that held them before the move, and of the files written from those.
    pub bytes_before: u64,
    pub bytes: u64,
}

/// What a move of a large file left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargeMoved {
    /// The bytes its copies took in the folder before the move, and after it.
    pub bytes_before: u64,
    pub bytes: u64,
}

/// One copy of a large file as the list names it (a proof's reading of the list in memory and of
/// the journal's head on the disk).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LargeListCopy {
    pub place: CopyPlace,
    pub packing: Option<CopyPacking>,
    /// The copy's file name in the folder (`oneiron.pages.<hex>`); `None` for a copy in memory.
    pub file: Option<String>,
    pub bytes: u64,
    pub last_read_good: u64,
}

/// One large file as the list names it (a proof's reading of the list in memory and of the
/// journal's head on the disk).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LargeListEntry {
    pub hash: BlobHash,
    pub plain_bytes: u64,
    pub copies: Vec<LargeListCopy>,
}

fn piece_slot(number: u32) -> Slot {
    Slot {
        part: PART_LARGE,
        table: TABLE_PIECES,
        key: number.to_be_bytes().to_vec(),
    }
}

/// Writes `plain` as one file of pieces, whole and flushed under its temporary name
/// ([`super::file::put_in_place`] gives it its own): each piece packed as `packing` says and then sealed alone.
pub(crate) fn write_pieces(
    files: &dyn StoreFiles,
    key: &FileKey,
    name: FileName,
    packing: &CopyPacking,
    plain: &[u8],
) -> Result<Written, Refusal> {
    let mut pieces: Vec<&[u8]> = plain.chunks(packing.piece()).collect();
    if pieces.is_empty() {
        pieces.push(&[]);
    }
    let mut run = pieces.into_iter().enumerate().map(|(number, piece)| {
        let entry = Entry {
            seq: 0,
            held: Held::Bytes(piece.to_vec()),
        };
        Ok((piece_slot(number as u32), entry))
    });
    write_run(files, key, name, packing.of_pages(), false, &mut run)
}

/// Reads the file of pieces `name` back whole, each piece checked against the hash its index names, opened under
/// its own number and unpacked, and the whole against the hash of its content. A copy that does not give exactly
/// the bytes of `hash` is an [`Unread`], never content.
pub(crate) fn read_pieces(
    files: &dyn StoreFiles,
    key: &FileKey,
    name: FileName,
    hash: &BlobHash,
) -> Result<Vec<u8>, Unread> {
    let file = PageFile::open(files, key, name)?;
    let no_piece = || {
        Unread::Damaged(format!(
            "the file of pieces {} holds what is no piece",
            name.short()
        ))
    };
    let entries = file.entries();
    let mut plain = Vec::new();
    for (number, next) in file.ahead(files, key, None).enumerate() {
        let (slot, entry) = next?;
        match entry.held {
            Held::Bytes(piece) if slot == piece_slot(number as u32) => {
                if number == 0 {
                    if entries <= 1 {
                        plain = piece;
                        continue;
                    }
                    let estimated = piece.len().saturating_mul(entries as usize);
                    let _ = plain.try_reserve(estimated);
                }
                plain.extend_from_slice(&piece);
            }
            _ => return Err(no_piece()),
        }
    }
    if BlobHash::of(&plain) != *hash {
        return Err(Unread::Damaged(format!(
            "the pieces of the file {} do not have the hash of their content",
            name.short()
        )));
    }
    Ok(plain)
}
