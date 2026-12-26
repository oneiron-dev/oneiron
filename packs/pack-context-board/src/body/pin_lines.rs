//! The line of a pin in a frame: the pinned row's handle, its words, and the reason it was pinned for.
//!
//! The words are read at the build, through the view of its caller, as every row a frame serves is. How many of them a
//! line carries is the reader's Setting ([`keys::PINS_TEXT_BYTES`]). Where the words of all the pins are more than a
//! frame has room for, [`shorten`] cuts the longest of them; no pin loses its line.

use super::Call;
use super::pins::PinRow;
use crate::frame::{self, RenderRules};
use crate::{keys, verbs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{
    ClaimBody, EntityBody, EntityId, RecordBody, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
    document_op_key,
};
use core_pack_api::rows::store::{Row, RowKey};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// How many bytes of a pinned row's words the reader asks a line to carry: all of them, where nobody set it.
pub(super) fn asked(call: &Call<'_>) -> usize {
    let set = call.cx.settings.get(&keys::PINS_TEXT_BYTES);
    let bytes = set.and_then(Value::as_int);
    bytes.map_or(usize::MAX, |bytes| usize::try_from(bytes).unwrap_or(0))
}

/// One pin's line, before it is drawn.
#[derive(Clone, Debug)]
pub(super) struct PinLine {
    handle: String,
    /// The pinned row's words, on one physical line. Empty: it has none to show, or its reader asks for none.
    words: String,
    /// The reason, as a quoted leaf.
    reason: String,
    /// The most bytes of the words the reader asks for.
    asked: usize,
    /// The most bytes of them the line carries.
    most: usize,
}

impl PinLine {
    fn new(handle: String, words: &str, reason: &str, asked: usize) -> PinLine {
        let mut words = frame::one_line(words);
        if words.trim().is_empty() {
            words.clear();
        }
        let reason = frame::quoted_leaf(reason);
        PinLine {
            handle,
            words,
            reason,
            asked,
            most: asked,
        }
    }

    /// The line of `pin` on the row `row`, and the rows its words came from that `row` itself does not name.
    pub(super) fn of(
        call: &Call<'_>,
        handle: String,
        (pin, row): (&PinRow, &Row),
        asked: usize,
    ) -> (PinLine, Vec<RowKey>) {
        let said = (asked > 0).then(|| said(call, &pin.row, row)).flatten();
        let (words, from) = said.unwrap_or_default();
        (PinLine::new(handle, &words, &pin.reason, asked), from)
    }

    /// The line with no more of the words than one row of a frame may hold ([`frame::MAX_ROW_BYTES`]).
    pub(super) fn within_the_row_ceiling(mut self) -> PinLine {
        let fits = |most| self.bytes(most, false) <= frame::MAX_ROW_BYTES;
        if !fits(self.most) {
            self.most = largest(frame::MAX_ROW_BYTES, fits);
        }
        self
    }

    /// The passage before quoting, with its suffix. A truncated passage must hold at least
    /// one character besides the ellipsis.
    fn passage(&self, most: usize) -> Option<(&str, &str)> {
        if self.words.is_empty() {
            return None;
        }
        if self.words.len() <= most {
            return Some((&self.words, ""));
        }
        let end = self
            .words
            .floor_char_boundary(most.saturating_sub('…'.len_utf8()));
        (end > 0).then_some((&self.words[..end], "…"))
    }

    fn words_in(&self, most: usize) -> Option<Cow<'_, str>> {
        let (words, suffix) = self.passage(most)?;
        Some(if suffix.is_empty() {
            Cow::Borrowed(words)
        } else {
            Cow::Owned(format!("{words}{suffix}"))
        })
    }

    /// `words` is already one line. Each quote and backslash in a quoted leaf adds one
    /// backslash, unaffected by the outer fence.
    fn bytes(&self, most: usize, fenced: bool) -> usize {
        let len = |s: &str| frame::drawn_row_len(s, fenced);
        let base = len(&self.handle) + " reason=".len() + len(&self.reason);
        let Some((words, suffix)) = self.passage(most) else {
            return base;
        };
        let slashes = words.matches(['"', '\\']).count();
        base + " text=\"\"".len() + len(words) + slashes + suffix.len()
    }

    /// The line with at most `most` bytes of the words.
    fn with(&self, most: usize) -> String {
        let (handle, reason) = (&self.handle, &self.reason);
        match self.words_in(most) {
            Some(words) => format!(
                "{handle} text={} reason={reason}",
                frame::quoted_leaf(&words)
            ),
            None => format!("{handle} reason={reason}"),
        }
    }

    /// The line as the frame has it.
    pub(super) fn text(&self) -> String {
        self.with(self.most)
    }

    /// The verb that opens the words, on a line that does not carry them whole.
    pub(super) fn verbs(&self) -> Vec<Name> {
        let whole = self.words.len() <= self.most;
        if whole {
            Vec::new()
        } else {
            vec![verbs::EXPAND]
        }
    }

    /// The frame took some of the words the reader asks for.
    pub(super) fn is_shortened(&self) -> bool {
        self.words_in(self.most) != self.words_in(self.asked)
    }
}

/// The greatest number under `than` that `fits`, where every number below one that fits does too; else 0.
fn largest(than: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut fitting, mut over) = (0, than);
    while over > fitting + 1 {
        let middle = fitting + (over - fitting) / 2;
        if fits(middle) {
            fitting = middle;
        } else {
            over = middle;
        }
    }
    fitting
}

