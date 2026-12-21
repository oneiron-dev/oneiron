//! The bounded writer for `ImageOut`. Its maps (including struct fields) are in
//! encoded-key order: for field names, shortest first, then lexical. A count
//! pass gives the exact number of authenticated parts before sealing begins.

mod encoding;
mod kinds;
mod pages;

use super::{Cursor, FeedItem, Marker, MarkerKey, Name, Row, RowKey, State};
use crate::BlobHash;
use core_rows::readers::{Readers, TERM_LEVEL, TERM_NAMED, TERM_ROSTER, Term};
use core_rows::scope::{Axis, Place};
use std::collections::BTreeSet;
use std::io::{Result, Write};

struct Image<'a> {
    out: Option<&'a mut dyn Write>,
    len: usize,
}

impl State {
    pub(crate) fn stream_image(&self, out: Option<&mut dyn Write>) -> Result<usize> {
        let mut image = Image { out, len: 0 };
        image.bytes(&[core_rows::form::FORM_V1])?;
        image.fields(self)?;
        Ok(image.len)
    }
}

impl Image<'_> {
    fn fields(&mut self, state: &State) -> Result<()> {
        self.map(10)?;
        self.text("seq")?;
        self.uint(state.seq)?;
        self.text("feed")?;
        self.array(state.feed.len())?;
        for item in state.feed.iter() {
            self.feed(item)?;
        }
        self.text("rows")?;
        let rows = &state.rows;
        self.ordered(rows.len(), || rows.iter(), pages::row, Self::row)?;
        self.text("kinds")?;
        self.kinds(state.kinds.as_deref())?;
        self.text("cursors")?;
        let cursors = &state.cursors;
        self.ordered(
            cursors.len(),
            || cursors.iter(),
            |a, b| pages::bytes(a, b),
            Self::cursor,
        )?;
        self.text("markers")?;
        let markers = &state.markers;
        self.ordered(
            markers.len(),
            || markers.iter(),
            pages::marker,
            Self::marker,
        )?;
        self.text("blob_rows")?;
        let blobs = &state.blob_rows;
        self.ordered(blobs.len(), || blobs.iter(), pages::row, Self::blobs)?;
        self.text("blob_uses")?;
        self.map(state.blob_uses.len())?;
        // Every BlobHash has the same binary header, so Rust order already fits.
        for (hash, count) in state.blob_uses.iter() {
            self.binary(&hash.0)?;
            self.uint(*count)?;
        }
        self.text("commit_of_row")?;
        let commits = &state.commit_of_row;
        self.ordered(commits.len(), || commits.iter(), pages::row, Self::commit)?;
        self.text("pruned_through")?;
        self.uint(state.pruned_through)
    }

    fn key(&mut self, key: &RowKey) -> Result<()> {
        self.map(2)?;
        self.text("key")?;
        self.binary(&key.key)?;
        self.text("table")?;
        self.text(key.table.as_str())
    }

    fn commit(&mut self, key: &RowKey, seq: &u64) -> Result<()> {
        self.key(key)?;
        self.uint(*seq)
    }

    fn blobs(&mut self, key: &RowKey, hashes: &BTreeSet<BlobHash>) -> Result<()> {
        self.key(key)?;
        self.array(hashes.len())?;
        for hash in hashes {
            self.binary(&hash.0)?;
        }
        Ok(())
    }

    fn cursor(&mut self, key: &Vec<u8>, cursor: &Cursor) -> Result<()> {
        self.numbers(key)?;
        self.map(2)?;
        self.text("at")?;
        self.uint(cursor.at.0)?;
        self.text("through")?;
        self.uint(cursor.through)
    }

    fn marker(&mut self, key: &MarkerKey, marker: &Marker) -> Result<()> {
        self.array(2)?;
        self.text(key.0.as_str())?;
        self.numbers(&key.1)?;
        self.map(3)?;
        self.text("key")?;
        self.numbers(&marker.key)?;
        self.text("work")?;
        self.text(marker.work.as_str())?;
        self.text("token")?;
        self.binary(&marker.token.to_stored())
    }

    fn axis(&mut self, axis: Axis) -> Result<()> {
        match axis {
            Axis::Whole => self.text("Whole"),
            Axis::One(id) => {
                self.map(1)?;
                self.text("One")?;
                self.binary(&id.to_stored())
            }
        }
    }

    fn place(&mut self, place: &Place) -> Result<()> {
        self.text("place")?;
        self.map(4)?;
        self.text("facet")?;
        self.axis(place.facet)?;
        self.text("world")?;
        self.binary(&place.world.to_stored())?;
        self.text("project")?;
        self.axis(place.project)?;
        self.text("relationship")?;
        self.axis(place.relationship)
    }

    fn feed(&mut self, item: &FeedItem) -> Result<()> {
        let entry = &item.entry;
        self.map(3)?;
        self.text("entry")?;
        self.map(4)?;
        self.text("key")?;
        self.key(&entry.key)?;
        self.text("seq")?;
        self.uint(entry.seq)?;
        self.text("kind")?;
        self.text(entry.kind.as_str())?;
        self.text("deleted")?;
        self.bytes(&[if entry.deleted { 0xc3 } else { 0xc2 }])?;
        self.place(&item.place)?;
        self.text("written")?;
        self.uint(item.written.0)
    }

    fn row(&mut self, key: &RowKey, row: &Row) -> Result<()> {
        self.key(key)?;
        self.map(4 + usize::from(row.readers.is_some()))?;
        self.text("body")?;
        self.binary(&row.body)?;
        self.text("kind")?;
        self.text(row.kind.as_str())?;
        self.place(&row.place)?;
        self.text("stamp")?;
        self.map(4)?;
        self.text("who")?;
        self.binary(&row.stamp.who.to_stored())?;
        self.text("when")?;
        self.uint(row.stamp.when.0)?;
        self.text("basis")?;
        self.binary(&row.stamp.basis.to_stored())?;
        self.text("machine")?;
        self.binary(&row.stamp.machine.to_stored())?;
        if let Some(readers) = &row.readers {
            self.text("readers")?;
            self.readers(readers)?;
        }
        Ok(())
    }

    fn readers(&mut self, readers: &Readers) -> Result<()> {
        self.array(readers.terms().len())?;
        for term in readers.terms() {
            self.array(2)?;
            self.term(term)?;
        }
        Ok(())
    }

    fn term(&mut self, term: &Term) -> Result<()> {
        let stored;
        let (number, bytes) = match term {
            Term::Named(ids) => {
                self.uint(TERM_NAMED.into())?;
                self.bin_len(ids.len() * 33)?;
                for id in ids {
                    self.bytes(&id.to_stored())?;
                }
                return Ok(());
            }
            Term::Roster(id) => {
                stored = id.to_stored();
                (TERM_ROSTER, stored.as_slice())
            }
            Term::Level(band) => (TERM_LEVEL, std::slice::from_ref(band)),
            Term::Later { number, bytes } => (*number, bytes.as_slice()),
        };
        self.uint(number.into())?;
        self.binary(bytes)
    }
}
