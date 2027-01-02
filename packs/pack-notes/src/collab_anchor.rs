//! A place in a note's text that names its characters, for a request to an agent and for a suggestion. An anchor
//! holds the identity of every character of its span, so it is found again after any edit elsewhere, and it is
//! found NOWHERE once one of its characters is gone or a new one stands between them: never at a near place, never
//! at another copy of the same words. Values in, values out; no row is read here.
//!
//! Every offset and length is in characters (Unicode scalar values) of the whole text, as `DocumentRead::places` is.

use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{CharId, DocumentRead, OpId, Version};
use serde::{Deserialize, Serialize};

/// The most characters one anchor spans.
pub const MAX_ANCHOR_CHARS: usize = 16_384;
/// The most runs of characters, each of one operation, one anchor is stored as.
pub const MAX_ANCHOR_RUNS: usize = 1_024;
/// The most heads of a version a caller names.
pub const MAX_HEADS: usize = 64;

/// Characters that one operation inserted side by side: its indexes `start..start + count`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharIdRun {
    pub op: OpId,
    pub start: u32,
    pub count: u32,
}

impl CharIdRun {
    fn ids(&self) -> impl Iterator<Item = CharId> + '_ {
        // A stored run that would pass the end of `u32` yields fewer ids than it counts, and so matches nothing.
        (0..self.count).map_while(|i| {
            let index = self.start.checked_add(i)?;
            Some(CharId { op: self.op, index })
        })
    }
}

/// A span of a note's text (`len` 0: the gap between two characters), as a row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAnchor {
    /// The version the span was named in, in its canonical form.
    pub at: Version,
    pub offset: usize,
    pub len: usize,
    /// The identity of each character of the span, in order.
    pub runs: Vec<CharIdRun>,
    /// The character just before the span; `None`: it begins the text.
    pub left: Option<CharId>,
    /// The character just after the span; `None`: it ends the text.
    pub right: Option<CharId>,
    /// The words of the span, as the text held them.
    pub before: String,
}

/// A span of a text, in characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRange {
    pub offset: usize,
    pub len: usize,
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::ANCHOR_INVALID, why)
}

/// The version a caller names, where it is in its one written form: at most [`MAX_HEADS`] heads, sorted, none twice.
/// Another spelling of the same version is refused, so equal versions are equal bytes. A version with no head is that
/// of a text nobody wrote a word of yet: whether the text at hand is one is the caller's to hold against it.
pub fn canonicalize_version(version: &Version) -> Result<Version, Refusal> {
    if version.heads.len() > MAX_HEADS {
        return Err(invalid(format!(
            "a version named here has at most {MAX_HEADS} heads"
        )));
    }
    let canonical = Version::of(version.heads.iter().copied());
    if canonical != *version {
        return Err(invalid(
            "the heads of the version are not sorted, each once",
        ));
    }
    Ok(canonical)
}

/// Whether a read gives its text whole: no operation left out, none still waited for.
pub fn is_complete_read(read: &DocumentRead) -> bool {
    read.skipped.is_empty() && read.waiting.is_empty()
}

/// Refuses a read that leaves an operation out: a place in it is not yet a place in the text.
pub fn require_complete_read(read: &DocumentRead) -> Result<(), Refusal> {
    if is_complete_read(read) {
        return Ok(());
    }
    Err(Refusal::new(
        words::REFUSED_BY_RULE,
        "the note's text is not here whole yet: an edit of it is still waited for",
    ))
}

/// The characters `offset..offset + len` of `text`; what is past its end is left out.
pub fn slice_chars(text: &str, offset: usize, len: usize) -> &str {
    let byte = |from: &str, chars: usize| {
        from.char_indices()
            .nth(chars)
            .map_or(from.len(), |(at, _)| at)
    };
    let rest = &text[byte(text, offset)..];
    &rest[..byte(rest, len)]
}

fn runs_of(places: &[CharId]) -> Vec<CharIdRun> {
    let mut runs: Vec<CharIdRun> = Vec::new();
    for place in places {
        match runs.last_mut() {
            Some(run)
                if run.op == place.op && run.start.checked_add(run.count) == Some(place.index) =>
            {
                run.count += 1
            }
            _ => runs.push(CharIdRun {
                op: place.op,
                start: place.index,
                count: 1,
            }),
        }
    }
    runs
}

