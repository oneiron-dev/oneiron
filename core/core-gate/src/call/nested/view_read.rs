//! A read for a viewer ([`core_pack_api::CoreCalls::read_as_viewer`]): judged as an act of the caller's program is, in
//! the same run cut, and held to the read contract in every act inside it ([`refuses`]). With the answer go the rows
//! it names, each at the version served and with who wrote it ([`links`]).

use super::GateCalls;
use crate::call::InnerRead;
use crate::judge;
use core_base::register::{Name, Refusal};
use core_pack_api::body::{ServedLink, ViewRead};
use core_pack_api::{ActInput, InnerCall, PlaceFrom};
use core_people::{PersonId, PersonKind};
use core_rows::memory::{
    ClaimBody, RecordBody, Source, TABLE_CLAIM, TABLE_RECORD, WriterClass, writer_held,
};
use core_rows::store::{Row, RowKey, View};
use std::cell::Cell;
use std::collections::BTreeSet;

/// The bytes of a stored id. A shorter key could stand in an answer by chance.
const ID_BYTES: usize = 33;

thread_local! {
    /// How many reads for a viewer run on this thread, one inside another: an act and the acts inside it run on one.
    static READING: Cell<u32> = const { Cell::new(0) };
}

/// Held while a read for a viewer runs.
struct Reading;

impl Reading {
    fn enter() -> Reading {
        READING.set(READING.get() + 1);
        Reading
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        READING.set(READING.get() - 1);
    }
}

/// True while inside [`CoreCalls::read_as_viewer`], where every nested act is held to the pure
/// read contract (no writes, effects, losses, spends, holds, or leaving the vault).
pub(crate) fn in_view_read() -> bool {
    READING.get() > 0
}

/// Why `verb` may not run inside a read for a viewer: it writes, reaches an effect or a loss, spends, or leaves the
/// vault. `None` outside such a read, and for a verb nobody declared, which the Gate refuses in its own word.
pub(super) fn refuses(calls: &GateCalls<'_>, verb: &Name) -> Option<Refusal> {
    if READING.get() == 0 {
        return None;
    }
    let gate = calls.gate.try_borrow().ok()?;
    let decl = &gate.tables.verbs.get(verb)?.decl;
    let reaches = !decl.effects.is_empty() || !decl.losses.is_empty() || decl.money.is_some();
    if !decl.is_write() && !reaches && !judge::leaves_store(&gate.tables, decl) {
        return None;
    }
    Some(Refusal::new(
        crate::words::READ_WROTE,
        format!("a view only reads: {verb} writes, reaches an effect, spends or leaves the vault"),
    ))
}

pub(super) fn read(calls: &GateCalls<'_>, verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
    let caller = calls.program_caller(verb)?;
    let (input, at) = calls.placed(verb, &at_the_judged_place(calls, verb, input))?;
    let before = calls.read_inside.borrow().len();
    let answer = {
        let _reading = Reading::enter();
        calls.inner_act(verb, input, caller, None, None, at, None)
    };
    match answer {
        InnerCall::Done(output) => {
            let links = links(calls, &calls.read_inside.borrow()[before..], &output);
            Ok(ViewRead { output, links })
        }
        InnerCall::Refused(refusal) => Err(refusal),
        // A plain read ends in neither way.
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            crate::words::READ_WROTE,
            format!("a view only reads: {verb} ended without an answer"),
        )),
    }
}

/// The frame as it came; or, for a verb that reads its place there and is named none, with the place this act was
/// judged at.
fn at_the_judged_place(calls: &GateCalls<'_>, verb: &Name, input: &[u8]) -> Vec<u8> {
    let from_the_frame = calls.gate.try_borrow().is_ok_and(|gate| {
        let entry = gate.tables.verbs.get(verb);
        entry.is_some_and(|entry| entry.decl.place == PlaceFrom::Input)
    });
    match postcard::from_bytes::<ActInput>(input) {
        Ok(mut frame) if from_the_frame && frame.place.is_none() => {
            frame.place = Some(calls.place);
            frame.encode()
        }
        _ => input.to_vec(),
    }
}

/// The rows of `served` that `answer` names, in the order of their keys: those whose key stands whole in the answer's
/// bytes. What else the read was served on its way is not told. Each row is read again through this act's own view,
/// so one the calling body may not be shown is not told either.
fn links(calls: &GateCalls<'_>, served: &[InnerRead], answer: &[u8]) -> Vec<ServedLink> {
    let rows = served.iter().flat_map(|read| &read.served);
    let rows: BTreeSet<&RowKey> = rows.filter(|row| row.key.len() >= ID_BYTES).collect();
    let keys: BTreeSet<&[u8]> = rows.iter().map(|row| row.key.as_slice()).collect();
    let lengths: BTreeSet<usize> = keys.iter().map(|key| key.len()).collect();
    let runs = lengths.into_iter().flat_map(|bytes| answer.windows(bytes));
    let named: BTreeSet<&[u8]> = runs.filter(|run| keys.contains(run)).collect();
    let view = calls.header.memory.act_view();
    rows.into_iter()
        .filter(|row| named.contains(row.key.as_slice()))
        .filter_map(|key| {
            let row = view.get(key)?;
            let (writer, source) = written_by(calls, key, &row);
            Some(ServedLink {
                row: key.clone(),
                version: row.version(),
                writer,
                source,
            })
        })
        .collect()
}

