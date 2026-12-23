//! The branches a vault keeps of the texts its packs ship, read and written through Memory's own moves
//! (`core_pack::files::text` holds the rules and the forms of the cells).
//!
//! The one place that builds such a write: the door a pack's body is handed ([`crate::memory_door`]), the core's
//! bodies at a change of a pin and the tick call it over the WHOLE view, and each judges first who may. Every row of
//! it is a move of Memory's, laid over the ones before it ([`Overlay`]) and answered as ONE batch, so a base, a branch
//! and the choice of it land together or not at all.

use crate::overlay::Overlay;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_memory::{layout_ops, text_ops};
use core_pack::files::text::{
    CELL_ACTIVE, CELL_RESTS_ON, Kept, RestsOn, ShippedFile, Staged, owes_update, rests_on,
    shipped_file, to_cell,
};
use core_pack::{PackFile, words};
use core_pack_api::definition::{is_one_text, one_text_cells};
use core_pack_api::{FileDecl, Pin};
use core_rows::document::{DocumentId, DocumentRead, TextChange};
use core_rows::layout::{
    CellValue, ChildPlace, ContainerId, DocumentCut, DocumentEdits, LayoutChange,
    change_of_this_call,
};
use core_rows::memory::{EntityId, NewEntity, Source, WriteContext};
use core_rows::shipped::ShippedBranch;
use core_rows::store::{Batch, KindDecl, RowKey, View, Want};
use core_rows::text_diff::{changed_runs, smallest_change};
use std::collections::{BTreeMap, BTreeSet};

/// The entity that keeps the branches of the text a pack ships at `path`, under its kind. The vault, the kind and the
/// path name it; no release of the pack does, so it is the same after every upgrade.
pub fn entity_of(kind: &Name, path: &str) -> EntityId {
    core_memory::entity_id(kind, path.as_bytes())
}

/// The Owner-only shipped text that `(key, row)` belongs to, if any: checks an entity row or any document/layout row
/// under it against `texts`, keeping the hot path free of hashing when no Owner-only text is in force or when a live
/// entity is of another kind.
pub fn owner_only_shipped_text<'a>(
    texts: &'a core_pack::files::text::Texts,
    key: &RowKey,
    row: Option<&core_rows::store::Row>,
) -> Option<&'a ShippedFile> {
    if !texts.all().any(|(_, shipped)| shipped.owner_only) {
        return None;
    }
    if key.table == core_rows::memory::TABLE_ENTITY {
        if let Some(row) = row {
            let of_kind = texts.of_kind(&row.kind)?;
            if !of_kind.files.iter().any(|shipped| shipped.owner_only) {
                return None;
            }
            if let Some(entity) = Id::from_stored(&key.key).map(EntityId)
                && let Some(matched) = of_kind
                    .files
                    .iter()
                    .find(|shipped| entity_of(&shipped.kind, &shipped.file.path) == entity)
            {
                return matched.owner_only.then_some(matched);
            }
            return of_kind.files.iter().find(|shipped| shipped.owner_only);
        }
        let entity = Id::from_stored(&key.key).map(EntityId)?;
        return texts.all().find_map(|(_, shipped)| {
            (shipped.owner_only && entity_of(&shipped.kind, &shipped.file.path) == entity)
                .then_some(shipped)
        });
    }
    if key.table == core_memory::shapes::TABLE_DOCUMENT {
        let entity = core_memory::keys::entity_of_document_key(key)
            .or_else(|| key.key.get(..33).and_then(Id::from_stored).map(EntityId))?;
        return texts.all().find_map(|(_, shipped)| {
            (shipped.owner_only && entity_of(&shipped.kind, &shipped.file.path) == entity)
                .then_some(shipped)
        });
    }
    row.and_then(|row| texts.of_kind(&row.kind))
        .and_then(|of_kind| of_kind.files.iter().find(|shipped| shipped.owner_only))
}

