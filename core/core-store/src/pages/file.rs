//! One file of pages: a sorted run, written once and never changed.
//!
//! The file lies in the store's folder as `oneiron.pages.<name>`, the name sixteen random bytes
//! in hex, drawn when the file is begun and handed in. It holds:
//! - a front of fixed length, plain: what the file is, its name, and where its head and its
//!   index lie, with a check of its own (a file cut short has no whole front, or a front that
//!   names bytes the file does not have);
//! - the head, sealed: the format, the packing (codec, level, piece size) and whether the file is
//!   made from rows (a kept index, which the rows can make again) or holds rows themselves;
//! - the dictionary, sealed, in a file of many compressed pages: what its pages say again and again, each in
//!   another page (an id, a stamp, the names of the fields), trained from the file's own first pages when it is
//!   written. The head's packing names it. Every page is compressed with it and still opens alone, given the
//!   file's dictionary; a file written again (a merge, an erase) trains its own from what it holds;
//! - the pages, each about [`PIECE_BYTES`] plain: packed as the head says, then sealed alone;
//! - the index, sealed: for each page its first slot, its place in the file, its plain length and
//!   the hash of its sealed bytes; the last slot, the commits the file spans, and the filter.
//!
//! Every piece is sealed with [`FileKey::seal_for`] bound to the file's own name and the piece's
//! number. A file begun again has another name, so no number comes twice under the file key,
//! whatever was cut short; every seal draws fresh randomness besides.
//!
//! A page says each table's name, each kind, each place, each stamp and each list of readers
//! once, and its entries name them by number: the rows of one act repeat about 240 bytes of them
//! each.
//!
//! Three things are asked of a file, and nothing else reaches its bytes: write a sorted run
//! ([`write_run`], [`put_in_place`]), read at a key ([`PageFile::page_of`], then
//! [`PageFile::read_page`] or, for the pages of many keys together, [`PageFile::read_pages`]),
//! and read ahead ([`PageFile::ahead`], or [`PageFile::past`] for a pass that goes on past what
//! it cannot read and says so). A page that cannot be read or does not open is an [`Unread`],
//! never "not here".

use crate::files::StoreFiles;
use crate::{Row, Stamp, words};
use core_base::fingerprint::file_hash;
use core_base::register::{Name, Refusal};
use core_rows::readers::Readers;
use core_rows::scope::Place;
use core_secret::{FileKey, SealPurpose};
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::collections::{HashMap, VecDeque};
use std::io::{self, Write};

/// The name of a file of pages in the store's folder begins so.
pub(crate) const FILE_PREFIX: &str = "oneiron.pages.";
const TMP_SUFFIX: &str = ".tmp";
const MAGIC: &[u8; 8] = b"1ironpgs";
/// The format of a file of pages, said in its head.
const FORMAT: u8 = 1;
/// The front: the magic, the name, the length of the head, the place and the length of the
/// index, and the first four bytes of the hash of all of that.
const FRONT: usize = 8 + 16 + 4 + 8 + 4 + 4;
const FRONT_CHECKED: usize = FRONT - 4;
/// The head and the index are sealed under numbers no page has.
const HEAD_NUMBER: u64 = u64::MAX;
const INDEX_NUMBER: u64 = u64::MAX - 1;
const DICTIONARY_NUMBER: u64 = u64::MAX - 2;
/// What every binding of a piece begins with, so that it is never the binding of another seal.
const BOUND_TO: &[u8; 16] = b"core-store pages";
/// The first byte under a page's seal: its plain bytes as they are, or one zstd frame of them.
const STORED: u8 = 0;
const ZSTD: u8 = 1;
/// One zstd frame of them that opens with the file's dictionary.
const ZSTD_DICTIONARY: u8 = 2;
/// A page is cut once it holds about this many plain bytes.
pub(crate) const PIECE_BYTES: u32 = 16 * 1024;
const ZSTD_LEVEL: i32 = 3;
/// A file's dictionary is no longer than this: about one page, held in memory while the file is open.
const DICTIONARY_BYTES: usize = 16 * 1024;
/// A file whose pages hold fewer plain bytes than this gets no dictionary: what a small file would win is
/// less than the dictionary and what holding it open costs.
const DICTIONARY_FROM: usize = 512 * 1024;
/// The dictionary is trained from the first pages of the file, this many plain bytes of them at most: they
/// wait in memory until it is trained, and every later page is packed and written as it fills.
const SAMPLE_BYTES: usize = 2 * 1024 * 1024;
/// How many pages are asked of the disk together: a page alone took 0.17 ms on a busy disk,
/// eight side by side 0.03 ms each.
pub(crate) const TOGETHER: usize = 8;
/// A whole-file open keeps at most two lots waiting per opener, besides the one it is making.
const LOT: u32 = 32;
const LOTS_WAITING: usize = 2;
const OPENERS: usize = 8;
const FILTER_BITS_A_SLOT: usize = 10;
const FILTER_HASHES: u8 = 7;

/// The random name of one file of pages: sixteen bytes drawn for it alone, handed to
/// [`write_run`] by whoever may draw (the Store draws nothing itself). Not secret: it is the
/// file's name in the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) struct FileName(pub [u8; 16]);

impl FileName {
    fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The file's name in the store's folder.
    pub fn on_disk(&self) -> String {
        format!("{FILE_PREFIX}{}", self.hex())
    }

    /// The name the file is written under until it is whole.
    pub fn tmp_on_disk(&self) -> String {
        format!("{}{TMP_SUFFIX}", self.on_disk())
    }

    /// The first of the name, for a refusal's text.
    pub fn short(&self) -> String {
        self.hex()[..8].to_string()
    }

    /// The name of the file of pages that lies in the folder as `on_disk`; `None` for any other
    /// file, one still under its temporary name included.
    pub fn of_file(on_disk: &str) -> Option<FileName> {
        let hex = on_disk.strip_prefix(FILE_PREFIX)?;
        if hex.len() != 32 || !hex.is_ascii() {
            return None;
        }
        let mut name = [0; 16];
        for (i, byte) in name.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(FileName(name))
    }
}

/// What an entry is filed under: its part (rows, the entries of an index, markers, the uses of
/// large bytes, the feed), then its table, then its key. A file is in the order of its slots.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Slot {
    pub part: u8,
    pub table: Name,
    pub key: Vec<u8>,
}

/// What a slot holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// A row, its bytes untouched.
    Row(Row),
    /// Bytes of the Store's own (an index entry, a marker, a use of large bytes, a feed item).
    Bytes(Vec<u8>),
    /// Nothing any more: what an older file holds under this slot is gone.
    Gone,
}

/// A row whose BODY LEFT ITS PAGE (objective 52, piece A2), as the slot of the row holds it: its kind,
/// place, stamp and readers, and where the body is found again ([`BodyAt`]). The slot of a row holds
/// no other bytes, so [`Held::Bytes`] under the part of the rows is this and nothing else.
#[derive(Serialize, Deserialize)]
struct Left {
    kind: String,
    place: Place,
    stamp: Stamp,
    readers: Option<Readers>,
    hash: [u8; 32],
    bytes: u64,
}

/// The row without its body, and where the body lies, when `bytes` under `slot` are of a row whose
/// body left its page.
fn left_in(slot: &Slot, bytes: &[u8]) -> Option<(Row, BodyAt)> {
    if slot.part != super::PART_ROWS {
        return None;
    }
    let left: Left = core_rows::form::decode(bytes).ok()?;
    let kind = Name::parse(&left.kind).ok()?;
    let row = Row::new(kind, left.place, left.stamp, Vec::new()).with_readers(left.readers);
    let at = BodyAt {
        hash: left.hash,
        bytes: left.bytes,
    };
    Some((row, at))
}