/// The anchor of `offset..offset + len` in `base`, the text at the version `at`. A span that is not wholly in the
/// text is refused, never cut to it.
pub fn capture_anchor(
    base: &DocumentRead,
    at: Version,
    offset: usize,
    len: usize,
) -> Result<StoredAnchor, Refusal> {
    require_complete_read(base)?;
    if len > MAX_ANCHOR_CHARS {
        return Err(invalid(format!(
            "a span holds at most {MAX_ANCHOR_CHARS} characters"
        )));
    }
    let end = offset
        .checked_add(len)
        .filter(|end| *end <= base.places.len())
        .ok_or_else(|| {
            invalid(format!(
                "the span ends past the text, which has {} characters",
                base.places.len()
            ))
        })?;
    let runs = runs_of(&base.places[offset..end]);
    if runs.len() > MAX_ANCHOR_RUNS {
        return Err(invalid(format!(
            "the span was written in more than {MAX_ANCHOR_RUNS} pieces: name a shorter one"
        )));
    }
    Ok(StoredAnchor {
        at,
        offset,
        len,
        runs,
        left: offset
            .checked_sub(1)
            .and_then(|i| base.places.get(i).copied()),
        right: base.places.get(end).copied(),
        before: slice_chars(&base.text, offset, len).to_owned(),
    })
}

/// Where the anchor's own characters stand in `live`. `None`: a read that is not whole; a span that lost a character,
/// took one in, or holds other words; a gap whose two neighbours no longer stand side by side.
pub fn resolve_anchor(live: &DocumentRead, anchor: &StoredAnchor) -> Option<TextRange> {
    if !is_complete_read(live) {
        return None;
    }
    let find = |id: CharId| live.places.iter().position(|place| *place == id);
    let len = anchor.len;
    if len == 0 {
        let offset = match anchor.left {
            None => 0,
            Some(left) => find(left)? + 1,
        };
        return (live.places.get(offset).copied() == anchor.right)
            .then_some(TextRange { offset, len });
    }
    let mut ids = anchor.runs.iter().flat_map(CharIdRun::ids).peekable();
    let offset = find(*ids.peek()?)?;
    let stands = live.places.get(offset..offset.checked_add(len)?)?;
    let same =
        ids.eq(stands.iter().copied()) && slice_chars(&live.text, offset, len) == anchor.before;
    same.then_some(TextRange { offset, len })
}

