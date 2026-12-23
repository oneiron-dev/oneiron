//! A text a pack ships, named by its pack and path (row shipped-text-behind-the-vault-fork): `documents.read`, `fork`
//! and `edit` by file, and what differs in the life of its forks.
//!
//! The words as they were shipped stand on the head of the entity that keeps a text's forks, and nobody writes there. So
//! the line the verbs take for "the document" is the fork in force ([`Act::home`]): a whole new text, a new fork and an
//! accept go to it. Which words are in force, where they are kept and who may say so is the core's
//! (`MemoryCalls::{shipped_text, fork_shipped, select_shipped}`); no declaration and no file is read here.
//!
//! A changed file that an upgrade brought is a fork the core staged beside the one in force. It has no row of this pack's
//! until somebody settles it ([`row_of_update`]).

use super::edit::{Planned, changes_to, edit, fits, planned};
use super::forks::proposal_of;
use super::{
    Act, PURPOSE_PROPOSAL, done, draft, entity_key, fork_key, not_shown, over_bound, proposal_key,
};
use crate::anchored_edit::{quote_hash, whole_text_says_new};
use crate::forms::{
    Anchor, AnchoredEdit, BranchSeen, EditArgs, EditFile, EditOf, Edited, FileSeen, ForkFile,
    ForkRow, ForkState, Placement, REASON_BYTES, Replace, ShippedFile, UpdateSeen, by_file,
};
use crate::{kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::document::{DocumentId, DocumentOp, DocumentRead, TextChange, Version};
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::{EntityId, document_op_key};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Want};
use core_pack_api::shipped::{ShippedBranch, ShippedRef, ShippedText, ShippedUpdate};
use serde::Serialize;

impl Act<'_> {
    /// The shipped text whose forks `entity` keeps; `None` for every other document.
    pub fn shipped(&self, entity: EntityId) -> Result<Option<ShippedText>, Refusal> {
        self.memory.shipped_text(ShippedRef::Entity(entity))
    }

    /// The line `entity`'s document is changed on: its head, or of a shipped text the fork in force.
    pub fn home(&self, entity: EntityId) -> Result<DocumentId, Refusal> {
        let text = self.shipped(entity)?;
        Ok(text.map_or(DocumentId::head(entity), |text| text.line(entity)))
    }

    /// The line a fork was opened from, as the operation that opened it says: the head, save for a fork of a shipped
    /// text's fork.
    pub fn opened_from(&self, fork: DocumentId) -> DocumentId {
        let opened = fork
            .fork
            .and_then(|op| self.view.get(&document_op_key(fork.entity, op)));
        let document = opened.and_then(|row| {
            let (op, _) = postcard::take_from_bytes::<DocumentOp>(&row.body).ok()?;
            Some(op.document)
        });
        document.unwrap_or(DocumentId::head(fork.entity))
    }

    /// True for a call an Owner made himself: not for one another body made inside his act.
    pub fn is_an_owners(&self) -> bool {
        let owners = self.core.owners();
        !self.core.called_by_a_body() && owners.is_ok_and(|owners| self.cx.actor_is_owner(&owners))
    }

    /// Refuses a read of the vault's own words of a text kept for the Owners to everybody else.
    pub fn may_read(&self, entity: EntityId) -> Result<(), Refusal> {
        match self.shipped(entity)? {
            Some(text) if text.owner_only && !self.is_an_owners() => Err(Refusal::new(
                words::NOT_SHOWN,
                "the vault's own words of this text are the Owners' alone to read",
            )),
            _ => Ok(()),
        }
    }

    /// Every fork of `entity` this act is shown: the pack's rows, and each changed file nobody settled yet.
    pub fn forks_of(&self, entity: EntityId) -> Result<Vec<ForkRow>, Refusal> {
        let mut rows = self.rows_of::<ForkRow>(&kinds::FORK, entity);
        if let Some(text) = self.shipped(entity)? {
            let settled = |update: &&ShippedUpdate| rows.iter().any(|row| row.fork == update.line);
            let waits: Vec<_> = text
                .updates
                .iter()
                .filter(|update| !settled(update))
                .collect();
            rows.extend(waits.into_iter().map(|update| row_of_update(&text, update)));
        }
        Ok(rows)
    }

    /// The row of the changed file kept on `fork`, where nobody settled it yet.
    pub fn unsettled(&self, fork: DocumentId) -> Result<Option<ForkRow>, Refusal> {
        let text = self.shipped(fork.entity)?;
        Ok(text.and_then(|text| text.update(fork).map(|update| row_of_update(&text, update))))
    }

    /// [`Act::put`] beside `opened`, the batch that opens `fork` and may put its entity too. The entity is another pack's:
    /// a row names it as its source where it stands, and one this very batch puts through the operation that opens the
    /// fork in it, whose readers and whose erase are the entity's.
    fn put_beside<T: Serialize>(
        &self,
        (kind, key): (&Name, RowKey),
        fork: DocumentId,
        row: &T,
        opened: &Batch,
    ) -> Result<Batch, Refusal> {
        let entity = entity_key(fork.entity);
        if let Some(stands) = self.view.get(&entity) {
            return self.put(kind, key, &stands.place, fork.entity, row);
        }
        let place = opened.wants.iter().find_map(|want| match want {
            Want::Put(put) if put.key == entity => Some(&put.place),
            _ => None,
        });
        let opening = fork.fork.map(|op| document_op_key(fork.entity, op));
        let (place, opening) = place.zip(opening).ok_or_else(not_shown)?;
        let draft = draft(kind, key.clone(), place, row)?;
        let (kind, writer) = (self.body.kind(kind), self.writer());
        let put = self.memory.put_table_row_in_batch(
            self.view,
            kind,
            &writer,
            draft,
            &[opening],
            opened,
        )?;
        Ok(put.expect(key, Expected::Absent))
    }
}

