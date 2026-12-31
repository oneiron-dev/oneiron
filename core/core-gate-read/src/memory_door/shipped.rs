//! The door's three moves on the branches a vault keeps of the texts its packs ship (`MemoryCalls::shipped_text`,
//! `fork_shipped`, `select_shipped`), and the one rule of who writes on their lines, which every move of the door that
//! writes a document asks ([`ActMemory::line_writable`]).
//!
//! What is judged here is the CHANGE and the act's proved actor: whether it alters which words of the text are in force.
//! The class of the writer, the verb and the way the change came (an edit, an accept of a fork, a take-back, a layout's
//! cell) say nothing of it.

use super::ActMemory;
use crate::shipped_text::{self, Opening};
use core_base::register::{Name, Refusal};
use core_pack::files::text::{ShippedFile, pin_text, words_in_force};
use core_pack::{PackFile, words};
use core_pack_api::{ContentHash, TextBranch, TextInForce};
use core_rows::document::{DocumentId, DocumentRead, TextChange};
use core_rows::memory::{EntityId, Source, WriteContext};
use core_rows::shipped::{ShippedBranch, ShippedRef, ShippedText, ShippedUpdate};
use core_rows::store::{Batch, KindDecl, RowKey, View, Want};

/// A text as the pin in force ships it.
struct Named {
    pack: Name,
    file: PackFile,
    shipped: ShippedFile,
}