/// What the lines count together as a frame draws them, with at most `most` bytes of the words of each.
pub(super) fn tokens<'a>(
    pins: impl IntoIterator<Item = &'a PinLine>,
    most: usize,
    rules: &RenderRules<'_>,
) -> usize {
    let bytes = pins
        .into_iter()
        .map(|pin| 1 + pin.bytes(most.min(pin.most), rules.fenced_as_data))
        .sum::<usize>();
    frame::tokens_for_bytes(bytes.saturating_sub(1))
}

/// Cuts the longest words of `pins` to one length: the greatest at which their lines count more than `less` tokens
/// fewer than they do, or to nothing where none does. Words no longer than that stay whole, and no line goes. False:
/// there were no words left to cut.
pub(super) fn shorten(pins: &mut [&mut PinLine], less: usize, rules: &RenderRules<'_>) -> bool {
    let longest = pins.iter().map(|pin| pin.most.min(pin.words.len())).max();
    let Some(longest) = longest.filter(|bytes| *bytes > 0) else {
        return false;
    };
    let count = |most: usize| tokens(pins.iter().map(|pin| &**pin), most, rules);
    let now = count(longest);
    let most = largest(longest, |most| count(most) + less < now);
    for pin in pins {
        pin.most = pin.most.min(most);
    }
    true
}

/// What a row says to its reader, and the rows that came from beside it: the text of a record, a message or a turn, the
/// predicate and the value of a claim, the label of an entity and its document. `None`: a row of another table, whose
/// form is its pack's own.
fn said(call: &Call<'_>, key: &RowKey, row: &Row) -> Option<(String, Vec<RowKey>)> {
    let table = &key.table;
    if *table == TABLE_ENTITY {
        let label = row.read::<EntityBody>()?.label;
        let document = document(call, EntityId(Id::from_stored(&key.key)?));
        return Some(match document {
            Some((text, from)) if !text.is_empty() => (format!("{label}\n{text}"), from),
            _ => (label, Vec::new()),
        });
    }
    let words = if *table == TABLE_RECORD {
        row.read::<RecordBody>()?.text
    } else if *table == TABLE_MESSAGE {
        row.read_in_form::<MessageBody>().ok()?.text
    } else if *table == TABLE_TURN {
        row.read_in_form::<TurnBody>().ok()?.text
    } else if *table == TABLE_CLAIM {
        let claim = row.read::<ClaimBody>()?;
        format!("{} {}", claim.predicate, claim.value)
    } else {
        return None;
    };
    Some((words, Vec::new()))
}

/// The document of an entity, where its reader is given it whole, and each edit in it that was written from rows of its
/// own: an erase of such a row takes the words of the edit, and the entity's row does not name it.
fn document(call: &Call<'_>, entity: EntityId) -> Option<(String, Vec<RowKey>)> {
    let memory = call.core.memory();
    let read = memory.read_at(call.view, DocumentId::head(entity), None)?;
    let edits: BTreeSet<_> = read.places.iter().map(|place| place.op).collect();
    let edits = edits.into_iter().map(|edit| document_op_key(entity, edit));
    let sourced = edits.filter(|edit| memory.sources_of(call.view, edit).is_some());
    Some((read.text, sourced.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// No pin loses its line, words that are short enough stay whole, longer ones are passages of one length, and
        /// that length is the greatest there is room for.
        #[test]
        fn the_longest_words_of_the_pins_give_way_and_no_more_of_them_than_must(
            pins in proptest::collection::vec(("[a-zé…<&\"\\\\ \n\u{2028}]{0,90}", "[a-z\"]{0,9}"), 1..8),
            less in 0usize..300,
            fenced_as_data in any::<bool>(),
        ) {
            let count_tokens = &crate::body::count_tokens;
            let rules = RenderRules { order: &[], fenced_as_data, count_tokens };
            let line = |(at, (words, reason)): (usize, &(String, String))| {
                PinLine::new(format!("row{at}"), words, reason, usize::MAX)
            };
            let before: Vec<PinLine> = pins.iter().enumerate().map(line).collect();
            let mut after = before.clone();
            let cut = shorten(&mut after.iter_mut().collect::<Vec<_>>(), less, &rules);
            prop_assert_eq!(cut, before.iter().any(|pin| !pin.words.is_empty()));

            let most = after[0].most;
            for (was, is) in before.iter().zip(&after) {
                let (start, end) = (format!("{} ", was.handle), format!("reason={}", was.reason));
                prop_assert!(is.text().starts_with(&start) && is.text().ends_with(&end));
                let words = is.words_in(most).map(Cow::into_owned);
                if was.words.len() <= most {
                    prop_assert_eq!(words.unwrap_or_default(), was.words.clone());
                } else if let Some(passage) = words {
                    let from_the_start = passage.strip_suffix('…').unwrap_or_default();
                    prop_assert!(!from_the_start.is_empty() && passage.len() <= most);
                    prop_assert!(was.words.starts_with(from_the_start));
                    prop_assert!(is.is_shortened() && is.verbs() == [verbs::EXPAND]);
                }
            }
            if cut {
                let now = tokens(&before, usize::MAX, &rules);
                let fits = |most: usize| tokens(&before, most, &rules) + less < now;
                prop_assert!(most == 0 || fits(most));
                prop_assert!(!fits(most + 1), "one byte more has no room");
            }
        }
    }
}
