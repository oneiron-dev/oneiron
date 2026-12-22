//! How a cut lies in its parts: which row goes to which side, in what order, once or as often as it was asked for,
//! what of a row a line holds, and the pins a part's record keeps of its occurrences. Values in, values out.

use crate::forms::{Content, Holdout, OccurrencePin, Order, PrepareChoices, Repeats, SetSide};
use crate::pure::{self, Cut, CutRow, Side};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{BlobHash, RowKey};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Which rows of a cut are held out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Split {
    /// By the source family, this share in thousandths: a family is never on both sides.
    BySource(u16),
    /// The rows at these places, whatever their family: the caller's own choice.
    At(BTreeSet<usize>),
    /// None: the cut has a training part alone.
    TrainingOnly,
}

/// How a cut is laid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub content: Content,
    pub order: Order,
    pub repeats: Repeats,
    pub split: Split,
}

/// One requested occurrence that entered a cut: its place in the request, its row, and the version that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Occurrence {
    pub at: u32,
    pub source: RowKey,
    pub version: Id,
}

/// Which of the rows offered to a cut one side of it is: the row of each line, in the order of the lines (`at`), and
/// the rows the side is made from (`from`), the repeats left out of the same families among them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Places {
    pub at: Vec<usize>,
    pub from: Vec<usize>,
}

/// A cut as it was laid, and where each side's rows were offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Laid {
    pub cut: Cut,
    pub training: Places,
    pub held_out: Places,
}

/// A row on its side, before the side is laid.
struct Placed<'a> {
    hash: BlobHash,
    at: usize,
    row: &'a CutRow,
}

impl Layout {
    /// The layout a call asks for over a request of `requested` rows. A share and a choice that names its held-out
    /// rows (or none) contradict each other: only the automatic split takes a share.
    pub fn asked(
        choices: &PrepareChoices,
        held_out_permille: u16,
        requested: usize,
    ) -> Result<Layout, (Name, String)> {
        let unreadable = |why: &str| Err((words::INPUT_UNREADABLE, why.to_string()));
        let split = match (&choices.holdout, held_out_permille) {
            (Holdout::Automatic, 1..=999) => Split::BySource(held_out_permille),
            (Holdout::Automatic, _) => {
                return unreadable("the held-out share is between 1 and 999 thousandths");
            }
            (_, 1..) => {
                return unreadable(
                    "a cut that names its held-out rows, or holds none out, takes no share: 0 thousandths",
                );
            }
            (Holdout::Indices(at), 0) if at.iter().any(|at| *at as usize >= requested) => {
                return unreadable("a held-out index names a row of the request, counted from 0");
            }
            (Holdout::Indices(at), 0) => Split::At(at.iter().map(|at| *at as usize).collect()),
            (Holdout::None, 0) => Split::TrainingOnly,
        };
        Ok(Layout {
            content: choices.content,
            order: choices.order,
            repeats: choices.repeats,
            split,
        })
    }

    /// The same layout over the rows that ENTERED: a held-out index names a place of the request, and a row that was
    /// left out before the cut moves none of the others to the wrong side.
    pub fn over(self, entered: &[Occurrence]) -> Layout {
        let Split::At(asked) = &self.split else {
            return self;
        };
        let entered = entered.iter().enumerate();
        let at = entered
            .filter(|(_, one)| asked.contains(&(one.at as usize)))
            .map(|(at, _)| at)
            .collect();
        Layout {
            split: Split::At(at),
            ..self
        }
    }

    fn holds_out(&self, at: usize, row: &CutRow) -> bool {
        match &self.split {
            Split::BySource(permille) => pure::held_out(&row.group, *permille),
            Split::At(places) => places.contains(&at),
            Split::TrainingOnly => false,
        }
    }