/// The file `path` of `pack` at the pin in force, and what the declaration of that pin says of it as a text (`None`: a
/// file, but no text a vault forks). `whole`: the whole view, whose catalogue row says which pin that is.
pub fn in_force(
    whole: &dyn View,
    pack: &Name,
    path: &str,
) -> Result<(PackFile, Option<ShippedFile>), Refusal> {
    let row = core_pack::read_row(whole, pack)?;
    let file = core_pack::file_in_force(pack, row.as_ref(), path)?;
    let of_pin = row.map(|(_, row)| row.declaration(&file.pin.hash));
    let shipped = of_pin
        .transpose()?
        .and_then(|decl| shipped_file(&decl, path));
    Ok((file, shipped))
}

/// The words of `file` as `pin` declares it, from the bytes a machine holds of it, checked against that pin.
pub fn words_of(pin: &Pin, file: &FileDecl, bytes: Option<&[u8]>) -> Result<String, Refusal> {
    let bytes = core_pack::serve_pinned(pin, file, bytes)?;
    let words = std::str::from_utf8(bytes).map_err(|_| {
        let why = format!("{} of {} is no text", file.path, pin.name);
        Refusal::new(words::TEXT_UNREADABLE, why)
    });
    words.map(str::to_string)
}

/// What a vault keeps of one shipped text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branches {
    pub entity: EntityId,
    /// The node of the one text block, the same on every line: the cells say which branch is in force and what each
    /// rests on.
    node: ContainerId,
    pub kept: Kept,
}

impl Branches {
    /// The branch whose words are in force.
    pub fn active(&self) -> Option<DocumentId> {
        self.kept.active.map(|op| DocumentId {
            entity: self.entity,
            fork: Some(op),
        })
    }
}

fn unreadable(why: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::TEXT_UNREADABLE, why.to_string())
}

/// The node of the one text block of `line`, with its cells.
fn node_of(
    view: &dyn View,
    kind: &KindDecl,
    line: DocumentId,
) -> Result<(ContainerId, BTreeMap<String, CellValue>), Refusal> {
    let layout = layout_ops::read_layout(view, kind, line, None, None)?;
    let found = layout.containers.into_iter().find(|(_, c)| is_one_text(c));
    let found = found.map(|(node, container)| (node, container.cells));
    found.ok_or_else(|| unreadable("the text's branch has lost its one text block"))
}

/// What the vault keeps of the text at `path`. `None`: nobody forked it, and only then does the shipped file speak for
/// it: a document that does not read is refused.
pub fn branches(view: &dyn View, kind: &KindDecl, path: &str) -> Result<Option<Branches>, Refusal> {
    let entity = entity_of(&kind.name, path);
    if view.get(&core_memory::entity_key(entity)).is_none() {
        return Ok(None);
    }
    let (node, cells) = node_of(view, kind, DocumentId::head(entity))?;
    Ok(Some(Branches {
        entity,
        node,
        kept: Kept::read(&cells)?,
    }))
}

/// The shipped file `line` rests on.
pub fn line_rests_on(
    view: &dyn View,
    kind: &KindDecl,
    line: DocumentId,
) -> Result<RestsOn, Refusal> {
    rests_on(&node_of(view, kind, line)?.1)
}

/// The words of `line` with the version of both its bodies, through `view`: the whole text document, so words added at
/// its very end are of it too.
pub fn read_line(
    view: &dyn View,
    kind: &KindDecl,
    line: DocumentId,
) -> Result<(DocumentRead, DocumentCut), Refusal> {
    let read = text_ops::read_at(view, line, None);
    let read = read.ok_or_else(|| unreadable("the text's branch does not read"))?;
    let cut = DocumentCut {
        text: read.version.clone(),
        layout: layout_ops::layout_now(view, kind, line)?,
    };
    Ok((read, cut))
}