impl Held {
    /// What the slot of `row` holds when its body left its page for a file of bodies: the row's
    /// kind, place, stamp and readers stay here, and the bytes lie there under the row's own key.
    pub(crate) fn away(row: &Row, at: BodyAt) -> Result<Held, Refusal> {
        let left = Left {
            kind: row.kind.as_str().to_string(),
            place: row.place.clone(),
            stamp: row.stamp.clone(),
            readers: row.readers.clone(),
            hash: at.hash,
            bytes: at.bytes,
        };
        match core_rows::form::encode(&left) {
            Ok(bytes) => Ok(Held::Bytes(bytes)),
            Err(_) => {
                let why = "a row whose body left its page does not encode";
                Err(Refusal::new(words::IO, why.to_string()))
            }
        }
    }

    /// True when `slot` is of a row and holds no row and no mark "gone": a row whose body left.
    pub(crate) fn is_left(&self, slot: &Slot) -> bool {
        slot.part == super::PART_ROWS && matches!(self, Held::Bytes(_))
    }

    /// The row without its body, and where the body lies, when this is a row whose body left its
    /// page ([`Held::away`]).
    pub(crate) fn left(&self, slot: &Slot) -> Option<(Row, BodyAt)> {
        match self {
            Held::Bytes(bytes) => left_in(slot, bytes),
            _ => None,
        }
    }
}

/// Where the body of a row that left its page is found again: by the hash of its plain bytes and their length. The
/// file of bodies holds it under the row's table and key, with the commit of the row's entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BodyAt {
    pub hash: [u8; 32],
    pub bytes: u64,
}

/// One entry of a file: what its slot holds, and the commit that put it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub seq: u64,
    pub held: Held,
}

/// Why bytes of a file were not given. Never "not here": a reader that gets one ends its act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The bytes could not be read, or are not what was written: they do not have the hash the
    /// index names, do not open under the key, the file's name and their number, or do not
    /// unpack to what they name.
    Damaged(String),
    /// The file is no longer in the folder: it was removed after the reader's moment was taken.
    Gone(FileName),
    /// The reader's moment is older than an erase that wrote files again: it was let go whole.
    LetGo,
    /// The word index was let go and is not made again yet, and the rows it stands for are too many to answer
    /// from one by one.
    BeingMade,
}

/// What a pass that goes on past what it cannot read is handed for each such stretch of a file
/// ([`PageFile::past`]): the stretch's first slot, the slot it ends before or with, and why.
pub(crate) type Passed<'a> = dyn Fn(&Slot, &Slot, Unread) + 'a;

impl Unread {
    /// What the writer of the store says of it: to a merge or a rewrite, a file that is gone is
    /// damage like bytes that do not open.
    pub fn to_a_writer(&self) -> Refusal {
        match self {
            Unread::Damaged(why) => Refusal::new(words::DAMAGED, why.clone()),
            Unread::Gone(name) => Refusal::new(
                words::DAMAGED,
                format!(
                    "the file of pages {} is no longer in the store's folder",
                    name.short()
                ),
            ),
            Unread::LetGo => Refusal::new(words::DAMAGED, "the moment was let go".to_string()),
            Unread::BeingMade => being_made(),
        }
    }

    /// What a reader that kept a moment is told: a file that is gone, or a moment let go, is an
    /// erase that came since, and the reader reads again at the newest moment.
    pub fn to_a_reader(&self) -> Refusal {
        let gone = |why: String| Refusal::new(words::MOMENT_GONE, why);
        match self {
            Unread::Damaged(why) => Refusal::new(words::DAMAGED, why.clone()),
            Unread::Gone(name) => gone(format!(
                "an erase removed the file of pages {} that this moment read; read again",
                name.short()
            )),
            Unread::LetGo => gone("an erase let this moment go; read again".to_string()),
            Unread::BeingMade => being_made(),
        }
    }
}

fn being_made() -> Refusal {
    let why = "the word index was let go at a full place and is made again; ask again then";
    Refusal::new(words::WORD_INDEX_BEING_MADE, why.to_string())
}

/// How a page is packed before it is sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Codec {
    /// As it is.
    Stored,
    /// One zstd frame, where that is the smaller.
    Zstd,
}

/// The dictionary of one file as its head names it: it lies sealed between the head and the first page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DictionaryAt {
    /// The sealed bytes of it in the file.
    pub len: u32,
    /// The bytes of the dictionary itself.
    pub plain_len: u32,
}

/// The packing of one file, said in its head: a later file may be packed another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Packing {
    pub codec: Codec,
    pub level: i32,
    pub piece_bytes: u32,
    /// The file's own dictionary, which its compressed pages open with. [`write_run`] trains it and names it
    /// here; whoever asks for a packing asks for none.
    pub dictionary: Option<DictionaryAt>,
}

impl Packing {
    /// The packing the Setting `store.compression` asks for.
    pub fn of(compress: bool) -> Packing {
        let codec = if compress { Codec::Zstd } else { Codec::Stored };
        Packing {
            codec,
            level: ZSTD_LEVEL,
            piece_bytes: PIECE_BYTES,
            dictionary: None,
        }
    }
}

/// The head of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Head {
    pub format: u8,
    pub packing: Packing,
    /// True for a file the rows can make again (the entries of a kept index).
    pub made_from_rows: bool,
}

/// A file written whole under its temporary name ([`write_run`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Written {
    pub name: FileName,
    pub made_from_rows: bool,
    /// The bytes of the file on the disk.
    pub bytes: u64,
    /// The plain bytes of its pages, before packing and sealing.
    pub plain_bytes: u64,
    pub pages: u32,
    pub entries: u64,
    /// The oldest and the newest commit of its entries (0 and 0 for a file with none).
    pub oldest: u64,
    pub newest: u64,
}

#[derive(Serialize, Deserialize)]
struct SlotPlain {
    part: u8,
    table: String,
    key: Vec<u8>,
}

impl SlotPlain {
    fn of(slot: &Slot) -> SlotPlain {
        SlotPlain {
            part: slot.part,
            table: slot.table.as_str().to_string(),
            key: slot.key.clone(),
        }
    }

