//! Home opening-host durable intake journal and reconciliation for bound GPU job reports.
//!
//! Persists verified completed opening evidence to the host's protected data folder BEFORE
//! issuing the authenticated `gpu.report.intake` call as `Holder::machine(<home>)`, so a
//! crash in the window before the protected call replays cleanly on restart without a second
//! delivery, wake, launch, or charge.

use core_base::fingerprint::{Id, Purpose};
use core_gate::Gate;
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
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
use std::collections::BTreeMap;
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

pub(crate) fn journal_path(data_dir: &Path) -> PathBuf {
    data_dir.join(JOURNAL_FILE)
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

fn load_journal(path: &Path) -> Journal {
    let Ok(bytes) = fs::read(path) else {
        return Journal::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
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

/// Discovers newly completed kit openings, persists their intake decision durably BEFORE calling
/// `gpu.report.intake`, and replays any pending intake calls as `Holder::machine(<home>)`.
pub(crate) fn reconcile(gate: &mut Gate, now: Times, path: &Path) {
    let mut journal = load_journal(path);
    let mut dirty = false;

    // 1. Discover newly completed kit openings for unread reports not yet intaked.
    {
        let snapshot = gate.store_snapshot();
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
            let progress = snapshot
                .get(&progress_key(record.order, record.report))
                .and_then(|r| r.read_in_form::<StoredProgress>().ok());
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
            if let Some(existing) = journal.entries.get(&key_hex)
                && existing.lead == current_lead
            {
                continue;
            }
            let Some((opening, receipt)) = find_completed_opening(
                &snapshot,
                record.target.place,
                record.target.room,
                current_lead,
                record.report,
                row.stamp.when,
            ) else {
                continue;
            };
            journal.entries.insert(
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
            dirty = true;
        }
    }

    // Persist the intake decision BEFORE issuing the protected call so crash recovery replays it.
    if dirty && save_journal(path, &journal).is_err() {
        return;
    }

    // 2. Replay pending intake calls (including entries loaded from disk after restart).
    let mut updated = false;
    let keys: Vec<String> = journal
        .entries
        .iter()
        .filter(|(_, e)| e.intake_act.is_none())
        .map(|(k, _)| k.clone())
        .collect();
    for key_hex in keys {
        let Some(entry) = journal.entries.get(&key_hex).cloned() else {
            continue;
        };
        let snapshot = gate.store_snapshot();
        if let Some(progress) = progress_for(&snapshot, entry.order, entry.report) {
            if let Some(act) = progress.intake_act() {
                if let Some(slot) = journal.entries.get_mut(&key_hex) {
                    slot.intake_act = Some(act);
                    updated = true;
                }
                continue;
            }
            if should_prune_superseded(&progress, entry.lead) {
                journal.entries.remove(&key_hex);
                updated = true;
                continue;
            }
        }
        let req = ReportIntake {
            report: entry.report,
            lead: entry.lead,
            opening: entry.opening,
            receipt: entry.receipt,
        };
        let Ok(args) = postcard::to_allocvec(&req) else {
            continue;
        };
        let call_id = CallId::of(&[
            b"home.report.intake",
            entry.report.as_bytes(),
            entry.lead.as_bytes(),
            entry.opening.as_bytes(),
        ]);
        let Some(presented) = gate.present_machine_key(call_id, now) else {
            continue;
        };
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
                place: entry.place,
            },
            now,
        ) {
            CallAnswer::Done { output, .. } => {
                if let Ok(act) = postcard::from_bytes::<Id>(&output)
                    && let Some(slot) = journal.entries.get_mut(&key_hex)
                {
                    slot.intake_act = Some(act);
                    updated = true;
                }
            }
            CallAnswer::Refused { .. } | CallAnswer::Held { .. } => {}
        }
    }
    if updated {
        let _ = save_journal(path, &journal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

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
