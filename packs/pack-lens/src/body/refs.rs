//! References: `lens.ref.make` and `lens.ref.resolve`. A reference is made by the pack from a read of the row and
//! is read again under the reader's own view. It grants nothing: a row that is missing and a row the reader is
//! not shown answer the same word and the same sentence.

use super::{LensBody, done, encode};
use crate::forms::{LensRef, Locator, RefMakeArgs, RefResolved};
use crate::{PURPOSE_REF, keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{
    ClaimBody, EntityBody, EntityId, RecordBody, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::sync::LazyLock;

static WHOLE_LOCATOR_BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| encode(&Locator::Whole));

/// One refusal for a row that is not there and a row this reader is not shown.
fn not_visible() -> Refusal {
    Refusal::new(words::NOT_VISIBLE, "no such row is shown to this reader")
}

fn stale() -> Refusal {
    Refusal::new(
        words::STALE_REF,
        "what this reference was made from has changed since",
    )
}

/// Only decoded words can become snippets or appear in a drawing.
pub(super) enum Content {
    Document { label: String, text: String },
    Entry { author: Id, text: String },
    Opaque,
}

impl Content {
    fn entry(table: &Name, row: &Row) -> Option<Self> {
        let (author, text) = if *table == TABLE_RECORD {
            let record = row.read::<RecordBody>()?;
            (record.writer.id, record.text)
        } else if *table == TABLE_CLAIM {
            let claim = row.read::<ClaimBody>()?;
            (claim.writer.id, claim.value)
        } else if *table == TABLE_TURN {
            let turn = row.read_in_form::<TurnBody>().ok()?;
            (turn.author, turn.text)
        } else if *table == TABLE_MESSAGE {
            let message = row.read_in_form::<MessageBody>().ok()?;
            (row.stamp.who, message.text)
        } else {
            return Some(Self::Opaque);
        };
        if *table != TABLE_RECORD && text.trim().is_empty() {
            return None;
        }
        Some(Self::Entry { author, text })
    }
}

/// A single read under this act's view, shared by the drawing and its reference.
pub(super) struct Read {
    pub kind: Name,
    pub content: Content,
    body: Vec<u8>,
}

fn pin(key: &RowKey, locator: &[u8], covered: &[u8], body: &[u8]) -> Id {
    Id::of(
        PURPOSE_REF,
        &[
            key.table.as_str().as_bytes(),
            &key.key,
            locator,
            covered,
            body,
        ],
    )
}

impl Read {
    /// Keep existing whole-row pins, including the stored bytes of a claim, turn or message.
    pub(super) fn whole_pin(&self, key: &RowKey) -> Id {
        let (bytes, body): (&[u8], &[u8]) = match &self.content {
            Content::Document { text, .. } => (text.as_bytes(), &self.body),
            Content::Entry { text, .. } if key.table == TABLE_RECORD => (text.as_bytes(), &[]),
            _ => (&self.body, &[]),
        };
        pin(key, &WHOLE_LOCATOR_BYTES, bytes, body)
    }

    /// A span pins only the selected bytes, never text or fields outside the selection.
    fn locate(&self, key: &RowKey, locator: &Locator) -> Option<(Id, &str)> {
        let words = match &self.content {
            Content::Document { text, .. } | Content::Entry { text, .. } => Some(text.as_str()),
            Content::Opaque => None,
        };
        let (from, to) = match locator {
            Locator::Whole => return Some((self.whole_pin(key), words.unwrap_or_default())),
            Locator::TextSpan { from, to } => (*from, *to),
            Locator::InForm { form, bytes } => {
                if form != &self.kind || words.is_none() {
                    return None;
                }
                let ((from, to), rest) = postcard::take_from_bytes::<(u64, u64)>(bytes).ok()?;
                if !rest.is_empty() || from >= to {
                    return None;
                }
                (from, to)
            }
        };
        let text = words.or_else(|| std::str::from_utf8(&self.body).ok())?;
        let span = text.get(usize::try_from(from).ok()?..usize::try_from(to).ok()?)?;
        let pinned = pin(key, &encode(locator), span.as_bytes(), &[]);
        Some((pinned, if words.is_some() { span } else { "" }))
    }
}

impl LensBody {
    pub(super) fn read_for_ref(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        key: &RowKey,
    ) -> Option<Read> {
        let memory = core.memory();
        let row = memory
            .read_row(view, key)
            .filter(|row| row.place.is_inside(&cx.place))?;
        let content = if key.table == TABLE_ENTITY {
            let id = EntityId(Id::from_stored(&key.key)?);
            Content::Document {
                label: row.read::<EntityBody>()?.label,
                text: memory.read_document(view, id)?,
            }
        } else {
            Content::entry(&key.table, &row)?
        };
        Some(Read {
            kind: row.kind,
            content,
            body: row.body,
        })
    }

    pub(super) fn ref_make(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RefMakeArgs,
    ) -> Result<Answer, Refusal> {
        let read = self
            .read_for_ref(cx, view, core, &args.row)
            .ok_or_else(not_visible)?;
        let (pinned, _) = read.locate(&args.row, &args.locator).ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "the locator does not address text in this row",
            )
        })?;
        done(
            &LensRef {
                row: args.row,
                locator: args.locator,
                pinned,
            },
            Batch::new(),
        )
    }

    pub(super) fn ref_resolve(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        reference: LensRef,
    ) -> Result<Answer, Refusal> {
        let read = self
            .read_for_ref(cx, view, core, &reference.row)
            .ok_or_else(not_visible)?;
        let (pinned, shown) = read
            .locate(&reference.row, &reference.locator)
            .ok_or_else(stale)?;
        if pinned != reference.pinned {
            return Err(stale());
        }
        let most = self.most(cx, &keys::REF_SNIPPET_CHARS);
        let snippet = shown.chars().take(most).collect();
        done(
            &RefResolved {
                row: reference.row,
                locator: reference.locator,
                snippet,
            },
            Batch::new(),
        )
    }
}