/// The changes that make `read` say `words`, each run that differs its own.
fn turned_into(read: &DocumentRead, words: &str) -> Vec<TextChange> {
    let change = |(from, to): (usize, usize), insert: String| TextChange {
        from: read.cursor(from),
        to: read.cursor(to),
        insert,
    };
    let Some(runs) = changed_runs(&read.text, words) else {
        let (from, to, insert) = smallest_change(&read.text, words);
        return vec![change((from, to), insert)];
    };
    let chars: Vec<char> = words.chars().collect();
    let insert = |(from, to): (usize, usize)| chars[from..to].iter().collect();
    runs.iter()
        .map(|run| change(run.base, insert(run.text)))
        .collect()
}

/// The moves of one commit, each made over the rows of those before it.
struct Commit<'a> {
    over: Overlay<'a>,
    batch: Batch,
    kind: &'a KindDecl,
    cx: &'a WriteContext,
}

impl<'a> Commit<'a> {
    fn new(view: &'a dyn View, kind: &'a KindDecl, cx: &'a WriteContext) -> Commit<'a> {
        Commit {
            over: Overlay::new(view),
            batch: Batch::new(),
            kind,
            cx,
        }
    }

    fn take_in(&mut self, batch: Batch) {
        let batch = self.over.take_in(batch);
        self.batch = std::mem::take(&mut self.batch).and(batch);
    }

    /// The batch of all the moves, with each row in it once, as the last of them left it. A pack's row written beside
    /// them reads its source from this batch, and the commit takes it only where every step of the batch is the last at
    /// its key (`MadeByMemory::handed_whole`).
    fn made(self) -> Batch {
        let Batch {
            expects,
            wants,
            uses,
        } = self.batch;
        let mut written = BTreeSet::new();
        let last = |want: &Want| match want {
            Want::Put(draft) => written.insert(draft.key.clone()),
            Want::Delete(key) => written.insert(key.clone()),
            Want::Owe { .. } => true,
        };
        let mut wants: Vec<Want> = wants.into_iter().rev().filter(last).collect();
        wants.reverse();
        Batch {
            expects,
            wants,
            uses,
        }
    }

    /// Sets a cell of the text block's node on `line` (`None`: clears it).
    fn set(
        &mut self,
        line: DocumentId,
        node: ContainerId,
        name: &str,
        value: Option<CellValue>,
    ) -> Result<DocumentCut, Refusal> {
        let (read, at) = read_line(&self.over, self.kind, line)?;
        let change = LayoutChange::Set {
            map: node,
            name: name.to_string(),
            value,
        };
        let (layout, batch) = layout_ops::edit_layout(
            &self.over,
            self.kind,
            self.cx,
            line,
            &at.layout.unwrap_or_default(),
            vec![change],
            Source::Imported,
            &[],
        )?;
        self.take_in(batch);
        Ok(DocumentCut {
            text: read.version,
            layout: Some(layout),
        })
    }

    /// Puts the entity that keeps a text's branches, its head reading `words` and resting on that very file.
    fn seed(&mut self, pin: &Pin, shipped: &ShippedFile, words: &str) -> Result<Branches, Refusal> {
        let path = &shipped.file.path;
        // CHOICE[text-band]: the lowest band. Every copy of the pack carries these words, a branch of them goes out in each request the pack makes, and a higher band would stop a pack (`fold`) that sends nothing above it.
        let new = NewEntity {
            origin: path.as_bytes().to_vec(),
            place: core_vault::log::log_place(),
            label: format!("{} {path}", pin.name),
            fields: BTreeMap::new(),
            level: core_rows::scope::level::PUBLIC,
            document: Some(words.to_string()),
            source: Source::Imported,
            written_from: Vec::new(),
        };
        let put = core_memory::body_moves::put_entity_with_document(
            &self.over,
            &|_| true,
            self.kind,
            self.cx,
            new,
        );
        let (entity, batch) = put?;
        self.take_in(batch);
        let head = DocumentId::head(entity);
        let (read, at) = read_line(&self.over, self.kind, head)?;
        let rests = RestsOn {
            pin: pin.clone(),
            file: shipped.file.clone(),
            line: head,
            text: read.version.clone(),
        };
        let mut cells = one_text_cells(&read).map_err(unreadable)?;
        cells.push((CELL_RESTS_ON.to_string(), to_cell(&rests)?));
        let node = ContainerId::made_by(change_of_this_call(0));
        let insert = LayoutChange::Insert {
            at: ChildPlace {
                parent: ContainerId::root(entity),
                after: None,
            },
        };
        let sets = cells.into_iter().map(|(name, value)| LayoutChange::Set {
            map: node,
            name,
            value: Some(value),
        });
        let (_, batch) = layout_ops::edit_layout(
            &self.over,
            self.kind,
            self.cx,
            head,
            &at.layout.unwrap_or_default(),
            std::iter::once(insert).chain(sets).collect(),
            Source::Imported,
            &[],
        )?;
        self.take_in(batch);
        let seeded = branches(&self.over, self.kind, path)?;
        seeded.ok_or_else(|| unreadable("the text's base did not land"))
    }
}

/// A branch to open: of which file, by whom, and what it is written from.
pub struct Opening<'a> {
    pub pin: &'a Pin,
    pub shipped: &'a ShippedFile,
    /// The words of that file ([`words_of`]).
    pub words: Result<String, Refusal>,
    pub source: Source,
    pub written_from: &'a [RowKey],
    /// The act may say which words are in force.
    pub may_choose: bool,
}

