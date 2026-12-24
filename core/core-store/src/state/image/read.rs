//! The reader of the v1 image, the mirror of its writer beside it: it reads the image from a stream and hands each row
//! over as it comes, so no moment of an open holds the image whole (the plain image of a big vault is many times the
//! moment it gives). It is as strict as the reader of the canonical form ([`core_base::fingerprint::read_canonical`]),
//! and never writes a value again to be so: a number, a length, a field name or a field order that the writer would not
//! have written is refused where it stands, and the keys of a map must grow in the writer's order. The few values of a
//! free shape (the kinds, a row's readers) go through the canonical reader itself, each alone.

use super::pages;
use crate::word_rows::follows_from_a_list;
use crate::state::{Cursor, FeedItem, Marker, MarkerKey, State};
use crate::{BlobHash, FeedEntry, Row, RowKey};
use core_base::fingerprint::{Id, read_canonical};
use core_base::register::Name;
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::Stamp;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::sync::Arc;

/// How much of the image stands in the reader at once, beside the one value it is reading.
const WINDOW: usize = 256 * 1024;
/// A value nests no deeper than this (the kinds nest four deep).
const DEEPEST: usize = 32;

/// Why a stream gave no moment.
#[derive(Debug)]
pub(crate) enum Unread {
    /// The stream itself failed or ended early.
    Stream(io::Error),
    /// The bytes are not what the writer of an image writes.
    Form(&'static str),
    /// The feed, the prune floor and the commit number do not fit together.
    Feed,
}

type Parsed<T> = Result<T, Unread>;

const NOT_A_VALUE: Unread = Unread::Form("a value the writer does not write");
const OUT_OF_ORDER: Unread = Unread::Form("a map out of the writer's order");

struct Reader<'a> {
    from: &'a mut dyn Read,
    window: Box<[u8]>,
    at: usize,
    end: usize,
}

impl State {
    /// The moment the image holds that `from` gives, to its last byte. Its words are not counted yet ([`Rows::settle`]).
    pub(crate) fn read_image(from: &mut dyn Read) -> Parsed<State> {
        let mut reader = Reader { from, window: vec![0; WINDOW].into(), at: 0, end: 0 };
        let state = reader.state()?;
        reader.at_end()?;
        Ok(state)
    }
}

