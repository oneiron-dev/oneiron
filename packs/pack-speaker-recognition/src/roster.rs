// PORTED FROM crates/oneiron/src/voice_identity/vault.rs (the roster: carry_unheard_speakers, placements, the revision), voice_identity/recognition.rs (recheck_roster_evidence_in), conversation/voice_roster.rs and task_verb/ask_record/attendee_entry.rs @ fc850abbb26
//! The roster of a session: how each speaker was told, never a vector or a score. A partial run keeps the speakers
//! it did not hear; a run over the whole recording rules; the revision moves only when a placement moves.

use crate::forms::{Coverage, FirstEntry, RosterPutArgs, SegmentTold, ToldBy};
use crate::kinds;
use crate::matching::session_key_holds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A speaker's first entry into a container, with the roster's revision it entered under (old fix 3634: a speaker
/// the owner names later joins that person from this revision).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryKept {
    pub entry: FirstEntry,
    pub revision: u64,
}

/// The stored form of a `speaker.roster` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterRow {
    pub session: Id,
    pub space: Id,
    pub segments: Vec<SegmentTold>,
    pub entries: Vec<EntryKept>,
    pub revision: u64,
}

/// The key of a session's roster: the session's stored id, then `/roster`.
pub fn roster_key(session: &Id) -> RowKey {
    let mut key = session.to_stored().to_vec();
    key.extend_from_slice(b"/roster");
    RowKey::new(kinds::TABLE_ROSTER, key)
}

/// The segments hold together: distinct ids, `start_ms < end_ms`, well-formed speaker keys.
pub fn segments_hold(segments: &[SegmentTold]) -> Result<(), &'static str> {
    if segments.len() > crate::matching::MAX_SEGMENTS {
        return Err("more segments than one roster takes");
    }
    let mut seen = BTreeSet::new();
    for s in segments {
        if s.segment_id.trim().is_empty() || s.segment_id.len().max(s.label.len()) > crate::matching::MAX_SESSION_KEY_BYTES || !seen.insert(s.segment_id.as_str()) {
            return Err("segment ids must be present and distinct");
        }
        if s.start_ms >= s.end_ms {
            return Err("a segment needs start_ms < end_ms");
        }
        if !session_key_holds(&s.speaker_key) {
            return Err("a speaker key must be non-empty, trimmed and at most 128 bytes");
        }
    }
    Ok(())
}

/// Where each speaker sits, without spans or labels: the revision moves only when this does.
fn placements(segments: &[SegmentTold]) -> BTreeSet<(String, Vec<u8>)> {
    segments
        .iter()
        .map(|s| {
            let placed = match &s.told {
                ToldBy::Print { subject, .. } => [b"print/".as_slice(), &subject.to_stored()].concat(),
                ToldBy::Invitation { attendee } => [b"invite/".as_slice(), &attendee.to_stored()].concat(),
                ToldBy::Unknown { .. } => b"unknown".to_vec(),
            };
            (s.speaker_key.clone(), placed)
        })
        .collect()
}

/// The roster a put leaves. `current(subject, generation)` says whether a print a segment is told by is still the
/// subject's print at that generation in this space for this purpose. A segment heard in this put told by a print
/// that no longer holds refuses the put (`Err(true)`); one carried from the earlier roster leaves it. A partial run
/// carries the speakers it did not hear; a whole-recording run keeps only what it heard. An entry is kept once per
/// speaker and container, under the revision it entered with.
pub fn put(args: &RosterPutArgs, space: Id, prior: Option<&RosterRow>, current: impl Fn(&Id, u64) -> bool) -> Result<RosterRow, PutRefused> {
    segments_hold(&args.segments).map_err(PutRefused::Bad)?;
    let holds = |s: &SegmentTold| match &s.told {
        ToldBy::Print { subject, generation, .. } => current(subject, *generation),
        _ => true,
    };
    if args.segments.iter().any(|s| !holds(s)) {
        return Err(PutRefused::PrintChanged);
    }
    let mut segments = args.segments.clone();
    if let Some(prior) = prior.filter(|p| p.space == space)
        && args.coverage == Coverage::Partial
    {
        let heard: BTreeSet<&str> = args.segments.iter().map(|s| s.speaker_key.as_str()).collect();
        let ids: BTreeSet<String> = segments.iter().map(|s| s.segment_id.clone()).collect();
        segments.extend(prior.segments.iter().filter(|s| !heard.contains(s.speaker_key.as_str()) && !ids.contains(&s.segment_id) && holds(s)).cloned());
    }
    let revision = match prior {
        None => 1,
        Some(p) if placements(&p.segments) == placements(&segments) => p.revision,
        Some(p) => p.revision.checked_add(1).ok_or(PutRefused::Bad("the roster's revision is exhausted"))?,
    };
    if args.entries.len() > crate::matching::MAX_SEGMENTS {
        return Err(PutRefused::Bad("more entries than one roster takes"));
    }
    let mut entries: Vec<EntryKept> = prior.map(|p| p.entries.clone()).unwrap_or_default();
    for entry in &args.entries {
        if !session_key_holds(&entry.speaker_key) {
            return Err(PutRefused::Bad("an entry's speaker key must be non-empty, trimmed and at most 128 bytes"));
        }
        let known = entries.iter().any(|k| k.entry.speaker_key == entry.speaker_key && k.entry.container == entry.container);
        if !known {
            entries.push(EntryKept { entry: entry.clone(), revision });
        }
    }
    Ok(RosterRow { session: args.session, space, segments, entries, revision })
}

/// Why a put is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PutRefused {
    Bad(&'static str),
    PrintChanged,
}
