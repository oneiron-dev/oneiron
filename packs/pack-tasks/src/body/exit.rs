//! Non-holder handed-in exit pause (`tasks.pause_handed_in`) and wire-compatible `tasks.tries` view.

use super::expected::moved;
use super::rows::{entry_key, settlement_key, task_of_part_key};
use super::{Act, refuse};
use crate::facts::Fact;
use crate::forms::{PauseHandedInArgs, TaskRef, TriesSeen, TriesWire};
use crate::state::{ReportKind, TaskState};
use crate::table::{EntryRow, TableCut};
use crate::{kinds, purposes, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::document::DocumentId;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use std::collections::BTreeMap;

fn invalid() -> Refusal {
    refuse(words::INPUT_UNREADABLE, "invalid handed-in pause request")
}

impl Act<'_> {
    pub(super) fn pause_handed_in_request(&self, raw: &[u8]) -> Result<Answer, Refusal> {
        let (args, rest) =
            postcard::take_from_bytes::<PauseHandedInArgs>(raw).map_err(|_| invalid())?;
        if !rest.is_empty() {
            return Err(invalid());
        }
        self.pause_handed_in(args)
    }

    fn pause_handed_in(&self, args: PauseHandedInArgs) -> Result<Answer, Refusal> {
        self.validate_pause_labels(&args.reason, &args.head, &args.session, &args.session_id)?;
        if args.via != "honest-exit" {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "handed-in pause requires via=\"honest-exit\"",
            ));
        }
        if args.hand_in_seq == 0 {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "handed-in pause requires a positive hand-in ordinal",
            ));
        }
        let task = self.ordinary_task(args.task)?;
        if task.place != self.cx.place {
            return Err(refuse(words::NO_SUCH_TASK, "no task at this exact place"));
        }
        task.unpaused()?;
        if task.state.is_end() {
            return Err(refuse(words::NOT_IN_THAT_STATE, "the task has ended"));
        }
        self.in_state(
            &task,
            &verbs::PAUSE_HANDED_IN,
            &[TaskState::Taken, TaskState::Blocked],
        )?;
        let Some(holder) = task.standing.holder else {
            return Err(refuse(
                words::NOT_HOLDER,
                format!("nobody holds the task: it reads as {}", task.state.word()),
            ));
        };
        if self.me() == holder.by || self.cx.for_whom.id == holder.by {
            return Err(refuse(
                words::NOT_OWNER,
                "the try's holder may not execute tasks.pause_handed_in",
            ));
        }
        if args.attempt != holder.attempt {
            return Err(refuse(
                words::CLOSED_TRY,
                format!(
                    "the try named is not the try that stands (try {})",
                    holder.number
                ),
            ));
        }
        if !task.meta.open_to_take || !task.live_tries().eq([&holder]) {
            return Err(refuse(
                words::NOT_IN_THAT_STATE,
                "expected an open gate and one live try",
            ));
        }
        let cut = self.place_table_cut()?;
        let (proof, seq) = self
            .compare_with_cut(cut, args.expected, Some(args.task))?
            .ok_or_else(moved)?;
        if Some(args.attempt) != args.expected.attempt
            || proof.attempt != holder.attempt
            || proof.holder != holder.by
            || proof.head != args.head
            || args.hand_in_seq != seq
        {
            return Err(moved());
        }
        let state = task.after_release(holder.attempt)?;
        let back = self.report(
            &task,
            Some(holder.attempt),
            ReportKind::GivenBack,
            args.reason.clone(),
            Vec::new(),
        )?;
        let paused = Fact::PausedHandedIn {
            by: self.me(),
            holder: holder.by,
            attempt: holder.attempt,
            hand_in: proof.id,
            hand_in_seq: seq,
            reason: args.reason,
            head: args.head,
            session: args.session,
            session_id: args.session_id,
            via: args.via,
        };
        let batch = self
            .toggle_gate(&task, false)?
            .put(back)
            .put(self.fact(task.id, task.place, paused)?);
        self.moved(task.id, state, Some(holder.attempt), batch)
    }

    /// Computes the exact-place table cut `T` for an authorized caller with whole-place sight.
    /// Matches `body::table::Table::cut` byte-for-byte without weakening Owner-only `tasks.list`.
    fn place_table_cut(&self) -> Result<TableCut, Refusal> {
        const DOCUMENT: Name = Name::new("memory.document");
        let whole_place = self.cx.scope.sights.iter().any(|sight| {
            self.cx.place.is_inside(&sight.place)
                && sight.window == Window::ALWAYS
                && sight.floor >= level::RESTRICTED
        });
        if !whole_place {
            return Err(moved());
        }
        let mut versions: BTreeMap<RowKey, (Id, Id)> = BTreeMap::new();
        let mut edits = 0u64;
        let mut histories: BTreeMap<Id, Vec<(EntryRow, Id)>> = BTreeMap::new();
        for (key, row) in self.view.scan(&TABLE_ENTITY, b"") {
            if row.kind != kinds::TASK || row.place != self.cx.place {
                continue;
            }
            let task = Id::from_stored(&key).ok_or_else(moved)?;
            let loaded = self.checked_task(task, &row).ok_or_else(moved)?;
            let head = DocumentId::head(EntityId(loaded.id));
            let document = self
                .core
                .memory()
                .read_at(self.view, head, None)
                .ok_or_else(moved)?;
            if !document.waiting.is_empty() || !document.skipped.is_empty() {
                return Err(moved());
            }
            let briefs = crate::revisions::read(&document.text);
            let whole: String = briefs
                .iter()
                .zip(1..)
                .map(|(brief, n)| crate::revisions::block(n, brief))
                .collect();
            if briefs.len() != loaded.meta.revision as usize || whole != document.text {
                return Err(moved());
            }
            for (dkey, drow) in self.view.scan(&DOCUMENT, &loaded.id.to_stored()) {
                if loaded.meta.revision == 0 || drow.place != loaded.place || drow.body.is_empty() {
                    return Err(moved());
                }
                versions.insert(
                    RowKey::new(DOCUMENT, dkey),
                    (drow.version(), drow.stamp.basis),
                );
            }
            versions.insert(
                RowKey::new(TABLE_ENTITY, key),
                (row.version(), row.stamp.basis),
            );
            edits += u64::from(loaded.meta.edits);
            histories.insert(task, Vec::new());
        }
        for kind in crate::declaration::TABLE_PARTS {
            for (key, row) in self.view.scan(&kind, b"") {
                if row.place != self.cx.place {
                    continue;
                }
                let task = task_of_part_key(&key).ok_or_else(moved)?;
                let history = histories.get_mut(&task).ok_or_else(moved)?;
                let rkey = RowKey::new(kind.clone(), key);
                if row.kind != kind || (kind == kinds::SETTLEMENT && rkey != settlement_key(task)) {
                    return Err(moved());
                }
                if kind == kinds::ENTRY {
                    let entry = row.read_in_form::<EntryRow>().map_err(|_| moved())?;
                    if row.kind != kinds::ENTRY
                        || entry.task != task
                        || rkey != entry_key(task, entry.event.seq)
                    {
                        return Err(moved());
                    }
                    history.push((entry, row.stamp.basis));
                }
                versions.insert(rkey, (row.version(), row.stamp.basis));
            }
        }
        let mut targets: BTreeMap<Id, Id> = BTreeMap::new();
        for (&task, history) in &mut histories {
            history.sort_by_key(|(row, act)| (row.event.seq, *act));
            if let Some((first, _)) = history.first() {
                let base = first.event.seq;
                let source = first.source;
                for (offset, (row, _)) in (0u64..).zip(history.iter()) {
                    if row.first_seq != base
                        || base.checked_add(offset) != Some(row.event.seq)
                        || row.source != source
                    {
                        return Err(moved());
                    }
                }
                if targets.insert(source, task).is_some() {
                    return Err(moved());
                }
            }
        }
        let canonical = postcard::to_allocvec(&(self.cx.place, &versions)).expect("plain data");
        Ok(TableCut {
            stamp: Id::of(purposes::ROW, &[b"tasks.table.cut", &canonical]),
            revision: versions.len() as u64 + edits,
            through: histories
                .values()
                .filter_map(|history| history.last())
                .map(|(row, _)| row.event.seq)
                .max()
                .unwrap_or(0),
        })
    }

    /// Preserves exact `TriesSeen` wire bytes when no handed-in pauses exist, and appends
    /// `handed_in_pauses` compatibly when present.
    pub(super) fn exit_tries(&self, raw: &[u8]) -> Result<Answer, Refusal> {
        let mut answer = self.table_tries(raw)?;
        let (args, _) = postcard::take_from_bytes::<TaskRef>(raw).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the arguments of tasks.tries do not read as its input form",
            )
        })?;
        let task = self.load(args.task)?;
        if task.pauses.handed_in.is_empty() {
            return Ok(answer);
        }
        let base: TriesSeen = postcard::from_bytes(&answer.output).map_err(|_| {
            refuse(
                words::ROW_UNREADABLE,
                "tasks.tries output did not read cleanly",
            )
        })?;
        let wire = TriesWire::with_handed_in(base, task.pauses.handed_in);
        answer.output = postcard::to_allocvec(&wire).expect("an output form encodes: plain data");
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use crate::facts::Fact;
    use crate::forms::{HandedInPauseSeen, TriesSeen, TriesWire};
    use crate::state::TaskState;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Moment;

    fn sample_id(label: &[u8]) -> Id {
        Id::of(Purpose::new("tasks.test.exit"), &[label])
    }

    #[test]
    fn fact_wire_tags_preserved_and_new_variant_appended() {
        let paused = Fact::Paused {
            by: sample_id(b"holder"),
            attempt: sample_id(b"attempt"),
            reason: "hold".into(),
            head: "a".repeat(40),
            session: "s".into(),
            session_id: "sid".into(),
            via: "kit/pause".into(),
        };
        let resumed = Fact::Resumed {
            by: sample_id(b"operator"),
            pause: sample_id(b"pause"),
        };
        let handed_in = Fact::PausedHandedIn {
            by: sample_id(b"adapter"),
            holder: sample_id(b"holder"),
            attempt: sample_id(b"attempt"),
            hand_in: sample_id(b"proof"),
            hand_in_seq: 2,
            reason: "honest exit".into(),
            head: "b".repeat(40),
            session: "lane".into(),
            session_id: "sid-2".into(),
            via: "honest-exit".into(),
        };
        let p_bytes = postcard::to_allocvec(&paused).unwrap();
        let r_bytes = postcard::to_allocvec(&resumed).unwrap();
        let h_bytes = postcard::to_allocvec(&handed_in).unwrap();
        assert_eq!(p_bytes[0], 11);
        assert_eq!(r_bytes[0], 12);
        assert_eq!(h_bytes[0], 13);
        assert_eq!(
            postcard::take_from_bytes::<Fact>(&p_bytes).unwrap(),
            (paused, &[][..])
        );
        assert_eq!(
            postcard::take_from_bytes::<Fact>(&r_bytes).unwrap(),
            (resumed, &[][..])
        );
        assert_eq!(
            postcard::take_from_bytes::<Fact>(&h_bytes).unwrap(),
            (handed_in, &[][..])
        );
    }

    #[test]
    fn tries_wire_preserves_legacy_bytes_without_handed_in_pauses() {
        let base = TriesSeen {
            task: sample_id(b"task"),
            state: TaskState::Open,
            tries: Vec::new(),
            made_by: Some(sample_id(b"owner")),
            made_at: Some(Moment(10)),
            results: Vec::new(),
            declined: Vec::new(),
            dispositions: Vec::new(),
            pauses: Vec::new(),
            prior_check: None,
            entries: Vec::new(),
            next: None,
        };
        let base_bytes = postcard::to_allocvec(&base).unwrap();
        let empty_wire = TriesWire::with_handed_in(base.clone(), Vec::new());
        let wire_bytes = postcard::to_allocvec(&empty_wire).unwrap();
        assert_eq!(wire_bytes, base_bytes);
        assert_eq!(
            postcard::take_from_bytes::<TriesSeen>(&wire_bytes).unwrap(),
            (base.clone(), &[][..])
        );

        let record = HandedInPauseSeen {
            id: sample_id(b"pause-id"),
            task: base.task,
            by: sample_id(b"adapter"),
            holder: sample_id(b"holder"),
            attempt: sample_id(b"attempt"),
            hand_in: sample_id(b"proof"),
            hand_in_seq: 3,
            at: Moment(42),
            reason: "honest pause".into(),
            head: "c".repeat(40),
            session: "runner".into(),
            session_id: "run-3".into(),
            via: "honest-exit".into(),
        };
        let with_exit = TriesWire::with_handed_in(base.clone(), vec![record.clone()]);
        let exit_bytes = postcard::to_allocvec(&with_exit).unwrap();
        let decoded_wire: TriesWire = postcard::from_bytes(&exit_bytes).unwrap();
        assert_eq!(decoded_wire.handed_in_pauses, vec![record]);
        let decoded_base: TriesSeen = postcard::from_bytes(&exit_bytes).unwrap();
        assert_eq!(decoded_base, base);
    }
}
