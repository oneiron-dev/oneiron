//! A read for a viewer ([`core_pack_api::CoreCalls::read_as_viewer`]): judged as an act of the caller's program is, in
//! the same run cut, and held to the read contract in every act inside it ([`refuses`]). With the answer go the rows
//! it names, each at the version served and with who wrote it ([`links`]).

use super::{CallSource, GateCalls};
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
pub(super) fn refuses(calls: &GateCalls<'_, impl CallSource>, verb: &Name) -> Option<Refusal> {
    if READING.get() == 0 {
        return None;
    }
    let gate = calls.gate.try_borrow().ok()?;
    let decl = &gate.tables().verbs.get(verb)?.decl;
    let reaches = !decl.effects.is_empty() || !decl.losses.is_empty() || decl.money.is_some();
    if !decl.is_write() && !reaches && !judge::leaves_store(gate.tables(), decl) {
        return None;
    }
    Some(Refusal::new(
        crate::words::READ_WROTE,
        format!("a view only reads: {verb} writes, reaches an effect, spends or leaves the vault"),
    ))
}

pub(super) fn read<G: CallSource>(
    calls: &GateCalls<'_, G>,
    verb: &Name,
    input: &[u8],
) -> Result<ViewRead, Refusal> {
    let caller = calls.program_caller(verb)?;
    let placed_input = at_the_judged_place(calls, verb, input);
    let frame_audience: Vec<core_pack_api::Audience> =
        postcard::from_bytes::<ActInput>(&placed_input)
            .map(|frame| frame.audience)
            .unwrap_or_default();
    let (input, at) = calls.placed(verb, &placed_input)?;
    let read_place = calls.resolved_inner_place(verb, &input, at)?;
    let profile = calls.disclosure_profile_in_force();
    let before = calls.read_inside.borrow().len();
    let answer = {
        let _reading = Reading::enter();
        G::viewer(calls, verb, input, caller, at)
    };
    match answer {
        InnerCall::Done(output) => {
            let checked = {
                let served_guard = calls.read_inside.borrow();
                let served = &served_guard[before..];
                enforce_served_viewer_read(
                    calls,
                    verb,
                    &read_place,
                    &frame_audience,
                    served,
                    profile,
                )
                .map(|()| links(calls, served, &output))
            };
            match checked {
                Ok(links) => Ok(ViewRead { output, links }),
                Err(refusal) => {
                    calls.read_inside.borrow_mut().truncate(before);
                    Err(refusal)
                }
            }
        }
        InnerCall::Refused(refusal) => {
            let checked = {
                let served_guard = calls.read_inside.borrow();
                let served = &served_guard[before..];
                if served.is_empty() {
                    Ok(())
                } else {
                    enforce_served_viewer_read(
                        calls,
                        verb,
                        &read_place,
                        &frame_audience,
                        served,
                        profile,
                    )
                }
            };
            calls.read_inside.borrow_mut().truncate(before);
            match checked {
                Ok(()) => {
                    if refusal.word == crate::effect::words::REQUEST_CARRIES_LOGIN {
                        calls.record_stopped(&refusal);
                    }
                    Err(refusal)
                }
                Err(gate_refusal) => Err(gate_refusal),
            }
        }
        // A plain read ends in neither way.
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            calls.read_inside.borrow_mut().truncate(before);
            Err(Refusal::new(
                crate::words::READ_WROTE,
                format!("a view only reads: {verb} ended without an answer"),
            ))
        }
    }
}

