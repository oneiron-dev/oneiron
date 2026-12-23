//! References: `lens.ref.make` and `lens.ref.resolve`. A reference is made by the pack from a read of the row and
//! is read again under the reader's own view. It grants nothing: a row that is missing and a row the reader is
//! not shown answer the same word and the same sentence.

use super::{LensBody, done};
use crate::forms::{LensRef, Locator, RefMakeArgs, RefResolved};
use crate::{PURPOSE_REF, keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// One refusal for a row that is not there and a row this reader is not shown.
fn not_visible() -> Refusal {
    Refusal::new(words::NOT_VISIBLE, "no such row is shown to this reader")
}

fn stale() -> Refusal {
    Refusal::new(words::STALE_REF, "what this reference was made from has changed since")
}

/// A row as a reference reads it: its text, whether the text is words, and the row's own stored bytes.
pub(super) struct Read {
    pub text: Vec<u8>,
    words: bool,
    pub body: Vec<u8>,
}

/// What a locator covers of a row's text, when it lies inside the text on character boundaries.
fn covered<'a>(text: &'a [u8], locator: &Locator) -> Option<&'a [u8]> {
    match locator {
        Locator::Whole | Locator::InForm { .. } => Some(text),
        Locator::TextSpan { from, to } => {
            let (from, to) = (usize::try_from(*from).ok()?, usize::try_from(*to).ok()?);
            let text = std::str::from_utf8(text).ok()?;
            (from <= to && text.is_char_boundary(from) && text.is_char_boundary(to)).then(|| &text.as_bytes()[from..to])
        }
    }
}

/// The pin of a reference: the row's key, the locator and what it covers. A reference to a span is pinned to the
/// span's own bytes, so an edit outside it leaves it valid; a reference to the whole row is pinned to the row's
/// stored bytes too (an entity's name and facts), so any change of the row makes it stale. It carries none of the
/// words, names no person and gives no power.
pub(super) fn pin(row: &RowKey, locator: &Locator, read: &Read) -> Option<Id> {
    let covered = covered(&read.text, locator)?;
    let body: &[u8] = if matches!(locator, Locator::TextSpan { .. }) { &[] } else { &read.body };
    let locator = postcard::to_allocvec(locator).expect("a locator encodes");
    Some(Id::of(PURPOSE_REF, &[row.table.as_str().as_bytes(), &row.key, &locator, covered, body]))
}

impl LensBody {
    /// The row a reference is made from, as THIS act's view gives it: an entity's document as it reads now, a
    /// record's text, any other row's stored bytes. None for a row that is missing, not shown, or outside the
    /// place of the call.
    pub(super) fn read_for_ref(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<Read> {
        let row = core.memory().read_row(view, key).filter(|row| row.place.is_inside(&cx.place))?;
        if key.table == TABLE_ENTITY {
            let id = Id::from_stored(&key.key)?;
            core.memory().read_document(view, EntityId(id)).map(|text| Read { text: text.into_bytes(), words: true, body: row.body })
        } else if key.table == TABLE_RECORD {
            row.read::<RecordBody>().map(|record| Read { text: record.text.into_bytes(), words: true, body: Vec::new() })
        } else {
            Some(Read { text: row.body, words: false, body: Vec::new() })
        }
    }

    pub(super) fn ref_make(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RefMakeArgs) -> Result<Answer, Refusal> {
        let read = self.read_for_ref(cx, view, core, &args.row).ok_or_else(not_visible)?;
        let pinned = pin(&args.row, &args.locator, &read).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the locator does not lie inside the row's text on character boundaries"))?;
        done(&LensRef { row: args.row, locator: args.locator, pinned }, Batch::new())
    }

    pub(super) fn ref_resolve(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, reference: LensRef) -> Result<Answer, Refusal> {
        let read = self.read_for_ref(cx, view, core, &reference.row).ok_or_else(not_visible)?;
        // A span that no longer lies inside the text, and a row that reads otherwise: the reference is stale.
        if pin(&reference.row, &reference.locator, &read) != Some(reference.pinned) {
            return Err(stale());
        }
        // A snippet is cut from words alone: a row that is no text gives none.
        let shown = covered(&read.text, &reference.locator).filter(|_| read.words).unwrap_or_default();
        let most = self.most(cx, &keys::REF_SNIPPET_CHARS);
        let snippet: String = String::from_utf8_lossy(shown).chars().take(most).collect();
        done(&RefResolved { row: reference.row, locator: reference.locator, snippet }, Batch::new())
    }
}