    fn slot(self) -> Option<Slot> {
        Some(Slot {
            part: self.part,
            table: Name::parse(&self.table).ok()?,
            key: self.key,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct PageAt {
    first: SlotPlain,
    at: u64,
    len: u32,
    plain_len: u32,
    hash: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct IndexPlain {
    pages: Vec<PageAt>,
    last: Option<SlotPlain>,
    entries: u64,
    oldest: u64,
    newest: u64,
    filter: Filter,
}

#[derive(Serialize, Deserialize)]
enum HeldPlain {
    Gone,
    Bytes(Vec<u8>),
    Row {
        kind: u32,
        place: u32,
        stamp: u32,
        readers: Option<u32>,
        body: Vec<u8>,
    },
    /// A row whose body left its page: written last, so every page of before reads as it did.
    Away {
        kind: u32,
        place: u32,
        stamp: u32,
        readers: Option<u32>,
        hash: [u8; 32],
        bytes: u64,
    },
}

#[derive(Serialize, Deserialize)]
struct EntryPlain {
    part: u8,
    table: u32,
    key: Vec<u8>,
    seq: u64,
    held: HeldPlain,
}

/// A page as it is packed: what is said once, then the entries that name it by number.
#[derive(Serialize, Deserialize)]
struct PagePlain {
    said: Vec<Vec<u8>>,
    entries: Vec<EntryPlain>,
}

/// The filter of a file: it answers "not here" for nearly every slot the file does not hold,
/// and never for one it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Filter {
    bits: Vec<u8>,
    hashes: u8,
}

/// The marks of one slot in every filter, hashed at the first file whose ends hold the slot and no more than once
/// for the files one read asks.
pub(crate) type Marks = OnceCell<(u64, u64)>;

fn marks_of(slot: &Slot) -> (u64, u64) {
    let table = slot.table.as_str().as_bytes();
    let mut text = Vec::with_capacity(2 + table.len() + slot.key.len());
    text.push(slot.part);
    text.extend_from_slice(table);
    text.push(0);
    text.extend_from_slice(&slot.key);
    let hash = file_hash(&text);
    let part = |from: usize| {
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&hash[from..from + 8]);
        u64::from_le_bytes(bytes)
    };
    (part(0), part(8) | 1)
}

impl Filter {
    fn of(marks: &[(u64, u64)]) -> Filter {
        let bits = (marks.len() * FILTER_BITS_A_SLOT).max(64).div_ceil(8) * 8;
        let mut filter = Filter {
            bits: vec![0; bits / 8],
            hashes: FILTER_HASHES,
        };
        for mark in marks {
            for n in 0..filter.hashes {
                let bit = filter.bit(*mark, n);
                filter.bits[bit / 8] |= 1 << (bit % 8);
            }
        }
        filter
    }

    /// The `n`th bit a slot with these marks sets.
    fn bit(&self, (first, step): (u64, u64), n: u8) -> usize {
        let bits = (self.bits.len() * 8) as u64;
        (first.wrapping_add(u64::from(n).wrapping_mul(step)) % bits) as usize
    }

    fn may_hold(&self, slot: &Slot, marks: &Marks) -> bool {
        if self.bits.is_empty() {
            return false;
        }
        let marks = *marks.get_or_init(|| marks_of(slot));
        (0..self.hashes).all(|n| {
            let bit = self.bit(marks, n);
            self.bits[bit / 8] & (1 << (bit % 8)) != 0
        })
    }
}

/// What a piece is sealed bound to: the file's own name and the piece's number.
pub(crate) fn bound(name: &FileName, number: u64) -> [u8; 40] {
    let mut binding = [0; 40];
    binding[..16].copy_from_slice(BOUND_TO);
    binding[16..32].copy_from_slice(&name.0);
    binding[32..].copy_from_slice(&number.to_le_bytes());
    binding
}

/// A compressor that holds the dictionary of the file being written.
type WithDictionary = zstd::bulk::Compressor<'static>;

/// Packs `plain` as `packing` says, with the file's dictionary when `with` holds it.
fn pack(plain: &[u8], packing: Packing, with: Option<&mut WithDictionary>) -> Vec<u8> {
    if packing.codec == Codec::Zstd {
        let (how, smaller) = match with {
            Some(with) => (ZSTD_DICTIONARY, with.compress(plain)),
            None => (ZSTD, zstd::bulk::compress(plain, packing.level)),
        };
        if let Ok(smaller) = smaller
            && smaller.len() < plain.len()
        {
            return [&[how][..], &smaller].concat();
        }
    }
    [&[STORED][..], plain].concat()
}

thread_local! {
    static ZSTD_DECOMPRESSOR: std::cell::RefCell<Option<zstd::bulk::Decompressor<'static>>> =
        const { std::cell::RefCell::new(None) };
}

fn decompress_zstd(rest: &[u8], plain_len: usize) -> Option<Vec<u8>> {
    ZSTD_DECOMPRESSOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let decoder = match slot.as_mut() {
            Some(decoder) => decoder,
            None => slot.insert(zstd::bulk::Decompressor::new().ok()?),
        };
        decoder.decompress(rest, plain_len).ok()
    })
}

fn unpack(packed: &[u8], plain_len: usize, dictionary: Option<&Dictionary>) -> Option<Vec<u8>> {
    let (how, rest) = packed.split_first()?;
    let plain = match *how {
        STORED => rest.to_vec(),
        ZSTD => decompress_zstd(rest, plain_len)?,
        ZSTD_DICTIONARY => zstd::bulk::Decompressor::with_prepared_dictionary(dictionary?)
            .and_then(|mut with| with.decompress(rest, plain_len))
            .ok()?,
        _ => return None,
    };
    (plain.len() == plain_len).then_some(plain)
}

/// The dictionary of an open file, made ready once for every page that is read.
type Dictionary = zstd::dict::DecoderDictionary<'static>;

/// A page that waits, plain, until the dictionary of its file is trained.
struct Waiting {
    first: Slot,
    plain: Vec<u8>,
}

/// The dictionary for a file that begins with `pages`, and a compressor that holds it: trained from these
/// pages and from nothing else, so it holds only what the file holds. `None` when no dictionary comes of
/// them (too few pages, or pages with nothing in common).
fn trained(pages: &[Waiting], packing: Packing) -> Option<(Vec<u8>, WithDictionary)> {
    let sizes: Vec<usize> = pages.iter().map(|page| page.plain.len()).collect();
    let samples: Vec<u8> = pages.iter().flat_map(|page| &page.plain).copied().collect();
    let dictionary = zstd::dict::from_continuous(&samples, &sizes, DICTIONARY_BYTES).ok()?;
    if dictionary.is_empty() {
        return None;
    }
    let with = WithDictionary::with_dictionary(packing.level, &dictionary).ok()?;
    Some((dictionary, with))
}

struct Front {
    head_len: u32,
    index_at: u64,
    index_len: u32,
}

impl Front {
    fn bytes(&self, name: &FileName) -> [u8; FRONT] {
        let mut out = [0; FRONT];
        out[..8].copy_from_slice(MAGIC);
        out[8..24].copy_from_slice(&name.0);
        out[24..28].copy_from_slice(&self.head_len.to_le_bytes());
        out[28..36].copy_from_slice(&self.index_at.to_le_bytes());
        out[36..40].copy_from_slice(&self.index_len.to_le_bytes());
        let check = file_hash(&out[..FRONT_CHECKED]);
        out[FRONT_CHECKED..].copy_from_slice(&check[..4]);
        out
    }

    fn read(bytes: &[u8], name: &FileName) -> Option<Front> {
        if bytes.len() != FRONT || bytes[..8] != MAGIC[..] || bytes[8..24] != name.0[..] {
            return None;
        }
        if bytes[FRONT_CHECKED..] != file_hash(&bytes[..FRONT_CHECKED])[..4] {
            return None;
        }
        Some(Front {
            head_len: u32::from_le_bytes(bytes[24..28].try_into().ok()?),
            index_at: u64::from_le_bytes(bytes[28..36].try_into().ok()?),
            index_len: u32::from_le_bytes(bytes[36..40].try_into().ok()?),
        })
    }
}

/// Why a write of a run ended early.
enum Failed {
    Write(io::Error),
    Refused(Refusal),
}

impl From<io::Error> for Failed {
    fn from(e: io::Error) -> Failed {
        Failed::Write(e)
    }
}

fn not_encoded(what: &str) -> Failed {
    Failed::Refused(Refusal::new(
        words::IO,
        format!("{what} of a file of pages does not encode"),
    ))
}

fn stored<T: Serialize>(value: &T, what: &str) -> Result<Vec<u8>, Failed> {
    core_rows::form::encode(value).map_err(|_| not_encoded(what))
}

/// A page while it is filled.
#[derive(Default)]
struct Building {
    said: Vec<Vec<u8>>,
    known: HashMap<Vec<u8>, u32>,
    entries: Vec<EntryPlain>,
    first: Option<Slot>,
    plain: usize,
}

impl Building {
    /// The number `bytes` are named by in this page: said the first time, named from then on.
    fn say(&mut self, bytes: &[u8]) -> u32 {
        if let Some(number) = self.known.get(bytes) {
            return *number;
        }
        let number = self.said.len() as u32;
        self.said.push(bytes.to_vec());
        self.known.insert(bytes.to_vec(), number);
        self.plain += bytes.len() + 1;
        number
    }