/// The row a changed file reads as before anybody settled it: a fork the pack that ships it opened, of a proposal of its
/// own.
fn row_of_update(text: &ShippedText, update: &ShippedUpdate) -> ForkRow {
    let fork = update.line;
    let opened = fork
        .fork
        .map(|op| op.id().to_stored().to_vec())
        .unwrap_or_default();
    ForkRow {
        fork,
        base: update.base.clone(),
        proposal: Id::of(PURPOSE_PROPOSAL, &[&fork.entity.id().to_stored(), &opened]),
        opener: pack_holder(&text.pack),
        rewrite: false,
        state: ForkState::Open,
        opened_at: update.staged_at,
        reopened: None,
        layout_base: None,
    }
}

/// True while an accept of the changed file does what it was made for: its file is the one the pack ships now, and the
/// fork it was made for is in force and rests on the file it was made over.
pub(super) fn is_current(text: &ShippedText, update: &ShippedUpdate) -> bool {
    text.file == update.file
        && text.active == Some(update.target)
        && text.rests_on == Some(update.over)
}

/// The cut `fork` stands at. A caller who names another one read words that are not what would be in force.
pub(super) fn as_it_stands(
    act: &Act,
    kind: &KindDecl,
    fork: DocumentId,
    named: Option<&DocumentCut>,
) -> Result<DocumentCut, Refusal> {
    let text = act.text(fork, None)?.version;
    let stands = DocumentCut {
        text,
        layout: act.memory.layout_now(act.view, kind, fork)?,
    };
    let is_named = |at: &DocumentCut| {
        at.text == stands.text && (at.layout.is_none() || at.layout == stands.layout)
    };
    if named.is_none_or(is_named) {
        return Ok(stands);
    }
    Err(Refusal::new(
        words::BASE_MOVED,
        "the fork was written since the version named, and it is put in force as it stands: read it again",
    ))
}

