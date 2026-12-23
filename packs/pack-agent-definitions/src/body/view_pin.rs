//! What a start changes of the view its child is given, as the versions it is made of keep it and its call says it; and
//! the exact version of a view that such a change is pinned to. The view is the context board's. It is read here so that
//! a start pinned to one its caller is not shown is refused, and so that the Gate, which records what this read was
//! given, holds the pin to the same version when it commits.

use super::document::line_of;
use super::read::{Link, Reads};
use super::resolve::content_unreadable;
use crate::kinds;
use crate::rules::tree::malformed;
use core_pack_api::ContentHash;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::{
    Basis, ContextPatch, DefinitionReader, ForkedContext, KeptPatches, Reference, digest_of,
    patches_in,
};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use serde::Deserialize;

/// The view a start changes: what an agent is shown of the context board from turn to turn.
const VIEW: Name = Name::new("board.turn");

/// What the Gate recorded of the change of a view, behind the rest of a launch: its fields in the order of those bytes.
#[derive(Deserialize)]
pub(super) struct RecordedContext {
    view: Name,
    /// Where the versions keep theirs, and the digest of each.
    kept: Vec<(Reference, ContentHash)>,
    pub(super) call: Option<ContextPatch>,
}

/// What the versions of `chain` keep of changes of the view; `None`: nothing.
pub(super) fn kept_by(chain: &[Link]) -> Result<Option<ForkedContext>, Refusal> {
    let mut kept = Vec::new();
    for link in chain.iter().filter(|link| !link.sheet.context.is_empty()) {
        let cut = link.exact.cut.as_ref().ok_or_else(content_unreadable)?;
        kept.push(KeptPatches {
            at: Reference {
                kind: kinds::DOCUMENT,
                line: line_of(&link.exact.version.definition),
                basis: Basis::Pinned(cut.at.clone()),
            },
            says: link.sheet.context.clone(),
        });
    }
    Ok((!kept.is_empty()).then_some(ForkedContext {
        view: VIEW,
        kept,
        call: None,
    }))
}

impl Reads<'_> {
    /// What a new start changes of the view: what the versions of `laid` keep, those of a definition it picked, with what
    /// its call says; `None`: nothing. Only the pin of what will be laid is read.
    pub(super) fn context(
        &self,
        laid: &[Link],
        call: Option<ContextPatch>,
    ) -> Result<Option<ForkedContext>, Refusal> {
        let mut context = kept_by(laid)?;
        if call.is_some() {
            let nothing = || ForkedContext {
                view: VIEW,
                kept: Vec::new(),
                call: None,
            };
            context.get_or_insert_with(nothing).call = call;
        }
        if let Some(ForkedContext { kept, call, .. }) = &context {
            self.pinned(kept.iter().flat_map(|kept| &kept.says).chain(call))?;
        }
        Ok(context)
    }

    /// Reads the version of a view that `changes` are pinned to: the last of them that names one.
    pub(super) fn pinned<'c>(
        &self,
        changes: impl DoubleEndedIterator<Item = &'c ContextPatch>,
    ) -> Result<(), Refusal> {
        let Some(pin) = changes.rev().find_map(|change| change.pin.as_ref()) else {
            return Ok(());
        };
        let shown = self.row(&RowKey::by_id(TABLE_ENTITY, pin.line.entity.0));
        let reader = DefinitionReader {
            memory: self.memory,
            view: self.view,
        };
        let read = shown.and_then(|_| reader.read(&VIEW, pin.line, Some(&pin.at)).ok());
        let not_shown = "a change of the view is pinned to a version of a view that is not shown";
        read.map(|_| ()).ok_or_else(|| malformed(not_shown.into()))
    }

    /// What a recorded start changed of the view: what each version kept then, read where the Gate recorded it.
    pub(super) fn recorded_context(
        &self,
        recorded: RecordedContext,
    ) -> Result<ForkedContext, Refusal> {
        let mut kept = Vec::new();
        for (at, digest) in recorded.kept {
            let shown = self.row(&RowKey::by_id(TABLE_ENTITY, at.line.entity.0));
            let reader = DefinitionReader {
                memory: self.memory,
                view: self.view,
            };
            let read = shown.and_then(|_| reader.follow(&at).ok().flatten());
            let says = read.and_then(|read| patches_in(&read).ok());
            let says = says.filter(|says| digest_of(says) == digest);
            let says = says.ok_or_else(content_unreadable)?;
            kept.push(KeptPatches { at, says });
        }
        Ok(ForkedContext {
            view: recorded.view,
            kept,
            call: recorded.call,
        })
    }
}