    /// The numbers a row's kind, place, stamp and readers are named by in this page.
    fn say_row(&mut self, row: &Row) -> Result<(u32, u32, u32, Option<u32>), Failed> {
        let kind = self.say(row.kind.as_str().as_bytes());
        let place = self.say(&stored(&row.place, "a place")?);
        let stamp = self.say(&stored(&row.stamp, "a stamp")?);
        let readers = match &row.readers {
            Some(readers) => Some(self.say(&stored(readers, "a list of readers")?)),
            None => None,
        };
        Ok((kind, place, stamp, readers))
    }

    fn push(&mut self, slot: &Slot, entry: Entry) -> Result<(), Failed> {
        if self.first.is_none() {
            self.first = Some(slot.clone());
        }
        let table = self.say(slot.table.as_str().as_bytes());
        let held = match entry.held {
            Held::Gone => HeldPlain::Gone,
            Held::Bytes(bytes) => match left_in(slot, &bytes) {
                Some((row, at)) => {
                    let (kind, place, stamp, readers) = self.say_row(&row)?;
                    HeldPlain::Away {
                        kind,
                        place,
                        stamp,
                        readers,
                        hash: at.hash,
                        bytes: at.bytes,
                    }
                }
                None => HeldPlain::Bytes(bytes),
            },
            Held::Row(row) => {
                let (kind, place, stamp, readers) = self.say_row(&row)?;
                HeldPlain::Row {
                    kind,
                    place,
                    stamp,
                    readers,
                    body: row.body,
                }
            }
        };
        let held_len = match &held {
            HeldPlain::Gone => 0,
            HeldPlain::Bytes(bytes) => bytes.len(),
            HeldPlain::Row { body, .. } => body.len() + 4,
            HeldPlain::Away { .. } => 32 + 8 + 4,
        };
        self.plain += slot.key.len() + held_len + 8;
        let key = slot.key.clone();
        self.entries.push(EntryPlain {
            part: slot.part,
            table,
            key,
            seq: entry.seq,
            held,
        });
        Ok(())
    }
}

/// A file while it is written.
struct Writing<'a> {
    key: &'a FileKey,
    name: FileName,
    packing: Packing,
    made_from_rows: bool,
    /// The sealed bytes of the head, once it is written: until then the first pages wait.
    head_len: Option<u32>,
    waiting: Vec<Waiting>,
    waiting_bytes: usize,
    /// The compressor that holds the file's dictionary, when it has one.
    with: Option<WithDictionary>,
    /// Where the next piece begins.
    at: u64,
    pages: Vec<PageAt>,
    marks: Vec<(u64, u64)>,
    last: Option<Slot>,
    entries: u64,
    plain_bytes: u64,
    oldest: u64,
    newest: u64,
}

impl Writing<'_> {
    fn seal(&self, number: u64, plain: &[u8]) -> Vec<u8> {
        self.key
            .seal_for(SealPurpose::Image, &bound(&self.name, number), plain)
    }

    /// Writes the head, the dictionary when the file gets one, and the pages that waited for it. The
    /// dictionary is trained from those pages, and kept only when it makes them smaller by more than its
    /// own bytes in the file.
    fn begin(&mut self, out: &mut dyn Write) -> Result<(), Failed> {
        let waiting = std::mem::take(&mut self.waiting);
        let alone = Packing {
            dictionary: None,
            ..self.packing
        };
        let mut packed: Vec<Vec<u8>> = Vec::new();
        let mut dictionary_sealed = Vec::new();
        let compresses = self.packing.codec == Codec::Zstd;
        if compresses && self.waiting_bytes >= DICTIONARY_FROM {
            packed = waiting
                .iter()
                .map(|page| pack(&page.plain, alone, None))
                .collect();
            if let Some((dictionary, mut with)) = trained(&waiting, alone) {
                let with_it: Vec<Vec<u8>> = waiting
                    .iter()
                    .map(|page| pack(&page.plain, alone, Some(&mut with)))
                    .collect();
                let sealed = self.seal(DICTIONARY_NUMBER, &pack(&dictionary, alone, None));
                let bytes = |pages: &[Vec<u8>]| pages.iter().map(Vec::len).sum::<usize>();
                if bytes(&with_it) + sealed.len() < bytes(&packed) {
                    self.packing.dictionary = Some(DictionaryAt {
                        len: sealed.len() as u32,
                        plain_len: dictionary.len() as u32,
                    });
                    (packed, dictionary_sealed, self.with) = (with_it, sealed, Some(with));
                }
            }
        }
        let head = Head {
            format: FORMAT,
            packing: self.packing,
            made_from_rows: self.made_from_rows,
        };
        let head_plain = postcard::to_allocvec(&head).map_err(|_| not_encoded("the head"))?;
        let head_sealed = self.seal(HEAD_NUMBER, &head_plain);
        out.write_all(&head_sealed)?;
        out.write_all(&dictionary_sealed)?;
        self.head_len = Some(head_sealed.len() as u32);
        self.at = (FRONT + head_sealed.len() + dictionary_sealed.len()) as u64;
        let mut packed = packed.into_iter();
        for page in waiting {
            let packed = match packed.next() {
                Some(packed) => packed,
                None => pack(&page.plain, self.packing, self.with.as_mut()),
            };
            self.packed_page(out, page.first, page.plain.len(), &packed)?;
        }
        Ok(())
    }

    /// Writes everything after the front, and gives the front.
    fn whole(
        &mut self,
        out: &mut dyn Write,
        run: &mut dyn Iterator<Item = Result<(Slot, Entry), Refusal>>,
    ) -> Result<[u8; FRONT], Failed> {
        if self.packing.codec != Codec::Zstd {
            // No dictionary to wait for: the head is written first and every page as it fills.
            self.begin(out)?;
        }
        let mut page = Building::default();
        for next in run {
            let (slot, entry) = next.map_err(Failed::Refused)?;
            if self.last.as_ref().is_some_and(|last| *last >= slot) {
                let why = "a run of pages is in the order of its slots, each slot once";
                return Err(Failed::Refused(Refusal::new(words::IO, why)));
            }
            self.oldest = if self.entries == 0 {
                entry.seq
            } else {
                self.oldest.min(entry.seq)
            };
            self.newest = self.newest.max(entry.seq);
            self.entries += 1;
            self.marks.push(marks_of(&slot));
            page.push(&slot, entry)?;
            self.last = Some(slot);
            if page.plain >= self.packing.piece_bytes as usize {
                self.page(out, std::mem::take(&mut page))?;
            }
        }
        self.page(out, page)?;
        if self.head_len.is_none() {
            self.begin(out)?;
        }
        let head_len = self.head_len.unwrap_or_default();
        let index = IndexPlain {
            pages: std::mem::take(&mut self.pages),
            last: self.last.as_ref().map(SlotPlain::of),
            entries: self.entries,
            oldest: self.oldest,
            newest: self.newest,
            filter: Filter::of(&self.marks),
        };
        let index_plain = postcard::to_allocvec(&index).map_err(|_| not_encoded("the index"))?;
        self.pages = index.pages;
        let index_sealed = self.seal(INDEX_NUMBER, &index_plain);
        out.write_all(&index_sealed)?;
        let front = Front {
            head_len,
            index_at: self.at,
            index_len: index_sealed.len() as u32,
        };
        self.at += index_sealed.len() as u64;
        Ok(front.bytes(&self.name))
    }

    /// Packs, seals and writes one page; a page with no entry is none. One of the first pages of a file
    /// that may get a dictionary waits for it instead.
    fn page(&mut self, out: &mut dyn Write, page: Building) -> Result<(), Failed> {
        let Some(first) = page.first else {
            return Ok(());
        };
        let plain = PagePlain {
            said: page.said,
            entries: page.entries,
        };
        let plain = postcard::to_allocvec(&plain).map_err(|_| not_encoded("a page"))?;
        if self.head_len.is_some() {
            let packed = pack(&plain, self.packing, self.with.as_mut());
            return self.packed_page(out, first, plain.len(), &packed);
        }
        self.waiting_bytes += plain.len();
        self.waiting.push(Waiting { first, plain });
        if self.waiting_bytes >= SAMPLE_BYTES {
            self.begin(out)?;
        }
        Ok(())
    }

    /// Seals and writes one packed page.
    fn packed_page(
        &mut self,
        out: &mut dyn Write,
        first: Slot,
        plain_len: usize,
        packed: &[u8],
    ) -> Result<(), Failed> {
        let sealed = self.seal(self.pages.len() as u64, packed);
        out.write_all(&sealed)?;
        self.pages.push(PageAt {
            first: SlotPlain::of(&first),
            at: self.at,
            len: sealed.len() as u32,
            plain_len: plain_len as u32,
            hash: file_hash(&sealed),
        });
        self.at += sealed.len() as u64;
        self.plain_bytes += plain_len as u64;
        Ok(())
    }
}