/// Opens a fork of the shipped text `which` with `changes` made on it, and writes its row and its proposal as every
/// fork has them. The core says where it starts and whether it is in force.
fn open(
    act: &Act,
    which: ShippedRef<'_>,
    changes: &dyn Fn(&DocumentRead) -> Result<Vec<TextChange>, Refusal>,
    sources: &[RowKey],
    (proposal, reason): (Option<Id>, Option<String>),
    rewrite: bool,
) -> Result<(ForkRow, ShippedBranch, Batch), Refusal> {
    if reason
        .as_ref()
        .is_some_and(|reason| reason.len() > REASON_BYTES)
    {
        return Err(over_bound("the proposal's reason"));
    }
    let (branch, opened) =
        act.memory
            .fork_shipped(&act.writer(), which, changes, act.source(), sources)?;
    let (entity, fork) = (branch.entity, branch.line);
    let (proposal, started) = proposal_of(act, entity, proposal, reason, |row| {
        let key = proposal_key(entity, row.proposal);
        act.put_beside((&kinds::PROPOSAL, key), fork, row, &opened)
    })?;
    let row = ForkRow {
        fork,
        base: branch.base.text.clone(),
        proposal,
        opener: act.cx.actor,
        rewrite,
        state: ForkState::Open,
        opened_at: act.cx.at,
        reopened: None,
        layout_base: branch.base.layout.clone(),
    };
    let key = fork_key(fork).ok_or_else(not_shown)?;
    let kept = act.put_beside((&kinds::FORK, key), fork, &row, &opened)?;
    Ok((row, branch, opened.and(started).and(kept)))
}

/// The fork a call opens of the line `line`, where that is the head of a shipped text with no fork in force: what is in
/// force there is the shipped file, so the fork starts from that and is in force. `None`: of any other line.
pub(super) fn open_first(
    act: &Act,
    kind: &KindDecl,
    (line, base, layout): (DocumentId, &DocumentRead, Option<&Version>),
    named: (Option<Id>, Option<String>),
    rewrite: Option<(&str, &[RowKey])>,
) -> Result<Option<(ForkRow, Batch)>, Refusal> {
    let Some(text) = act
        .shipped(line.entity)?
        .filter(|text| text.active.is_none())
    else {
        return Ok(None);
    };
    // The head keeps the words the vault first forked, and an upgrade may have brought others since.
    let layout_moved =
        layout.is_some() && act.memory.layout_now(act.view, kind, line)?.as_ref() != layout;
    if layout_moved || text.words? != base.text {
        return Err(Refusal::new(
            words::BASE_MOVED,
            "the version named is not what is in force: read the text by its file, and fork that",
        ));
    }
    let whole = rewrite.filter(|(whole, _)| whole_text_says_new(whole, &base.text));
    let changes =
        |read: &DocumentRead| Ok(whole.map_or(Vec::new(), |(whole, _)| changes_to(read, whole).0));
    let sources = whole.map_or(&[][..], |(_, sources)| sources);
    let which = ShippedRef::Entity(line.entity);
    let (row, _, batch) = open(act, which, &changes, sources, named, rewrite.is_some())?;
    Ok(Some((row, batch)))
}

/// `documents.fork` by file.
pub(super) fn fork_file(
    act: &Act,
    ForkFile {
        file,
        proposal,
        reason,
    }: ForkFile,
) -> Result<Answer, Refusal> {
    let none = |_: &DocumentRead| Ok(Vec::new());
    let (row, _, batch) = open(act, file.which(), &none, &[], (proposal, reason), false)?;
    done(&row.forked(), batch, Some(receipts::FORKED))
}

impl ShippedFile {
    fn which(&self) -> ShippedRef<'_> {
        ShippedRef::File {
            pack: &self.pack,
            path: &self.path,
        }
    }
}

fn named(act: &Act, file: &ShippedFile) -> Result<ShippedText, Refusal> {
    let text = act.memory.shipped_text(file.which())?;
    text.ok_or_else(|| {
        Refusal::new(
            words::NOT_SHOWN,
            "the pack in force ships no text at that path for a vault to fork",
        )
    })
}

