//! The task table at one exact place, read locally: its cut `T`, the carried entries of its tasks, and the entries a
//! carried segment adds to a caller's batch under a guard of the whole table. No peer is called here.

use super::rows::{Loaded, ceilings, entry_key, part_key, settlement_key, task_of_part_key};
use super::{Act, done, refuse};
use crate::forms::{ListArgs, ListArgsFirst, ListSeen, Steered, TaskRef, TriesArgs};
use crate::table::{Entry, EntryCursor, EntryPage, EntryRow, Event, TableCut};
use crate::{kinds, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::document::DocumentId;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey};
use std::collections::BTreeMap;

fn bad_input() -> Refusal {
    refuse(words::INPUT_UNREADABLE, "invalid task table request")
}

/// Old positional requests end at field boundaries. Default only on a clean
/// end, never on an invalid tag, a truncated cursor or a partial page request.
fn optional<T: serde::de::DeserializeOwned + Default>(bytes: &mut &[u8]) -> Result<T, Refusal> {
    if bytes.is_empty() {
        return Ok(T::default());
    }
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(|_| bad_input())?;
    *bytes = rest;
    Ok(value)
}

fn list_request(raw: &[u8]) -> Result<(ListArgs, bool, bool, bool), Refusal> {
    let (first, mut tail) =
        postcard::take_from_bytes::<ListArgsFirst>(raw).map_err(|_| bad_input())?;
    let args = ListArgs {
        after: optional(&mut tail)?,
        ready_only: optional(&mut tail)?,
        ..first.into()
    };
    let cut = optional(&mut tail)?;
    let stamp_only = optional(&mut tail)?;
    let newest_first = optional(&mut tail)?;
    if !tail.is_empty() {
        return Err(bad_input());
    }
    Ok((args, cut, stamp_only, newest_first))
}

fn incomplete() -> Refusal {
    refuse(
        words::ROW_UNREADABLE,
        "cannot read a complete task table at this place",
    )
}

fn conflict() -> Refusal {
    refuse(
        words::INPUT_UNREADABLE,
        "expected a contiguous extension of the same source row",
    )
}

/// Pause and resume labels constrain an import, never the native fold. Check
/// the latest admission change in the new suffix only: a replay can outlive
/// a later native pause or resume without changing anything.
fn check_admission(task: &Loaded, extension: &[Event]) -> Result<(), Refusal> {
    let paused = extension
        .iter()
        .rev()
        .find_map(|event| match event.action.as_str() {
            "pause" | "paused" => Some(true),
            "resume" | "resumed" => Some(false),
            _ => None,
        });
    let matches = match paused {
        Some(true) => !task.pauses.active.is_empty() && !task.meta.open_to_take,
        Some(false) => task.pauses.active.is_empty() && task.meta.open_to_take,
        None => true,
    };
    if !matches {
        return Err(refuse(
            words::NOT_IN_THAT_STATE,
            "source pause or resume does not match native task admission",
        ));
    }
    Ok(())
}

/// The Gate supplies the vault-bound view. Never use its commit sequence or
/// this read's act id. Order by table and stored key, not by traversal order.
/// Only the Owner's view of the whole place is read, so two cuts of the same
/// table compare under the same visibility whoever of the Owners reads them.
pub(super) struct Table {
    place: Place,
    versions: BTreeMap<RowKey, (Id, Id)>,
    edits: u64,
    histories: BTreeMap<Id, History>,
    /// The one task each source is carried into.
    targets: BTreeMap<Id, Id>,
}

impl Table {
    fn record(&mut self, key: RowKey, row: &Row) {
        self.versions.insert(key, (row.version(), row.stamp.basis));
    }

    pub(super) fn cut(&self) -> TableCut {
        // The keys in order, each row's version and the act that wrote it, and the place.
        let canonical = postcard::to_allocvec(&(self.place, &self.versions)).expect("plain data");
        TableCut {
            stamp: Id::of(purposes::ROW, &[b"tasks.table.cut", &canonical]),
            revision: self.versions.len() as u64 + self.edits,
            through: self
                .histories
                .values()
                .filter_map(|h| h.0.last())
                .map(|(row, _)| row.event.seq)
                .max()
                .unwrap_or(0),
        }
    }

    pub(super) fn guard(&self, batch: Batch) -> Batch {
        self.versions.iter().fold(batch, |b, (key, (version, _))| {
            b.expect(key.clone(), Expected::Version(*version))
        })
    }

