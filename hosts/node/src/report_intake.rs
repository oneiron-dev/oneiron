//! Home opening-host durable intake journal and reconciliation for bound GPU job reports.
//!
//! Persists verified completed opening evidence to the host's protected data folder BEFORE
//! issuing the authenticated `gpu.report.intake` call as `Holder::machine(<home>)`, so a
//! crash in the window before the protected call replays cleanly on restart without a second
//! delivery, wake, launch, or charge.

use core_base::fingerprint::{Id, Purpose};
use core_gate::Gate;
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Times};
use core_pack_api::ActInput;
use core_rows::conversation::{
    ConversationId, MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
};
use core_rows::form;
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use pack_gpu_jobs::forms::{ReportIntake, ResultRecord};
use pack_gpu_jobs::{kinds as gpu_kinds, verbs as gpu_verbs};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

const UNREAD_PREFIX: &str = "the end of this turn is not kept: ";
const JOURNAL_FILE: &str = "report-intake.json";

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireTalkEnd {
    Complete,
    Incomplete,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireTurnMark {
    JobEnd,
    Carried,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireOnceScope {
    Author,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireOnceFor {
    turn: Id,
    scope: WireOnceScope,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireAskHow {
    GoOn,
    MakeAgain,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireAskAgain {
    turn: Id,
    how: WireAskHow,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireQuoteArgs {
    message: Id,
    start: u32,
    end: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WireTurnKept {
    room: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addressed_to: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    once_for: Option<WireOnceFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regenerates: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asks_again: Option<WireAskAgain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_session: Option<Id>,
    end: WireTalkEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<WireTurnMark>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    thread_participants: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WireMessageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quote: Option<WireQuoteArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<WireTalkEnd>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    host_ended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredHandover {
    from: Id,
    to: Id,
    revision: Id,
    act: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredIntake {
    act: Id,
    lead: Id,
    opening: Id,
    receipt: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredAck {
    act: Id,
    lead: Id,
    at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum StoredStage {
    Unread,
    Received(StoredIntake),
    Acked {
        intake: StoredIntake,
        ack: StoredAck,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredProgress {
    successor: Option<StoredHandover>,
    stage: StoredStage,
}

impl StoredProgress {
    fn intake_act(&self) -> Option<Id> {
        match &self.stage {
            StoredStage::Unread => None,
            StoredStage::Received(i) | StoredStage::Acked { intake: i, .. } => Some(i.act),
        }
    }

    fn effective_lead(&self, original: Id) -> Id {
        self.successor.as_ref().map_or(original, |h| h.to)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PendingIntake {
    report: Id,
    order: Id,
    place: Place,
    lead: Id,
    opening: Id,
    receipt: Id,
    intake_act: Option<Id>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Journal {
    entries: BTreeMap<String, PendingIntake>,
}

fn gpu_part(kind: core_base::register::Name, order: Id, rest: &[u8]) -> RowKey {
    let mut key = order.to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(rest);
    RowKey::new(kind, key)
}

fn progress_key(order: Id, report: Id) -> RowKey {
    gpu_part(gpu_kinds::REPORT_PROGRESS, order, &report.to_stored())
}

fn unread_key(order: Id) -> RowKey {
    gpu_part(gpu_kinds::RESULT_UNREAD, order, &[])
}

fn progress_for(view: &dyn View, order: Id, report: Id) -> Option<StoredProgress> {
    let row = view.get(&progress_key(order, report))?;
    row.read_in_form::<StoredProgress>().ok()
}

pub(crate) fn intake_act_for(view: &dyn View, order: Id, report: Id) -> Option<Id> {
    progress_for(view, order, report).and_then(|p| p.intake_act())
}

fn should_prune_superseded(progress: &StoredProgress, entry_lead: Id) -> bool {
    progress.intake_act().is_none()
        && progress.successor.is_some()
        && progress.effective_lead(entry_lead) != entry_lead
}

fn save_journal(path: &Path, journal: &Journal) -> std::io::Result<()> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    let tmp = dir.join(format!(".report-intake.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let bytes = serde_json::to_vec(journal)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)?;
    File::open(dir)?.sync_all()
}

/// Verifies that the opening header line (`order == 0`, line 0) written by `oneiron hook start`
/// explicitly names `report <report-hex>` inside its `(...)` recalled list.
fn opening_header_names_report(text: &str, report: Id) -> bool {
    let first = text.lines().next().unwrap_or("");
    let Some(rest) = first
        .strip_prefix(crate::hook::OPENED)
        .and_then(|s| s.strip_prefix(": "))
    else {
        return false;
    };
    let Some((_, inside)) = rest.split_once(" lines (") else {
        return false;
    };
    let Some(recalled) = inside.strip_suffix(')') else {
        return false;
    };
    let needle = format!("report {}", report.to_hex());
    recalled.split(", ").any(|item| item == needle)
}

/// Searches the durable vault snapshot for the earliest durably completed kit opening turn
/// in `(place, room)` authored by `lead` at or after `published_at` whose opening header
/// presented `report`. Returns `(opening_turn_id, completing_receipt_id)`.
fn find_completed_opening(
    view: &dyn View,
    place: Place,
    room: Id,
    lead: Id,
    report: Id,
    published_at: Moment,
) -> Option<(Id, Id)> {
    let conversation = ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ));
    let conv_prefix = conversation.0.to_stored().to_vec();
    let mut best: Option<(Moment, Id, Id)> = None;
    for (raw_key, turn_row) in view.scan(&TABLE_TURN, &conv_prefix) {
        if turn_row.place != place || turn_row.stamp.when < published_at {
            continue;
        }
        let Some(turn_id) = raw_key
            .len()
            .checked_sub(33)
            .and_then(|at| Id::from_stored(&raw_key[at..]))
        else {
            continue;
        };
        let Ok(turn_body) = form::decode::<TurnBody>(&turn_row.body) else {
            continue;
        };
        let Ok(turn_kept) = form::decode::<WireTurnKept>(&turn_body.kept) else {
            continue;
        };
        if turn_body.conversation != conversation
            || turn_body.author != lead
            || turn_kept.room != room
        {
            continue;
        }
        if turn_body.text.starts_with(UNREAD_PREFIX) {
            continue;
        }
        let msg_prefix = [conversation.0.to_stored(), turn_id.to_stored()].concat();
        let mut saw_report = opening_header_names_report(&turn_body.text, report);
        let mut unkept = false;
        let mut latest_msg: Option<(u32, Moment, Id, WireMessageKept)> = None;
        for (_, msg_row) in view.scan(&TABLE_MESSAGE, &msg_prefix) {
            if msg_row.place != place {
                continue;
            }
            let Ok(msg_body) = form::decode::<MessageBody>(&msg_row.body) else {
                continue;
            };
            if msg_body.conversation != conversation || msg_body.turn != TurnId(turn_id) {
                continue;
            }
            if msg_body.text.starts_with(UNREAD_PREFIX) {
                unkept = true;
                break;
            }
            if msg_body.order == 0 && opening_header_names_report(&msg_body.text, report) {
                saw_report = true;
            }
            let Ok(msg_kept) = form::decode::<WireMessageKept>(&msg_body.kept) else {
                continue;
            };
            if latest_msg
                .as_ref()
                .is_none_or(|(ord, _, _, _)| msg_body.order >= *ord)
            {
                latest_msg = Some((
                    msg_body.order,
                    msg_row.stamp.when,
                    msg_row.stamp.basis,
                    msg_kept,
                ));
            }
        }
        if unkept || !saw_report {
            continue;
        }
        let (completed_at, receipt_id) = match latest_msg {
            Some((_, completed_at, receipt_id, kept)) => {
                if kept.end != Some(WireTalkEnd::Complete) {
                    continue;
                }
                (completed_at, receipt_id)
            }
            None => {
                if turn_kept.end != WireTalkEnd::Complete {
                    continue;
                }
                (turn_row.stamp.when, turn_row.stamp.basis)
            }
        };
        if completed_at < published_at {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(when, id, _)| (turn_row.stamp.when, turn_id) < (*when, *id))
        {
            best = Some((turn_row.stamp.when, turn_id, receipt_id));
        }
    }
    best.map(|(_, opening, receipt)| (opening, receipt))
}

/// The host holds the keys directory lock for the lifetime of this journal. Only
/// its pending entries need another look between commits.
pub(super) struct State {
    path: PathBuf,
    journal: Journal,
    pending: BTreeSet<String>,
    last_discovery_seq: Option<u64>,
    dirty: bool,
}

impl State {
    pub(super) fn load(keys: &Path) -> Option<Self> {
        let path = keys.join(JOURNAL_FILE);
        #[cfg(test)]
        tests::READS.set(tests::READS.get() + 1);
        let journal = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Journal::default(),
            // Don't cache an empty journal on a transient read failure.
            Err(_) => return None,
        };
        let pending = journal
            .entries
            .iter()
            .filter(|(_, entry)| entry.intake_act.is_none())
            .map(|(key, _)| key.clone())
            .collect();
        Some(Self {
            path,
            journal,
            pending,
            last_discovery_seq: None,
            dirty: false,
        })
    }

    pub(super) fn reconcile(&mut self, gate: &mut Gate, clock: &dyn Clock) {
        let seq = gate.seq();
        if self.last_discovery_seq != Some(seq) {
            self.discover_openings(&gate.store_snapshot());
            // A retry can itself commit. Remember only the snapshot we scanned.
            self.last_discovery_seq = Some(seq);
        }

        // Persist the evidence BEFORE any protected call, even after a failed write.
        if self.flush().is_err() || self.pending.is_empty() {
            return;
        }
        // A key or a new moment can unblock a pending intake without a commit.
        self.retry_pending(gate, clock.now());
        let _ = self.flush();
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.dirty {
            save_journal(&self.path, &self.journal)?;
            self.dirty = false;
        }
        Ok(())
    }

    fn discover_openings(&mut self, snapshot: &dyn View) {
        #[cfg(test)]
        tests::SCANS.set(tests::SCANS.get() + 1);
        for (_, row) in snapshot.scan(&gpu_kinds::RESULT, &[]) {
            let Ok(record) = row.read_in_form::<ResultRecord>() else {
                continue;
            };
            let unread = snapshot
                .get(&unread_key(record.order))
                .and_then(|r| r.read_in_form::<bool>().ok())
                .unwrap_or(true);
            if !unread {
                continue;
            }
            let progress = progress_for(snapshot, record.order, record.report);
            if progress
                .as_ref()
                .and_then(StoredProgress::intake_act)
                .is_some()
            {
                continue;
            }
            let current_lead = progress
                .as_ref()
                .map_or(record.target.lead, |p| p.effective_lead(record.target.lead));
            let key_hex = record.report.to_hex();
            if let Some(existing) = self.journal.entries.get(&key_hex)
                && existing.lead == current_lead
            {
                continue;
            }
            let Some((opening, receipt)) = find_completed_opening(
                snapshot,
                record.target.place,
                record.target.room,
                current_lead,
                record.report,
                row.stamp.when,
            ) else {
                continue;
            };
            self.pending.insert(key_hex.clone());
            self.journal.entries.insert(
                key_hex,
                PendingIntake {
                    report: record.report,
                    order: record.order,
                    place: record.target.place,
                    lead: current_lead,
                    opening,
                    receipt,
                    intake_act: None,
                },
            );
            self.dirty = true;
        }
    }

    fn retry_pending(&mut self, gate: &mut Gate, now: Times) {
        self.pending.retain(|key| {
            let entry = self.journal.entries.get_mut(key).expect("pending intake");
            let progress = progress_for(&gate.store_snapshot(), entry.order, entry.report);
            if progress
                .as_ref()
                .is_some_and(|p| should_prune_superseded(p, entry.lead))
            {
                self.journal.entries.remove(key);
            } else {
                let Some(act) = progress
                    .and_then(|p| p.intake_act())
                    .or_else(|| entry.submit(gate, now))
                else {
                    return true;
                };
                entry.intake_act = Some(act);
            }
            self.dirty = true;
            false
        });
    }
}

impl PendingIntake {
    fn submit(&self, gate: &mut Gate, now: Times) -> Option<Id> {
        let req = ReportIntake {
            report: self.report,
            lead: self.lead,
            opening: self.opening,
            receipt: self.receipt,
        };
        let args = postcard::to_allocvec(&req).ok()?;
        let call_id = CallId::of(&[
            b"home.report.intake",
            self.report.as_bytes(),
            self.lead.as_bytes(),
            self.opening.as_bytes(),
        ]);
        let presented = gate.present_machine_key(call_id, now);
        #[cfg(test)]
        let presented = presented.filter(|_| !tests::WITHHOLD_KEY.get());
        let presented = presented?;
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        match gate.call(
            CallReq {
                call: call_id,
                verb: gpu_verbs::REPORT_INTAKE,
                input,
                presented,
                for_whom: None,
                place: self.place,
            },
            now,
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).ok(),
            CallAnswer::Refused { .. } | CallAnswer::Held { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::cell::Cell;

    thread_local! {
        pub(super) static READS: Cell<usize> = const { Cell::new(0) };
        pub(super) static SCANS: Cell<usize> = const { Cell::new(0) };
        pub(super) static WITHHOLD_KEY: Cell<bool> = const { Cell::new(false) };
    }

    #[test]
    fn idle_ticks_skip_discovery_fs_reads_while_held_intake_still_clears_without_commits() {
        use core_pack_api::Answer;
        use core_rows::store::{Batch, Draft, Expected};
        use pack_gpu_jobs::forms::{Finish, OrderState, ReturnPath};
        use pack_talk::forms::{End, PartArgs, PostArgs, Posted, TurnPlacing};
        use proofs_host::{Build, Reach, Steered, Steps, Vault, decode, done, openings};

        let steps = Steps::default();
        let gpu = Steered::new(pack_gpu_jobs::body(), steps.clone());
        let build = Build::default()
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(pack_gpu_jobs::declaration(), gpu);
        let mut vault = Vault::open(build);
        vault.install(&pack_talk::declaration());
        vault.install(&pack_gpu_jobs::declaration());
        vault.never_ask_for_reversible_work();
        let machine = vault.this_machine();
        vault.give(machine, None, &[gpu_verbs::REPORT_INTAKE], Reach::Vault);
        let place = Place::whole_world(tid(1));
        let room = vault.make_room(place, &[]);
        let lead = vault.owner_person().0;
        vault.ticks(8);
        vault.close();

        // Reopen the laboratory vault with the instrumented host of this unit test.
        let lab = vault.machine.opening();
        let path = lab.keys.join(JOURNAL_FILE);
        let journal = || -> Journal { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
        let mut host = crate::Host::open(crate::Opening {
            compiled: vault.build.compiled,
            bodies: vault.build.bodies,
            clock: lab.clock,
            ..crate::Opening::on_this_machine(lab.data, lab.keys)
        })
        .unwrap();
        let tick = |host: &mut crate::Host| host.tick(Default::default());
        tick(&mut host);
        assert_eq!((READS.get(), SCANS.get()), (1, 1));
        let idle = host.gate.seq();
        for _ in 0..5 {
            tick(&mut host);
            assert_eq!(host.gate.seq(), idle);
        }
        assert_eq!((READS.get(), SCANS.get()), (1, 1));

        // Stand in for the GPU work, not the host: publish through the Gate, post a
        // completed opening and require a machine-authenticated intake commit.
        let mut head = None;
        for (order, report, held) in [(tid(2), tid(3), false), (tid(4), tid(5), true)] {
            let record = ResultRecord {
                handle: tid(6),
                order,
                target: ReturnPath {
                    place,
                    lead,
                    carrier: tid(7),
                    room,
                    request: tid(8),
                    task: tid(9),
                    dispatch: tid(10),
                    attempt: None,
                    grant: tid(11),
                },
                state: OrderState::Done,
                verdict: "pass".into(),
                costs: vec![],
                outputs: vec![],
                report,
            };
            let finish = Finish {
                order,
                last: None,
                verdict: record.verdict.clone(),
            };
            steps.next(gpu_verbs::RESULT_FINISH, move |_| {
                let key = gpu_part(gpu_kinds::RESULT, order, &[]);
                let row = Draft::in_form(key.clone(), gpu_kinds::RESULT, place, &record).unwrap();
                Ok(Answer {
                    batch: Batch::new().expect(key, Expected::Absent).put(row),
                    output: postcard::to_allocvec(&record).unwrap(),
                    ..Answer::default()
                })
            });
            let before = host.gate.seq();
            let publish = host.call_with_this_machines_key(
                CallId::of(&[order.as_bytes()]),
                gpu_verbs::RESULT_FINISH,
                openings::plain(&finish).encode(),
                place,
            );
            done(publish.unwrap(), &gpu_verbs::RESULT_FINISH);
            assert!(host.gate.seq() > before);

            let post = PostArgs {
                placing: TurnPlacing {
                    room,
                    thread: None,
                    head,
                    answers: None,
                    addressed: vec![],
                    once_for: None,
                    continues: None,
                    regenerates: None,
                    started_session: None,
                },
                parts: vec![PartArgs {
                    text: format!(
                        "{}: 1 lines (report {})",
                        crate::hook::OPENED,
                        report.to_hex()
                    ),
                    quote: None,
                }],
                end: End::Complete,
                level: None,
            };
            let post_call = host.call_with_this_machines_key(
                CallId::of(&[report.as_bytes()]),
                pack_talk::verbs::TURN_POST,
                openings::at(place, &post).encode(),
                place,
            );
            let (output, receipt) = done(post_call.unwrap(), &pack_talk::verbs::TURN_POST);
            let posted: Posted = decode(&output);
            head = posted.head;
            steps.next(gpu_verbs::REPORT_INTAKE, move |call| {
                assert_eq!(call.cx.actor, machine);
                let act = call.cx.act;
                let progress = StoredProgress {
                    successor: None,
                    stage: StoredStage::Received(StoredIntake {
                        act,
                        lead,
                        opening: posted.turn,
                        receipt: receipt.id.0,
                    }),
                };
                let key = progress_key(order, report);
                let row = Draft::in_form(key.clone(), gpu_kinds::REPORT_PROGRESS, place, &progress)
                    .unwrap();
                Ok(Answer {
                    batch: Batch::new().expect(key, Expected::Absent).put(row),
                    output: postcard::to_allocvec(&act).unwrap(),
                    ..Answer::default()
                })
            });

            WITHHOLD_KEY.set(held);
            let scans = SCANS.get();
            tick(&mut host);
            assert_eq!(SCANS.get(), scans + 1);
            let key = report.to_hex();
            if held {
                // Let the Gate finish bookkeeping for the post, then hold the
                // machine proof back for a whole tick with no commits.
                tick(&mut host);
                let seq = host.gate.seq();
                let scans = SCANS.get();
                tick(&mut host);
                assert_eq!(host.gate.seq(), seq);
                assert_eq!(journal().entries[&key].intake_act, None);
                WITHHOLD_KEY.set(false);
                tick(&mut host);
                assert_eq!(SCANS.get(), scans);
            }
            let act = intake_act_for(&host.gate.store_snapshot(), order, report).unwrap();
            assert_eq!(journal().entries[&key].intake_act, Some(act));
            assert_eq!(READS.get(), 1);
        }
    }

    fn tid(seed: u64) -> Id {
        Id::of(Purpose::new("test.report_intake"), &[&seed.to_be_bytes()])
    }

    proptest! {
        #[test]
        fn superseded_prune_matches_handover_without_intake(
            entry_seed in 1u64..8,
            from_seed in 1u64..8,
            to_seed in 1u64..8,
            has_successor in any::<bool>(),
            stage_kind in 0u8..3,
        ) {
            let entry_lead = tid(entry_seed);
            let successor = has_successor.then(|| StoredHandover {
                from: tid(from_seed),
                to: tid(to_seed),
                revision: tid(90),
                act: tid(91),
            });
            let intake = StoredIntake {
                act: tid(92),
                lead: tid(to_seed),
                opening: tid(93),
                receipt: tid(94),
            };
            let stage = match stage_kind {
                0 => StoredStage::Unread,
                1 => StoredStage::Received(intake),
                _ => StoredStage::Acked {
                    intake,
                    ack: StoredAck {
                        act: tid(95),
                        lead: tid(to_seed),
                        at: Moment(100),
                    },
                },
            };
            let progress = StoredProgress { successor, stage };
            let want_prune = stage_kind == 0 && has_successor && to_seed != entry_seed;
            prop_assert_eq!(should_prune_superseded(&progress, entry_lead), want_prune);
        }
    }
}
