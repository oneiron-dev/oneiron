// PORTED FROM crates/oneiron/src/blob_artifact/esign/ledger.rs @ fc850abbb26
//! The chain of a request's events: each names the hash of the one before, in order of sequence and of time, and
//! the state is read from the chain whole. The hash is the core's one hashing place: the caller hands it in.
use crate::request_fold::EsignState;
use crate::request_forms::{Checked, EsignEvent, EsignEventRow, Refused};

/// The most events one request's chain is WRITTEN to: a ceiling in code on a count the callers choose (a signer may
/// save a field any number of times). It bounds the append, before anything is written; a read has no ceiling, so
/// no read meets a chain it cannot load (the old chain had none: added in the port, by the rule that what is taken
/// in is bounded).
pub const EVENTS_AT_MOST: usize = 100_000;
/// The places of the chain kept free for the events that end a request (a decline, a void, an expiry, the seal):
/// an ordinary event is refused this many places before the ceiling, so a full chain can still be ended.
pub const ENDING_EVENTS_KEPT_FREE: usize = 64;

/// Whether one more event may follow `standing` events: an event that ends the request up to the ceiling, any other
/// up to the places kept free before it.
pub fn append_admitted(standing: usize, ends_the_request: bool) -> Checked<()> {
    let room = if ends_the_request { EVENTS_AT_MOST } else { EVENTS_AT_MOST - ENDING_EVENTS_KEPT_FREE };
    if standing >= room {
        return Err(Refused("too many document events"));
    }
    Ok(())
}

/// Whether two of `rows` name the same event before them: a FORK, two machines that each appended at one place.
/// Both events stand (an event's key holds its place in the chain and its own hash). The part of the chain the
/// branches share is read; no act extends the chain while the fork stands, but a void.
pub fn forked(rows: &[EsignEventRow]) -> bool {
    let mut named = std::collections::BTreeSet::new();
    rows.iter().any(|row| !named.insert((row.sequence, row.previous_sha256)))
}

/// How many of `rows`, in the order of their sequence, stand before the first place two events stand at: the part
/// of a forked chain that every branch shares (all of an unforked one).
pub fn common_part(rows: &[EsignEventRow]) -> usize {
    rows.windows(2).position(|pair| pair[0].sequence == pair[1].sequence).unwrap_or(rows.len())
}

/// Whether `rows`, in the order of their sequence, are one hash chain from the first event: the sequences run from
/// 0 with no gap, each row names the hash of the row before (zero for the first), and no row is earlier than the
/// one before. `hash_of` is the hash of a written row.
pub fn check_event_chain(
    rows: &[EsignEventRow],
    hash_of: impl Fn(&EsignEventRow) -> [u8; 32],
) -> Checked<()> {
    let mut previous = [0; 32];
    let mut previous_at = 0;
    for (index, row) in rows.iter().enumerate() {
        if row.sequence != index as u64 || row.previous_sha256 != previous || row.at < previous_at {
            return Err(Refused("broken document hash chain"));
        }
        previous = hash_of(row);
        previous_at = row.at;
    }
    Ok(())
}

/// The state read from a chain already checked: `None` for no events; the first event must be the draft.
pub fn fold_event_rows(rows: &[EsignEventRow]) -> Checked<Option<EsignState>> {
    let Some((first, rest)) = rows.split_first() else {
        return Ok(None);
    };
    let EsignEvent::Drafted { document } = &first.event else {
        return Err(Refused("missing document draft"));
    };
    let mut state = EsignState::draft(document.clone(), first.at)?;
    for row in rest {
        state.apply(&row.event, row.at)?;
    }
    Ok(Some(state))
}

/// The row that follows `rows` with `event`: its sequence and the hash of the last row. An event whose moment is
/// before the last event's is refused (the old ledger's rule, checked before anything is written), and so is one
/// past the chain's ceiling.
pub fn next_event_row(
    rows: &[EsignEventRow],
    event: EsignEvent,
    actor: crate::request_forms::EsignAuditActor,
    at: u64,
    hash_of: impl Fn(&EsignEventRow) -> [u8; 32],
) -> Checked<EsignEventRow> {
    if rows.last().is_some_and(|prior| at < prior.at) {
        return Err(Refused("event clock moved backwards"));
    }
    append_admitted(rows.len(), event.narrows() || matches!(event, EsignEvent::Sealed { .. }))?;
    Ok(EsignEventRow {
        sequence: rows.len() as u64,
        previous_sha256: rows.last().map_or([0; 32], hash_of),
        event,
        actor,
        at,
    })
}