    /// One side, laid in the order asked for. By content, its lines stand in the order of their content hashes, and
    /// of two rows with one content the row of the smaller family is kept: the same rows give the same side however
    /// they came. In the request's order, the first of them is kept.
    fn side(&self, mut placed: Vec<Placed>) -> (Side, Places) {
        if self.order == Order::ByContent {
            placed.sort_by(|a, b| (a.hash, &a.row.group, a.at).cmp(&(b.hash, &b.row.group, b.at)));
        }
        let given: Vec<(usize, &[u8])> = placed
            .iter()
            .map(|one| (one.at, one.row.group.as_slice()))
            .collect();
        if self.repeats == Repeats::LeftOut {
            let mut seen = BTreeSet::new();
            placed.retain(|one| seen.insert(one.hash));
        }
        let groups: BTreeSet<&[u8]> = placed.iter().map(|one| one.row.group.as_slice()).collect();
        let mut bytes = Vec::new();
        for one in &placed {
            bytes.extend_from_slice(&laid(self.content, &one.row.line));
            bytes.push(b'\n');
        }
        let side = Side {
            bytes,
            rows: placed.len() as u32,
            groups: groups.iter().map(|group| group.to_vec()).collect(),
        };
        let from = given.iter().filter(|(_, group)| groups.contains(group));
        let places = Places {
            at: placed.iter().map(|one| one.at).collect(),
            from: from.map(|(at, _)| *at).collect(),
        };
        (side, places)
    }
}

/// Lays a cut. Both sides must hold a row, unless the cut is for training alone. Contents on both sides are counted
/// as exact overlaps, whoever chose the split.
pub(crate) fn lay(rows: &[CutRow], layout: &Layout) -> Result<Laid, (Name, String)> {
    ceilings(rows)?;
    let mut placed: [Vec<Placed>; 2] = Default::default();
    for (at, row) in rows.iter().enumerate() {
        let hash = BlobHash::of(&row.line);
        placed[usize::from(layout.holds_out(at, row))].push(Placed { hash, at, row });
    }
    let contents =
        |side: &[Placed]| -> BTreeSet<BlobHash> { side.iter().map(|one| one.hash).collect() };
    let exact_overlaps = contents(&placed[0])
        .intersection(&contents(&placed[1]))
        .count() as u64;
    let [(training, trained_on), (held_out, kept_out)] = placed.map(|side| layout.side(side));
    if training.rows == 0 || (held_out.rows == 0 && layout.split != Split::TrainingOnly) {
        return Err((
            words::SET_EMPTY,
            "a set needs training and held-out rows in separate sources".into(),
        ));
    }
    let repeats = rows.len() as u64 - u64::from(training.rows) - u64::from(held_out.rows);
    let left_out = (repeats > 0).then_some((pure::LEFT_DUPLICATE, repeats));
    Ok(Laid {
        cut: Cut {
            training,
            held_out,
            exact_overlaps,
            left_out: left_out.into_iter().collect(),
            others_joined: others_joined(rows),
        },
        training: trained_on,
        held_out: kept_out,
    })
}

fn ceilings(rows: &[CutRow]) -> Result<(), (Name, String)> {
    let too_large = |why: String| Err((words::TOO_LARGE, why));
    if rows.len() > pure::CUT_ROWS_MAX {
        return too_large(format!("a cut takes at most {} rows", pure::CUT_ROWS_MAX));
    }
    if rows.iter().any(|r| r.line.len() > pure::LINE_BYTES_MAX) {
        let most = pure::LINE_BYTES_MAX;
        return too_large(format!("one row's content is at most {most} bytes"));
    }
    Ok(())
}

/// The foreign sources of every row that entered, each once and sorted. The rows of one family share one set.
fn others_joined(rows: &[CutRow]) -> Vec<String> {
    let mut read = BTreeSet::new();
    let mut joined = BTreeSet::new();
    for others in rows.iter().filter_map(|row| row.others.as_ref()) {
        if read.insert(Rc::as_ptr(others)) {
            joined.extend(others.iter().cloned());
        }
    }
    joined.into_iter().collect()
}

/// The media type of a part's bytes, as the part's record names it.
pub(crate) fn media_type(content: Content) -> &'static str {
    match content {
        Content::Text => "text/plain",
        Content::Fields => "application/x-ndjson",
    }
}

