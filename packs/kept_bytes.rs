//! The kept bytes of a crate of published forms (`packs/forms-*/kept_bytes.tsv`), and what holds of them. Each such
//! crate's test includes this file (`#[path]`), as a pack's tests include `declaration_pin.rs`.
//!
//! A line of the file is one value of one form: its mark, the postcard bytes in hex, the same value as JSON text,
//! with a tab between them. An enum's line is a list that holds every case. The first lines were written from the
//! forms as each pack still spelled them. A line is added when a form grows, and no line is ever changed: a pack built
//! before the change still sends and reads those bytes.
//!
//! An id in a field whose name ends in `key` is that name in letters, then zeros: the scan before a landing takes a
//! digest there for a secret.

// A crate whose forms never grew has no earlier line to read, and most forms read their own text.
#![allow(dead_code)]

use core_pack_api::base::hex;
use serde::de::DeserializeOwned;
use serde::ser::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub struct Kept {
    lines: BTreeMap<&'static str, (Vec<u8>, &'static str)>,
    read: BTreeSet<&'static str>,
}

impl Kept {
    pub fn of(file: &'static str) -> Kept {
        let line = |line: &'static str| {
            let mut parts = line.splitn(3, '\t');
            let mut part = || {
                parts
                    .next()
                    .unwrap_or_else(|| panic!("three parts: {line}"))
            };
            let (mark, bytes, text) = (part(), part(), part());
            (
                mark,
                (
                    hex::decode_vec(bytes).unwrap_or_else(|| panic!("{mark}: hex")),
                    text,
                ),
            )
        };
        let lines: BTreeMap<_, _> = file.lines().map(line).collect();
        assert_eq!(lines.len(), file.lines().count(), "a mark stands once");
        Kept {
            lines,
            read: BTreeSet::new(),
        }
    }

    fn line(&mut self, mark: &str) -> (Vec<u8>, &'static str) {
        let (mark, line) = self
            .lines
            .get_key_value(mark)
            .unwrap_or_else(|| panic!("no line {mark}"));
        self.read.insert(*mark);
        line.clone()
    }

    /// The line is a value of `Form` and of `Published`, both ways: from its text to its bytes, from its bytes to
    /// its text.
    pub fn holds<Form: Serialize + DeserializeOwned, Published: Serialize + DeserializeOwned>(
        &mut self,
        mark: &str,
    ) {
        let (bytes, text) = self.line(mark);
        both_ways::<Published>(mark, &bytes, text);
        both_ways::<Form>(mark, &bytes, text);
    }

    /// As `holds`, for a form that does not read its own text: the value is read from the line's bytes, says the
    /// line's text and is written as those bytes again.
    pub fn holds_from_its_bytes<
        Form: Serialize + DeserializeOwned,
        Published: Serialize + DeserializeOwned,
    >(
        &mut self,
        mark: &str,
    ) {
        let (bytes, text) = self.line(mark);
        is_written(mark, &is_read::<Published>(mark, &bytes, text), &bytes);
        is_written(mark, &is_read::<Form>(mark, &bytes, text), &bytes);
    }

    /// As `holds`, for a publisher's type whose text is not its form's: `Form` is held both ways, `Published` to the
    /// line's bytes alone, read from them and written as them again. Gives the value it read.
    pub fn holds_postcard_of_publisher<
        Form: Serialize + DeserializeOwned,
        Published: Serialize + DeserializeOwned,
    >(
        &mut self,
        mark: &str,
    ) -> Published {
        let (bytes, text) = self.line(mark);
        both_ways::<Form>(mark, &bytes, text);
        let what = std::any::type_name::<Published>();
        let published = postcard::from_bytes::<Published>(&bytes)
            .unwrap_or_else(|e| panic!("{mark} as {what}: {e}"));
        is_written(mark, &published, &bytes);
        published
    }

    /// The line is a form as it was before it grew: today's `Form` still reads it, as the value its text says.
    pub fn still_reads<Form: Serialize + DeserializeOwned>(&mut self, mark: &str) {
        let (bytes, text) = self.line(mark);
        let read: Form = postcard::from_bytes(&bytes).unwrap_or_else(|e| panic!("{mark}: {e}"));
        let said: Form = serde_json::from_str(text).unwrap_or_else(|e| panic!("{mark}: {e}"));
        assert_eq!(json(&read), json(&said), "{mark}");
    }

    /// A reader of the shorter form alone reads the longer line, and what it reads is the shorter line.
    pub fn begins_with<Shorter: Serialize + DeserializeOwned>(
        &mut self,
        longer: &str,
        shorter: &str,
    ) {
        let ((long, _), (short, _)) = (self.line(longer), self.line(shorter));
        let (read, _) =
            postcard::take_from_bytes::<Shorter>(&long).unwrap_or_else(|e| panic!("{longer}: {e}"));
        assert_eq!(
            postcard::to_allocvec(&read).expect("plain data"),
            short,
            "{longer} begins with {shorter}"
        );
    }

    pub fn all_were_read(&self) {
        let left: Vec<_> = self
            .lines
            .keys()
            .filter(|mark| !self.read.contains(*mark))
            .collect();
        assert!(left.is_empty(), "lines no type was read from: {left:?}");
    }
}

fn both_ways<T: Serialize + DeserializeOwned>(mark: &str, bytes: &[u8], text: &str) {
    let what = std::any::type_name::<T>();
    let said: T = serde_json::from_str(text).unwrap_or_else(|e| panic!("{mark} as {what}: {e}"));
    is_written(mark, &said, bytes);
    is_read::<T>(mark, bytes, text);
}

fn is_written<T: Serialize>(mark: &str, value: &T, bytes: &[u8]) {
    let what = std::any::type_name::<T>();
    assert_eq!(
        hex::encode(&postcard::to_allocvec(value).expect("plain data")),
        hex::encode(bytes),
        "{mark} as {what} is written"
    );
}

fn is_read<T: Serialize + DeserializeOwned>(mark: &str, bytes: &[u8], text: &str) -> T {
    let what = std::any::type_name::<T>();
    let read: T = postcard::from_bytes(bytes).unwrap_or_else(|e| panic!("{mark} as {what}: {e}"));
    let text: serde_json::Value = serde_json::from_str(text).expect("JSON text");
    assert_eq!(json(&read), text, "{mark} as {what} is read");
    read
}

fn json<T: Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).expect("plain data")
}
