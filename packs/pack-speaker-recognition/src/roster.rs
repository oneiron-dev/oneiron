// PORTED FROM crates/oneiron/src/voice_identity/vault.rs (the roster: carry_unheard_speakers, placements, the revision), voice_identity/recognition.rs (recheck_roster_evidence_in), conversation/voice_roster.rs and task_verb/ask_record/attendee_entry.rs @ fc850abbb26
//! The roster of a session: how each speaker was told, never a vector or a score. A partial run keeps the speakers
//! it did not hear; a run over the whole recording rules; the revision moves only when a placement moves.

use crate::forms::{Coverage, FirstEntry, RosterPutArgs, SegmentTold, ToldBy};
use crate::kinds;
use crate::matching::{MAX_INVITEES, session_key_holds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The most first entries one roster keeps over all its runs: a ceiling that keeps the process alive, no policy.
pub const MAX_ENTRIES_KEPT: usize = 100_000;

/// A speaker's first entry into a container, with the roster's revision it entered under (old fix 3634: a speaker
/// the owner names later joins that person from this revision).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryKept {
    pub entry: FirstEntry,
    pub revision: u64,
}

/// One segment as a roster keeps it: ids, a span and how its speaker was told. No label and no free text: a
/// roster is a row no erase of a person reaches yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentKept {
    pub segment_id: String,
    pub speaker_key: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub told: ToldBy,
}

/// The stored form of a `speaker.roster` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterRow {
    pub session: Id,
    pub space: Id,
    pub segments: Vec<SegmentKept>,
    pub entries: Vec<EntryKept>,
    pub revision: u64,
}

/// The key of a session's roster: the session's stored id, then `/roster`.
pub fn roster_key(session: &Id) -> RowKey {
    let mut key = session.to_stored().to_vec();
    key.extend_from_slice(b"/roster");
    RowKey::new(kinds::ROSTER, key)
}

/// Where each speaker sits, without spans: the revision moves only when this does.
fn placements(segments: &[SegmentKept]) -> BTreeSet<(&str, Vec<u8>)> {
    segments
        .iter()
        .map(|s| {
            let placed = match &s.told {
                ToldBy::Print { subject, .. } => [b"print/".as_slice(), &subject.to_stored()].concat(),
                ToldBy::Invitation { attendee } => [b"invite/".as_slice(), &attendee.to_stored()].concat(),
                ToldBy::Unknown { .. } => b"unknown".to_vec(),
            };
            (s.speaker_key.as_str(), placed)
        })
        .collect()
}

/// The roster a put leaves, and how many earlier segments left with the departed speakers. `told` is this run's
/// segments as the put itself told them. `current(subject, generation)` says whether a print an EARLIER segment
/// is told by is still the subject's print of that enrolment in this space for this purpose: one that is not
/// leaves the roster. A partial run carries the speakers it did not hear; a run over the whole recording keeps
/// only what it heard; a speaker named in `depart` is not carried (old fix 1522). An entry is kept once per
/// speaker and container, under the revision it entered with.
pub fn put(args: &RosterPutArgs, told: Vec<SegmentTold>, space: Id, prior: Option<&RosterRow>, current: impl Fn(&Id, &Id) -> bool) -> Result<(RosterRow, u32), &'static str> {
    if args.depart.len() > MAX_INVITEES || !args.depart.iter().all(|key| session_key_holds(key)) {
        return Err("a put departs at most 1,024 speakers, each by a speaker key that is non-empty, trimmed and at most 128 bytes");
    }
    let depart: BTreeSet<&str> = args.depart.iter().map(String::as_str).collect();
    let mut segments: Vec<SegmentKept> =
        told.into_iter().map(|s| SegmentKept { segment_id: s.segment_id, speaker_key: s.speaker_key, start_ms: s.start_ms, end_ms: s.end_ms, told: s.told }).collect();
    let earlier: &[SegmentKept] = prior.filter(|p| p.space == space).map_or(&[], |p| &p.segments);
    let departed = earlier.iter().filter(|s| depart.contains(s.speaker_key.as_str())).count();
    if args.coverage == Coverage::Partial {
        let heard: BTreeSet<&str> = args.segments.iter().map(|s| s.speaker_key.as_str()).collect();
        let ids: BTreeSet<&str> = args.segments.iter().map(|s| s.segment_id.as_str()).collect();
        let holds = |s: &SegmentKept| match &s.told {
            ToldBy::Print { subject, generation, .. } => current(subject, generation),
            _ => true,
        };
        let stays = |s: &&SegmentKept| !heard.contains(s.speaker_key.as_str()) && !depart.contains(s.speaker_key.as_str()) && !ids.contains(s.segment_id.as_str()) && holds(s);
        segments.extend(earlier.iter().filter(stays).cloned());
    }
    let revision = match prior {
        None => 1,
        Some(p) if placements(&p.segments) == placements(&segments) => p.revision,
        Some(p) => p.revision.checked_add(1).ok_or("the roster's revision is exhausted")?,
    };
    let mut entries: Vec<EntryKept> = prior.map(|p| p.entries.clone()).unwrap_or_default();
    let mut known: BTreeSet<(String, Id)> = entries.iter().map(|k| (k.entry.speaker_key.clone(), k.entry.container)).collect();
    for entry in &args.entries {
        if !session_key_holds(&entry.speaker_key) {
            return Err("an entry's speaker key must be non-empty, trimmed and at most 128 bytes");
        }
        if known.insert((entry.speaker_key.clone(), entry.container)) {
            entries.push(EntryKept { entry: entry.clone(), revision });
        }
    }
    if entries.len() > MAX_ENTRIES_KEPT {
        return Err("a roster keeps at most 100,000 first entries (MAX_ENTRIES_KEPT)");
    }
    Ok((RosterRow { session: args.session, space, segments, entries, revision }, u32::try_from(departed).unwrap_or(u32::MAX)))
}