impl Reader<'_> {
    fn state(&mut self) -> Parsed<State> {
        let mut state = State::default();
        if self.byte()? != core_rows::form::FORM_V1 {
            return Err(Unread::Form("a form this build does not read"));
        }
        self.fields(10)?;
        self.field("seq")?;
        state.seq = self.uint()?;
        self.field("feed")?;
        let mut first = None;
        let mut last = 0;
        for _ in 0..self.array()? {
            let item = self.feed_item()?;
            if item.entry.seq < last {
                return Err(Unread::Feed);
            }
            last = item.entry.seq;
            first.get_or_insert(last);
            // An image of before the lists held the words tells each posting beside its list. No reader is told of
            // those rows any more (they stay on this machine and follow from the list), so their lines go with them.
            if !follows_from_a_list(&item.entry.key.table) {
                state.feed.push(item);
            }
        }
        self.field("rows")?;
        self.ordered(pages::row, Self::row_key, |r, key| {
            let row = r.row()?;
            state.rows.take_in(key.clone(), row);
            Ok(())
        })?;
        self.field("kinds")?;
        state.kinds = self.whole_value::<Option<_>>()?.map(Arc::new);
        self.field("cursors")?;
        self.ordered(|a: &Vec<u8>, b| pages::bytes(a, b), Self::numbers, |r, reader| {
            let cursor = r.cursor()?;
            state.cursors.insert(reader.clone(), cursor);
            Ok(())
        })?;
        self.field("markers")?;
        self.ordered(pages::marker, Self::marker_key, |r, at| {
            let marker = r.marker()?;
            state.markers.insert(at.clone(), marker);
            Ok(())
        })?;
        self.field("blob_rows")?;
        self.ordered(pages::row, Self::row_key, |r, key| {
            let used = r.blobs()?;
            state.blob_rows.insert(key.clone(), used);
            Ok(())
        })?;
        state.count_row_uses();
        self.field("blob_uses")?;
        self.ordered(BlobHash::cmp, Self::blob, |r, hash| {
            let uses = r.uint()?;
            state.blob_uses.insert(*hash, uses);
            Ok(())
        })?;
        self.field("commit_of_row")?;
        self.ordered(pages::row, Self::row_key, |r, key| {
            let seq = r.uint()?;
            state.rows.commit_of(key, seq);
            Ok(())
        })?;
        self.field("pruned_through")?;
        state.pruned_through = self.uint()?;
        let fits = first.is_none_or(|first| first > state.pruned_through && last <= state.seq);
        if state.pruned_through > state.seq || !fits {
            return Err(Unread::Feed);
        }
        Ok(state)
    }

    // --- the values of the image

    /// A map whose keys grow by `order`, each given to `take` with the stream at its value.
    fn ordered<K>(
        &mut self,
        order: impl Fn(&K, &K) -> Ordering,
        key: impl Fn(&mut Self) -> Parsed<K>,
        mut take: impl FnMut(&mut Self, &K) -> Parsed<()>,
    ) -> Parsed<()> {
        let mut last: Option<K> = None;
        for _ in 0..self.map()? {
            let now = key(self)?;
            if last.as_ref().is_some_and(|last| order(last, &now).is_ge()) {
                return Err(OUT_OF_ORDER);
            }
            take(self, &now)?;
            last = Some(now);
        }
        Ok(())
    }

    fn row_key(&mut self) -> Parsed<RowKey> {
        self.fields(2)?;
        self.field("key")?;
        let key = self.binary()?;
        self.field("table")?;
        Ok(RowKey { table: self.name()?, key })
    }

    fn feed_item(&mut self) -> Parsed<FeedItem> {
        self.fields(3)?;
        self.field("entry")?;
        self.fields(4)?;
        self.field("key")?;
        let key = self.row_key()?;
        self.field("seq")?;
        let seq = self.uint()?;
        self.field("kind")?;
        let kind = self.name()?;
        self.field("deleted")?;
        let deleted = match self.byte()? {
            0xc2 => false,
            0xc3 => true,
            _ => return Err(NOT_A_VALUE),
        };
        let place = self.place()?;
        self.field("written")?;
        let written = Moment(self.uint()?);
        Ok(FeedItem { entry: FeedEntry { seq, key, kind, deleted }, place, written })
    }

    fn row(&mut self) -> Parsed<Row> {
        let fields = self.map()?;
        if fields != 4 && fields != 5 {
            return Err(NOT_A_VALUE);
        }
        self.field("body")?;
        let body = self.binary()?;
        self.field("kind")?;
        let kind = self.name()?;
        let place = self.place()?;
        self.field("stamp")?;
        self.fields(4)?;
        self.field("who")?;
        let who = self.id()?;
        self.field("when")?;
        let when = Moment(self.uint()?);
        self.field("basis")?;
        let basis = self.id()?;
        self.field("machine")?;
        let machine = self.id()?;
        let readers = match fields {
            5 => {
                self.field("readers")?;
                Some(self.whole_value::<Readers>()?)
            }
            _ => None,
        };
        Ok(Row::new(kind, place, Stamp { who, when, basis, machine }, body).with_readers(readers))
    }

    fn place(&mut self) -> Parsed<Place> {
        self.field("place")?;
        self.fields(4)?;
        self.field("facet")?;
        let facet = self.axis()?;
        self.field("world")?;
        let world = self.id()?;
        self.field("project")?;
        let project = self.axis()?;
        self.field("relationship")?;
        let relationship = self.axis()?;
        Ok(Place { world, facet, relationship, project })
    }

    fn axis(&mut self) -> Parsed<Axis> {
        if self.peek()? == 0x81 {
            self.fields(1)?;
            self.field("One")?;
            return Ok(Axis::One(self.id()?));
        }
        self.field("Whole")?;
        Ok(Axis::Whole)
    }

    fn cursor(&mut self) -> Parsed<Cursor> {
        self.fields(2)?;
        self.field("at")?;
        let at = Moment(self.uint()?);
        self.field("through")?;
        Ok(Cursor { through: self.uint()?, at })
    }

    fn marker_key(&mut self) -> Parsed<MarkerKey> {
        if self.array()? != 2 {
            return Err(NOT_A_VALUE);
        }
        Ok((self.name()?, self.numbers()?))
    }

    fn marker(&mut self) -> Parsed<Marker> {
        self.fields(3)?;
        self.field("key")?;
        let key = self.numbers()?;
        self.field("work")?;
        let work = self.name()?;
        self.field("token")?;
        Ok(Marker { work, key, token: self.id()? })
    }

    fn blob(&mut self) -> Parsed<BlobHash> {
        let hash = self.binary()?;
        Ok(BlobHash(hash.try_into().map_err(|_| NOT_A_VALUE)?))
    }

    fn blobs(&mut self) -> Parsed<BTreeSet<BlobHash>> {
        let mut out = BTreeSet::new();
        for _ in 0..self.array()? {
            let hash = self.blob()?;
            if out.last().is_some_and(|last| *last >= hash) {
                return Err(OUT_OF_ORDER);
            }
            out.insert(hash);
        }
        Ok(out)
    }

    fn name(&mut self) -> Parsed<Name> {
        let len = self.text_len()?;
        let text = std::str::from_utf8(self.take(len)?).map_err(|_| NOT_A_VALUE)?;
        Name::parse(text).map_err(|_| NOT_A_VALUE)
    }

    fn id(&mut self) -> Parsed<Id> {
        if self.binary_len()? != 33 {
            return Err(NOT_A_VALUE);
        }
        Id::from_stored(self.take(33)?).ok_or(NOT_A_VALUE)
    }

    /// The keys of markers and cursors: an array of numbers under 256.
    fn numbers(&mut self) -> Parsed<Vec<u8>> {
        let mut out = Vec::new();
        for _ in 0..self.array()? {
            out.push(u8::try_from(self.uint()?).map_err(|_| NOT_A_VALUE)?);
        }
        Ok(out)
    }

    /// The next value, whatever its shape, through the canonical reader.
    fn whole_value<T: serde::Serialize + serde::de::DeserializeOwned>(&mut self) -> Parsed<T> {
        let mut bytes = Vec::new();
        self.copy_value(&mut bytes, 0)?;
        read_canonical(&bytes).map_err(|_| NOT_A_VALUE)
    }

    /// Copies one value: only its extent is judged here.
    fn copy_value(&mut self, out: &mut Vec<u8>, depth: usize) -> Parsed<()> {
        if depth > DEEPEST {
            return Err(NOT_A_VALUE);
        }
        let head = self.byte()?;
        out.push(head);
        let (plain, values) = match head {
            0x00..=0x7f | 0xc0 | 0xc2 | 0xc3 | 0xe0..=0xff => (0, 0),
            0x80..=0x8f => (0, 2 * usize::from(head & 0xf)),
            0x90..=0x9f => (0, usize::from(head & 0xf)),
            0xa0..=0xbf => (usize::from(head & 0x1f), 0),
            0xcc | 0xd0 => (1, 0),
            0xcd | 0xd1 => (2, 0),
            0xce | 0xd2 => (4, 0),
            0xcb | 0xcf | 0xd3 => (8, 0),
            0xc4 | 0xd9 => (self.copy_len(1, out)?, 0),
            0xc5 | 0xda => (self.copy_len(2, out)?, 0),
            0xc6 | 0xdb => (self.copy_len(4, out)?, 0),
            0xdc => (0, self.copy_len(2, out)?),
            0xdd => (0, self.copy_len(4, out)?),
            0xde => (0, 2 * self.copy_len(2, out)?),
            0xdf => (0, 2 * self.copy_len(4, out)?),
            _ => return Err(NOT_A_VALUE),
        };
        self.append(plain, out)?;
        for _ in 0..values {
            self.copy_value(out, depth + 1)?;
        }
        Ok(())
    }

    fn copy_len(&mut self, width: usize, out: &mut Vec<u8>) -> Parsed<usize> {
        let bytes = self.take(width)?;
        out.extend_from_slice(bytes);
        Ok(bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b)))
    }

    // --- the shortest MessagePack forms (`encoding.rs`)

    fn uint(&mut self) -> Parsed<u64> {
        let (width, least) = match self.byte()? {
            small @ 0..=0x7f => return Ok(small.into()),
            0xcc => (1, 0x80),
            0xcd => (2, 0x100),
            0xce => (4, 0x1_0000),
            0xcf => (8, 0x1_0000_0000),
            _ => return Err(NOT_A_VALUE),
        };
        self.number(width, least)
    }

    /// A number of `width` bytes that no shorter form writes.
    fn number(&mut self, width: usize, least: u64) -> Parsed<u64> {
        let n = self.take(width)?.iter().fold(0, |n, b| n << 8 | u64::from(*b));
        if n < least { Err(NOT_A_VALUE) } else { Ok(n) }
    }

    fn len(&mut self, width: usize, least: u64) -> Parsed<usize> {
        usize::try_from(self.number(width, least)?).map_err(|_| NOT_A_VALUE)
    }

    fn map(&mut self) -> Parsed<usize> {
        match self.byte()? {
            head @ 0x80..=0x8f => Ok(usize::from(head & 0xf)),
            0xde => self.len(2, 16),
            0xdf => self.len(4, 0x1_0000),
            _ => Err(NOT_A_VALUE),
        }
    }

    fn array(&mut self) -> Parsed<usize> {
        match self.byte()? {
            head @ 0x90..=0x9f => Ok(usize::from(head & 0xf)),
            0xdc => self.len(2, 16),
            0xdd => self.len(4, 0x1_0000),
            _ => Err(NOT_A_VALUE),
        }
    }

    fn text_len(&mut self) -> Parsed<usize> {
        match self.byte()? {
            head @ 0xa0..=0xbf => Ok(usize::from(head & 0x1f)),
            0xd9 => self.len(1, 32),
            // No name and no field of an image is longer.
            _ => Err(NOT_A_VALUE),
        }
    }

    fn binary_len(&mut self) -> Parsed<usize> {
        match self.byte()? {
            0xc4 => self.len(1, 0),
            0xc5 => self.len(2, 0x100),
            0xc6 => self.len(4, 0x1_0000),
            _ => Err(NOT_A_VALUE),
        }
    }

    fn binary(&mut self) -> Parsed<Vec<u8>> {
        let len = self.binary_len()?;
        // Room for what stands here, and no more than the stream really gives where it says a great length.
        let mut out = Vec::with_capacity(len.min(WINDOW));
        self.append(len, &mut out)?;
        Ok(out)
    }

    /// A struct of exactly this many fields.
    fn fields(&mut self, n: usize) -> Parsed<()> {
        if self.map()? == n { Ok(()) } else { Err(NOT_A_VALUE) }
    }

    fn field(&mut self, name: &'static str) -> Parsed<()> {
        let len = self.text_len()?;
        if len == name.len() && self.take(len)? == name.as_bytes() {
            Ok(())
        } else {
            Err(Unread::Form("a field the writer does not write there"))
        }
    }

    // --- the stream

    /// At least `n` bytes in the window (`n` at most [`WINDOW`]).
    fn fill(&mut self, n: usize) -> Parsed<()> {
        if self.end - self.at >= n {
            return Ok(());
        }
        self.window.copy_within(self.at..self.end, 0);
        self.end -= self.at;
        self.at = 0;
        while self.end < n {
            match self.from.read(&mut self.window[self.end..]) {
                Ok(0) => return Err(Unread::Form("an end before its end")),
                Ok(read) => self.end += read,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Unread::Stream(e)),
            }
        }
        Ok(())
    }

    fn peek(&mut self) -> Parsed<u8> {
        self.fill(1)?;
        Ok(self.window[self.at])
    }

    fn byte(&mut self) -> Parsed<u8> {
        let byte = self.peek()?;
        self.at += 1;
        Ok(byte)
    }

    /// The next `n` bytes, where they stand (`n` at most [`WINDOW`]).
    fn take(&mut self, n: usize) -> Parsed<&[u8]> {
        self.fill(n)?;
        self.at += n;
        Ok(&self.window[self.at - n..self.at])
    }

    fn append(&mut self, mut n: usize, out: &mut Vec<u8>) -> Parsed<()> {
        while n > 0 {
            let part = n.min(WINDOW);
            out.extend_from_slice(self.take(part)?);
            n -= part;
        }
        Ok(())
    }

    fn at_end(&mut self) -> Parsed<()> {
        match self.fill(1) {
            Err(Unread::Form(_)) => Ok(()),
            Err(stream) => Err(stream),
            Ok(()) => Err(Unread::Form("bytes after its end")),
        }
    }
}
