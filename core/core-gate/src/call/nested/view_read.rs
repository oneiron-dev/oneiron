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
        let tier = if row.readers.is_some() {
            Tier::A
        } else {
            effective_tier(Tier::B, row_level)
        };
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
        if holder_scopes.is_empty()
            || !holder_scopes
                .iter()
                .all(|scope| core_memory::readers_field_admits(&read.snapshot, scope, &row))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gate;
    use crate::call::nested::{FirstProof, PortFacts};
    use crate::core_body::part_a::memory::{
        DocumentAt, DocumentSeen, KindSelection, READ_BY_KIND, READ_BY_PLACE, READ_BY_TIME,
        READ_DOCUMENT, READ_DOCUMENT_AT, READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow,
        TableSelection, TimeSelection,
    };
    use crate::core_body::part_a::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
    use crate::core_body::part_b::grant::GIVE;
    use crate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{ActHeader, CallAnswer, CallId, CallReq, OnTheWay, Origin, Ports, Times};
    use crate::view::{BodyOf, NarrowedView, Reader};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::{Holder, Reach, powers};
    use core_memory::shapes::{TABLE_DOCUMENT, TABLE_RECORD};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
        Pin, ShownTo, VerbDecl, Version,
    };
    use core_people::Presented;
    use core_rows::document::DocumentId;
    use core_rows::memory::{
        EntityId, Holders, NewEntity, NewRecord, Source, WriteContext, Writer,
    };
    use core_rows::readers::Readers;
    use core_rows::scope::{Axis, Moment, Place, Window, level};
    use core_rows::store::{Batch, Change, Draft, Indexed, KindDecl, Shape, Stamp};
    use core_scope::disclosure::DisclosureProfile;
    use core_scope::log::History;
    use core_scope::reader::Sources;
    use core_secret::Keystore;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn viewer_read_and_memory_reads_enforce_all_holders_individually() {
        const P: Purpose = Purpose::new("test.gate.view_read.multi_holder");
        const VPACK: Name = Name::new("mhview");
        const VOUTER: Name = Name::new("mhview.outer");
        const VINNER: Name = Name::new("mhview.inner");
        const VFORM: Name = Name::new("mhview.form");
        const VNOT_VIS: Name = Name::new("mhview.not_visible");
        const NOTE_KIND: Name = Name::new("mhview.note");
        const PAGE_KIND: Name = Name::new("mhview.page");

        let mut vdecl = Declaration::new(VPACK, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        let mut note_decl = KindDecl::new(NOTE_KIND, TABLE_RECORD, Shape::Record);
        note_decl.indexed = Indexed {
            words: true,
            vector: false,
            graph: false,
        };
        let page_decl = KindDecl::new(
            PAGE_KIND,
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity {
                document: Some(core_rows::store::DocumentForm::Text),
            },
        );
        vdecl.kinds = vec![note_decl, page_decl];
        let mut outer_decl = VerbDecl::read(VOUTER, VFORM, VFORM);
        outer_decl.shows_to = ShownTo::Caller;
        vdecl.verbs = vec![outer_decl, VerbDecl::read(VINNER, VFORM, VFORM)];
        vdecl.runs_caller_program = vec![VOUTER];
        vdecl.words.error_words = vec![VNOT_VIS];

        struct MultiHolderViewerBody {
            pin: Pin,
        }
        impl CompiledBody for MultiHolderViewerBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == VOUTER {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad outer frame"))?;
                    let inner_frame = ActInput {
                        args: frame.args,
                        ..ActInput::default()
                    };
                    let vr = core.read_as_viewer(&VINNER, &inner_frame.encode())?;
                    Ok(Answer {
                        output: vr.output,
                        ..Answer::default()
                    })
                } else if *name == VINNER {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "row not visible"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS, "unknown verb"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(MultiHolderViewerBody { pin: vdecl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");

        let owner_key = gate.signing_key.expect("owner key");
        let owner_id = gate.folded.owners()[0].0;
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          for_whom: Option<Holder>,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            None,
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            None,
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "bob".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite bob: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let bob_id = invited.person.0;
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            None,
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(acc, CallAnswer::Done { .. }),
            "accept bob: {acc:?}"
        );

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"mh-room"])),
            ..whole
        };
        let mk_out = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            None,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
        let add_bob = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            None,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: bob_id,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(add_bob, CallAnswer::Done { .. }),
            "add bob: {add_bob:?}"
        );

        let give_bob = call_owner(
            &mut gate,
            &mut seq,
            GIVE,
            whole,
            None,
            ActInput {
                args: postcard::to_allocvec(&core_grant::fold::Give {
                    holder: Holder::person(bob_id),
                    role: None,
                    powers: [powers::READ, VOUTER, VINNER].into_iter().collect(),
                    reach: Reach::At(room_place),
                    kind: core_grant::GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(give_bob, CallAnswer::Done { .. }),
            "give bob READ: {give_bob:?}"
        );

        let apply_and_refold = |gate: &mut Gate, batch: Batch, when: u64, tag: &str| {
            let stamp = Stamp {
                who: owner_id,
                when: Moment(when),
                basis: Id::of(P, &[tag.as_bytes()]),
                machine: gate.machine,
            };
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let mut folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            folded.store_seq = committed.seq;
            gate.folded = Arc::new(folded);
        };

        let note_kind = gate
            .tables
            .kinds
            .get(&NOTE_KIND)
            .expect("note kind")
            .clone();
        let page_kind = gate
            .tables
            .kinds
            .get(&PAGE_KIND)
            .expect("page kind")
            .clone();

        let put_indexed_note = |gate: &mut Gate,
                                tag: &str,
                                text: &str,
                                band: u8,
                                when: u64,
                                readers: Option<Readers>,
                                holders: Option<Holders>|
         -> RowKey {
            let wcx = WriteContext {
                writer: Writer {
                    id: owner_id,
                    class: WriterClass::Human,
                },
                at: Moment(when),
            };
            let (rid, batch) = core_memory::put_record(
                &gate.store.snapshot(),
                &note_kind,
                &wcx,
                NewRecord {
                    place: room_place,
                    text: text.into(),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: band,
                    written_from: Vec::new(),
                    origin: format!("act-rec-{when}").into_bytes(),
                    occurred: None,
                },
            )
            .expect("put_record");
            apply_and_refold(gate, batch, when, tag);
            let rk = core_rows::memory::record_key(rid);
            if readers.is_some() || holders.is_some() {
                let mut side = Batch::new();
                if let Some(rdr) = readers {
                    let row = gate.store.snapshot().get(&rk).expect("row");
                    side = side.put(
                        Draft::new(rk.clone(), row.kind, row.place, row.body)
                            .with_readers(Some(rdr)),
                    );
                }
                if let Some(h) = holders {
                    side = side.put(Draft::of(
                        core_memory::holders_key(&rk),
                        core_rows::memory::KIND_HOLDERS,
                        room_place,
                        &h,
                    ));
                }
                apply_and_refold(gate, side, when + 1, &format!("{tag}-side"));
            }
            rk
        };

        let rk_rdr_owner = put_indexed_note(
            &mut gate,
            "rec-rdr-owner",
            "beryl owner readers only",
            level::PRIVATE,
            2_200,
            Some(Readers::named([owner_id])),
            None,
        );
        let rk_rdr_both = put_indexed_note(
            &mut gate,
            "rec-rdr-both",
            "beryl both readers allowed",
            level::PRIVATE,
            2_210,
            Some(Readers::named([owner_id, bob_id])),
            None,
        );
        let rk_hold_owner = put_indexed_note(
            &mut gate,
            "rec-hold-owner",
            "beryl owner holder only",
            level::PRIVATE,
            2_220,
            None,
            Some(Holders::of_writer(owner_id)),
        );
        let rk_hold_both = put_indexed_note(
            &mut gate,
            "rec-hold-both",
            "beryl both holders allowed",
            level::PRIVATE,
            2_230,
            None,
            Some(Holders {
                named: vec![
                    core_rows::memory::Holder::Person(owner_id),
                    core_rows::memory::Holder::Person(bob_id),
                ],
            }),
        );
        let rk_sealed = put_indexed_note(
            &mut gate,
            "rec-sealed-owner",
            "beryl owner sealed note",
            level::SEALED,
            2_240,
            None,
            None,
        );
        let rk_open = put_indexed_note(
            &mut gate,
            "rec-open-shared",
            "beryl open shared note",
            level::PRIVATE,
            2_245,
            None,
            None,
        );

        let put_doc = |gate: &mut Gate,
                       tag: &str,
                       text: &str,
                       when: u64,
                       entity_holders: Option<Holders>,
                       edit_readers: Option<Readers>|
         -> EntityId {
            let wcx = WriteContext {
                writer: Writer {
                    id: owner_id,
                    class: WriterClass::Human,
                },
                at: Moment(when),
            };
            let (eid, batch) = core_memory::put_entity_with_document(
                &gate.store.snapshot(),
                &|_: &RowKey| true,
                &page_kind,
                &wcx,
                NewEntity {
                    origin: format!("act-doc-{when}").into_bytes(),
                    place: room_place,
                    label: format!("title {tag}"),
                    fields: BTreeMap::new(),
                    level: level::PRIVATE,
                    document: Some(text.into()),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )
            .expect("put_entity_with_document");
            apply_and_refold(gate, batch, when, tag);
            let ekey = core_memory::entity_key(eid);
            if let Some(h) = entity_holders {
                apply_and_refold(
                    gate,
                    Batch::new().put(Draft::of(
                        core_memory::holders_key(&ekey),
                        core_rows::memory::KIND_HOLDERS,
                        room_place,
                        &h,
                    )),
                    when + 1,
                    &format!("{tag}-hold"),
                );
            }
            if let Some(rdr) = edit_readers {
                let edits = gate
                    .store
                    .snapshot()
                    .scan(&TABLE_DOCUMENT, &eid.0.to_stored());
                assert!(!edits.is_empty(), "doc edit exists");
                let (ek, erow) = edits[0].clone();
                apply_and_refold(
                    gate,
                    Batch::new().put(
                        Draft::new(
                            RowKey::new(TABLE_DOCUMENT, ek),
                            erow.kind,
                            erow.place,
                            erow.body,
                        )
                        .with_readers(Some(rdr)),
                    ),
                    when + 2,
                    &format!("{tag}-edit-rdr"),
                );
            }
            eid
        };

        let doc_owner_held = put_doc(
            &mut gate,
            "doc-owner-held",
            "owner only doc",
            2_250,
            Some(Holders::of_writer(owner_id)),
            None,
        );
        let doc_both_held = put_doc(
            &mut gate,
            "doc-both-held",
            "shared held doc",
            2_260,
            Some(Holders {
                named: vec![
                    core_rows::memory::Holder::Person(owner_id),
                    core_rows::memory::Holder::Person(bob_id),
                ],
            }),
            None,
        );
        let doc_edit_rdr = put_doc(
            &mut gate,
            "doc-edit-rdr",
            "owner only edit doc",
            2_270,
            None,
            Some(Readers::named([owner_id])),
        );

        let for_bob = Some(Holder::person(bob_id));
        let done_bytes = |ans: CallAnswer, label: &str| -> Vec<u8> {
            match ans {
                CallAnswer::Done { output, .. } => output,
                other => panic!("{label}: expected Done, got {other:?}"),
            }
        };

        let read_row_opt = |gate: &mut Gate, seq: &mut u64, key: &RowKey, fw: Option<Holder>| {
            let out = done_bytes(
                call_owner(
                    gate,
                    seq,
                    READ_ROW,
                    room_place,
                    fw,
                    ActInput {
                        args: postcard::to_allocvec(key).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_row",
            );
            postcard::from_bytes::<Option<SeenRow>>(&out).expect("decode Option<SeenRow>")
        };
        assert!(read_row_opt(&mut gate, &mut seq, &rk_rdr_owner, None).is_some());
        assert!(read_row_opt(&mut gate, &mut seq, &rk_hold_owner, None).is_some());
        assert!(read_row_opt(&mut gate, &mut seq, &rk_sealed, None).is_some());
        assert!(
            read_row_opt(&mut gate, &mut seq, &rk_rdr_owner, for_bob).is_none(),
            "memory.read_row must deny owner-only row.readers when acting for bob"
        );
        assert!(
            read_row_opt(&mut gate, &mut seq, &rk_hold_owner, for_bob).is_none(),
            "memory.read_row must deny owner-only holders when acting for bob"
        );
        assert!(
            read_row_opt(&mut gate, &mut seq, &rk_sealed, for_bob).is_none(),
            "memory.read_row must deny owner-written SEALED row when acting for bob"
        );
        assert!(
            read_row_opt(&mut gate, &mut seq, &rk_rdr_both, for_bob).is_some(),
            "memory.read_row allows legitimate multi-holder row.readers"
        );
        assert!(
            read_row_opt(&mut gate, &mut seq, &rk_hold_both, for_bob).is_some(),
            "memory.read_row allows legitimate multi-holder holders"
        );

        let keys_from = |ans: CallAnswer, label: &str| -> BTreeSet<RowKey> {
            let out = done_bytes(ans, label);
            let rows: Vec<SeenRow> = postcard::from_bytes(&out).expect("decode Vec<SeenRow>");
            rows.into_iter().map(|r| r.key).collect()
        };
        let by_kind_owner = keys_from(
            call_owner(
                &mut gate,
                &mut seq,
                READ_BY_KIND,
                room_place,
                None,
                ActInput {
                    args: postcard::to_allocvec(&KindSelection {
                        kind: NOTE_KIND,
                        limit: 0,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ),
            "read_by_kind owner",
        );
        assert!(by_kind_owner.contains(&rk_rdr_owner));
        assert!(by_kind_owner.contains(&rk_hold_owner));
        assert!(by_kind_owner.contains(&rk_sealed));

        let by_kind_bob = keys_from(
            call_owner(
                &mut gate,
                &mut seq,
                READ_BY_KIND,
                room_place,
                for_bob,
                ActInput {
                    args: postcard::to_allocvec(&KindSelection {
                        kind: NOTE_KIND,
                        limit: 0,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ),
            "read_by_kind for_bob",
        );
        assert!(!by_kind_bob.contains(&rk_rdr_owner));
        assert!(!by_kind_bob.contains(&rk_hold_owner));
        assert!(!by_kind_bob.contains(&rk_sealed));
        assert!(by_kind_bob.contains(&rk_rdr_both));
        assert!(by_kind_bob.contains(&rk_hold_both));

        let by_place_bob = keys_from(
            call_owner(
                &mut gate,
                &mut seq,
                READ_BY_PLACE,
                room_place,
                for_bob,
                ActInput {
                    place: Some(room_place),
                    args: postcard::to_allocvec(&TableSelection {
                        table: TABLE_RECORD,
                        limit: 0,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ),
            "read_by_place for_bob",
        );
        assert!(!by_place_bob.contains(&rk_rdr_owner));
        assert!(!by_place_bob.contains(&rk_hold_owner));
        assert!(!by_place_bob.contains(&rk_sealed));
        assert!(by_place_bob.contains(&rk_rdr_both));
        assert!(by_place_bob.contains(&rk_hold_both));

        let by_time_bob = keys_from(
            call_owner(
                &mut gate,
                &mut seq,
                READ_BY_TIME,
                room_place,
                for_bob,
                ActInput {
                    args: postcard::to_allocvec(&TimeSelection {
                        table: TABLE_RECORD,
                        written: Window::ALWAYS,
                        limit: 0,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ),
            "read_by_time for_bob",
        );
        assert!(!by_time_bob.contains(&rk_rdr_owner));
        assert!(!by_time_bob.contains(&rk_hold_owner));
        assert!(!by_time_bob.contains(&rk_sealed));
        assert!(by_time_bob.contains(&rk_rdr_both));
        assert!(by_time_bob.contains(&rk_hold_both));

        let search_out_bob = done_bytes(
            call_owner(
                &mut gate,
                &mut seq,
                SEARCH,
                room_place,
                for_bob,
                ActInput {
                    args: postcard::to_allocvec(&SearchQuery {
                        words: Some("beryl".into()),
                        vector: None,
                        tables: vec![TABLE_RECORD],
                        limit: 20,
                        inside: vec![room_place],
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ),
            "search for_bob",
        );
        let search_hits_bob: BTreeSet<RowKey> =
            postcard::from_bytes::<Vec<SearchHit>>(&search_out_bob)
                .expect("decode hits")
                .into_iter()
                .map(|h| h.key)
                .collect();
        assert!(!search_hits_bob.contains(&rk_rdr_owner));
        assert!(!search_hits_bob.contains(&rk_rdr_both));
        assert!(!search_hits_bob.contains(&rk_hold_owner));
        assert!(!search_hits_bob.contains(&rk_hold_both));
        assert!(!search_hits_bob.contains(&rk_sealed));
        assert!(search_hits_bob.contains(&rk_open));

        let read_doc_opt = |gate: &mut Gate, seq: &mut u64, eid: EntityId, fw: Option<Holder>| {
            let out = done_bytes(
                call_owner(
                    gate,
                    seq,
                    READ_DOCUMENT,
                    room_place,
                    fw,
                    ActInput {
                        args: postcard::to_allocvec(&eid).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_document",
            );
            postcard::from_bytes::<Option<String>>(&out).expect("decode Option<String>")
        };
        assert_eq!(
            read_doc_opt(&mut gate, &mut seq, doc_owner_held, None).as_deref(),
            Some("owner only doc")
        );
        assert_eq!(
            read_doc_opt(&mut gate, &mut seq, doc_edit_rdr, None).as_deref(),
            Some("owner only edit doc")
        );
        assert_eq!(
            read_doc_opt(&mut gate, &mut seq, doc_owner_held, for_bob),
            None
        );
        assert_eq!(
            read_doc_opt(&mut gate, &mut seq, doc_edit_rdr, for_bob),
            None
        );
        assert_eq!(
            read_doc_opt(&mut gate, &mut seq, doc_both_held, for_bob).as_deref(),
            Some("shared held doc")
        );

        let read_doc_at = |gate: &mut Gate, seq: &mut u64, eid: EntityId, fw: Option<Holder>| {
            call_owner(
                gate,
                seq,
                READ_DOCUMENT_AT,
                room_place,
                fw,
                ActInput {
                    args: postcard::to_allocvec(&DocumentAt {
                        document: DocumentId::head(eid),
                        at: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            )
        };
        let doc_at_owner = done_bytes(
            read_doc_at(&mut gate, &mut seq, doc_owner_held, None),
            "read_document_at owner",
        );
        assert_eq!(
            postcard::from_bytes::<Option<DocumentSeen>>(&doc_at_owner)
                .unwrap()
                .unwrap()
                .text,
            "owner only doc"
        );
        assert!(matches!(
            read_doc_at(&mut gate, &mut seq, doc_owner_held, for_bob),
            CallAnswer::Refused { ref refusal, .. } if refusal.word == core_memory::words::NOT_SHOWN
        ));
        assert!(matches!(
            read_doc_at(&mut gate, &mut seq, doc_edit_rdr, for_bob),
            CallAnswer::Refused { ref refusal, .. } if refusal.word == core_memory::words::NOT_SHOWN
        ));
        let doc_at_both = done_bytes(
            read_doc_at(&mut gate, &mut seq, doc_both_held, for_bob),
            "read_document_at both",
        );
        assert_eq!(
            postcard::from_bytes::<Option<DocumentSeen>>(&doc_at_both)
                .unwrap()
                .unwrap()
                .text,
            "shared held doc"
        );

        let viewer_call = |gate: &mut Gate, seq: &mut u64, key: &RowKey, fw: Option<Holder>| {
            call_owner(
                gate,
                seq,
                VOUTER,
                room_place,
                fw,
                ActInput {
                    args: postcard::to_allocvec(key).unwrap(),
                    ..ActInput::default()
                },
            )
        };
        assert!(matches!(
            viewer_call(&mut gate, &mut seq, &rk_rdr_owner, None),
            CallAnswer::Done { .. }
        ));
        assert!(matches!(
            viewer_call(&mut gate, &mut seq, &rk_rdr_owner, for_bob),
            CallAnswer::Refused { ref refusal, .. } if refusal.word == VNOT_VIS
        ));
        assert!(matches!(
            viewer_call(&mut gate, &mut seq, &rk_hold_owner, for_bob),
            CallAnswer::Refused { ref refusal, .. } if refusal.word == VNOT_VIS
        ));
        assert!(matches!(
            viewer_call(&mut gate, &mut seq, &rk_rdr_both, for_bob),
            CallAnswer::Done { .. }
        ));
        assert!(matches!(
            viewer_call(&mut gate, &mut seq, &rk_hold_both, for_bob),
            CallAnswer::Done { .. }
        ));

        let check_enforcer = |gate: &mut Gate,
                              holders: &[Holder],
                              force_empty: bool,
                              served_key: &RowKey,
                              profile: DisclosureProfile|
         -> Result<(), Refusal> {
            let t = Times {
                recording: Moment(3_000),
                authority: Moment(3_000),
            };
            let read = gate.read_state(t);
            let dummy_view = NarrowedView::new(
                &read,
                BodyOf::Pack(VPACK),
                Reader::Everything {
                    reader: owner_id,
                    at: t.authority,
                },
                Vec::new(),
            );
            let pf = Box::new(PortFacts {
                act: ActHeader {
                    call: CallId::of(&[b"direct-vr"]),
                    verb: VOUTER,
                    actor: Holder::person(owner_id),
                    for_whom: Holder::person(bob_id),
                    origin: Origin::Host,
                    place: room_place,
                    under: Vec::new(),
                    proved: None,
                },
                clock_enrolled: false,
                declared: Vec::new(),
                route: None,
                shown: Box::new(Vec::new),
                read: Box::new(Vec::new),
                gives: Box::new(|_| false),
                own_work: false,
                in_outcome: false,
                on_the_way: OnTheWay {
                    asked: holders.to_vec(),
                    power: powers::READ,
                    reach: Reach::At(room_place),
                },
                audience: Vec::new(),
                proved_destination_places: Vec::new(),
                memory: dummy_view.memory_admitting(crate::memory_door::ImportFacts {
                    machine: gate.machine,
                    owners: vec![owner_id],
                    judged: powers::READ,
                    by_a_body: false,
                    decides_owners_texts: false,
                }),
                owners: Box::new(move || vec![owner_id]),
                cover: None,
                hold: None,
                pricing: None,
                pack_holds_people_read: Box::new(|| false),
                artifact_file_place: Box::new(|_, _| None),
                readers_cover_place: Box::new(|_| true),
            });
            let mut calls = GateCalls::new(
                gate,
                VPACK,
                CallId::of(&[b"direct-vr"]),
                Id::of(P, &[b"direct-vr-req"]),
                holders,
                true,
                FirstProof::default(),
                Some(Holder::person(bob_id)),
                room_place,
                t,
                None,
                None,
                pf,
            );
            if force_empty {
                calls.caller_program = Some(&[]);
            }
            let served = vec![InnerRead {
                served: vec![served_key.clone()],
                sources: Sources::Proved(Vec::new()),
                read_bytes: false,
                floor: None,
                held_from_helper: false,
            }];
            enforce_served_viewer_read(&calls, &VINNER, &room_place, &[], &served, profile)
        };

        let multi = [Holder::person(owner_id), Holder::person(bob_id)];
        let err_secondary = check_enforcer(
            &mut gate,
            &multi,
            false,
            &rk_rdr_owner,
            DisclosureProfile::MeetAllReaders,
        )
        .expect_err("enforce_served_viewer_read must deny row.readers excluding secondary holder");
        assert_eq!(err_secondary.word, core_scope::words::AUDIENCE_WIDER);

        let err_empty = check_enforcer(
            &mut gate,
            &multi,
            true,
            &rk_rdr_both,
            DisclosureProfile::MeetAllReaders,
        )
        .expect_err("enforce_served_viewer_read must fail closed when holder_scopes is empty");
        assert_eq!(err_empty.word, core_scope::words::AUDIENCE_WIDER);

        check_enforcer(
            &mut gate,
            &multi,
            false,
            &rk_rdr_both,
            DisclosureProfile::MeetAllReaders,
        )
        .expect("enforce_served_viewer_read admits row.readers naming all holders");
    }

    const MH_PURPOSE: Purpose = Purpose::new("test.gate.view_read.multi_holder_fixes");
    const MH_PACK: Name = Name::new("mhfix");
    const MH_NOTE_KIND: Name = Name::new("mhfix.note");
    const MH_PAGE_KIND: Name = Name::new("mhfix.page");

    struct NoteSpec<'a> {
        who: Id,
        origin: Vec<u8>,
        text: &'a str,
        band: u8,
        when: u64,
        written_from: Vec<RowKey>,
        readers: Option<Readers>,
        holders: Option<Holders>,
    }

    struct DocSpec<'a> {
        who: Id,
        tag: &'a str,
        label: &'a str,
        text: &'a str,
        when: u64,
        entity_readers: Option<Readers>,
        edit_readers: Option<Readers>,
    }

    struct MultiHolderFixture {
        _dir: tempfile::TempDir,
        gate: Gate,
        owner_key: core_secret::KeyHandle,
        owner_id: Id,
        room_place: Place,
        room_id: Id,
        note_kind: KindDecl,
        page_kind: KindDecl,
        seq: u64,
    }

    impl MultiHolderFixture {
        fn new() -> Self {
            let mut decl = Declaration::new(MH_PACK, Version::new(1, 0, 0));
            decl.body = BodyForm::Compiled;
            let mut note_decl = KindDecl::new(MH_NOTE_KIND, TABLE_RECORD, Shape::Record);
            note_decl.indexed = Indexed {
                words: true,
                vector: false,
                graph: false,
            };
            let mut page_decl = KindDecl::new(
                MH_PAGE_KIND,
                core_rows::memory::TABLE_ENTITY,
                Shape::Entity {
                    document: Some(core_rows::store::DocumentForm::Text),
                },
            );
            page_decl.indexed = Indexed {
                words: true,
                vector: false,
                graph: false,
            };
            decl.kinds = vec![note_decl, page_decl];

            struct EmptyBody(Pin);
            impl CompiledBody for EmptyBody {
                fn pin(&self) -> Pin {
                    self.0.clone()
                }
                fn call(
                    &self,
                    _: &Name,
                    _: &ActContext,
                    _: &dyn View,
                    _: &[u8],
                    _: &dyn CoreCalls,
                ) -> Result<Answer, Refusal> {
                    Ok(Answer::default())
                }
                fn hook(
                    &self,
                    _: &Name,
                    _: &ActContext,
                    _: &dyn View,
                    _: &HookPoint,
                ) -> Result<Vec<HookOutcome>, Refusal> {
                    Ok(Vec::new())
                }
            }

            let dir = tempfile::tempdir().expect("tempdir");
            let gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(dir.path().join("vault")),
                keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
                compiled: vec![decl.clone()],
                bodies: vec![Arc::new(EmptyBody(decl.pin()))],
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: Times {
                    recording: Moment(1_000),
                    authority: Moment(1_000),
                },
            })
            .expect("gate opens");
            let owner_key = gate.signing_key.expect("owner key");
            let owner_id = gate.folded.owners()[0].0;
            let whole = vault_place();
            let room_place = Place {
                relationship: Axis::One(Id::of(MH_PURPOSE, &[b"room"])),
                ..whole
            };

            let mut fx = Self {
                _dir: dir,
                gate,
                owner_key,
                owner_id,
                room_place,
                room_id: Id::of(MH_PURPOSE, &[b"placeholder"]),
                note_kind: KindDecl::new(MH_NOTE_KIND, TABLE_RECORD, Shape::Record),
                page_kind: KindDecl::new(
                    MH_PAGE_KIND,
                    core_rows::memory::TABLE_ENTITY,
                    Shape::Entity {
                        document: Some(core_rows::store::DocumentForm::Text),
                    },
                ),
                seq: 2_000,
            };

            let inst = fx.call_as(
                fx.owner_key,
                core_pack::verbs::INSTALL,
                whole,
                None,
                ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
            fx.seq += 10;
            let _ = fx.gate.tick(
                Times {
                    recording: Moment(fx.seq),
                    authority: Moment(fx.seq),
                },
                TickBudget::default(),
            );

            let mk_out = Self::done_bytes(
                fx.call_as(
                    fx.owner_key,
                    MAKE_ROOM,
                    whole,
                    None,
                    ActInput {
                        place: Some(room_place),
                        args: postcard::to_allocvec(&Nothing).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "make_room",
            );
            fx.room_id = postcard::from_bytes(&mk_out).expect("room id");
            fx.note_kind = fx
                .gate
                .tables
                .kinds
                .get(&MH_NOTE_KIND)
                .expect("note kind")
                .clone();
            fx.page_kind = fx
                .gate
                .tables
                .kinds
                .get(&MH_PAGE_KIND)
                .expect("page kind")
                .clone();
            fx
        }

        fn done_bytes(ans: CallAnswer, label: &str) -> Vec<u8> {
            match ans {
                CallAnswer::Done { output, .. } => output,
                other => panic!("{label}: expected Done, got {other:?}"),
            }
        }

        fn call_as(
            &mut self,
            signer: core_secret::KeyHandle,
            verb: Name,
            place: Place,
            for_whom: Option<Holder>,
            input_frame: ActInput,
        ) -> CallAnswer {
            self.seq += 10;
            let t = Times {
                recording: Moment(self.seq),
                authority: Moment(self.seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &self.seq.to_le_bytes()]);
            let msg = self.gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: self.gate.keystore.public(&signer).expect("pub"),
                    signature: self
                        .gate
                        .keystore
                        .sign(&signer, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom,
                place,
            };
            self.gate.call(req, t)
        }

        fn add_member(
            &mut self,
            label: &str,
            enrol_key: bool,
            granted_powers: &[Name],
        ) -> (Id, Option<core_secret::KeyHandle>) {
            let whole = vault_place();
            let inv_out = Self::done_bytes(
                self.call_as(
                    self.owner_key,
                    INVITE,
                    whole,
                    None,
                    ActInput {
                        args: postcard::to_allocvec(&InviteArgs {
                            kind: PersonKind::Human,
                            label: label.into(),
                            lasts: 600_000,
                            by_link: false,
                            asks_account: false,
                        })
                        .unwrap(),
                        ..ActInput::default()
                    },
                ),
                "invite",
            );
            let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
            let person_id = invited.person.0;
            let acc = self.call_as(
                self.owner_key,
                ACCEPT,
                whole,
                None,
                ActInput {
                    args: postcard::to_allocvec(&InvitationArgs {
                        invitation: invited.invitation,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");

            let key_handle = if enrol_key {
                use crate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs};
                use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};

                let key = self.gate.keystore.generate();
                let public = self.gate.keystore.public(&key).expect("new key pub");
                let msg = possession_message(
                    self.gate.folded.vault.vault(),
                    invited.person,
                    public,
                    KeyClass::Device,
                );
                let possession = self
                    .gate
                    .keystore
                    .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
                    .expect("possession sig");
                let enrol_ans = self.call_as(
                    self.owner_key,
                    ENROL_KEY,
                    whole,
                    None,
                    ActInput {
                        args: postcard::to_allocvec(&EnrolKeyArgs {
                            person: invited.person,
                            key: public,
                            class: KeyClass::Device,
                            possession: Some(possession),
                        })
                        .unwrap(),
                        ..ActInput::default()
                    },
                );
                let held = match enrol_ans {
                    CallAnswer::Held { held, .. } => held,
                    other => panic!("enrol_key expected Held, got {other:?}"),
                };
                self.seq += 10;
                let t = Times {
                    recording: Moment(self.seq),
                    authority: Moment(self.seq),
                };
                let owner_key = self.owner_key;
                let confirm_tag = format!("confirm-key-{label}-{}", self.seq);
                let confirmed =
                    crate::walk::bench::confirm_held(&mut self.gate, &held, t, |gate, a, t| {
                        let call = CallId::of(&[confirm_tag.as_bytes()]);
                        let message = gate.challenge_for(call, t).message();
                        let presented = Presented::Key {
                            key: gate.keystore.public(&owner_key).expect("owner pub"),
                            signature: gate
                                .keystore
                                .sign(
                                    &owner_key,
                                    core_people::proof::PURPOSE_CALLER_PROOF,
                                    &message,
                                )
                                .expect("owner sig"),
                        };
                        let input = ActInput {
                            args: postcard::to_allocvec(a).expect("answer encodes"),
                            ..ActInput::default()
                        }
                        .encode();
                        gate.call(
                            CallReq {
                                call,
                                verb: Name::new("checkin.answer"),
                                input,
                                presented,
                                for_whom: None,
                                place: whole,
                            },
                            t,
                        )
                    });
                assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
                Some(key)
            } else {
                None
            };

            let add = self.call_as(
                self.owner_key,
                ADD_TO_ROOM,
                whole,
                None,
                ActInput {
                    place: Some(self.room_place),
                    args: postcard::to_allocvec(&RoomAdd {
                        room: self.room_id,
                        who: person_id,
                        history: History::Full,
                        role: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(add, CallAnswer::Done { .. }),
                "add_to_room: {add:?}"
            );

            let give = self.call_as(
                self.owner_key,
                GIVE,
                whole,
                None,
                ActInput {
                    args: postcard::to_allocvec(&core_grant::fold::Give {
                        holder: Holder::person(person_id),
                        role: None,
                        powers: granted_powers.iter().cloned().collect(),
                        reach: Reach::At(self.room_place),
                        kind: core_grant::GrantKind::Ordinary,
                        line_maxima: BTreeMap::new(),
                        widens: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(give, CallAnswer::Done { .. }), "give: {give:?}");

            (person_id, key_handle)
        }

        fn apply_and_refold(&mut self, who: Id, batch: Batch, when: u64, tag: &str) {
            let stamp = Stamp {
                who,
                when: Moment(when),
                basis: Id::of(MH_PURPOSE, &[tag.as_bytes()]),
                machine: self.gate.machine,
            };
            let committed = self
                .gate
                .writer
                .handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
            let snap = self.gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let mut folded = self
                .gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &self.gate.tables,
                            times: t,
                            machine: self.gate.machine,
                            copy: &self.gate.copy,
                        },
                    )
                })
                .expect("refold");
            folded.store_seq = committed.seq;
            self.gate.folded = Arc::new(folded);
        }

        fn put_private_thread_turn(&mut self, starter: Id, tag: &str, when: u64) -> RowKey {
            use core_rows::conversation::{
                ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN,
                TurnBody, TurnId, Within, conversation_key, turn_key,
            };
            use core_scope::thread::PrivateThread;
            use core_scope::{Actor, ActorKind, KIND_THREAD_AUDIENCE, TABLE_THREAD};

            let thread_id = Id::of(MH_PURPOSE, &[b"thread", tag.as_bytes()]);
            let actor = Actor {
                who: starter,
                kind: ActorKind::Human,
            };
            let thread = PrivateThread::start(
                thread_id,
                self.room_id,
                self.room_place,
                &actor,
                Moment(when.saturating_sub(20)),
            )
            .expect("start thread")
            .roster;
            let conversation = ConversationId::of(&[b"conv", tag.as_bytes()]);
            let tkey = turn_key(conversation, TurnId::of(&[b"turn", tag.as_bytes()]));
            let conv_body = ConversationBody {
                person: starter,
                at: Moment(when),
                level: level::PRIVATE,
                within: Some(Within::Thread(thread_id)),
                kept: Vec::new(),
            };
            let turn_body = TurnBody {
                conversation,
                session: SessionId::of(&[b"sess", tag.as_bytes()]),
                author: starter,
                at: Moment(when),
                follows: None,
                thread: None,
                text: format!("kept turn {tag}"),
                level: level::PRIVATE,
                kept: Vec::new(),
            };
            let batch = Batch::new()
                .put(Draft::new(
                    RowKey::by_id(TABLE_THREAD, thread_id),
                    KIND_THREAD_AUDIENCE,
                    self.room_place,
                    thread.to_bytes(),
                ))
                .put(
                    Draft::in_form(
                        conversation_key(conversation),
                        TABLE_CONVERSATION,
                        self.room_place,
                        &conv_body,
                    )
                    .expect("conv encodes"),
                )
                .put(
                    Draft::in_form(tkey.clone(), TABLE_TURN, self.room_place, &turn_body)
                        .expect("turn encodes"),
                );
            self.apply_and_refold(starter, batch, when, tag);
            tkey
        }

        fn put_note(&mut self, spec: NoteSpec<'_>) -> RowKey {
            let wcx = WriteContext {
                writer: Writer {
                    id: spec.who,
                    class: WriterClass::Human,
                },
                at: Moment(spec.when),
            };
            let (rid, batch) = core_memory::put_record(
                &self.gate.store.snapshot(),
                &self.note_kind,
                &wcx,
                NewRecord {
                    place: self.room_place,
                    text: spec.text.into(),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: spec.band,
                    written_from: spec.written_from,
                    origin: spec.origin,
                    occurred: None,
                },
            )
            .expect("put_record");
            self.apply_and_refold(spec.who, batch, spec.when, &format!("note-{}", spec.when));
            let rk = core_rows::memory::record_key(rid);
            if spec.readers.is_some() || spec.holders.is_some() {
                let mut side = Batch::new();
                if let Some(rdr) = spec.readers {
                    let row = self.gate.store.snapshot().get(&rk).expect("row");
                    side = side.put(
                        Draft::new(rk.clone(), row.kind, row.place, row.body)
                            .with_readers(Some(rdr)),
                    );
                }
                if let Some(h) = spec.holders {
                    side = side.put(Draft::of(
                        core_memory::holders_key(&rk),
                        core_rows::memory::KIND_HOLDERS,
                        self.room_place,
                        &h,
                    ));
                }
                self.apply_and_refold(
                    spec.who,
                    side,
                    spec.when + 1,
                    &format!("note-side-{}", spec.when),
                );
            }
            rk
        }

        fn put_doc(&mut self, spec: DocSpec<'_>) -> EntityId {
            let wcx = WriteContext {
                writer: Writer {
                    id: spec.who,
                    class: WriterClass::Human,
                },
                at: Moment(spec.when),
            };
            let (eid, batch) = core_memory::put_entity_with_document(
                &self.gate.store.snapshot(),
                &|_: &RowKey| true,
                &self.page_kind,
                &wcx,
                NewEntity {
                    origin: format!("act-doc-{}-{}", spec.tag, spec.when).into_bytes(),
                    place: self.room_place,
                    label: spec.label.into(),
                    fields: BTreeMap::new(),
                    level: level::PRIVATE,
                    document: Some(spec.text.into()),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )
            .expect("put_entity_with_document");
            self.apply_and_refold(spec.who, batch, spec.when, spec.tag);
            let ekey = core_memory::entity_key(eid);
            if let Some(rdr) = spec.entity_readers {
                let row = self.gate.store.snapshot().get(&ekey).expect("entity row");
                self.apply_and_refold(
                    spec.who,
                    Batch::new().put(
                        Draft::new(ekey, row.kind, row.place, row.body).with_readers(Some(rdr)),
                    ),
                    spec.when + 1,
                    &format!("{}-ent-rdr", spec.tag),
                );
            }
            if let Some(rdr) = spec.edit_readers {
                let edits = self
                    .gate
                    .store
                    .snapshot()
                    .scan(&TABLE_DOCUMENT, &eid.0.to_stored());
                assert!(!edits.is_empty(), "doc edit exists");
                let (ek, erow) = edits[0].clone();
                self.apply_and_refold(
                    spec.who,
                    Batch::new().put(
                        Draft::new(
                            RowKey::new(TABLE_DOCUMENT, ek),
                            erow.kind,
                            erow.place,
                            erow.body,
                        )
                        .with_readers(Some(rdr)),
                    ),
                    spec.when + 2,
                    &format!("{}-edit-rdr", spec.tag),
                );
            }
            eid
        }

        fn read_row(
            &mut self,
            signer: core_secret::KeyHandle,
            key: &RowKey,
            for_whom: Option<Holder>,
        ) -> Option<SeenRow> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    READ_ROW,
                    self.room_place,
                    for_whom,
                    ActInput {
                        args: postcard::to_allocvec(key).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_row",
            );
            postcard::from_bytes(&out).expect("decode Option<SeenRow>")
        }

        fn read_by_kind(
            &mut self,
            signer: core_secret::KeyHandle,
            kind: Name,
            limit: u32,
            for_whom: Option<Holder>,
        ) -> Vec<SeenRow> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    READ_BY_KIND,
                    self.room_place,
                    for_whom,
                    ActInput {
                        args: postcard::to_allocvec(&KindSelection { kind, limit }).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_by_kind",
            );
            postcard::from_bytes(&out).expect("decode Vec<SeenRow>")
        }

        fn read_by_place(
            &mut self,
            signer: core_secret::KeyHandle,
            table: Name,
            limit: u32,
            for_whom: Option<Holder>,
        ) -> Vec<SeenRow> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    READ_BY_PLACE,
                    self.room_place,
                    for_whom,
                    ActInput {
                        place: Some(self.room_place),
                        args: postcard::to_allocvec(&TableSelection { table, limit }).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_by_place",
            );
            postcard::from_bytes(&out).expect("decode Vec<SeenRow>")
        }

        fn read_by_time(
            &mut self,
            signer: core_secret::KeyHandle,
            table: Name,
            limit: u32,
            for_whom: Option<Holder>,
        ) -> Vec<SeenRow> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    READ_BY_TIME,
                    self.room_place,
                    for_whom,
                    ActInput {
                        args: postcard::to_allocvec(&TimeSelection {
                            table,
                            written: Window::ALWAYS,
                            limit,
                        })
                        .unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_by_time",
            );
            postcard::from_bytes(&out).expect("decode Vec<SeenRow>")
        }

        fn read_document(
            &mut self,
            signer: core_secret::KeyHandle,
            eid: EntityId,
            for_whom: Option<Holder>,
        ) -> Option<String> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    READ_DOCUMENT,
                    self.room_place,
                    for_whom,
                    ActInput {
                        args: postcard::to_allocvec(&eid).unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.read_document",
            );
            postcard::from_bytes(&out).expect("decode Option<String>")
        }

        fn read_document_at(
            &mut self,
            signer: core_secret::KeyHandle,
            eid: EntityId,
            for_whom: Option<Holder>,
        ) -> CallAnswer {
            self.call_as(
                signer,
                READ_DOCUMENT_AT,
                self.room_place,
                for_whom,
                ActInput {
                    args: postcard::to_allocvec(&DocumentAt {
                        document: DocumentId::head(eid),
                        at: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            )
        }

        fn search(
            &mut self,
            signer: core_secret::KeyHandle,
            words: &str,
            tables: Vec<Name>,
            limit: u32,
            for_whom: Option<Holder>,
        ) -> Vec<SearchHit> {
            let out = Self::done_bytes(
                self.call_as(
                    signer,
                    SEARCH,
                    self.room_place,
                    for_whom,
                    ActInput {
                        args: postcard::to_allocvec(&SearchQuery {
                            words: Some(words.into()),
                            vector: None,
                            tables,
                            limit,
                            inside: vec![self.room_place],
                        })
                        .unwrap(),
                        ..ActInput::default()
                    },
                ),
                "memory.search",
            );
            postcard::from_bytes(&out).expect("decode Vec<SearchHit>")
        }
    }

    fn origins_matching(prefix: &str, count: usize, pred: impl Fn(u8) -> bool) -> Vec<Vec<u8>> {
        let mut out = Vec::with_capacity(count);
        for i in 0u64..10_000 {
            let origin = format!("{prefix}-{i}").into_bytes();
            let rid = core_memory::shapes::record_id(&MH_NOTE_KIND, &origin);
            if pred(rid.0.to_stored()[1]) {
                out.push(origin);
                if out.len() == count {
                    return out;
                }
            }
        }
        panic!("could not find {count} origins for {prefix}");
    }

    #[test]
    fn non_owner_acting_for_owner_preserves_owner_access_across_memory_reads() {
        use core_rows::memory::{EntityBody, TABLE_ENTITY};

        let mut fx = MultiHolderFixture::new();
        let (alice_id, alice_key_opt) = fx.add_member("alice", true, &[powers::READ, powers::WORK]);
        let alice_key = alice_key_opt.expect("alice key enrolled");
        let for_owner = Some(Holder::person(fx.owner_id));

        // Kept private thread where alice is rostered and Owner is NOT explicitly rostered.
        let alice_turn = fx.put_private_thread_turn(alice_id, "alice-kept-thread", 2_140);

        let rk_hold_alice = fx.put_note(NoteSpec {
            who: alice_id,
            origin: b"alice-hold-origin".to_vec(),
            text: "topaz alice holders row",
            band: level::PRIVATE,
            when: 2_200,
            written_from: Vec::new(),
            readers: None,
            holders: Some(Holders::of_writer(alice_id)),
        });
        let rk_rdr_alice = fx.put_note(NoteSpec {
            who: alice_id,
            origin: b"alice-rdr-origin".to_vec(),
            text: "topaz alice named readers row",
            band: level::PRIVATE,
            when: 2_210,
            written_from: Vec::new(),
            readers: Some(Readers::named([alice_id])),
            holders: None,
        });
        let rk_sealed_alice = fx.put_note(NoteSpec {
            who: alice_id,
            origin: b"alice-sealed-origin".to_vec(),
            text: "topaz alice sealed row",
            band: level::SEALED,
            when: 2_220,
            written_from: Vec::new(),
            readers: None,
            holders: None,
        });
        let rk_kept_alice = fx.put_note(NoteSpec {
            who: alice_id,
            origin: b"alice-kept-origin".to_vec(),
            text: "topaz alice kept thread derived row",
            band: level::PRIVATE,
            when: 2_230,
            written_from: vec![alice_turn],
            readers: None,
            holders: None,
        });
        let rk_open_alice = fx.put_note(NoteSpec {
            who: alice_id,
            origin: b"alice-open-origin".to_vec(),
            text: "topaz alice open row",
            band: level::PRIVATE,
            when: 2_240,
            written_from: Vec::new(),
            readers: None,
            holders: None,
        });
        let doc_alice = fx.put_doc(DocSpec {
            who: alice_id,
            tag: "alice-doc",
            label: "topaz alice doc entity",
            text: "alice private document content",
            when: 2_250,
            entity_readers: Some(Readers::named([alice_id])),
            edit_readers: Some(Readers::named([alice_id])),
        });
        let ekey_alice = core_memory::entity_key(doc_alice);

        // 1. memory.read_row: exact parity between alice alone and alice acting for Owner.
        for key in [
            &rk_hold_alice,
            &rk_rdr_alice,
            &rk_sealed_alice,
            &rk_kept_alice,
            &rk_open_alice,
            &ekey_alice,
        ] {
            let alone = fx.read_row(alice_key, key, None);
            let acting_for_owner = fx.read_row(alice_key, key, for_owner);
            assert_eq!(
                acting_for_owner.as_ref().map(|r| &r.key),
                alone.as_ref().map(|r| &r.key),
                "read_row parity failed for {key:?}"
            );
            if *key != rk_sealed_alice {
                assert!(alone.is_some(), "alice alone must read her own row {key:?}");
            }
            if *key == ekey_alice {
                let tv_alone = alone
                    .expect("alone entity")
                    .row
                    .read::<EntityBody>()
                    .expect("body")
                    .text_version;
                let tv_for_owner = acting_for_owner
                    .expect("for_owner entity")
                    .row
                    .read::<EntityBody>()
                    .expect("body")
                    .text_version;
                assert!(tv_alone.is_some(), "alice alone gets text_version");
                assert_eq!(
                    tv_for_owner, tv_alone,
                    "alice acting for Owner must preserve entity text_version"
                );
            }
        }

        let key_set =
            |rows: Vec<SeenRow>| -> BTreeSet<RowKey> { rows.into_iter().map(|r| r.key).collect() };

        // 2. memory.read_by_kind
        let kind_alone = key_set(fx.read_by_kind(alice_key, MH_NOTE_KIND, 0, None));
        let kind_for_owner = key_set(fx.read_by_kind(alice_key, MH_NOTE_KIND, 0, for_owner));
        assert_eq!(kind_for_owner, kind_alone, "read_by_kind NOTE parity");
        for expected in [
            &rk_hold_alice,
            &rk_rdr_alice,
            &rk_kept_alice,
            &rk_open_alice,
        ] {
            assert!(
                kind_for_owner.contains(expected),
                "missing {expected:?} in read_by_kind"
            );
        }
        let page_kind_alone = key_set(fx.read_by_kind(alice_key, MH_PAGE_KIND, 0, None));
        let page_kind_for_owner = key_set(fx.read_by_kind(alice_key, MH_PAGE_KIND, 0, for_owner));
        assert_eq!(
            page_kind_for_owner, page_kind_alone,
            "read_by_kind PAGE parity"
        );
        assert!(page_kind_for_owner.contains(&ekey_alice));

        // 3. memory.read_by_place
        let place_alone = key_set(fx.read_by_place(alice_key, TABLE_RECORD, 0, None));
        let place_for_owner = key_set(fx.read_by_place(alice_key, TABLE_RECORD, 0, for_owner));
        assert_eq!(place_for_owner, place_alone, "read_by_place RECORD parity");
        for expected in [
            &rk_hold_alice,
            &rk_rdr_alice,
            &rk_kept_alice,
            &rk_open_alice,
        ] {
            assert!(
                place_for_owner.contains(expected),
                "missing {expected:?} in read_by_place"
            );
        }
        let place_ent_for_owner = key_set(fx.read_by_place(alice_key, TABLE_ENTITY, 0, for_owner));
        assert!(place_ent_for_owner.contains(&ekey_alice));

        // 4. memory.read_by_time
        let time_alone = key_set(fx.read_by_time(alice_key, TABLE_RECORD, 0, None));
        let time_for_owner = key_set(fx.read_by_time(alice_key, TABLE_RECORD, 0, for_owner));
        assert_eq!(time_for_owner, time_alone, "read_by_time RECORD parity");
        for expected in [
            &rk_hold_alice,
            &rk_rdr_alice,
            &rk_kept_alice,
            &rk_open_alice,
        ] {
            assert!(
                time_for_owner.contains(expected),
                "missing {expected:?} in read_by_time"
            );
        }
        let time_ent_for_owner = key_set(fx.read_by_time(alice_key, TABLE_ENTITY, 0, for_owner));
        assert!(time_ent_for_owner.contains(&ekey_alice));

        // 5. memory.read_document
        assert_eq!(
            fx.read_document(alice_key, doc_alice, None).as_deref(),
            Some("alice private document content")
        );
        assert_eq!(
            fx.read_document(alice_key, doc_alice, for_owner).as_deref(),
            Some("alice private document content")
        );

        // 6. memory.read_document_at
        let at_alone_bytes = MultiHolderFixture::done_bytes(
            fx.read_document_at(alice_key, doc_alice, None),
            "read_document_at alice alone",
        );
        let at_for_owner_bytes = MultiHolderFixture::done_bytes(
            fx.read_document_at(alice_key, doc_alice, for_owner),
            "read_document_at alice for_owner",
        );
        assert_eq!(
            postcard::from_bytes::<Option<DocumentSeen>>(&at_for_owner_bytes)
                .unwrap()
                .unwrap()
                .text,
            postcard::from_bytes::<Option<DocumentSeen>>(&at_alone_bytes)
                .unwrap()
                .unwrap()
                .text
        );

        // 7. memory.search: exact parity between alice alone and alice acting for Owner,
        // including the kept-thread row where Owner relies on owner_access.
        let search_alone: BTreeSet<RowKey> = fx
            .search(alice_key, "topaz", vec![TABLE_RECORD], 20, None)
            .into_iter()
            .map(|h| h.key)
            .collect();
        let search_for_owner: BTreeSet<RowKey> = fx
            .search(alice_key, "topaz", vec![TABLE_RECORD], 20, for_owner)
            .into_iter()
            .map(|h| h.key)
            .collect();
        assert_eq!(search_for_owner, search_alone, "memory.search parity");
        assert!(search_for_owner.contains(&rk_open_alice));
        assert!(
            search_for_owner.contains(&rk_kept_alice),
            "kept-thread row admitted to alice must be searchable when alice acts for Owner"
        );
    }

    #[test]
    fn multi_holder_limit_filters_before_cut_and_hides_primary_only_rows_from_search() {
        let mut fx = MultiHolderFixture::new();
        let (bob_id, _) = fx.add_member("bob", false, &[powers::READ]);
        let for_bob = Some(Holder::person(bob_id));

        // Kept private thread where Owner is rostered and bob is NOT rostered.
        let owner_turn = fx.put_private_thread_turn(fx.owner_id, "owner-only-thread", 2_140);

        // Pick deterministic origins so EVERY Owner-only key sorts strictly BEFORE EVERY shared key.
        let low_origins = origins_matching("low-owner", 7, |b| b < 0x30);
        let high_origins = origins_matching("high-shared", 3, |b| b >= 0xc0);

        let rk_owner_rdr = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[0].clone(),
            text: "quartz quartz quartz quartz quartz owner readers",
            band: level::PRIVATE,
            when: 2_200,
            written_from: Vec::new(),
            readers: Some(Readers::named([fx.owner_id])),
            holders: None,
        });
        let rk_owner_hold = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[1].clone(),
            text: "quartz quartz quartz quartz quartz owner holders",
            band: level::PRIVATE,
            when: 2_210,
            written_from: Vec::new(),
            readers: None,
            holders: Some(Holders::of_writer(fx.owner_id)),
        });
        let rk_owner_kept_1 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[2].clone(),
            text: "quartz quartz quartz quartz quartz owner kept one",
            band: level::PRIVATE,
            when: 2_220,
            written_from: vec![owner_turn.clone()],
            readers: None,
            holders: None,
        });
        let rk_owner_kept_2 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[3].clone(),
            text: "quartz quartz quartz quartz quartz owner kept two",
            band: level::PRIVATE,
            when: 2_230,
            written_from: vec![owner_turn.clone()],
            readers: None,
            holders: None,
        });

        let rk_shared_open_1 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: high_origins[0].clone(),
            text: "quartz shared open alpha",
            band: level::PRIVATE,
            when: 2_240,
            written_from: Vec::new(),
            readers: None,
            holders: None,
        });
        let rk_shared_open_2 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: high_origins[1].clone(),
            text: "quartz shared open beta",
            band: level::PRIVATE,
            when: 2_250,
            written_from: Vec::new(),
            readers: None,
            holders: None,
        });
        let rk_shared_rdr = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: high_origins[2].clone(),
            text: "quartz shared readers gamma",
            band: level::PRIVATE,
            when: 2_260,
            written_from: Vec::new(),
            readers: Some(Readers::named([fx.owner_id, bob_id])),
            holders: None,
        });

        let owner_only: BTreeSet<RowKey> = [
            rk_owner_rdr.clone(),
            rk_owner_hold.clone(),
            rk_owner_kept_1.clone(),
            rk_owner_kept_2.clone(),
        ]
        .into_iter()
        .collect();
        let shared_all: BTreeSet<RowKey> = [
            rk_shared_open_1.clone(),
            rk_shared_open_2.clone(),
            rk_shared_rdr.clone(),
        ]
        .into_iter()
        .collect();
        let shared_open: BTreeSet<RowKey> = [rk_shared_open_1.clone(), rk_shared_open_2.clone()]
            .into_iter()
            .collect();

        assert!(
            owner_only.iter().max().unwrap() < shared_all.iter().min().unwrap(),
            "all Owner-only keys must sort ahead of all shared keys"
        );

        // Sanity check: in unnarrowed search for Owner alone, the high-TF Owner-only kept rows
        // genuinely rank AHEAD of the shared open rows.
        let owner_top2: BTreeSet<RowKey> = fx
            .search(fx.owner_key, "quartz", vec![TABLE_RECORD], 2, None)
            .into_iter()
            .map(|h| h.key)
            .collect();
        assert_eq!(
            owner_top2,
            BTreeSet::from([rk_owner_kept_1.clone(), rk_owner_kept_2.clone()]),
            "Owner-only high-TF rows must rank ahead of shared rows for Owner alone"
        );

        // Verify limit=1 and limit=2 never truncate below limit and never return Owner-only rows.
        for limit in [1u32, 2u32] {
            let by_kind = fx.read_by_kind(fx.owner_key, MH_NOTE_KIND, limit, for_bob);
            assert_eq!(by_kind.len(), limit as usize, "read_by_kind limit={limit}");
            for r in &by_kind {
                assert!(!owner_only.contains(&r.key));
                assert!(shared_all.contains(&r.key));
            }

            let by_place = fx.read_by_place(fx.owner_key, TABLE_RECORD, limit, for_bob);
            assert_eq!(
                by_place.len(),
                limit as usize,
                "read_by_place limit={limit}"
            );
            for r in &by_place {
                assert!(!owner_only.contains(&r.key));
                assert!(shared_all.contains(&r.key));
            }

            let by_time = fx.read_by_time(fx.owner_key, TABLE_RECORD, limit, for_bob);
            assert_eq!(by_time.len(), limit as usize, "read_by_time limit={limit}");
            for r in &by_time {
                assert!(!owner_only.contains(&r.key));
                assert!(shared_all.contains(&r.key));
            }

            let hits = fx.search(fx.owner_key, "quartz", vec![TABLE_RECORD], limit, for_bob);
            assert_eq!(hits.len(), limit as usize, "memory.search limit={limit}");
            for h in &hits {
                assert!(!owner_only.contains(&h.key));
                assert!(shared_open.contains(&h.key));
            }
        }

        // Capture BM25 scores for shared hits before adding more Owner-only rows.
        let hits_before = fx.search(fx.owner_key, "quartz", vec![TABLE_RECORD], 2, for_bob);
        let scores_before: Vec<(RowKey, u32)> = hits_before
            .iter()
            .map(|h| (h.key.clone(), h.score.to_bits()))
            .collect();
        assert_eq!(scores_before.len(), 2);

        // Add extra Owner-only rows containing the search term; BM25 scores for Owner acting
        // for_whom = bob must remain bit-for-bit identical (narrow-before-count/score parity).
        let _extra_kept_1 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[4].clone(),
            text: "quartz quartz quartz extra owner kept three",
            band: level::PRIVATE,
            when: 2_300,
            written_from: vec![owner_turn.clone()],
            readers: None,
            holders: None,
        });
        let _extra_kept_2 = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[5].clone(),
            text: "quartz quartz quartz extra owner kept four with longer body text",
            band: level::PRIVATE,
            when: 2_310,
            written_from: vec![owner_turn],
            readers: None,
            holders: None,
        });
        let _extra_rdr = fx.put_note(NoteSpec {
            who: fx.owner_id,
            origin: low_origins[6].clone(),
            text: "quartz quartz quartz extra owner readers five",
            band: level::PRIVATE,
            when: 2_320,
            written_from: Vec::new(),
            readers: Some(Readers::named([fx.owner_id])),
            holders: None,
        });

        let hits_after = fx.search(fx.owner_key, "quartz", vec![TABLE_RECORD], 2, for_bob);
        let scores_after: Vec<(RowKey, u32)> = hits_after
            .iter()
            .map(|h| (h.key.clone(), h.score.to_bits()))
            .collect();
        assert_eq!(
            scores_after, scores_before,
            "adding Owner-only rows must not perturb BM25 scores when acting for bob"
        );
    }

    #[test]
    fn multi_holder_document_edit_readers_and_third_judge_withhold_text_version_and_document() {
        use core_rows::memory::{EntityBody, TABLE_ENTITY};

        let mut fx = MultiHolderFixture::new();
        let (bob_id, _) = fx.add_member("bob", false, &[powers::READ]);
        let (carol_id, _) = fx.add_member("carol", false, &[powers::READ]);
        let for_bob = Some(Holder::person(bob_id));

        // Open entity readable by Owner, bob, and carol; edit.readers admits ONLY Owner.
        let doc_owner_only_edit = fx.put_doc(DocSpec {
            who: fx.owner_id,
            tag: "doc-edit-owner-only",
            label: "amber open entity owner edit",
            text: "amber owner only edit text",
            when: 2_200,
            entity_readers: None,
            edit_readers: Some(Readers::named([fx.owner_id])),
        });
        let ekey_owner_edit = core_memory::entity_key(doc_owner_only_edit);

        // Open entity readable by Owner, bob, and carol; edit.readers admits Owner and bob, excluding 3rd judge carol.
        let doc_two_holder_edit = fx.put_doc(DocSpec {
            who: fx.owner_id,
            tag: "doc-edit-two-holders",
            label: "amber open entity two holders",
            text: "amber two holder edit text",
            when: 2_220,
            entity_readers: None,
            edit_readers: Some(Readers::named([fx.owner_id, bob_id])),
        });
        let ekey_two_edit = core_memory::entity_key(doc_two_holder_edit);

        // (a) Owner acting for self still gets text_version and document text.
        let self_row = fx
            .read_row(fx.owner_key, &ekey_owner_edit, None)
            .expect("owner reads entity");
        assert!(
            self_row
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version
                .is_some(),
            "Owner acting for self must get text_version"
        );
        let self_hits = fx.search(fx.owner_key, "amber", vec![TABLE_ENTITY], 10, None);
        let self_hit = self_hits
            .iter()
            .find(|h| h.key == ekey_owner_edit)
            .expect("owner search finds entity");
        assert!(
            self_hit
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version
                .is_some(),
            "Owner acting for self must get text_version in search"
        );
        assert_eq!(
            fx.read_document(fx.owner_key, doc_owner_only_edit, None)
                .as_deref(),
            Some("amber owner only edit text")
        );
        let self_at = MultiHolderFixture::done_bytes(
            fx.read_document_at(fx.owner_key, doc_owner_only_edit, None),
            "read_document_at owner self",
        );
        assert_eq!(
            postcard::from_bytes::<Option<DocumentSeen>>(&self_at)
                .unwrap()
                .unwrap()
                .text,
            "amber owner only edit text"
        );

        // Owner acting for_whom = bob gets text_version == None in BOTH read_row and search,
        // None from read_document, and memory.not_shown from read_document_at.
        let bob_row = fx
            .read_row(fx.owner_key, &ekey_owner_edit, for_bob)
            .expect("open entity remains readable");
        assert_eq!(
            bob_row
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version,
            None,
            "memory.read_row must withhold text_version when edit.readers excludes bob"
        );
        let bob_hits = fx.search(fx.owner_key, "amber", vec![TABLE_ENTITY], 10, for_bob);
        let bob_hit = bob_hits
            .iter()
            .find(|h| h.key == ekey_owner_edit)
            .expect("open entity remains searchable");
        assert_eq!(
            bob_hit
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version,
            None,
            "memory.search must withhold text_version when edit.readers excludes bob"
        );
        assert_eq!(
            fx.read_document(fx.owner_key, doc_owner_only_edit, for_bob),
            None
        );
        assert!(matches!(
            fx.read_document_at(fx.owner_key, doc_owner_only_edit, for_bob),
            CallAnswer::Refused { ref refusal, .. } if refusal.word == core_memory::words::NOT_SHOWN
        ));

        // Positive check: when edit.readers names [owner, bob], Owner acting for bob sees text_version and document.
        let bob_allowed_row = fx
            .read_row(fx.owner_key, &ekey_two_edit, for_bob)
            .expect("open entity readable");
        assert!(
            bob_allowed_row
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version
                .is_some()
        );
        assert_eq!(
            fx.read_document(fx.owner_key, doc_two_holder_edit, for_bob)
                .as_deref(),
            Some("amber two holder edit text")
        );

        // Real 3-judge NarrowedView ([owner, bob, carol]): entity is open to all 3 judges, while
        // edit.readers = [owner, bob] excludes ONLY the 3rd judging holder carol.
        let t = Times {
            recording: Moment(3_000),
            authority: Moment(3_000),
        };
        let read = fx.gate.read_state(t);
        let role_table = core_grant::default_role_table();
        let owner_reader = judge::scope_of(&read, &Holder::person(fx.owner_id), &role_table);
        let bob_reader = judge::scope_of(&read, &Holder::person(bob_id), &role_table);
        let carol_reader = judge::scope_of(&read, &Holder::person(carol_id), &role_table);
        let worlds = BTreeSet::from([fx.room_place.world]);
        let met_scope = core_scope::reader::met_into_one(
            &owner_reader.value_over(&worlds),
            &[
                bob_reader.value_over(&worlds),
                carol_reader.value_over(&worlds),
            ],
        );
        let three_judge_view = NarrowedView::new(
            &read,
            BodyOf::Core,
            owner_reader,
            vec![bob_reader, carol_reader],
        )
        .judging_writes_by(&[true, true, true]);
        let edits = read
            .snapshot
            .scan(&TABLE_DOCUMENT, &doc_two_holder_edit.0.to_stored());
        assert_eq!(edits.len(), 1);
        let edit_key = RowKey::new(TABLE_DOCUMENT, edits[0].0.clone());
        assert!(
            !three_judge_view
                .callers_value(&ekey_two_edit)
                .expect("entity judged")
                .sights
                .is_empty(),
            "all 3 judges see open entity"
        );
        assert!(
            three_judge_view
                .callers_value(&edit_key)
                .expect("edit judged")
                .sights
                .is_empty(),
            "3rd judge carol denied on edit_key"
        );

        let cx = ActContext {
            actor: Holder::person(fx.owner_id),
            for_whom: Holder::person(fx.owner_id),
            place: fx.room_place,
            settings: [(core_grant::KEY_ROLE_TABLE, role_table)]
                .into_iter()
                .collect(),
            at: t.recording,
            act: Id::of(MH_PURPOSE, &[b"three-judge-act"]),
            scope: met_scope,
        };
        let facts = core_gate_read::types::CoreFacts {
            folded: &read.folded,
            tables: &read.tables,
            machine: read.machine,
            copy: read.copy,
            times: t,
            signer: None,
            large_bytes_of: &|_| Vec::new(),
            parent_fields: &[],
            called_by: None,
            children_in_vault: &|_, _| Vec::new(),
            live_held_of: &|_| Ok(BTreeSet::new()),
            grant_basis: core_decls::grant::GrantBasis::None,
            heard_rows: None,
            person_labels_of: &|_| None,
        };
        let all_verbs = crate::core_body::all();
        let run_verb = |verb: &Name, args: Vec<u8>| {
            let v = all_verbs
                .iter()
                .find(|v| &v.decl.name == verb)
                .expect("core verb");
            let frame = ActInput {
                args,
                ..ActInput::default()
            }
            .encode();
            (v.run)(&cx, &three_judge_view, &frame, &facts)
        };

        let doc_out: Option<String> = postcard::from_bytes(
            &run_verb(
                &READ_DOCUMENT,
                postcard::to_allocvec(&doc_two_holder_edit).unwrap(),
            )
            .expect("read_document ok")
            .output,
        )
        .expect("decode doc");
        assert_eq!(doc_out, None, "3rd judge must withhold read_document");

        let at_err = run_verb(
            &READ_DOCUMENT_AT,
            postcard::to_allocvec(&DocumentAt {
                document: DocumentId::head(doc_two_holder_edit),
                at: None,
            })
            .unwrap(),
        )
        .expect_err("3rd judge must refuse read_document_at");
        assert_eq!(at_err.word, core_memory::words::NOT_SHOWN);

        let row_out: Option<SeenRow> = postcard::from_bytes(
            &run_verb(&READ_ROW, postcard::to_allocvec(&ekey_two_edit).unwrap())
                .expect("read_row ok")
                .output,
        )
        .expect("decode row");
        assert_eq!(
            row_out
                .expect("open entity readable")
                .row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version,
            None,
            "3rd judge must withhold text_version in read_row"
        );

        let search_out: Vec<SearchHit> = postcard::from_bytes(
            &run_verb(
                &SEARCH,
                postcard::to_allocvec(&SearchQuery {
                    words: Some("amber".into()),
                    vector: None,
                    tables: vec![TABLE_ENTITY],
                    limit: 10,
                    inside: vec![fx.room_place],
                })
                .unwrap(),
            )
            .expect("search ok")
            .output,
        )
        .expect("decode search");
        let hit = search_out
            .into_iter()
            .find(|h| h.key == ekey_two_edit)
            .expect("open entity searchable");
        assert_eq!(
            hit.row
                .read::<EntityBody>()
                .expect("entity body")
                .text_version,
            None,
            "3rd judge must withhold text_version in search"
        );
    }
}