/// What a cut takes of one row: what it hashes, and what [`laid`] writes as one line.
pub(crate) fn content_of(
    content: Content,
    text: String,
    fields: &BTreeMap<String, String>,
) -> Vec<u8> {
    match content {
        Content::Text => text.into_bytes(),
        Content::Fields => {
            let mut out = String::from("{\"text\":");
            json_text(&mut out, &text);
            out.push_str(",\"fields\":{");
            for (n, (name, value)) in fields.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                json_text(&mut out, name);
                out.push(':');
                json_text(&mut out, value);
            }
            out.push_str("}}");
            out.into_bytes()
        }
    }
}

/// A string as JSON writes it, on one line: a reader of JSON is given back the same bytes.
fn json_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The line a part holds of a row's content. A JSON object is one line already; plain words have theirs escaped.
fn laid(content: Content, line: &[u8]) -> Cow<'_, [u8]> {
    match content {
        Content::Text => Cow::Owned(pure::line_of(line)),
        Content::Fields => Cow::Borrowed(line),
    }
}

/// Counts one row's content as its part will hold it ([`pure::Collected`]).
pub(crate) fn collect(
    collected: &mut pure::Collected,
    content: Content,
    line: &[u8],
) -> Result<(), (Name, String)> {
    match content {
        Content::Text => collected.add(line),
        Content::Fields => collected.add_laid(line.len() as u64),
    }
}

/// The pins of a part: one for each line, in the order the lines lie.
pub(crate) fn pins(
    which: SetSide,
    places: &Places,
    rows: &[CutRow],
    entered: &[Occurrence],
) -> Vec<OccurrencePin> {
    let pin = |at: &usize| OccurrencePin {
        at: entered[*at].at,
        source: entered[*at].source.clone(),
        version: entered[*at].version,
        family: pure::family_id(&rows[*at].group),
        side: which,
    };
    places.at.iter().map(pin).collect()
}