/// Writes a sorted run as one new file of pages, whole and flushed, under its temporary name;
/// [`put_in_place`] gives it its own. `name` is drawn for this file and no other: a write begun
/// again takes another. `run` gives the entries in the order of their slots, each
/// slot once; a refusal it gives ends the write, and what was written of the file is removed.
/// The file is never held whole in memory: a page is sealed and written when it is full, but for the first
/// pages of a compressed file, which wait ([`SAMPLE_BYTES`] at most) until its dictionary is trained from them.
pub(crate) fn write_run(
    files: &dyn StoreFiles,
    key: &FileKey,
    name: FileName,
    packing: Packing,
    made_from_rows: bool,
    run: &mut dyn Iterator<Item = Result<(Slot, Entry), Refusal>>,
) -> Result<Written, Refusal> {
    let tmp = name.tmp_on_disk();
    let mut writing = Writing {
        key,
        name,
        packing: Packing {
            dictionary: None,
            ..packing
        },
        made_from_rows,
        head_len: None,
        waiting: Vec::new(),
        waiting_bytes: 0,
        with: None,
        at: 0,
        pages: Vec::new(),
        marks: Vec::new(),
        last: None,
        entries: 0,
        plain_bytes: 0,
        oldest: 0,
        newest: 0,
    };
    let mut refused = None;
    let mut front = [0; FRONT];
    let wrote = files.stream_new_beside(
        &tmp,
        &mut front,
        &mut |out: &mut dyn Write, front: &mut [u8]| match writing.whole(out, run) {
            Ok(filled) => {
                front.copy_from_slice(&filled);
                Ok(())
            }
            Err(Failed::Write(e)) => Err(e),
            Err(Failed::Refused(refusal)) => {
                refused = Some(refusal);
                Err(io::Error::other("the run ended in a refusal"))
            }
        },
    );
    if let Err(e) = wrote {
        // No list names the temporary file: what was written of it goes.
        let _ = files.remove(&tmp);
        return Err(refused.unwrap_or_else(|| crate::files::io("write a file of pages", e)));
    }
    Ok(Written {
        name,
        made_from_rows,
        bytes: writing.at,
        plain_bytes: writing.plain_bytes,
        pages: writing.pages.len() as u32,
        entries: writing.entries,
        oldest: writing.oldest,
        newest: writing.newest,
    })
}

/// Gives a file written whole its own name, durably: from here a list may name it.
pub(crate) fn put_in_place(files: &dyn StoreFiles, written: &Written) -> Result<(), Refusal> {
    let name = written.name;
    files
        .rename(&name.tmp_on_disk(), &name.on_disk())
        .map_err(|e| crate::files::io("put a file of pages in place", e))?;
    files
        .flush_folder("")
        .map_err(|e| crate::files::io("flush the store's folder", e))
}

/// One page of a file, opened: its entries in the order of their slots.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Page {
    entries: Vec<(Slot, Entry)>,
    held: usize,
}

impl Page {
    /// What the page holds under `slot`.
    pub fn get(&self, slot: &Slot) -> Option<&Entry> {
        let at = self
            .entries
            .binary_search_by(|(filed, _)| filed.cmp(slot))
            .ok()?;
        Some(&self.entries[at].1)
    }

    pub fn entries(&self) -> &[(Slot, Entry)] {
        &self.entries
    }

    /// The entries from `slot` on.
    pub fn from(&self, slot: &Slot) -> &[(Slot, Entry)] {
        &self.entries[self.entries.partition_point(|(filed, _)| filed < slot)..]
    }

    /// The entries from the first of `part` on.
    pub fn from_part(&self, part: u8) -> &[(Slot, Entry)] {
        &self.entries[self.entries.partition_point(|(filed, _)| filed.part < part)..]
    }

    /// About how many bytes of memory the opened page takes: what the one number counts.
    pub fn held_bytes(&self) -> usize {
        self.held
    }

    fn into_entries(self) -> Vec<(Slot, Entry)> {
        self.entries
    }
}

fn held_by(slot: &Slot, entry: &Entry) -> usize {
    let held = match &entry.held {
        Held::Gone => 0,
        Held::Bytes(bytes) => bytes.len(),
        Held::Row(row) => {
            let readers = row
                .readers
                .as_ref()
                .map_or(0, |readers| 64 * readers.terms().len());
            row.kind.as_str().len() + row.body.len() + readers
        }
    };
    std::mem::size_of::<(Slot, Entry)>() + slot.table.as_str().len() + slot.key.len() + held
}

/// What a page said once, read back at the first ask of each.
struct Said {
    bytes: Vec<Vec<u8>>,
    names: Vec<Option<Name>>,
    places: Vec<Option<Place>>,
    stamps: Vec<Option<Stamp>>,
    readers: Vec<Option<Readers>>,
}

fn said<T: Clone>(
    read: &mut [Option<T>],
    bytes: &[Vec<u8>],
    number: u32,
    reads: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    let at = number as usize;
    if read.get(at)?.is_none() {
        read[at] = Some(reads(bytes.get(at)?)?);
    }
    read[at].clone()
}

fn name_in(bytes: &[u8]) -> Option<Name> {
    Name::parse(std::str::from_utf8(bytes).ok()?).ok()
}

impl Said {
    fn of(bytes: Vec<Vec<u8>>) -> Said {
        let n = bytes.len();
        Said {
            bytes,
            names: vec![None; n],
            places: vec![None; n],
            stamps: vec![None; n],
            readers: vec![None; n],
        }
    }

    fn name(&mut self, number: u32) -> Option<Name> {
        said(&mut self.names, &self.bytes, number, name_in)
    }

    fn row(&mut self, kind: u32, place: u32, stamp: u32, readers: Option<u32>) -> Option<Row> {
        let decode_place = |bytes: &[u8]| core_rows::form::decode::<Place>(bytes).ok();
        let decode_stamp = |bytes: &[u8]| core_rows::form::decode::<Stamp>(bytes).ok();
        let decode_readers = |bytes: &[u8]| core_rows::form::decode::<Readers>(bytes).ok();
        let kind = self.name(kind)?;
        let place = said(&mut self.places, &self.bytes, place, decode_place)?;
        let stamp = said(&mut self.stamps, &self.bytes, stamp, decode_stamp)?;
        let readers = match readers {
            Some(number) => Some(said(
                &mut self.readers,
                &self.bytes,
                number,
                decode_readers,
            )?),
            None => None,
        };
        Some(Row::new(kind, place, stamp, Vec::new()).with_readers(readers))
    }
}