/// Opens a branch of a shipped text with `changes` made on it. Where a branch is in force the new one starts from it, as
/// it stands, and waits beside it. Else it starts from the file in force and, where the act may choose, is in force from
/// this commit on; the entity and its base are put in the same commit where nobody forked the text yet.
pub fn open_branch(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    open: Opening<'_>,
    changes: &dyn Fn(&DocumentRead) -> Result<Vec<TextChange>, Refusal>,
) -> Result<(ShippedBranch, Batch), Refusal> {
    let mut commit = Commit::new(view, kind, cx);
    let branches = match branches(view, kind, &open.shipped.file.path)? {
        Some(branches) => branches,
        None => commit.seed(open.pin, open.shipped, &open.words.clone()?)?,
    };
    let head = DocumentId::head(branches.entity);
    let of = branches.active().unwrap_or(head);
    let (mut before, base) = read_line(&commit.over, kind, of)?;
    let rests = line_rests_on(&commit.over, kind, of)?;
    let selected = of == head && open.may_choose;
    let (line, after) = if of != head || rests.file.hash == open.shipped.file.hash {
        let edits = DocumentEdits {
            text: changes(&before)?,
            layout: Vec::new(),
        };
        let (line, written, batch) = layout_ops::fork_cut(
            &commit.over,
            kind,
            cx,
            of,
            &base,
            edits,
            open.source,
            open.written_from,
        )?;
        commit.take_in(batch);
        (line, written.after.text)
    } else {
        // The head holds an older release's words, and nothing rests on them any more: the branch says the words of the
        // file in force first, as that file's and nobody's own, and rests on them.
        let edits = DocumentEdits {
            text: turned_into(&before, &open.words?),
            layout: Vec::new(),
        };
        let imported = Source::Imported;
        let (line, _, batch) =
            layout_ops::fork_cut(&commit.over, kind, cx, head, &base, edits, imported, &[])?;
        commit.take_in(batch);
        let shipped = read_line(&commit.over, kind, line)?.0;
        let rests = RestsOn {
            pin: open.pin.clone(),
            file: open.shipped.file.clone(),
            line,
            text: shipped.version.clone(),
        };
        let at = commit.set(line, branches.node, CELL_RESTS_ON, Some(to_cell(&rests)?))?;
        let edits = DocumentEdits {
            text: changes(&shipped)?,
            layout: Vec::new(),
        };
        let after = if edits.is_empty() {
            at.text
        } else {
            let (written, batch) = layout_ops::edit_cut(
                &commit.over,
                kind,
                cx,
                line,
                &at,
                edits,
                open.source,
                open.written_from,
            )?;
            commit.take_in(batch);
            written.after.text
        };
        before = shipped;
        (line, after)
    };
    if selected {
        let chosen = line.fork.map(|op| to_cell(&op)).transpose()?;
        commit.set(head, branches.node, CELL_ACTIVE, chosen)?;
    }
    let branch = ShippedBranch {
        entity: branches.entity,
        line,
        of,
        base,
        before,
        after,
        selected,
    };
    Ok((branch, commit.made()))
}