/// Shared constructor for [`crate::view::ViewerDisclosure`], invoked identically by
/// `call.rs::run_body_with_input` (for `NarrowedView::with_viewer_disclosure`) and
/// [`enforce_served_viewer_read`] (for post-execution viewer-read enforcement).
///
/// Only people active in the live Gate-proved destination roster across EVERY active destination
/// place (`proved_destination_places` plus `read_place` when `verb_shows_audience`) enter
/// `proved_audience`; all remaining entries (contacts, non-proved members, and untrusted outer
/// `ActInput.audience` or inner `frame_audience`) enter `narrowing_audience` (`is_owner: false`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_viewer_disclosure(
    read: &core_gate_read::types::ReadState,
    public_places: &[core_rows::scope::Place],
    role_table: &core_decls::setting::Value,
    holders: &[core_decls::grant::Holder],
    outer_audience: &[core_pack_api::Audience],
    proved_destination_places: &[core_rows::scope::Place],
    read_place: &core_rows::scope::Place,
    verb_shows_audience: bool,
    frame_audience: &[core_pack_api::Audience],
    profile: core_scope::disclosure::DisclosureProfile,
    scope_of: core_base::fingerprint::Id,
) -> crate::view::ViewerDisclosure {
    use core_base::fingerprint::Id;
    use core_pack_api::Audience as Named;

    let mut active_places: Vec<core_rows::scope::Place> = Vec::new();
    for place in proved_destination_places {
        if !active_places.contains(place) {
            active_places.push(*place);
        }
    }
    if verb_shows_audience && !active_places.contains(read_place) {
        active_places.push(*read_place);
    }

    let mut all_named: BTreeSet<Named> = BTreeSet::new();
    all_named.extend(outer_audience.iter().copied());
    all_named.extend(frame_audience.iter().copied());

    let mut proved_present_ids: Option<BTreeSet<Id>> = None;
    for place in &active_places {
        let roster = judge::destination_roster_for_read(read, place);
        let active: BTreeSet<Id> = roster
            .members
            .into_iter()
            .filter(|m| m.window.contains(read.times.authority))
            .map(|m| m.who)
            .collect();
        if verb_shows_audience && place == read_place {
            for id in &active {
                all_named.insert(Named::Person(*id));
            }
        }
        proved_present_ids = Some(match proved_present_ids {
            None => active,
            Some(prev) => prev.intersection(&active).copied().collect(),
        });
    }
    let proved_present_ids = proved_present_ids.unwrap_or_default();

    let mut proved_named = Vec::new();
    let mut narrowing_named = Vec::new();
    for named in all_named {
        match named {
            Named::Person(id) if proved_present_ids.contains(&id) => {
                proved_named.push(named);
            }
            other => {
                narrowing_named.push(other);
            }
        }
    }

    let holder_readers: Vec<crate::view::Reader> = holders
        .iter()
        .map(|h| judge::scope_of(read, h, role_table))
        .collect();
    let proved_audience = judge::readers_of(read, &proved_named, role_table, public_places);
    let narrowing_audience = judge::readers_of(read, &narrowing_named, role_table, public_places);

    crate::view::ViewerDisclosure {
        profile,
        holders: holder_readers,
        proved_audience,
        narrowing_audience,
        at: read.times.authority,
        scope_of,
    }
}

/// Enforces live `scope.disclosure_profile` and the central [`core_scope::disclosure::Clamp`]
/// (`DisclosureSurface::ViewerRead`) on every row served by a real viewer read before returning
/// any bytes or links.
fn enforce_served_viewer_read(
    calls: &GateCalls<'_, impl CallSource>,
    verb: &Name,
    read_place: &core_rows::scope::Place,
    frame_audience: &[core_pack_api::Audience],
    served: &[InnerRead],
    profile: core_scope::disclosure::DisclosureProfile,
) -> Result<(), Refusal> {
    use core_rows::scope::ScopeValue;
    use core_scope::disclosure::{Tier, effective_tier};

    let served_keys: BTreeSet<&RowKey> = served.iter().flat_map(|r| r.served.iter()).collect();
    let has_sources = served.iter().any(|r| match &r.sources {
        core_scope::reader::Sources::Unproved => true,
        core_scope::reader::Sources::Proved(sources) => !sources.is_empty(),
    });
    if served_keys.is_empty() && !has_sources {
        return Ok(());
    }
    let mut worlds: BTreeSet<core_base::fingerprint::Id> = BTreeSet::new();
    worlds.insert(read_place.world);
    let mut proved_sources: Vec<core_scope::audience::Shown> = Vec::new();
    for r in served {
        match &r.sources {
            core_scope::reader::Sources::Unproved => {
                return Err(Refusal::new(
                    crate::judge::words::SOURCE_UNPROVED,
                    format!(
                        "viewer read refused unproved sources under {} disclosure profile",
                        profile.as_str()
                    ),
                ));
            }
            core_scope::reader::Sources::Proved(sources) => {
                for source in sources {
                    worlds.insert(source.shown.place.world);
                    proved_sources.push(source.shown);
                }
            }
        }
    }
    let Ok(gate) = calls.gate.try_borrow() else {
        return Err(Refusal::new(
            core_scope::words::AUDIENCE_WIDER,
            "viewer read disclosure clamp could not borrow live Gate state",
        ));
    };
    let read = gate.state(calls.times);
    let mut rows_checked: Vec<(&RowKey, Row, Tier, u8)> = Vec::with_capacity(served_keys.len());
    for key in served_keys {
        let Some(row) = read.snapshot.get(key) else {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_WIDER,
                format!(
                    "viewer read served row {} missing from live snapshot",
                    key.table
                ),
            ));
        };
        let row_level = crate::view::viewer_row_level(&read.snapshot, key, &row);
        let tier = effective_tier(Tier::B, row_level);
        worlds.insert(row.place.world);
        rows_checked.push((key, row, tier, row_level));
    }

    let role_table = read.folded.role_value();
    let holders = calls.caller_program.unwrap_or(&calls.chain);
    let verb_shows_audience = gate
        .tables()
        .verbs
        .get(verb)
        .is_some_and(|entry| entry.decl.shows_to != core_pack_api::ShownTo::Caller);
    let vd = build_viewer_disclosure(
        &read,
        gate.public_places(),
        role_table,
        holders,
        &calls.header.audience,
        &calls.header.proved_destination_places,
        read_place,
        verb_shows_audience,
        frame_audience,
        profile,
        calls.outer.0,
    );
    let clamp = vd.clamp_over(&worlds);
    let holder_scopes: Vec<ScopeValue> = vd.holders.iter().map(|r| r.value_over(&worlds)).collect();
    let caller_scope = match holder_scopes.split_first() {
        Some((first, rest)) => core_scope::reader::met_into_one(first, rest),
        None => ScopeValue::nothing(vd.scope_of, vd.at),
    };
    let audience_scopes: Vec<ScopeValue> = vd
        .all_audience_readers()
        .map(|r| r.value_over(&worlds))
        .collect();

    for shown in proved_sources {
        let tier = effective_tier(Tier::B, shown.level);
        let verdict =
            enforce_viewer_read_disclosure(&clamp, tier, &shown.place, shown.written, shown.level);
        if !verdict.admitted {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_WIDER,
                format!(
                    "viewer read refused source under {} disclosure profile",
                    profile.as_str()
                ),
            ));
        }
    }
    for (key, row, tier, row_level) in rows_checked {
        let verdict =
            enforce_viewer_read_disclosure(&clamp, tier, &row.place, row.stamp.when, row_level);
        if !verdict.admitted {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_WIDER,
                format!(
                    "viewer read refused row {} under {} disclosure profile",
                    key.table,
                    profile.as_str()
                ),
            ));
        }
        if !core_memory::readers_field_admits(&read.snapshot, &caller_scope, &row)
            || !audience_scopes
                .iter()
                .all(|scope| core_memory::readers_field_admits(&read.snapshot, scope, &row))
        {
            return Err(Refusal::new(
                core_scope::words::AUDIENCE_WIDER,
                format!(
                    "viewer read refused row {} excluded by row.readers",
                    key.table
                ),
            ));
        }
    }
    Ok(())
}