fn page_of_plain(plain: PagePlain) -> Option<Page> {
    let mut said = Said::of(plain.said);
    let mut entries = Vec::with_capacity(plain.entries.len());
    let mut held = 0;
    for entry in plain.entries {
        let slot = Slot {
            part: entry.part,
            table: said.name(entry.table)?,
            key: entry.key,
        };
        let what = match entry.held {
            HeldPlain::Gone => Held::Gone,
            HeldPlain::Bytes(bytes) => Held::Bytes(bytes),
            HeldPlain::Row {
                kind,
                place,
                stamp,
                readers,
                body,
            } => {
                let mut row = said.row(kind, place, stamp, readers)?;
                row.body = body;
                Held::Row(row)
            }
            HeldPlain::Away {
                kind,
                place,
                stamp,
                readers,
                hash,
                bytes,
            } => {
                let row = said.row(kind, place, stamp, readers)?;
                Held::away(&row, BodyAt { hash, bytes }).ok()?
            }
        };
        let entry = Entry {
            seq: entry.seq,
            held: what,
        };
        held += held_by(&slot, &entry);
        entries.push((slot, entry));
    }
    let in_order = entries.windows(2).all(|pair| pair[0].0 < pair[1].0);
    in_order.then_some(Page { entries, held })
}

/// Where one page lies, as the opened index holds it.
struct Located {
    first: Slot,
    at: u64,
    len: u32,
    plain_len: u32,
    hash: [u8; 32],
}

/// One file of pages, opened: its head, its first keys and its filter are in memory, its pages
/// on the disk. Opening it reads the front, the head and the index, and no page.
pub(crate) struct PageFile {
    name: FileName,
    on_disk: String,
    head: Head,
    pages: Vec<Located>,
    last: Option<Slot>,
    entries: u64,
    oldest: u64,
    newest: u64,
    filter: Filter,
    bytes: u64,
    /// The file's dictionary, when its head names one.
    dictionary: Option<Dictionary>,
}

impl PageFile {
    /// Opens the file `name` of the folder.
    pub fn open(files: &dyn StoreFiles, key: &FileKey, name: FileName) -> Result<PageFile, Unread> {
        let on_disk = name.on_disk();
        let damaged =
            |why: &str| Unread::Damaged(format!("the file of pages {} {why}", name.short()));
        let unread = |e: io::Error| damaged(&format!("could not be read ({})", e.kind()));
        let bytes = files
            .len_of(&on_disk)
            .map_err(unread)?
            .ok_or(Unread::Gone(name))?;
        let stretch = |from: u64, len: u64| -> Result<Vec<u8>, Unread> {
            if from.checked_add(len).is_none_or(|end| end > bytes) {
                return Err(damaged("is cut short"));
            }
            files
                .read_at(&on_disk, from, len as usize)
                .map_err(unread)?
                .ok_or(Unread::Gone(name))
        };
        let front = Front::read(&stretch(0, FRONT as u64)?, &name)
            .ok_or_else(|| damaged("does not begin as a file written whole"))?;
        let head_end = FRONT as u64 + u64::from(front.head_len);
        let index_end = front.index_at.checked_add(u64::from(front.index_len));
        if head_end > front.index_at || index_end != Some(bytes) {
            return Err(damaged("is cut short"));
        }
        let head = key
            .open_for(
                SealPurpose::Image,
                &bound(&name, HEAD_NUMBER),
                &stretch(FRONT as u64, u64::from(front.head_len))?,
            )
            .ok_or_else(|| damaged("has a head that does not open under the key and its name"))?;
        let head: Head =
            postcard::from_bytes(&head).map_err(|_| damaged("has a head that cannot be read"))?;
        if head.format != FORMAT {
            return Err(damaged("is of a format this build does not read"));
        }
        let mut pages_from = head_end;
        let mut dictionary = None;
        if let Some(at) = head.packing.dictionary {
            pages_from += u64::from(at.len);
            if pages_from > front.index_at {
                return Err(damaged("is cut short"));
            }
            let plain = key
                .open_for(
                    SealPurpose::Image,
                    &bound(&name, DICTIONARY_NUMBER),
                    &stretch(head_end, u64::from(at.len))?,
                )
                .and_then(|packed| unpack(&packed, at.plain_len as usize, None))
                .ok_or_else(|| {
                    damaged("has a dictionary that does not open under the key and its name")
                })?;
            dictionary = Some(Dictionary::copy(&plain));
        }
        let index = key
            .open_for(
                SealPurpose::Image,
                &bound(&name, INDEX_NUMBER),
                &stretch(front.index_at, u64::from(front.index_len))?,
            )
            .ok_or_else(|| damaged("has an index that does not open under the key and its name"))?;
        let index: IndexPlain = postcard::from_bytes(&index)
            .map_err(|_| damaged("has an index that cannot be read"))?;
        let mut pages: Vec<Located> = Vec::with_capacity(index.pages.len());
        let mut at = pages_from;
        for page in index.pages {
            let first = page
                .first
                .slot()
                .ok_or_else(|| damaged("names a table that is none"))?;
            let follows = pages.last().is_none_or(|before| before.first < first);
            if page.at != at || !follows {
                return Err(damaged("has an index that does not fit its pages"));
            }
            at += u64::from(page.len);
            pages.push(Located {
                first,
                at: page.at,
                len: page.len,
                plain_len: page.plain_len,
                hash: page.hash,
            });
        }
        let last = match index.last {
            Some(last) => Some(
                last.slot()
                    .ok_or_else(|| damaged("names a table that is none"))?,
            ),
            None => None,
        };
        if at != front.index_at || last.is_some() == pages.is_empty() {
            return Err(damaged("has an index that does not fit its pages"));
        }
        Ok(PageFile {
            name,
            on_disk,
            head,
            pages,
            last,
            entries: index.entries,
            oldest: index.oldest,
            newest: index.newest,
            filter: index.filter,
            bytes,
            dictionary,
        })
    }

    pub fn name(&self) -> FileName {
        self.name
    }

    pub fn head(&self) -> Head {
        self.head
    }

    pub fn pages(&self) -> u32 {
        self.pages.len() as u32
    }

    pub fn entries(&self) -> u64 {
        self.entries
    }

    /// The bytes of the file on the disk.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The total uncompressed bytes of the file's pages (known in memory from its index).
    pub fn plain_bytes(&self) -> u64 {
        self.pages
            .iter()
            .map(|page| u64::from(page.plain_len))
            .sum()
    }

    /// The oldest and the newest commit of its entries.
    pub fn commits(&self) -> (u64, u64) {
        (self.oldest, self.newest)
    }

    /// About how many bytes of memory the file's dictionary takes while the file is open: they count under
    /// the one number, like the first keys and the filter.
    pub fn dictionary_bytes(&self) -> u64 {
        let held = |dictionary: &Dictionary| dictionary.as_ddict().sizeof() as u64;
        self.dictionary.as_ref().map_or(0, held)
    }

    /// Where the sealed bytes of page `number` lie in the file: from which byte, and how many.
    pub fn place_of(&self, number: u32) -> Option<(u64, usize)> {
        self.pages
            .get(number as usize)
            .map(|page| (page.at, page.len as usize))
    }

    /// About how many bytes of memory the first keys take, and how many the filter: both count
    /// under the one number.
    pub fn held_bytes(&self) -> (u64, u64) {
        let key = |page: &Located| {
            std::mem::size_of::<Located>() + page.first.table.as_str().len() + page.first.key.len()
        };
        (
            self.pages.iter().map(key).sum::<usize>() as u64,
            self.filter.bits.len() as u64,
        )
    }

    /// The page that holds `slot` if the file holds it. `None` is "not here", answered from the
    /// first keys and the filter with no read of the disk.
    pub fn page_of(&self, slot: &Slot) -> Option<u32> {
        self.page_of_marked(slot, &Marks::new())
    }

    /// [`PageFile::page_of`] for a read that asks more than one file for `slot`: `marks` are that slot's alone.
    pub fn page_of_marked(&self, slot: &Slot, marks: &Marks) -> Option<u32> {
        // Both ends first, the filter after them: it hashes the slot, and a pass asks every file of
        // bodies for each body that left its page.
        let begun = self.pages.first().is_some_and(|page| page.first <= *slot);
        let within = begun && self.last.as_ref().is_some_and(|last| slot <= last);
        if !within || !self.filter.may_hold(slot, marks) {
            return None;
        }
        self.pages
            .partition_point(|page| page.first <= *slot)
            .checked_sub(1)
            .map(|at| at as u32)
    }