/// Who wrote `row`, and where its content came from when the row says it. A record and a claim hold both, as the Gate
/// proved them at the write; the writer of any other row is the one its stamp names, by the kind of person they are.
fn written_by(calls: &GateCalls<'_>, key: &RowKey, row: &Row) -> (WriterClass, Option<Source>) {
    let held = match &key.table {
        table if *table == TABLE_RECORD => row
            .read::<RecordBody>()
            .map(|body| (body.writer.class, body.source)),
        table if *table == TABLE_CLAIM => row
            .read::<ClaimBody>()
            .map(|body| (body.writer.class, body.source)),
        _ => None,
    };
    if let Some((writer, source)) = held {
        return (writer, Some(source));
    }
    let writer = class_by_stamp(calls, row).unwrap_or(WriterClass::Outside);
    (writer, None)
}

/// The writer the stamp of `row` names, by the kind of person they are; one the vault's People do not know writes as from
/// outside them. `None` while the Gate cannot be read.
fn class_by_stamp(calls: &GateCalls<'_>, row: &Row) -> Option<WriterClass> {
    let gate = calls.gate.try_borrow().ok()?;
    Some(match gate.folded.people.kind(&PersonId(row.stamp.who)) {
        Some(PersonKind::Human) => WriterClass::Human,
        Some(PersonKind::Agent) => WriterClass::Agent,
        None => WriterClass::Outside,
    })
}

/// The class of who wrote the row at `key` ([`core_pack_api::CoreCalls::row_writer_class`]), by the rule of
/// [`written_by`], and by the writer an edge holds. A row the act's own view does not give has no writer here.
pub(super) fn row_writer_class(calls: &GateCalls<'_>, key: &RowKey) -> Option<WriterClass> {
    let row = calls.header.memory.act_view().get(key)?;
    match writer_held(key, &row) {
        Some(writer) => Some(writer.class),
        None => class_by_stamp(calls, &row),
    }
}

/// Reads the active `scope.disclosure_profile` at the vault for viewer reads and stream
/// revalidation, failing closed to [`core_scope::disclosure::DisclosureProfile::MeetAllReaders`].
pub(super) fn disclosure_profile_for_calls(
    calls: &GateCalls<'_>,
) -> core_scope::disclosure::DisclosureProfile {
    let Ok(gate) = calls.gate.try_borrow() else {
        return core_scope::disclosure::DisclosureProfile::MeetAllReaders;
    };
    crate::tables::disclosure_profile_in_force(&gate.store.snapshot(), &gate.tables.keys)
}

/// Central viewer-read disclosure clamp enforcement (`DisclosureSurface::ViewerRead`), matching
/// row reads, derived results, and stream revalidation.
pub(crate) fn enforce_viewer_read_disclosure(
    clamp: &core_scope::disclosure::Clamp,
    tier: core_scope::disclosure::Tier,
    place: &core_rows::scope::Place,
    written: core_rows::scope::Moment,
    level: u8,
) -> core_scope::disclosure::DisclosureVerdict {
    clamp.admits_row(
        core_scope::disclosure::DisclosureSurface::ViewerRead,
        tier,
        place,
        written,
        level,
    )
}

/// Central stream revalidation: validates projected audience revocation epoch (`scope.audience_revoked`
/// on stale membership/Grant revocation without leaking private labels) AND applies the central
/// disclosure clamp (`DisclosureSurface::StreamRevalidation`) identically to row and viewer reads.
#[allow(clippy::too_many_arguments)]
pub(crate) fn enforce_stream_revalidation(
    read: &core_gate_read::types::ReadState,
    projected: &core_scope::audience::ProjectedAudience,
    destination_place: &core_rows::scope::Place,
    contacts: &[core_base::fingerprint::Id],
    role_table: &core_decls::setting::Value,
    public: &[core_rows::scope::Place],
    shown: &[core_scope::audience::Shown],
    clamp: &core_scope::disclosure::Clamp,
    tier: core_scope::disclosure::Tier,
) -> Result<
    (
        core_scope::audience::AudienceBound,
        core_scope::disclosure::DisclosureVerdict,
    ),
    Refusal,
> {
    let bound = core_gate_read::judge::revalidate_projected_audience(
        read,
        projected,
        destination_place,
        contacts,
        role_table,
        public,
        shown,
    )?;
    let checks: Vec<(
        core_scope::disclosure::Tier,
        core_rows::scope::Place,
        core_rows::scope::Moment,
        u8,
    )> = shown
        .iter()
        .map(|row| (tier, row.place, row.written, row.level))
        .collect();
    let verdict = clamp.admits_derived(
        core_scope::disclosure::DisclosureSurface::StreamRevalidation,
        &checks,
    );
    Ok((bound, verdict))
}