impl ActMemory<'_> {
    /// The shipped text a call means. `None`: the pin in force ships no such text, or the entity keeps none.
    fn named(&self, which: ShippedRef<'_>) -> Result<Option<Named>, Refusal> {
        let whole = self.0.whole();
        let (pack, path) = match which {
            ShippedRef::File { pack, path } => (pack.clone(), path.to_string()),
            ShippedRef::Entity(entity) => {
                let texts = &self.0.tables().texts;
                let row = whole.get(&core_memory::entity_key(entity));
                let kind = row.and_then(|row| texts.of_kind(&row.kind));
                let Some((kind, shipped)) =
                    kind.and_then(|kind| Some((kind, of_entity(&kind.files, entity)?)))
                else {
                    return Ok(None);
                };
                (kind.pin.name.clone(), shipped.file.path.clone())
            }
        };
        let (file, shipped) = shipped_text::in_force(&whole, &pack, &path)?;
        Ok(shipped.map(|shipped| Named {
            pack,
            file,
            shipped,
        }))
    }

    /// The kind that keeps a text's branches, as the register declares it.
    fn kind_of(&self, shipped: &ShippedFile) -> Result<&KindDecl, Refusal> {
        let kind = self.0.tables().kinds.get(&shipped.kind);
        kind.ok_or_else(|| {
            Refusal::new(
                words::TEXT_UNREADABLE,
                format!("no declaration in force declares the kind {}", shipped.kind),
            )
        })
    }

    /// True for a call made directly (not by another body inside the act) by a holder of the Grant power that decides
    /// the texts a pack keeps for the Owners (`pack.power.accept_upgrade`), as the Gate proved its actor: every Owner,
    /// and anyone an Owner gave it to, a person or an agent.
    fn actor_decides_owners_texts(&self) -> bool {
        let (Some(facts), Some(writer)) = (&self.1, self.0.writer()) else {
            return false;
        };
        !facts.by_a_body && (facts.decides_owners_texts || facts.owners.contains(&writer.id))
    }

    fn may_choose(&self, shipped: &ShippedFile) -> Result<(), Refusal> {
        if !shipped.owner_only || self.actor_decides_owners_texts() {
            return Ok(());
        }
        let why = format!(
            "{} is kept for the Owners: fork it and leave the fork open, and a holder of {} (every Owner, or anyone an Owner gave it to) accepts it",
            shipped.file.path,
            core_pack::verbs::ACCEPT_UPGRADE_POWER
        );
        Err(Refusal::new(words::TEXT_OWNER_ONLY, why))
    }

    /// `CoreCalls::text_in_force` for the body of `pack`: the text that pack ships at `path`, as it is in force in this
    /// vault. The branch in force is read through the act's own view, so it is counted among what the act was served,
    /// and what the act is not given is refused and never answered as the file. One text is not judged by its reader: a
    /// list kept for the Owners (it is what a body screens with, and shows nobody), which holds in the act of whoever
    /// calls.
    pub fn text_in_force(&self, pack: &Name, path: &str) -> Result<TextInForce, Refusal> {
        let whole = self.0.whole();
        let (file, shipped) = shipped_text::in_force(&whole, pack, path)?;
        let ships = self.words(&file);
        let mut found = TextInForce {
            path: path.to_string(),
            text: String::new(),
            hash: file.file.hash,
            shipped: file.file,
            pin: Some(file.pin),
            branch: None,
            read_from: Vec::new(),
        };
        let kept = match &shipped {
            Some(shipped) => shipped_text::branches(&whole, self.kind_of(shipped)?, path)?,
            None => None,
        };
        let active = kept.and_then(|kept| kept.active());
        let (Some(shipped), Some(line)) = (shipped, active) else {
            found.text = ships?;
            return Ok(found);
        };
        if !shipped.owner_only && !self.document_given(line.entity) {
            return Err(not_shown(&shipped));
        }
        let view: &dyn View = if shipped.owner_only { &whole } else { self.0 };
        let (read, cut) = shipped_text::read_line(view, self.kind_of(&shipped)?, line)?;
        // A branch wins, and is served also where this machine holds no bytes of the file.
        let ships = ships.ok();
        let ships = ships
            .as_deref()
            .map(|words| (DocumentId::head(line.entity), words));
        let words = words_in_force(&shipped.kind, ships, Some((line, &cut, &read.text)))?;
        found.text = words.ok_or_else(|| {
            Refusal::new(words::TEXT_UNREADABLE, "the text's branch holds no text")
        })?;
        found.hash = ContentHash::of(found.text.as_bytes());
        found.branch = Some(TextBranch { line, cut });
        found.read_from = vec![core_memory::entity_key(line.entity)];
        Ok(found)
    }

    fn words(&self, file: &PackFile) -> Result<String, Refusal> {
        shipped_text::words_of(
            &file.pin,
            &file.file,
            self.0.tables().texts.linked.bytes(&file.file),
        )
    }

    /// Refuses a write on `line` of a document of `kind` where the line holds words that are not this act's to change:
    /// the head of a shipped text's branches, which keeps the words as they were shipped, for everybody; and the branch in
    /// force of a text kept for the Owners, for everybody else. Every other line of such a text, and every other document,
    /// is judged as it was.
    pub(super) fn line_writable(&self, kind: &Name, line: DocumentId) -> Result<(), Refusal> {
        let Some(of_kind) = self.0.tables().texts.of_kind(kind) else {
            return Ok(());
        };
        let Some(shipped) = of_entity(&of_kind.files, line.entity) else {
            return Ok(());
        };
        if line.fork.is_none() {
            let why = format!(
                "this line keeps {} as {} shipped it: fork it, and change the fork",
                shipped.file.path, of_kind.pin.name
            );
            return Err(Refusal::new(words::TEXT_BASE_PINNED, why));
        }
        let whole = self.0.whole();
        let kept = || shipped_text::branches(&whole, self.kind_of(shipped)?, &shipped.file.path);
        match self.may_choose(shipped) {
            Err(refusal) if kept()?.and_then(|branches| branches.active()) == Some(line) => {
                Err(refusal)
            }
            _ => Ok(()),
        }
    }

    /// Refuses a put of an entity of a kind that keeps a shipped text's branches: [`Self::fork_shipped`] alone puts one,
    /// with the words the pin declares.
    pub(super) fn puts_no_base(&self, kind: &Name) -> Result<(), Refusal> {
        match self.0.tables().texts.of_kind(kind) {
            None => Ok(()),
            Some(_) => Err(Refusal::new(
                words::TEXT_BASE_PINNED,
                "the branches of a shipped text start from the file its pin declares, with the first fork of it",
            )),
        }
    }

    /// Refuses a pack body's archive, restore, or delete of an entity or document row keeping an Owner-only shipped
    /// text when the act is not a direct act of a holder of `pack.power.accept_upgrade`.
    pub(super) fn owner_text_row_writable(&self, key: &RowKey) -> Result<(), Refusal> {
        let whole = self.0.whole();
        let row = whole.get(key);
        let Some(shipped) =
            shipped_text::owner_only_shipped_text(&self.0.tables().texts, key, row.as_ref())
        else {
            return Ok(());
        };
        self.may_choose(shipped)
    }

    /// Refuses a pack body's batch if any row it deletes belongs to an Owner-only shipped text and the act is not a
    /// direct act of a holder of `pack.power.accept_upgrade`.
    pub(super) fn owner_text_batch_writable(&self, batch: &Batch) -> Result<(), Refusal> {
        for want in &batch.wants {
            if let Want::Delete(key) = want {
                self.owner_text_row_writable(key)?;
            }
        }
        Ok(())
    }

    pub(super) fn shipped_text_named(
        &self,
        which: ShippedRef<'_>,
    ) -> Result<Option<ShippedText>, Refusal> {
        let Some(Named {
            pack,
            file,
            shipped,
        }) = self.named(which)?
        else {
            return Ok(None);
        };
        let (whole, kind) = (self.0.whole(), self.kind_of(&shipped)?);
        let branches = shipped_text::branches(&whole, kind, &shipped.file.path)?;
        if branches
            .as_ref()
            .is_some_and(|branches| !self.document_given(branches.entity))
        {
            // An entity named by its id is answered as every other that is not shown.
            return match which {
                ShippedRef::Entity(_) => Ok(None),
                ShippedRef::File { .. } => Err(not_shown(&shipped)),
            };
        }
        let active = branches.as_ref().and_then(|branches| branches.active());
        let rests_on = active
            .map(|line| shipped_text::line_rests_on(&whole, kind, line))
            .transpose()?;
        let staged = branches.iter().flat_map(|branches| &branches.kept.staged);
        let updates = staged.map(|staged| ShippedUpdate {
            line: staged.brings.line,
            at: staged.at.clone(),
            base: staged.base.clone(),
            target: staged.target,
            over: staged.over.0,
            file: staged.brings.file.hash.0,
            pin: pin_text(&staged.brings.pin),
            staged_at: staged.staged_at,
        });
        Ok(Some(ShippedText {
            pack,
            path: shipped.file.path,
            pin: pin_text(&file.pin),
            file: file.file.hash.0,
            words: self.words(&file),
            owner_only: shipped.owner_only,
            updates: updates.collect(),
            entity: branches.map(|branches| branches.entity),
            active,
            rests_on: rests_on.map(|rests| rests.file.hash.0),
        }))
    }

    pub(super) fn fork_shipped_named(
        &self,
        cx: &WriteContext,
        which: ShippedRef<'_>,
        changes: &dyn Fn(&DocumentRead) -> Result<Vec<TextChange>, Refusal>,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(ShippedBranch, Batch), Refusal> {
        let named = self.named(which)?;
        let Named { file, shipped, .. } = named.ok_or_else(|| {
            Refusal::new(
                words::FILE_NOT_DECLARED,
                "the pin in force ships no text there that a vault forks",
            )
        })?;
        let kind = self.writable_kind(self.kind_of(&shipped)?)?;
        let whole = self.0.whole();
        let entity = shipped_text::entity_of(&kind.name, &shipped.file.path);
        if whole.get(&core_memory::entity_key(entity)).is_some() {
            if !self.document_given(entity) {
                return Err(not_shown(&shipped));
            }
            self.document_writable(entity, written_from)?;
        } else if !written_from.iter().all(|key| self.shown(key)) {
            return Err(Refusal::new(
                core_memory::words::NOT_SHOWN,
                "a source this reader is not shown",
            ));
        }
        let open = Opening {
            pin: &file.pin,
            shipped: &shipped,
            words: self.words(&file),
            source,
            written_from,
            may_choose: self.may_choose(&shipped).is_ok(),
        };
        let opened = shipped_text::open_branch(&whole, kind, &self.proved(cx), open, changes);
        self.kept_for(&kind.name, opened, |(_, batch)| batch)
    }

    pub(super) fn select_shipped_line(
        &self,
        cx: &WriteContext,
        entity: EntityId,
        branch: Option<DocumentId>,
    ) -> Result<Batch, Refusal> {
        let missing = || {
            Refusal::new(
                core_memory::words::NOT_SHOWN,
                "no branches of a shipped text this reader is given",
            )
        };
        let Named { shipped, .. } = self
            .named(ShippedRef::Entity(entity))?
            .ok_or_else(missing)?;
        let kind = self.writable_kind(self.kind_of(&shipped)?)?;
        self.document_writable(entity, &[])?;
        self.may_choose(&shipped)?;
        if branch.is_some_and(|line| line.entity != entity) {
            return Err(missing());
        }
        let whole = self.0.whole();
        let branches =
            shipped_text::branches(&whole, kind, &shipped.file.path)?.ok_or_else(missing)?;
        let chosen = shipped_text::choose(&whole, kind, &self.proved(cx), &branches, branch);
        self.kept_for(&kind.name, chosen, |batch| batch)
    }
}

/// The one of `files` whose branches `entity` keeps.
fn of_entity(files: &[ShippedFile], entity: EntityId) -> Option<&ShippedFile> {
    let keeps = |shipped: &&ShippedFile| {
        shipped_text::entity_of(&shipped.kind, &shipped.file.path) == entity
    };
    files.iter().find(keeps)
}

/// The refusal of a text whose branches are there and not shown to the act: said, and never answered as the file.
fn not_shown(shipped: &ShippedFile) -> Refusal {
    let why = format!(
        "the vault keeps a branch of {} this act is not shown; the file as it was shipped is not what is in force",
        shipped.file.path
    );
    Refusal::new(words::TEXT_NOT_SHOWN, why)
}
