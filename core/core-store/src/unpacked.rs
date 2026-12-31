//! A folder of the journal engine opened with the file key and unpacked, without a store (row
//! `a-vault-is-larger-than-its-memory`): what a proof and a measuring tool read the files by.
//! Every sealed piece is opened under its own number: the journal's head and each record, each
//! file of pages (its head, its index and every page, under the file's own name), an image of
//! before format 8, and the large bytes. Nothing is written.

use crate::engine::image_piece;
use crate::files::{BLOB_FOLDER, BlobFiles, StoreFiles, io, unhex};
use crate::journal::paged::Head;
use crate::journal::{Frame, JOURNAL_FILE, compression, frame_at};
use crate::pages::carry_over::IMAGE_PREFIX;
use crate::pages::file::{Codec, FileName, PageFile};
use core_base::register::Refusal;
use core_secret::FileKey;

/// One file of pages that the journal's head names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedFile {
    /// Its name in the folder.
    pub name: String,
    /// Its bytes on the disk.
    pub bytes: u64,
    /// True for a file that holds what is made from rows (the entries of the kept indexes).
    pub made_from_rows: bool,
    /// True for the file of the words.
    pub of_words: bool,
    /// True for the file of one copy of a large file, in pieces.
    pub of_large: bool,
    pub pages: u32,
    /// True when its head says that a page is compressed before it is sealed, where that makes it smaller.
    pub compresses: bool,
    /// How many of its pages are compressed under their seal.
    pub compressed_pages: u32,
    pub entries: u64,
}

/// What a folder holds, opened and unpacked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unpacked {
    /// How many heads the journal has had before this one.
    pub generation: u64,
    /// The files the journal's head names: those of rows from the newest, then those made from
    /// rows from the newest, then the file of the words, then the copies of the large files.
    pub listed: Vec<UnpackedFile>,
    /// The files of pages in the folder that the head does not name.
    pub unlisted: Vec<String>,
    /// How many records follow the journal's head.
    pub records: usize,
    /// The plain bytes of every piece: decompressed and unpacked where it was packed. A file that
    /// is no sealed piece (the format stamp, the lock) is given as it lies.
    pub pieces: Vec<Vec<u8>>,
    /// The pieces that did not open under the key and their own number.
    pub unopened: usize,
}

impl Unpacked {
    fn take(&mut self, piece: Option<Vec<u8>>) {
        match piece {
            Some(plain) => self.pieces.push(plain),
            None => self.unopened += 1,
        }
    }

    /// True when a piece holds `bytes`.
    pub fn holds(&self, bytes: &[u8]) -> bool {
        let found = |piece: &Vec<u8>| piece.windows(bytes.len()).any(|window| window == bytes);
        !bytes.is_empty() && self.pieces.iter().any(found)
    }

    /// The journal: its head, then each record under its own number. Gives the head.
    fn journal(&mut self, bytes: &[u8], key: &FileKey) -> Option<Head> {
        let Frame::Whole { sealed, end } = frame_at(bytes, 0) else {
            self.unopened += usize::from(!bytes.is_empty());
            return None;
        };
        let plain = key.open(0, sealed);
        let head = plain.as_deref().and_then(Head::read);
        self.take(plain);
        let head = head?;
        self.generation = head.generation();
        let (mut at, mut number) = (end, head.first_record());
        while let Frame::Whole { sealed, end } = frame_at(bytes, at) {
            self.take(key.open(number, sealed).and_then(compression::stored_form));
            self.records += 1;
            (at, number) = (end, number + 1);
        }
        Some(head)
    }

    /// One file of pages; gives what the list says of it when `head` names it.
    fn file_of_pages(
        &mut self,
        files: &dyn StoreFiles,
        key: &FileKey,
        head: Option<&Head>,
        (name, file): (String, FileName),
    ) -> Option<((u8, usize), UnpackedFile)> {
        let mut said = (0, 0, 0, 0);
        let mut compresses = false;
        match PageFile::open(files, key, file) {
            Ok(open) => {
                let pieces = open.plain_pieces(files, key);
                let compressed = pieces.iter().flatten().filter(|piece| piece.1).count();
                said = (
                    open.pages(),
                    compressed as u32,
                    open.entries(),
                    open.bytes(),
                );
                compresses = open.head().packing.codec == Codec::Zstd;
                for piece in pieces {
                    self.take(piece.map(|piece| piece.0));
                }
            }
            Err(_) => self.unopened += 1,
        }
        let order = match head {
            Some(Head::List(head)) => {
                let at = |list: &crate::pages::List| {
                    list.files().iter().position(|listed| listed.names(&file))
                };
                let words = head.words.as_ref().is_some_and(|words| words.name == file);
                let listed = at(&head.rows).map(|at| (0, at));
                let large = head.large.iter().position(|large| large.names(&file));
                listed
                    .or(at(&head.made).map(|at| (1, at)))
                    .or(words.then_some((2, 0)))
                    .or(large.map(|at| (3, at)))
            }
            _ => None,
        };
        let Some(order) = order else {
            self.unlisted.push(name);
            return None;
        };
        let unpacked = UnpackedFile {
            name,
            bytes: said.3,
            made_from_rows: order.0 == 1,
            of_words: order.0 == 2,
            of_large: order.0 == 3,
            pages: said.0,
            compresses,
            compressed_pages: said.1,
            entries: said.2,
        };
        Some((order, unpacked))
    }
}

/// Opens every piece of the folder `files` with `key`.
pub fn unpack(files: &dyn StoreFiles, key: &FileKey) -> Result<Unpacked, Refusal> {
    let read = |name: &str| -> Result<Vec<u8>, Refusal> {
        let bytes = files
            .read(name)
            .map_err(|e| io("read a file of the store", e))?;
        Ok(bytes.unwrap_or_default())
    };
    let mut out = Unpacked::default();
    let mut head = None;
    let mut of_pages = Vec::new();
    for name in files
        .list("")
        .map_err(|e| io("list the store's folder", e))?
    {
        if name == JOURNAL_FILE {
            head = out.journal(&read(&name)?, key);
        } else if let Some(generation) = name.strip_prefix(IMAGE_PREFIX) {
            let bytes = read(&name)?;
            let piece = match (frame_at(&bytes, 0), generation.parse::<u64>()) {
                (Frame::Whole { sealed, .. }, Ok(generation)) => {
                    let opened = key.open(image_piece(generation), sealed);
                    opened.and_then(compression::stored_form)
                }
                _ => None,
            };
            out.take(piece);
        } else if let Some(file) = FileName::of_file(&name) {
            of_pages.push((name, file));
        } else {
            out.pieces.push(read(&name)?);
        }
    }
    let mut listed = Vec::new();
    for file in of_pages {
        listed.extend(out.file_of_pages(files, key, head.as_ref(), file));
    }
    listed.sort_by_key(|(order, _)| *order);
    out.listed = listed.into_iter().map(|(_, file)| file).collect();
    for name in files.list(BLOB_FOLDER).unwrap_or_default() {
        let bytes = read(&format!("{BLOB_FOLDER}/{name}"))?;
        match unhex(&name) {
            Some(hash) => {
                let plain = BlobFiles::open_sealed_bytes(key, &hash, &bytes)
                    .ok_or_else(|| BlobFiles::damaged(&hash))?;
                out.pieces.push(plain);
            }
            None => out.pieces.push(bytes),
        }
    }
    Ok(out)
}