/// The frame as it came; or, for a verb that reads its place there and is named none, with the place this act was
/// judged at.
fn at_the_judged_place(
    calls: &GateCalls<'_, impl CallSource>,
    verb: &Name,
    input: &[u8],
) -> Vec<u8> {
    let from_the_frame = calls.gate.try_borrow().is_ok_and(|gate| {
        let entry = gate.tables().verbs.get(verb);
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
fn links(
    calls: &GateCalls<'_, impl CallSource>,
    served: &[InnerRead],
    answer: &[u8],
) -> Vec<ServedLink> {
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
fn written_by(
    calls: &GateCalls<'_, impl CallSource>,
    key: &RowKey,
    row: &Row,
) -> (WriterClass, Option<Source>) {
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
fn class_by_stamp(calls: &GateCalls<'_, impl CallSource>, row: &Row) -> Option<WriterClass> {
    let gate = calls.gate.try_borrow().ok()?;
    Some(match gate.folded().people.kind(&PersonId(row.stamp.who)) {
        Some(PersonKind::Human) => WriterClass::Human,
        Some(PersonKind::Agent) => WriterClass::Agent,
        None => WriterClass::Outside,
    })
}

/// The class of who wrote the row at `key` ([`core_pack_api::CoreCalls::row_writer_class`]), by the rule of
/// [`written_by`], and by the writer an edge holds. A row the act's own view does not give has no writer here.
pub(super) fn row_writer_class(
    calls: &GateCalls<'_, impl CallSource>,
    key: &RowKey,
) -> Option<WriterClass> {
    let row = calls.header.memory.act_view().get(key)?;
    match writer_held(key, &row) {
        Some(writer) => Some(writer.class),
        None => class_by_stamp(calls, &row),
    }
}

/// Reads the active `scope.disclosure_profile` at the vault for viewer reads and stream
/// revalidation, failing closed to [`core_scope::disclosure::DisclosureProfile::MeetAllReaders`].
pub(super) fn disclosure_profile_for_calls(
    calls: &GateCalls<'_, impl CallSource>,
) -> core_scope::disclosure::DisclosureProfile {
    let Ok(gate) = calls.gate.try_borrow() else {
        return core_scope::disclosure::DisclosureProfile::MeetAllReaders;
    };
    crate::tables::disclosure_profile_in_force(&gate.snapshot(), &gate.tables().keys)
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
    core_gate_read::judge::revalidate_projected_audience_with_clamp(
        read,
        projected,
        destination_place,
        contacts,
        role_table,
        public,
        shown,
        Some(clamp),
        tier,
    )
}
