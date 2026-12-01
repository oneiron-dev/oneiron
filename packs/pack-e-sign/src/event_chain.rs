// PORTED FROM crates/oneiron/src/blob_artifact/esign/ledger.rs @ fc850abbb26
//! The chain of a request's events: each names the hash of the one before, in order of sequence and of time, and
//! the state is read from the chain whole. The hash is the core's one hashing place: the caller hands it in.
use crate::request_fold::EsignState;
use crate::request_forms::{Checked, EsignEvent, EsignEventRow, Refused};

/// The most events one request's chain is read with (added in the port: the old chain had no ceiling).
pub const EVENTS_AT_MOST: usize = 100_000;

/// Whether `rows`, in the order of their sequence, are one hash chain from the first event: the sequences run from
/// 0 with no gap, each row names the hash of the row before (zero for the first), and no row is earlier than the
/// one before. `hash_of` is the hash of a written row.
pub fn check_event_chain(
    rows: &[EsignEventRow],
    hash_of: impl Fn(&EsignEventRow) -> [u8; 32],
) -> Checked<()> {
    if rows.len() > EVENTS_AT_MOST {
        return Err(Refused("too many document events"));
    }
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
    if rows.len() > EVENTS_AT_MOST {
        return Err(Refused("too many document events"));
    }
    let mut state = EsignState::draft(document.clone(), first.at)?;
    for row in rest {
        state.apply(&row.event, row.at)?;
    }
    Ok(Some(state))
}

/// The row that follows `rows` with `event`: its sequence and the hash of the last row.
pub fn next_event_row(
    rows: &[EsignEventRow],
    event: EsignEvent,
    actor: crate::request_forms::EsignAuditActor,
    at: u64,
    hash_of: impl Fn(&EsignEventRow) -> [u8; 32],
) -> EsignEventRow {
    EsignEventRow {
        sequence: rows.len() as u64,
        previous_sha256: rows.last().map_or([0; 32], hash_of),
        event,
        actor,
        at,
    }
}