    /// The first page that may hold a slot at or after `slot`; the number of pages when none can.
    pub fn page_from(&self, slot: &Slot) -> u32 {
        if self.last.as_ref().is_none_or(|last| slot > last) {
            return self.pages();
        }
        self.pages
            .partition_point(|page| page.first <= *slot)
            .saturating_sub(1) as u32
    }

    /// The first page that may hold an entry of `part` or of a part after it; the number of
    /// pages when none can.
    pub fn page_from_part(&self, part: u8) -> u32 {
        if self.last.as_ref().is_none_or(|last| last.part < part) {
            return self.pages();
        }
        self.pages
            .partition_point(|page| page.first.part < part)
            .saturating_sub(1) as u32
    }

    /// Reads and opens page `number`.
    pub fn read_page(
        &self,
        files: &dyn StoreFiles,
        key: &FileKey,
        number: u32,
    ) -> Result<Page, Unread> {
        let mut pages = self.read_pages(files, key, &[number])?;
        pages
            .pop()
            .ok_or_else(|| self.damaged(number, "was not given"))
    }

    /// Reads and opens the pages `numbers`, asked of the disk together, in the order asked.
    pub fn read_pages(
        &self,
        files: &dyn StoreFiles,
        key: &FileKey,
        numbers: &[u32],
    ) -> Result<Vec<Page>, Unread> {
        if numbers.is_empty() {
            return Ok(Vec::new());
        }
        let mut stretches = Vec::with_capacity(numbers.len());
        for number in numbers {
            let place = self.place_of(*number);
            stretches.push(place.ok_or_else(|| self.damaged(*number, "is none of its pages"))?);
        }
        let sealed = files
            .read_each_at(&self.on_disk, &stretches)
            .map_err(|e| self.damaged(numbers[0], &format!("could not be read ({})", e.kind())))?
            .ok_or(Unread::Gone(self.name))?;
        numbers
            .iter()
            .zip(sealed)
            .map(|(number, sealed)| self.opened(key, *number, &sealed))
            .collect()
    }

    fn damaged(&self, number: u32, why: &str) -> Unread {
        Unread::Damaged(format!(
            "page {number} of the file of pages {} {why}",
            self.name.short()
        ))
    }

    fn opened(&self, key: &FileKey, number: u32, sealed: &[u8]) -> Result<Page, Unread> {
        let at = &self.pages[number as usize];
        if file_hash(sealed) != at.hash {
            return Err(self.damaged(number, "does not have the hash its index names"));
        }
        let packed = key
            .open_for(
                SealPurpose::Image,
                &bound(&self.name, u64::from(number)),
                sealed,
            )
            .ok_or_else(|| self.damaged(number, "does not open under the key and its number"))?;
        let plain = unpack(&packed, at.plain_len as usize, self.dictionary.as_ref())
            .ok_or_else(|| self.damaged(number, "does not unpack to the length its index names"))?;
        let plain: PagePlain =
            postcard::from_bytes(&plain).map_err(|_| self.damaged(number, "cannot be read"))?;
        let page = page_of_plain(plain).ok_or_else(|| self.damaged(number, "cannot be read"))?;
        let begins = page
            .entries
            .first()
            .is_some_and(|(first, _)| *first == at.first);
        let last = page.entries.last().map(|(last, _)| last);
        let ends = match self.pages.get(number as usize + 1) {
            Some(next) => last.is_some_and(|last| *last < next.first),
            None => last.is_some() && last == self.last.as_ref(),
        };
        if !begins || !ends {
            return Err(self.damaged(number, "does not hold the slots its index names"));
        }
        Ok(page)
    }