/// Puts the words of `branch` in force (`None`: the shipped file's again).
pub fn choose(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    branches: &Branches,
    branch: Option<DocumentId>,
) -> Result<Batch, Refusal> {
    // A line that rests on no shipped file is no branch of the text.
    let chosen = branch.map(|line| line_rests_on(view, kind, line).map(|_| line.fork));
    let chosen = chosen.transpose()?.flatten();
    let cell = chosen.map(|op| to_cell(&op)).transpose()?;
    let mut commit = Commit::new(view, kind, cx);
    let head = DocumentId::head(branches.entity);
    commit.set(head, branches.node, CELL_ACTIVE, cell)?;
    Ok(commit.made())
}

/// Stages the file `shipped` of the pin `pin`, now in force, beside the branch in force of its text, where that is owed
/// ([`owes_update`]). `None`: nobody keeps a branch in force, it rests on this very file, or the change was staged
/// before. The sibling is forked from the exact place the branch rests on, so it holds the words shipped before with what
/// the new file changes of them and nothing of the vault's own: joining it brings that change alone. The branch is not
/// written.
pub fn stage_update(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    (pin, shipped): (&Pin, &ShippedFile),
    words: &dyn Fn() -> Result<String, Refusal>,
    machine: Id,
) -> Result<Option<(Staged, Batch)>, Refusal> {
    let Some(branches) = branches(view, kind, &shipped.file.path)? else {
        return Ok(None);
    };
    let Some(target) = branches.active() else {
        return Ok(None);
    };
    let over = line_rests_on(view, kind, target)?;
    if !owes_update(target, &over, &branches.kept.staged, &shipped.file) {
        return Ok(None);
    }
    let mut commit = Commit::new(view, kind, cx);
    let was = text_ops::read_at(view, over.line, Some(&over.text));
    let was = was.ok_or_else(|| unreadable("the words the branch rests on do not read"))?;
    let at = DocumentCut {
        text: over.text.clone(),
        layout: None,
    };
    let edits = DocumentEdits {
        text: turned_into(&was, &words()?),
        layout: Vec::new(),
    };
    let imported = Source::Imported;
    let (line, _, batch) =
        layout_ops::fork_cut(view, kind, cx, over.line, &at, edits, imported, &[])?;
    commit.take_in(batch);
    let brings = RestsOn {
        pin: pin.clone(),
        file: shipped.file.clone(),
        line,
        text: read_line(&commit.over, kind, line)?.0.version,
    };
    let at = commit.set(line, branches.node, CELL_RESTS_ON, Some(to_cell(&brings)?))?;
    let staged = Staged {
        target,
        over: over.file.hash,
        brings,
        base: over.text,
        at,
        staged_at: cx.at,
        machine,
        asked: false,
    };
    let head = DocumentId::head(branches.entity);
    commit.set(head, branches.node, &staged.cell(), Some(to_cell(&staged)?))?;
    Ok(Some((staged, commit.made())))
}

/// Says of a staged change that an Owner was asked about it, so no later tick asks again.
pub fn mark_asked(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    branches: &Branches,
    staged: &Staged,
) -> Result<Batch, Refusal> {
    let asked = Staged {
        asked: true,
        ..staged.clone()
    };
    let mut commit = Commit::new(view, kind, cx);
    let head = DocumentId::head(branches.entity);
    commit.set(head, branches.node, &asked.cell(), Some(to_cell(&asked)?))?;
    Ok(commit.made())
}