/// The edits of a call by file as edits at anchors, each quote found in the text read, where it stands exactly once.
fn quoted(
    document: DocumentId,
    read: &DocumentRead,
    replace: &[Replace],
) -> Result<Vec<AnchoredEdit>, Refusal> {
    let anchored = |Replace { quote, text }: &Replace| {
        let found = read
            .text
            .find(quote.as_str())
            .filter(|at| read.text.rfind(quote.as_str()) == Some(*at));
        let not_once = || {
            Refusal::new(
                words::ANCHOR_DETACHED,
                "the words quoted do not stand in the text exactly once: read it again, and quote more of it",
            )
        };
        let start = read.text[..found.ok_or_else(not_once)?].chars().count();
        let anchor = Anchor {
            document,
            version: read.version.clone(),
            from: read.cursor(start),
            to: read.cursor(start + quote.chars().count()),
            quote: quote.clone(),
            quote_hash: quote_hash(quote),
        };
        Ok(AnchoredEdit {
            placement: Placement::ReplaceQuotedSpan,
            anchor,
            text: text.clone(),
        })
    };
    replace.iter().map(anchored).collect()
}

/// `documents.edit` by file.
pub(super) fn edit_file(
    act: &Act,
    EditFile {
        file,
        replace,
        sources,
    }: EditFile,
) -> Result<Answer, Refusal> {
    let text = named(act, &file)?;
    // The fork in force takes the changes as every line does. Where there is none they open it; and those another makes of
    // a text kept for the Owners open a fork that waits.
    let takes = text
        .active
        .filter(|_| !text.owner_only || act.is_an_owners());
    if let Some(document) = takes {
        let edits = quoted(document, &act.text(document, None)?, &replace)?;
        let plain = EditArgs {
            document,
            edits,
            sources,
        };
        return edit(act, EditOf::Document(plain.into()));
    }
    fits(replace.iter().map(|change| change.text.len()), &sources)?;
    // No line of it is named before the core opens one, and every anchor is made of the very read it is planned on.
    let document = DocumentId::head(by_file());
    let plan = |read: &DocumentRead| {
        let edits = quoted(document, read, &replace)?;
        planned(
            &EditArgs {
                document,
                edits,
                sources: Vec::new(),
            },
            read,
            &|_| Ok(()),
        )
    };
    let changes = |read: &DocumentRead| {
        let changes = plan(read)?.changes;
        if changes.is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "the edit changes nothing: the text says this already, and no fork is opened for it",
            ));
        }
        Ok(changes)
    };
    let (row, branch, batch) = open(act, file.which(), &changes, &sources, (None, None), false)?;
    let Planned {
        taken_out,
        said_new,
        landed,
        ..
    } = plan(&branch.before)?;
    let edited = Edited {
        document: row.fork,
        before: branch.before.version,
        after: branch.after,
        taken_out,
        said_new,
        landed,
    };
    let word = if branch.selected {
        receipts::EDITED
    } else {
        receipts::FORKED
    };
    done(&edited, batch, Some(word))
}

/// `documents.read` by file: the words in force, exactly what they are, and what waits beside them.
pub(super) fn seen(act: &Act, file: ShippedFile) -> Result<FileSeen, Refusal> {
    let text = named(act, &file)?;
    let (words, branch) = match text.active {
        None => (text.words.clone()?, None),
        Some(fork) => {
            act.may_read(fork.entity)?;
            let (_, kind) = act.entity(fork.entity)?;
            let read = act.text(fork, None)?;
            let layout = act.memory.layout_now(act.view, &kind, fork)?;
            let at = DocumentCut {
                text: read.version,
                layout,
            };
            (read.text, Some(BranchSeen { fork, at }))
        }
    };
    let forks = text
        .entity
        .map(|entity| act.forks_of(entity))
        .transpose()?
        .unwrap_or_default();
    let state = |line| {
        forks
            .iter()
            .find(|row| row.fork == line)
            .map_or(ForkState::Open, |row| row.state)
    };
    let updates = text.updates.iter().map(|update| UpdateSeen {
        fork: update.line,
        at: update.at.clone(),
        target: update.target,
        pin: update.pin.clone(),
        file: hex::encode(&update.file),
        state: state(update.line),
        current: is_current(&text, update),
    });
    Ok(FileSeen {
        updates: updates.collect(),
        file,
        text: words,
        branch,
        pin: text.pin.clone(),
        shipped: hex::encode(&text.file),
        rests_on: text.rests_on.map(|hash| hex::encode(&hash)),
        entity: text.entity,
        owner_only: text.owner_only,
    })
}