    /// Every task's entries run without a hole from one source, and no
    /// source runs into two tasks.
    fn validate_sources(&mut self) -> Result<(), Refusal> {
        for (&task, history) in &mut self.histories {
            history.validate()?;
            if let Some(source) = history.source()
                && self.targets.insert(source, task).is_some()
            {
                return Err(incomplete());
            }
        }
        Ok(())
    }
}

/// The carried entries of one task with the act that wrote each, in the order
/// `tasks.tries` gives them: source ordinal, then act.
#[derive(Default)]
struct History(Vec<(EntryRow, Id)>);

impl History {
    /// A stored entry reads whole, names its task and sits at its ordinal's key.
    fn read(&mut self, task: Id, key: &RowKey, row: &Row) -> Result<(), Refusal> {
        let entry = row.read_in_form::<EntryRow>().map_err(|_| incomplete())?;
        if row.kind != kinds::ENTRY
            || entry.task != task
            || *key != entry_key(task, entry.event.seq)
        {
            return Err(incomplete());
        }
        self.0.push((entry, row.stamp.basis));
        Ok(())
    }

    /// The source the task's entries came from, when it has any.
    fn source(&self) -> Option<Id> {
        self.0.first().map(|(row, _)| row.source)
    }

    /// The manifest supplies the first ordinal; it need not start its numbering at zero.
    fn base(&self) -> Option<u64> {
        self.0.first().map(|(row, _)| row.event.seq)
    }

    /// Numbered on by one from the source's first ordinal with no hole, all from
    /// one source: a store that lost an entry is not read as a shorter history.
    fn validate(&mut self) -> Result<(), Refusal> {
        self.0.sort_by_key(|(row, act)| (row.event.seq, *act));
        let (Some(base), Some(source)) = (self.base(), self.source()) else {
            return Ok(());
        };
        for (offset, (row, _)) in (0u64..).zip(&self.0) {
            if row.first_seq != base
                || base.checked_add(offset) != Some(row.event.seq)
                || row.source != source
            {
                return Err(incomplete());
            }
        }
        Ok(())
    }

    /// The part of a contiguous segment past the stored entries. A first segment
    /// establishes the source's first ordinal; a later one must start inside the
    /// stored entries or right after the last. It comes from their source, and
    /// where it overlaps them it is the same, event for event.
    fn extension<'a>(
        &self,
        events: &'a [Event],
        source: Id,
    ) -> Result<(u64, &'a [Event]), Refusal> {
        if self.source().is_some_and(|bound| bound != source) {
            return Err(conflict());
        }
        let first = events.first().ok_or_else(conflict)?.seq;
        let base = self.base().unwrap_or(first);
        let start = first
            .checked_sub(base)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(conflict)?;
        let stored = self.0.get(start..).ok_or_else(conflict)?;
        if stored
            .iter()
            .zip(events)
            .any(|((row, _), event)| row.event != *event)
        {
            return Err(conflict());
        }
        Ok((base, &events[stored.len().min(events.len())..]))
    }

    /// Every entry, or the opt-in page after a cursor with the cursor of its
    /// last entry when more follow.
    fn page(self, page: Option<EntryPage>) -> Result<(Vec<Entry>, Option<EntryCursor>), Refusal> {
        let cursor = |(row, act): &(EntryRow, Id)| EntryCursor {
            seq: row.event.seq,
            act: *act,
        };
        let Some(EntryPage { after, count }) = page else {
            return Ok((
                self.0.into_iter().map(|(row, _)| row.entry()).collect(),
                None,
            ));
        };
        if count == 0 {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "expected a positive page size",
            ));
        }
        let start = match after {
            None => 0,
            Some(at) => {
                self.0.binary_search_by_key(&at, cursor).map_err(|_| {
                    refuse(words::INPUT_UNREADABLE, "no such entry cursor on this task")
                })? + 1
            }
        };
        let end = start.saturating_add(count as usize).min(self.0.len());
        let next = (end < self.0.len()).then(|| cursor(&self.0[end - 1]));
        let entries = self
            .0
            .into_iter()
            .skip(start)
            .take(count as usize)
            .map(|(row, _)| row.entry())
            .collect();
        Ok((entries, next))
    }
}