    /// Reads ahead: every entry from `from` on (from the first, with `None`), in the order of
    /// the slots, as owned values. It asks the disk for one page, then two, then four, then
    /// [`TOGETHER`] at a time, so one that is soon left reads few in vain, and holds no more than those; it passes by the cache, so a whole pass counts as no use of a page.
    pub fn ahead<'a>(
        &'a self,
        files: &'a dyn StoreFiles,
        key: &'a FileKey,
        from: Option<&Slot>,
    ) -> Ahead<'a> {
        let next = from.map_or(0, |from| self.page_from(from));
        Ahead {
            file: self,
            files,
            key,
            next,
            end: self.pages(),
            from: from.cloned(),
            together: 1,
            part: 0,
            table: None,
            ready: VecDeque::new(),
        }
    }

    /// Like `ahead` over the whole file, but the openers can make pages independently. Only
    /// the caller takes them, in file order, including the good prefix of a lot that failed.
    pub fn each_page<T: Send>(
        &self,
        files: &dyn StoreFiles,
        key: &FileKey,
        make: impl Fn(Vec<(Slot, Entry)>) -> Result<T, Unread> + Sync,
        mut take: impl FnMut(T) -> Result<(), Unread>,
    ) -> Result<(), Unread> {
        let lots = self.pages().div_ceil(LOT);
        let openers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(OPENERS)
            .min(lots as usize / 2);
        let lot_of = |lot: u32| {
            let first = lot.saturating_mul(LOT);
            let end = self.pages().min(lot.saturating_add(1).saturating_mul(LOT));
            let numbers: Vec<_> = (first..end).collect();
            let mut ready = Vec::with_capacity(numbers.len());
            let result = numbers.chunks(TOGETHER).try_for_each(|together| {
                let (pages, end) = match self.read_pages(files, key, together) {
                    Ok(pages) => (pages, Ok(())),
                    Err(unread) => {
                        // A bad page costs read_pages the entire batch. Recover only the
                        // prefix before it, never turning a failed read into success.
                        let mut prefix: Vec<_> = together
                            .iter()
                            .map_while(|&n| self.read_page(files, key, n).ok())
                            .collect();
                        if prefix.len() == together.len() {
                            prefix.clear();
                        }
                        (prefix, Err(unread))
                    }
                };
                for page in pages {
                    ready.push(make(page.into_entries())?);
                }
                end
            });
            (ready, result)
        };
        let mut take_lot = |(pages, result): (Vec<T>, Result<(), Unread>)| {
            pages.into_iter().try_for_each(&mut take)?;
            result
        };
        if openers < 2 {
            return (0..lots).map(lot_of).try_for_each(take_lot);
        }

        std::thread::scope(|scope| {
            // Keep the receivers inside the scope: an early return drops them before the
            // scope joins any opener that might be waiting to send.
            let mut waiting = Vec::with_capacity(openers);
            for first in 0..openers as u32 {
                let (give, receive) = std::sync::mpsc::sync_channel(LOTS_WAITING);
                let lot_of = &lot_of;
                let opener = std::thread::Builder::new().name("store-open".into());
                let started = opener.spawn_scoped(scope, move || {
                    for lot in (first..lots).step_by(openers) {
                        let pages = lot_of(lot);
                        let failed = pages.1.is_err();
                        if give.send(pages).is_err() || failed {
                            return;
                        }
                    }
                });
                waiting.push(started.is_ok().then_some(receive));
            }
            for lot in 0..lots {
                let pages = match &waiting[lot as usize % openers] {
                    Some(receive) => receive
                        .recv()
                        .expect("an opener sends through its first error"),
                    None => lot_of(lot),
                };
                take_lot(pages)?;
            }
            Ok(())
        })
    }

    /// [`PageFile::ahead`] from the first entry of `part` on.
    pub fn ahead_part<'a>(
        &'a self,
        files: &'a dyn StoreFiles,
        key: &'a FileKey,
        part: u8,
    ) -> Ahead<'a> {
        Ahead {
            file: self,
            files,
            key,
            next: self.page_from_part(part),
            end: self.pages(),
            from: None,
            together: 1,
            part,
            table: None,
            ready: VecDeque::new(),
        }
    }

    /// [`PageFile::ahead_part`], and no page is read that can hold no entry of `part`.
    pub fn ahead_part_alone<'a>(
        &'a self,
        files: &'a dyn StoreFiles,
        key: &'a FileKey,
        part: u8,
    ) -> Ahead<'a> {
        let past = self.pages.partition_point(|page| page.first.part <= part);
        Ahead {
            end: past as u32,
            ..self.ahead_part(files, key, part)
        }
    }

    /// The range of pages that could hold a slot of this table, from the first keys alone.
    fn pages_of_table(&self, part: u8, table: &Name) -> Option<(u32, u32)> {
        let first = Slot {
            part,
            table: table.clone(),
            key: Vec::new(),
        };
        let start = self.page_from(&first);
        let not_past = |page: &Located| (page.first.part, &page.first.table) <= (part, table);
        let end = self.pages.partition_point(not_past) as u32;
        (start < end).then_some((start, end))
    }

    pub fn may_hold_table(&self, part: u8, table: &Name) -> bool {
        self.pages_of_table(part, table).is_some()
    }

    /// [`PageFile::ahead`] over the entries of `part` under `table` alone. No page that can hold none
    /// of them is read: not one of a file that lies whole before the table, or whole after it.
    pub fn ahead_table<'a>(
        &'a self,
        files: &'a dyn StoreFiles,
        key: &'a FileKey,
        part: u8,
        table: &Name,
    ) -> Ahead<'a> {
        let (next, end) = self.pages_of_table(part, table).unwrap_or_default();
        Ahead {
            file: self,
            files,
            key,
            next,
            end,
            from: None,
            together: 1,
            part,
            table: Some(table.clone()),
            ready: VecDeque::new(),
        }
    }

    /// Every entry of `part` that can be read, in the order of the slots: a pass that does not end
    /// at what it cannot read. A page that gives nothing is told to `passed`, from its first slot to
    /// the next page's (the file's last, for the last page); a file that is gone is told once, from
    /// the page at hand to its last slot. So each entry of the part is given or lies in a stretch
    /// that was told. The pass goes by the cache as [`PageFile::ahead`] does, and asks for as many
    /// pages together as fit `most` bytes once opened, by the size of those before them: one at
    /// least, [`TOGETHER`] at most.
    pub fn past<'a>(
        &'a self,
        files: &'a dyn StoreFiles,
        key: &'a FileKey,
        part: u8,
        most: u64,
        passed: &'a Passed<'a>,
    ) -> impl Iterator<Item = (Slot, Entry)> + 'a {
        let end = self.pages.partition_point(|page| page.first.part <= part) as u32;
        let mut next = self.page_from_part(part);
        // Pages asked for together from here on, and the page up to which each is asked for alone.
        let (mut together, mut alone) = (1, 0);
        let mut ready = VecDeque::new();
        std::iter::from_fn(move || {
            while ready.is_empty() {
                if next >= end {
                    return None;
                }
                let many = if next < alone { 1 } else { together };
                let until = end.min(next + many);
                let numbers: Vec<u32> = (next..until).collect();
                match self.read_pages(files, key, &numbers) {
                    Ok(read) => {
                        let held: usize = read.iter().map(Page::held_bytes).sum();
                        let each = (held / numbers.len()).max(1) as u64;
                        together = (most / each).clamp(1, TOGETHER as u64) as u32;
                        let entries = read.into_iter().flat_map(Page::into_entries);
                        ready.extend(entries.filter(|(slot, _)| slot.part == part));
                        next = until;
                    }
                    // One of them gives nothing: asked for alone, the others give theirs.
                    Err(_) if numbers.len() > 1 => alone = until,
                    Err(unread) => {
                        let first = &self.pages[next as usize].first;
                        next = match unread {
                            Unread::Gone(_) => end,
                            _ => until,
                        };
                        let after = self.pages.get(until as usize).map(|page| &page.first);
                        let after = after.filter(|_| next == until);
                        let to = after.or(self.last.as_ref()).unwrap_or(first);
                        passed(first, to, unread);
                    }
                }
            }
            ready.pop_front()
        })
    }
}

impl PageFile {
    /// The plain bytes of every sealed piece of the file (its head, its index, its dictionary when it has
    /// one, each page), each opened under the file's name and the piece's own number, and for a page whether
    /// it was compressed under its seal: a proof reads what a file holds without the reader of pages. `None`
    /// for a piece that does not open.
    pub fn plain_pieces(
        &self,
        files: &dyn StoreFiles,
        key: &FileKey,
    ) -> Vec<Option<(Vec<u8>, bool)>> {
        let whole = files.read(&self.on_disk).ok().flatten().unwrap_or_default();
        let front = whole
            .get(..FRONT)
            .and_then(|front| Front::read(front, &self.name));
        let Some(front) = front else {
            return vec![None];
        };
        let piece = |from: u64, len: u64, number: u64| {
            let sealed = whole.get(from as usize..(from + len) as usize)?;
            key.open_for(SealPurpose::Image, &bound(&self.name, number), sealed)
        };
        let unpacked = |plain: Vec<u8>| (plain, false);
        let mut out = vec![
            piece(FRONT as u64, u64::from(front.head_len), HEAD_NUMBER).map(unpacked),
            piece(front.index_at, u64::from(front.index_len), INDEX_NUMBER).map(unpacked),
        ];
        if let Some(at) = self.head.packing.dictionary {
            let from = FRONT as u64 + u64::from(front.head_len);
            let packed = piece(from, u64::from(at.len), DICTIONARY_NUMBER);
            let plain = |packed: Vec<u8>| unpack(&packed, at.plain_len as usize, None);
            out.push(packed.and_then(plain).map(unpacked));
        }
        for (number, page) in self.pages.iter().enumerate() {
            let packed = piece(page.at, u64::from(page.len), number as u64);
            out.push(packed.and_then(|packed| {
                let plain = unpack(&packed, page.plain_len as usize, self.dictionary.as_ref())?;
                let compressed = matches!(packed.first(), Some(&ZSTD | &ZSTD_DICTIONARY));
                Some((plain, compressed))
            }));
        }
        out
    }
}

/// A read ahead of one file ([`PageFile::ahead`]). After an [`Unread`] it gives nothing more.
pub(crate) struct Ahead<'a> {
    file: &'a PageFile,
    files: &'a dyn StoreFiles,
    key: &'a FileKey,
    /// The next page to ask for.
    next: u32,
    /// The page the read ends before: neither it nor one after it is asked for.
    end: u32,
    from: Option<Slot>,
    /// How many pages are asked for together next.
    together: u32,
    /// Nothing of a part before this one is given.
    part: u8,
    /// With a table, nothing is given but the entries of `part` under it.
    table: Option<Name>,
    ready: VecDeque<(Slot, Entry)>,
}

impl Iterator for Ahead<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.ready.is_empty() {
            if self.next >= self.end {
                return None;
            }
            let until = self.end.min(self.next + self.together);
            self.together = (self.together * 2).min(TOGETHER as u32);
            let numbers: Vec<u32> = (self.next..until).collect();
            self.next = until;
            match self.file.read_pages(self.files, self.key, &numbers) {
                Ok(read) => {
                    let (from, part, table) = (self.from.take(), self.part, self.table.as_ref());
                    let entries = read.into_iter().flat_map(Page::into_entries);
                    self.ready.extend(entries.filter(|(slot, _)| {
                        slot.part >= part
                            && from.as_ref().is_none_or(|from| slot >= from)
                            && table.is_none_or(|table| slot.part == part && slot.table == *table)
                    }));
                }
                Err(unread) => {
                    self.next = self.end;
                    return Some(Err(unread));
                }
            }
        }
        self.ready.pop_front().map(Ok)
    }
}