/// The words of a span, and at most `radius` characters before and after it.
pub fn derive_context(
    text: &str,
    offset: usize,
    len: usize,
    radius: usize,
) -> (String, String, String) {
    let from = offset.saturating_sub(radius);
    let piece = |offset, len| slice_chars(text, offset, len).to_owned();
    (
        piece(offset, len),
        piece(from, offset - from),
        piece(offset.saturating_add(len), radius),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn op(n: u32) -> OpId {
        OpId::of(&[&n.to_le_bytes()])
    }

    fn at() -> Version {
        Version::of([op(0)])
    }

    /// A text as a list of characters that know who they are: the model the anchors are held against.
    #[derive(Clone, Debug, Default)]
    struct Text {
        chars: Vec<(CharId, char)>,
        ops: u32,
    }

    impl Text {
        fn new(text: &str) -> Text {
            let mut made = Text::default();
            made.splice(0, 0, text);
            made
        }

        fn splice(&mut self, from: usize, remove: usize, insert: &str) {
            let from = from.min(self.chars.len());
            let to = (from + remove).min(self.chars.len());
            let op = op(self.ops);
            self.ops += 1;
            let new = insert.chars().enumerate().map(|(i, c)| {
                (
                    CharId {
                        op,
                        index: i as u32,
                    },
                    c,
                )
            });
            self.chars.splice(from..to, new);
        }

        fn read(&self) -> DocumentRead {
            DocumentRead {
                text: self.chars.iter().map(|(_, c)| c).collect(),
                version: at(),
                places: self.chars.iter().map(|(id, _)| *id).collect(),
                ..DocumentRead::default()
            }
        }

        fn anchor(&self, offset: usize, len: usize) -> StoredAnchor {
            capture_anchor(&self.read(), at(), offset, len).unwrap()
        }

        /// The rule said anew, over every place of the text, with no help of the module's own code.
        fn finds(&self, was: &Text, offset: usize, len: usize) -> Option<TextRange> {
            let found = |offset| Some(TextRange { offset, len });
            if len > 0 {
                let wanted = &was.chars[offset..offset + len];
                return self
                    .chars
                    .windows(len)
                    .position(|w| w == wanted)
                    .and_then(found);
            }
            let ends = |text: &Text, gap: usize| {
                let left = (gap > 0).then(|| text.chars[gap - 1].0);
                (left, text.chars.get(gap).map(|(id, _)| *id))
            };
            let wanted = ends(was, offset);
            (0..=self.chars.len())
                .find(|gap| ends(self, *gap) == wanted)
                .and_then(found)
        }
    }

    const WORDS: &str = "[ab\u{1fab5}\u{301}\u{200d}\r\n ]{0,6}";

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// After any splices, an anchor is where the model finds the very same characters, and nowhere else.
        #[test]
        fn an_anchor_is_found_exactly_where_its_own_characters_stand(
            start in "[ab\u{1fab5}\u{301}\r\n]{0,24}",
            pick in any::<(prop::sample::Index, prop::sample::Index)>(),
            edits in prop::collection::vec((0usize..30, 0usize..4, WORDS), 0..6),
        ) {
            let was = Text::new(&start);
            let size = was.chars.len();
            let offset = pick.0.index(size + 1);
            let len = pick.1.index(size - offset + 1);
            let anchor = was.anchor(offset, len);
            let mut now = was.clone();
            prop_assert_eq!(resolve_anchor(&now.read(), &anchor), Some(TextRange { offset, len }));
            for (from, remove, insert) in edits {
                now.splice(from, remove, &insert);
                let found = resolve_anchor(&now.read(), &anchor);
                prop_assert_eq!(found, now.finds(&was, offset, len));
                if let Some(range) = found {
                    let text = now.read().text;
                    prop_assert_eq!(slice_chars(&text, range.offset, range.len), &anchor.before);
                }
            }
        }

        /// The stored runs hold every character of the span, each once and in order.
        #[test]
        fn the_runs_of_a_span_give_back_its_characters(edits in prop::collection::vec((0usize..30, 0usize..3, WORDS), 0..8)) {
            let mut text = Text::new("one line");
            for (from, remove, insert) in edits {
                text.splice(from, remove, &insert);
            }
            let places = text.read().places;
            let back: Vec<CharId> = runs_of(&places).iter().flat_map(CharIdRun::ids).collect();
            prop_assert_eq!(back, places);
        }

        /// The three pieces join to one stretch of the text, and neither side is longer than asked.
        #[test]
        fn the_context_of_a_span_is_the_text_around_it(text in "[ab\u{1fab5}\u{301}\r\n]{0,40}", offset in 0usize..45, len in 0usize..45, radius in 0usize..12) {
            let chars: Vec<char> = text.chars().collect();
            let cut = |from: usize, to: usize| -> String {
                chars[from.min(chars.len())..to.min(chars.len())].iter().collect()
            };
            let (span, before, after) = derive_context(&text, offset, len, radius);
            prop_assert_eq!(span, cut(offset, offset + len));
            prop_assert_eq!(before, cut(offset.saturating_sub(radius), offset));
            prop_assert_eq!(after, cut(offset + len, offset + len + radius));
        }
    }

    fn found(text: &Text, anchor: &StoredAnchor) -> Option<usize> {
        resolve_anchor(&text.read(), anchor).map(|range| range.offset)
    }

    #[test]
    fn edits_beside_a_span_move_it_and_edits_inside_it_lose_it() {
        let was = Text::new("to be or to be");
        let second = was.anchor(9, 5);
        assert_eq!(second.before, "to be");
        for (from, remove, insert, expected) in [
            (0, 0, "🪵 ", Some(11)),
            (0, 5, "", Some(4)),
            (9, 0, "e\u{301}", Some(11)),
            (14, 0, "!", Some(9)),
            (11, 0, "x", None),
            (11, 1, "", None),
            (9, 5, "to be", None),
            (11, 1, " ", None),
        ] {
            let mut now = was.clone();
            now.splice(from, remove, insert);
            assert_eq!(
                found(&now, &second),
                expected,
                "{from} -{remove} +{insert:?}"
            );
        }
        // Words put in and taken out again leave the same characters side by side.
        let mut now = was.clone();
        now.splice(11, 0, "x");
        now.splice(11, 1, "");
        assert_eq!(found(&now, &second), Some(9));
    }

    #[test]
    fn a_gap_holds_while_its_two_neighbours_stand_side_by_side() {
        let was = Text::new("ab\r\n");
        for gap in 0..=4 {
            let anchor = was.anchor(gap, 0);
            let mut typed = was.clone();
            typed.splice(gap, 0, "x");
            assert_eq!(found(&typed, &anchor), None, "typed into the gap {gap}");
            for neighbour in [gap.checked_sub(1), Some(gap).filter(|g| *g < 4)]
                .into_iter()
                .flatten()
            {
                let mut lost = was.clone();
                lost.splice(neighbour, 1, "");
                assert_eq!(
                    found(&lost, &anchor),
                    None,
                    "the gap {gap} without {neighbour}"
                );
            }
        }
        let mut far = was.clone();
        far.splice(0, 0, "xyz");
        assert_eq!(found(&far, &was.anchor(2, 0)), Some(5));
        assert_eq!(
            found(&far, &was.anchor(4, 0)),
            Some(7),
            "the end of the text"
        );
        let empty = Text::default();
        let anchor = empty.anchor(0, 0);
        assert_eq!(found(&empty, &anchor), Some(0));
        assert_eq!(found(&far, &anchor), None, "the text is no longer empty");
    }

    #[test]
    fn a_span_past_the_text_or_over_a_bound_and_a_read_that_is_not_whole_are_refused() {
        let read = Text::new("🪵é").read();
        let word = |offset, len| capture_anchor(&read, at(), offset, len).unwrap_err().word;
        for (offset, len) in [(3, 0), (0, 3), (1, 2), (usize::MAX, 1), (1, usize::MAX)] {
            assert_eq!(word(offset, len), words::ANCHOR_INVALID, "{offset} {len}");
        }
        assert!(capture_anchor(&read, at(), 2, 0).is_ok());
        let long = Text::new(&"a".repeat(MAX_ANCHOR_CHARS + 1)).read();
        assert!(capture_anchor(&long, at(), 0, MAX_ANCHOR_CHARS).is_ok());
        assert!(capture_anchor(&long, at(), 0, MAX_ANCHOR_CHARS + 1).is_err());
        let mut pieces = Text::default();
        for _ in 0..=MAX_ANCHOR_RUNS {
            pieces.splice(0, 0, "a");
        }
        assert!(capture_anchor(&pieces.read(), at(), 0, MAX_ANCHOR_RUNS).is_ok());
        assert!(capture_anchor(&pieces.read(), at(), 0, MAX_ANCHOR_RUNS + 1).is_err());

        let anchor = capture_anchor(&read, at(), 0, 1).unwrap();
        for partial in [
            DocumentRead {
                skipped: vec![op(9)],
                ..read.clone()
            },
            DocumentRead {
                waiting: vec![op(9)],
                ..read.clone()
            },
        ] {
            assert!(capture_anchor(&partial, at(), 0, 1).is_err());
            assert_eq!(resolve_anchor(&partial, &anchor), None);
        }
    }

    #[test]
    fn an_anchor_whose_stored_parts_disagree_is_found_nowhere() {
        let text = Text::new("abcd");
        let good = text.anchor(1, 2);
        let changed = |change: fn(&mut StoredAnchor)| {
            let mut anchor = good.clone();
            change(&mut anchor);
            anchor
        };
        for bad in [
            changed(|a| a.before = "bx".into()),
            changed(|a| a.runs.clear()),
            changed(|a| a.runs[0].count = 3),
            changed(|a| a.runs[0].count = 1),
            changed(|a| a.runs[0].start = u32::MAX),
            changed(|a| a.len = usize::MAX),
        ] {
            assert_eq!(found(&text, &bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_version_is_taken_in_its_one_written_form_alone() {
        let sorted = Version::of((0..3).map(op));
        assert_eq!(canonicalize_version(&sorted).unwrap(), sorted);
        assert!(
            canonicalize_version(&Version::default()).is_ok(),
            "the version of an empty text"
        );
        let mut twice = sorted.clone();
        twice.heads.insert(0, sorted.heads[0]);
        let mut turned = sorted.clone();
        turned.heads.reverse();
        let many = Version::of((0..=MAX_HEADS as u32).map(op));
        for bad in [twice, turned, many] {
            assert_eq!(
                canonicalize_version(&bad).unwrap_err().word,
                words::ANCHOR_INVALID
            );
        }
    }
}