impl Act<'_> {
    /// `T`'s local read: the same authorized read for a list, a peer's stamp and
    /// a guard. A restricted reader cannot tell an invisible task from an absent
    /// one, so only the Owner's view of the whole place is read.
    pub(super) fn local_table(&self) -> Result<Table, Refusal> {
        // The actor can be an Owner even when a nested call or an audience
        // narrows the view. Require sight over the entire place and history,
        // through the highest band available to a peer pack.
        let whole_place = self.cx.scope.sights.iter().any(|sight| {
            self.cx.place.is_inside(&sight.place)
                && sight.window == Window::ALWAYS
                && sight.floor >= level::RESTRICTED
        });
        if !whole_place || !self.cx.actor_is_owner(&self.core.owners()?) {
            return Err(refuse(
                words::NOT_OWNER,
                "a table cut requires the vault Owner's view",
            ));
        }
        let mut table = Table {
            place: self.cx.place,
            versions: BTreeMap::new(),
            edits: 0,
            histories: BTreeMap::new(),
            targets: BTreeMap::new(),
        };
        for (key, row) in self.view.scan(&TABLE_ENTITY, b"") {
            if row.kind != kinds::TASK || row.place != self.cx.place {
                continue;
            }
            let task = Id::from_stored(&key).ok_or_else(incomplete)?;
            let loaded = self.checked_task(task, &row).ok_or_else(incomplete)?;
            self.record_brief(&mut table, &loaded)?;
            table.record(RowKey::new(TABLE_ENTITY, key), &row);
            table.edits += u64::from(loaded.meta.edits);
            table.histories.insert(task, History::default());
        }
        for kind in crate::declaration::TABLE_PARTS {
            self.record_parts(&mut table, &kind)?;
        }
        table.validate_sources()?;
        Ok(table)
    }

    fn record_brief(&self, table: &mut Table, task: &Loaded) -> Result<(), Refusal> {
        // Memory's document table holds both legacy edits and text operations.
        // Include the actual rows, even if an edit leaves the displayed text unchanged.
        const DOCUMENT: Name = Name::new("memory.document");
        // The text-only read silently omits unplaced edits and those waiting for a cause.
        let head = DocumentId::head(EntityId(task.id));
        let document = self
            .core
            .memory()
            .read_at(self.view, head, None)
            .ok_or_else(incomplete)?;
        if !document.waiting.is_empty() || !document.skipped.is_empty() {
            return Err(incomplete());
        }
        let briefs = crate::revisions::read(&document.text);
        let whole: String = briefs
            .iter()
            .zip(1..)
            .map(|(brief, n)| crate::revisions::block(n, brief))
            .collect();
        if briefs.len() != task.meta.revision as usize || whole != document.text {
            return Err(incomplete());
        }
        for (key, row) in self.view.scan(&DOCUMENT, &task.id.to_stored()) {
            if task.meta.revision == 0 || row.place != task.place || row.body.is_empty() {
                return Err(incomplete());
            }
            table.record(RowKey::new(DOCUMENT, key), &row);
        }
        Ok(())
    }

    /// `checked_task` has decoded the native parts by prefix. Scan the tables
    /// without a page ceiling to reject orphaned rows and stray settlement keys.
    fn record_parts(&self, table: &mut Table, kind: &Name) -> Result<(), Refusal> {
        for (key, row) in self.view.scan(kind, b"") {
            if row.place != self.cx.place {
                continue;
            }
            let task = task_of_part_key(&key).ok_or_else(incomplete)?;
            let history = table.histories.get_mut(&task).ok_or_else(incomplete)?;
            let key = RowKey::new(kind.clone(), key);
            if row.kind != *kind || (*kind == kinds::SETTLEMENT && key != settlement_key(task)) {
                return Err(incomplete());
            }
            if *kind == kinds::ENTRY {
                history.read(task, &key, &row)?;
            }
            table.record(key, &row);
        }
        Ok(())
    }

    pub(super) fn table_list(&self, raw: &[u8]) -> Result<Answer, Refusal> {
        let (args, cut, stamp_only, newest_first) = list_request(raw)?;
        if !cut && !stamp_only {
            return self.list(args, newest_first);
        }
        if args.asked.is_some()
            || args.origin.is_some()
            || args.role.is_some()
            || args.live_only
            || args.ready_only
        {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "a cut is for the unfiltered table",
            ));
        }
        let cut = self.local_table()?.cut();
        if stamp_only {
            let stamp = ListSeen {
                cut: Some(cut),
                ..ListSeen::default()
            };
            return done(&stamp, Batch::new());
        }
        // The ordinary page byte for byte, read in the same view, then the cut.
        let mut answer = self.list(args, newest_first)?;
        answer
            .output
            .extend(postcard::to_allocvec(&Some(cut)).expect("plain data"));
        Ok(answer)
    }

    pub(super) fn table_tries(&self, raw: &[u8]) -> Result<Answer, Refusal> {
        let (args, mut rest) =
            postcard::take_from_bytes::<TaskRef>(raw).map_err(|_| bad_input())?;
        let page: Option<EntryPage> = optional(&mut rest)?;
        if !rest.is_empty() {
            return Err(bad_input());
        }
        self.tries(TriesArgs {
            task: args.task,
            page,
        })
    }

    pub(super) fn entry_page(
        &self,
        task: &Loaded,
        page: Option<EntryPage>,
    ) -> Result<(Vec<Entry>, Option<EntryCursor>), Refusal> {
        let mut history = History::default();
        let prefix = part_key(&kinds::ENTRY, task.id, b"");
        for (key, row) in self.view.scan(&kinds::ENTRY, &prefix.key) {
            if row.place != task.place {
                return Err(incomplete());
            }
            history.read(task.id, &RowKey::new(kinds::ENTRY, key), &row)?;
        }
        history.validate()?;
        history.page(page)
    }

    /// `tasks.steer` `Carry`: evidence only, at the task's exact place, against
    /// the cut the caller read. The native admission state (the pause and
    /// resume facts, the open-to-take mark, the tries) is part of that cut, so
    /// a carry is taken only under the admission it was read with; it writes no
    /// pause, resume, Accepted or holder, so a seed cannot make a paused row
    /// claimable. The task's state, admission and holder stay as its native
    /// rows make them.
    pub(super) fn carry(
        &self,
        id: Id,
        expected: TableCut,
        source: Id,
        events: Vec<Event>,
    ) -> Result<Answer, Refusal> {
        let task = self.load(id)?;
        if task.place != self.cx.place {
            return Err(refuse(words::NO_SUCH_TASK, "no task at this exact place"));
        }
        let table = self.local_table()?;
        if table.cut() != expected {
            return Err(refuse(
                words::MOVED_SINCE_READ,
                "the table changed; read the cut again",
            ));
        }
        let batch = self.append_entries(&table, &task, source, &events, Batch::new())?;
        done(
            &Steered {
                task: id,
                state: task.state,
                ordered: Vec::new(),
            },
            batch,
        )
    }

    /// The same-batch entry builder: the entries a segment adds to `task`, joined
    /// to the caller's `batch` with a guard of every row of the table as `table`
    /// read it, so the batch commits only on that cut. A segment the stored
    /// entries already hold adds nothing. No receipt, fact, state, holder or
    /// answer is written.
    pub(super) fn append_entries(
        &self,
        table: &Table,
        task: &Loaded,
        source: Id,
        events: &[Event],
        batch: Batch,
    ) -> Result<Batch, Refusal> {
        self.segment(events)?;
        if table
            .targets
            .get(&source)
            .is_some_and(|bound| *bound != task.id)
        {
            return Err(conflict());
        }
        let history = table.histories.get(&task.id).ok_or_else(incomplete)?;
        let (first_seq, extension) = history.extension(events, source)?;
        check_admission(task, extension)?;
        let mut batch = table.guard(batch);
        for event in extension {
            let row = EntryRow {
                task: task.id,
                source,
                first_seq,
                event: event.clone(),
            };
            let key = entry_key(task.id, event.seq);
            let draft = self.draft(&kinds::ENTRY, key.clone(), task.place, &row)?;
            batch = batch.expect(key, Expected::Absent).put(draft);
        }
        Ok(batch)
    }

    /// A carried segment: one to `ceilings::EVENTS` events numbered on by one,
    /// each within the ceilings of a line and a text.
    fn segment(&self, events: &[Event]) -> Result<(), Refusal> {
        let first = events.first().ok_or_else(conflict)?.seq;
        self.fits("a carried segment", events.len(), ceilings::EVENTS)?;
        for (event, step) in events.iter().zip(0u64..) {
            if first.checked_add(step) != Some(event.seq) {
                return Err(conflict());
            }
            self.fits(
                "the action of a carried event",
                event.action.len(),
                ceilings::LINE_BYTES,
            )?;
            self.fits(
                "the detail of a carried event",
                event.detail.len(),
                ceilings::TEXT_BYTES,
            )?;
        }
        Ok(())
    }
}