/// The rows a part is made from, each once: every row on its side of a family that has a line there, the repeats that
/// were left out among them. An erase of any of them takes the part.
pub(crate) fn made_from(places: &Places, entered: &[Occurrence]) -> Vec<RowKey> {
    let keys: BTreeSet<&RowKey> = places.from.iter().map(|at| &entered[*at].source).collect();
    keys.into_iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn rows_strategy() -> impl Strategy<Value = Vec<CutRow>> {
        let row = (0u8..6, prop::collection::vec(any::<u8>(), 0..4));
        prop::collection::vec(row, 1..24).prop_map(|rows| {
            let row = |(group, line)| CutRow {
                group: vec![group],
                line,
                others: None,
            };
            rows.into_iter().map(row).collect()
        })
    }

    /// The words of the rows as they were asked for: in their order, with their repeats.
    fn as_asked(split: Split) -> Layout {
        Layout {
            content: Content::Text,
            order: Order::Input,
            repeats: Repeats::Kept,
            split,
        }
    }

    /// Reads a line of plain words back: the other half of [`pure::line_of`].
    fn unescaped(line: &[u8]) -> Vec<u8> {
        let mut bytes = line.iter().copied();
        let mut out = Vec::new();
        while let Some(b) = bytes.next() {
            out.push(match b {
                b'\\' => match bytes.next().expect("an escape has its letter") {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b => b,
                },
                b => b,
            });
        }
        out
    }

    /// Reads one JSON string as RFC 8259 spells it, and gives what follows it.
    fn json_string(from: &str) -> (String, &str) {
        let mut rest = from.strip_prefix('"').expect("a string opens");
        let mut out = String::new();
        loop {
            let c = rest.chars().next().expect("a string closes");
            rest = &rest[c.len_utf8()..];
            match c {
                '"' => return (out, rest),
                '\\' => {
                    let escaped = rest.as_bytes()[0];
                    let mut taken = 1;
                    out.push(match escaped {
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            taken = 5;
                            let code = u32::from_str_radix(&rest[1..5], 16).expect("four digits");
                            char::from_u32(code).expect("a character")
                        }
                        other => char::from(other),
                    });
                    rest = &rest[taken..];
                }
                c => {
                    assert!(c >= ' ', "a control character stands escaped");
                    out.push(c);
                }
            }
        }
    }

    proptest! {
        /// The request's order with its repeats kept and its held-out places named: each side IS the rows asked for on
        /// it, one for one, in their order and to the byte, and each line's pin names the place it was asked at.
        #[test]
        fn a_side_in_the_requests_order_is_the_rows_asked_for_on_it_byte_for_byte(
            rows in rows_strategy(),
            picks in prop::collection::vec(any::<bool>(), 24),
        ) {
            let held: BTreeSet<usize> = (0..rows.len()).filter(|at| picks[*at]).collect();
            let layout = as_asked(Split::At(held.clone()));
            let asked = |on_held: bool| -> Vec<usize> {
                let on_side = |at: &usize| held.contains(at) == on_held;
                (0..rows.len()).filter(on_side).collect()
            };
            let cut = lay(&rows, &layout);
            if held.is_empty() || held.len() == rows.len() {
                prop_assert_eq!(cut.err().map(|refused| refused.0), Some(words::SET_EMPTY));
                return Ok(());
            }
            let Laid { cut, training, held_out } = cut.expect("both sides hold a row");
            let sides = [(&cut.training, training, false), (&cut.held_out, held_out, true)];
            for (side, places, on_held) in sides {
                let mut lines: Vec<&[u8]> = side.bytes.split(|b| *b == b'\n').collect();
                prop_assert_eq!(lines.pop(), Some(&b""[..]), "the last line ends");
                let read: Vec<Vec<u8>> = lines.into_iter().map(unescaped).collect();
                let wanted = asked(on_held).into_iter().map(|at| rows[at].line.clone());
                prop_assert_eq!(read, wanted.collect::<Vec<_>>());
                prop_assert_eq!(places.at, asked(on_held));
            }
            prop_assert!(cut.left_out.is_empty(), "nothing asked for is left out");
        }

        /// A cut for training alone lays every row in its one part.
        #[test]
        fn a_cut_for_training_alone_holds_nothing_out(rows in rows_strategy()) {
            let cut = lay(&rows, &as_asked(Split::TrainingOnly)).expect("one part is enough").cut;
            prop_assert_eq!(cut.training.rows as usize, rows.len());
            prop_assert_eq!(cut.held_out, Side::default());
        }

        /// Every field's name and value comes back from its line, byte for byte, in one line.
        #[test]
        fn a_line_of_fields_gives_every_value_back_byte_for_byte(
            text in any::<String>(),
            fields in prop::collection::btree_map(any::<String>(), any::<String>(), 0..4),
        ) {
            let line = content_of(Content::Fields, text.clone(), &fields);
            let line = String::from_utf8(line).expect("JSON is text");
            prop_assert!(!line.contains(['\n', '\r']), "one row is one line");
            let words = line.strip_prefix("{\"text\":").expect("the row's words first");
            let (read, mut rest) = json_string(words);
            prop_assert_eq!(read, text);
            rest = rest.strip_prefix(",\"fields\":{").expect("then its fields");
            let mut found = BTreeMap::new();
            while rest != "}}" {
                let (name, after) = json_string(rest.strip_prefix(',').unwrap_or(rest));
                let after = after.strip_prefix(':').expect("a value follows its name");
                let (value, after) = json_string(after);
                found.insert(name, value);
                rest = after;
            }
            prop_assert_eq!(found, fields);
        }
    }

    /// A held-out index is a place of the REQUEST: a row left out before the cut shifts nothing.
    #[test]
    fn a_held_out_index_keeps_its_row_when_an_earlier_one_was_left_out() {
        let source = RowKey::new(Name::new("memory.record"), b"a row".to_vec());
        let version = Id::of(pure::PURPOSE_RUN, &[b"a version"]);
        let entered = [0, 2, 3].map(|at| Occurrence {
            at,
            source: source.clone(),
            version,
        });
        let choices = PrepareChoices {
            holdout: Holdout::Indices([1, 3].into()),
            ..PrepareChoices::default()
        };
        let layout = Layout::asked(&choices, 0, 4).expect("reads").over(&entered);
        assert_eq!(
            layout.split,
            Split::At([2].into()),
            "the row asked for at 3 alone"
        );
        for (permille, requested, why) in [(300, 4, "a share too"), (0, 3, "past the request")] {
            let refused = Layout::asked(&choices, permille, requested).err();
            assert_eq!(refused.map(|r| r.0), Some(words::INPUT_UNREADABLE), "{why}");
        }
    }
}
