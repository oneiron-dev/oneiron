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

impl<G: CallSource> GateCalls<'_, G> {
    pub(crate) fn disclosure_profile_in_force(&self) -> core_scope::disclosure::DisclosureProfile {
        let Ok(gate) = self.gate.try_borrow() else {
            return core_scope::disclosure::DisclosureProfile::MeetAllReaders;
        };
        crate::tables::disclosure_profile_in_force(&gate.snapshot(), &gate.tables().keys)
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::nested::tests::{core_facts, with_nested_call};
    use crate::call::tests::{
        args_frame, at, done, encode, held_of,
        rooted::{Caller, Vault, enrol_args, open_args},
    };
    use crate::core_body::part_a::memory::{
        DocumentAt, DocumentSeen, KindSelection, READ_BY_KIND, READ_BY_PLACE, READ_BY_TIME,
        READ_DOCUMENT, READ_DOCUMENT_AT, READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow,
        TableSelection, TimeSelection,
    };
    use crate::core_body::part_a::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
    use crate::core_body::part_b::grant::GIVE;
    use crate::core_body::part_b::people::ENROL_KEY;
    use crate::open::{OpenArgs, StoreAt, vault_place};
    use crate::types::{CallAnswer, CallId};
    use crate::view::{BodyOf, NarrowedView};
    use crate::walk::verbs::verbs;
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::{Holder, Reach, powers};
    use core_memory::shapes::{TABLE_DOCUMENT, TABLE_RECORD};
    use core_pack_api::{ActContext, Answer, BodyForm, Declaration, ShownTo, VerbDecl, Version};
    use core_rows::document::DocumentId;
    use core_rows::memory::{
        EntityBody, EntityId, Holders, NewEntity, NewRecord, Source, TABLE_ENTITY, WriteContext,
        Writer,
    };
    use core_rows::readers::Readers;
    use core_rows::scope::{Axis, Moment, Place, Window, level};
    use core_rows::store::{Batch, Change, Draft, Indexed, KindDecl, Shape, Stamp};
    use core_scope::disclosure::DisclosureProfile;
    use core_scope::log::History;
    use core_scope::reader::Sources;
    use core_secret::{KeyHandle, Keystore};
    use proofs_host::openings::at as frame_at;
    use serde::{Serialize, de::DeserializeOwned};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    const MH_PURPOSE: Purpose = Purpose::new("test.gate.view_read.multi_holder_fixes");
    const MH_PACK: Name = Name::new("mhfix");
    const NOTE: Name = Name::new("mhfix.note");
    const PAGE: Name = Name::new("mhfix.page");
    const OUTER: Name = Name::new("mhfix.outer");
    const INNER: Name = Name::new("mhfix.inner");
    const FORM: Name = Name::new("mhfix.form");
    const NOT_VISIBLE: Name = Name::new("mhfix.not_visible");

    #[derive(Clone, Copy)]
    struct SignedBy {
        key: KeyHandle,
        for_whom: Option<Holder>,
    }

    impl SignedBy {
        fn acting_for(self, who: Id) -> Self {
            Self {
                for_whom: Some(Holder::person(who)),
                ..self
            }
        }
    }

    enum Visibility {
        Open,
        Sealed,
        Named(Readers),
        Held(Holders),
        FromTurn(RowKey),
    }
    use Visibility::{FromTurn, Held, Named, Open, Sealed};

    struct Room {
        vault: Vault,
        owner: SignedBy,
        owner_id: Id,
        room_place: Place,
        room_id: Id,
        _dir: tempfile::TempDir,
    }

    impl Room {
        fn new() -> Self {
            let mut decl = Declaration::new(MH_PACK, Version::new(1, 0, 0));
            decl.body = BodyForm::Compiled;
            let mut note = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
            let mut page = KindDecl::new(
                PAGE,
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(core_rows::store::DocumentForm::Text),
                },
            );
            for kind in [&mut note, &mut page] {
                kind.indexed = Indexed {
                    words: true,
                    vector: false,
                    graph: false,
                };
            }
            let mut outer = VerbDecl::read(OUTER, FORM, FORM);
            outer.shows_to = ShownTo::Caller;
            decl.kinds = vec![note, page];
            decl.verbs = vec![outer, VerbDecl::read(INNER, FORM, FORM)];
            decl.runs_caller_program = vec![OUTER];
            decl.words.error_words = vec![NOT_VISIBLE];
            let body = verbs(decl.pin(), |call| {
                let frame: ActInput = postcard::from_bytes(call.input).unwrap();
                let key: RowKey = postcard::from_bytes(&frame.args).unwrap();
                let output = if *call.verb == OUTER {
                    call.core.read_as_viewer(&INNER, &args_frame(&key))?.output
                } else {
                    assert_eq!(*call.verb, INNER);
                    call.view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(NOT_VISIBLE, "row not visible"))?
                        .body
                };
                Ok(Answer {
                    output,
                    ..Answer::default()
                })
            });
            let dir = tempfile::tempdir().unwrap();
            let mut vault = Vault::installed(OpenArgs {
                times: at(2000),
                store: StoreAt::Folder(dir.path().join("vault")),
                keystore: Keystore::open(&dir.path().join("keys")).unwrap(),
                ..open_args(vec![decl], vec![Arc::new(body)])
            });
            let owner = SignedBy {
                key: vault.gate.signing_key.unwrap(),
                for_whom: None,
            };
            let owner_id = vault.owner.0;
            let room_place = Place {
                relationship: Axis::One(Id::of(MH_PURPOSE, &[b"room"])),
                ..vault_place()
            };
            let make = frame_at(room_place, &Nothing);
            let (bytes, _) = done(vault.call_at(MAKE_ROOM, make, vault_place()));
            Self {
                vault,
                owner,
                owner_id,
                room_place,
                room_id: postcard::from_bytes(&bytes).unwrap(),
                _dir: dir,
            }
        }

        fn add_member(&mut self, label: &str, granted: &[Name]) -> Id {
            let person = self.vault.admit(PersonKind::Human, label).0;
            let input = frame_at(
                self.room_place,
                &RoomAdd {
                    room: self.room_id,
                    who: person,
                    history: History::Full,
                    role: None,
                },
            );
            done(self.vault.call_at(ADD_TO_ROOM, input, vault_place()));
            done(self.vault.call(
                GIVE,
                &core_grant::fold::Give::new(
                    Holder::person(person),
                    None,
                    granted.iter().cloned().collect(),
                    Reach::At(self.room_place),
                    core_grant::GrantKind::Ordinary,
                ),
            ));
            person
        }

        fn enrol(&mut self, person: Id) -> SignedBy {
            let gate = &mut self.vault.gate;
            let key = gate.keystore.generate();
            let args = enrol_args(
                gate.folded.vault.vault(),
                core_people::PersonId(person),
                &gate.keystore,
                &key,
            );
            let (held, _) = held_of(self.vault.call(ENROL_KEY, &args));
            let time = self.vault.next_time();
            let confirmed = crate::walk::bench::confirm_held(
                &mut self.vault.gate,
                &held,
                time,
                |gate, args, t| {
                    Caller::Owner.call(
                        gate,
                        "confirm-key",
                        crate::core_body::part_b::checkin::ANSWER,
                        args_frame(args),
                        t,
                    )
                },
            );
            assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
            SignedBy {
                key,
                for_whom: None,
            }
        }

        fn apply_and_refold(&mut self, who: Id, batch: Batch, when: u64, tag: &str) {
            let gate = &mut self.vault.gate;
            self.vault.seq = self.vault.seq.max(when);
            let stamp = Stamp {
                who,
                when: Moment(when),
                basis: Id::of(MH_PURPOSE, &[tag.as_bytes()]),
                machine: gate.machine,
            };
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(batch, &stamp))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = at(when);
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

        fn restrict(&mut self, who: Id, key: &RowKey, when: u64, access: Visibility) {
            let draft = match access {
                Named(readers) => {
                    let row = self.vault.gate.store.snapshot().get(key).unwrap();
                    Draft::new(key.clone(), row.kind, row.place, row.body)
                        .with_readers(Some(readers))
                }
                Held(holders) => Draft::of(
                    core_memory::holders_key(key),
                    core_rows::memory::KIND_HOLDERS,
                    self.room_place,
                    &holders,
                ),
                Open | Sealed | FromTurn(_) => return,
            };
            self.apply_and_refold(
                who,
                Batch::new().put(draft),
                when,
                &format!("restriction-{when}"),
            );
        }

        fn note(
            &mut self,
            who: Id,
            when: u64,
            origin: Vec<u8>,
            text: &str,
            access: Visibility,
        ) -> RowKey {
            let (id, batch) = core_memory::put_record(
                &self.vault.gate.store.snapshot(),
                self.vault.gate.tables.kinds.get(&NOTE).unwrap(),
                &writer(who, when),
                NewRecord {
                    place: self.room_place,
                    text: text.into(),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: if matches!(access, Sealed) {
                        level::SEALED
                    } else {
                        level::PRIVATE
                    },
                    written_from: match &access {
                        FromTurn(key) => vec![key.clone()],
                        _ => vec![],
                    },
                    origin,
                    occurred: None,
                },
            )
            .unwrap();
            self.apply_and_refold(who, batch, when, &format!("note-{when}"));
            let key = core_rows::memory::record_key(id);
            self.restrict(who, &key, when + 1, access);
            key
        }

        fn document(
            &mut self,
            who: Id,
            when: u64,
            label: &str,
            text: &str,
            access: Visibility,
            edits: Option<Readers>,
        ) -> EntityId {
            let (id, batch) = core_memory::put_entity_with_document(
                &self.vault.gate.store.snapshot(),
                &|_: &RowKey| true,
                self.vault.gate.tables.kinds.get(&PAGE).unwrap(),
                &writer(who, when),
                NewEntity {
                    origin: format!("doc-{when}").into_bytes(),
                    place: self.room_place,
                    label: label.into(),
                    fields: BTreeMap::new(),
                    level: level::PRIVATE,
                    document: Some(text.into()),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )
            .unwrap();
            self.apply_and_refold(who, batch, when, label);
            self.restrict(who, &core_memory::entity_key(id), when + 1, access);
            if let Some(readers) = edits {
                let edits = self
                    .vault
                    .gate
                    .store
                    .snapshot()
                    .scan(&TABLE_DOCUMENT, &id.0.to_stored());
                assert_eq!(edits.len(), 1);
                let key = RowKey::new(TABLE_DOCUMENT, edits[0].0.clone());
                self.restrict(who, &key, when + 2, Named(readers));
            }
            id
        }

        fn call(
            &mut self,
            actor: SignedBy,
            verb: Name,
            args: &impl Serialize,
        ) -> Result<Vec<u8>, Name> {
            let time = self.vault.next_time();
            let id = CallId::of(&[verb.as_str().as_bytes(), &self.vault.seq.to_le_bytes()]);
            let input = ActInput {
                place: (verb == READ_BY_PLACE).then_some(self.room_place),
                args: encode(args),
                ..ActInput::default()
            };
            let mut request = Caller::Device(&self.vault.gate.keystore, &actor.key).request(
                &self.vault.gate,
                id,
                verb,
                input.encode(),
                time,
            );
            request.place = self.room_place;
            request.for_whom = actor.for_whom;
            match self.vault.gate.call(request, time) {
                CallAnswer::Done { output, .. } => Ok(output),
                CallAnswer::Refused { refusal, .. } => Err(refusal.word),
                other => panic!("unexpected read outcome: {other:?}"),
            }
        }

        fn read<T: DeserializeOwned>(
            &mut self,
            actor: SignedBy,
            verb: Name,
            args: &impl Serialize,
        ) -> T {
            postcard::from_bytes(&self.call(actor, verb, args).unwrap()).unwrap()
        }

        fn row(&mut self, actor: SignedBy, key: &RowKey) -> Option<SeenRow> {
            self.read(actor, READ_ROW, key)
        }

        fn scans(
            &mut self,
            actor: SignedBy,
            kind: Name,
            table: Name,
            limit: u32,
        ) -> [(Name, BTreeSet<RowKey>); 3] {
            let rows: [(Name, Vec<SeenRow>); 3] = [
                (
                    READ_BY_KIND,
                    self.read(actor, READ_BY_KIND, &KindSelection { kind, limit }),
                ),
                (
                    READ_BY_PLACE,
                    self.read(
                        actor,
                        READ_BY_PLACE,
                        &TableSelection {
                            table: table.clone(),
                            limit,
                        },
                    ),
                ),
                (
                    READ_BY_TIME,
                    self.read(
                        actor,
                        READ_BY_TIME,
                        &TimeSelection {
                            table,
                            written: Window::ALWAYS,
                            limit,
                        },
                    ),
                ),
            ];
            rows.map(|(verb, rows)| {
                let keys: BTreeSet<_> = rows.iter().map(|row| row.key.clone()).collect();
                assert_eq!(keys.len(), rows.len(), "{verb} returned duplicate rows");
                (verb, keys)
            })
        }

        fn search(
            &mut self,
            actor: SignedBy,
            words: &str,
            table: Name,
            limit: u32,
        ) -> Vec<SearchHit> {
            self.read(actor, SEARCH, &query(words, table, limit, self.room_place))
        }

        fn check_document(&mut self, actor: SignedBy, doc: EntityId, expected: Option<&str>) {
            let text: Option<String> = self.read(actor, READ_DOCUMENT, &doc);
            assert_eq!(text.as_deref(), expected);
            let seen = self.call(actor, READ_DOCUMENT_AT, &document_at(doc));
            match expected {
                Some(text) => {
                    let doc: Option<DocumentSeen> = postcard::from_bytes(&seen.unwrap()).unwrap();
                    assert_eq!(doc.unwrap().text, text);
                }
                None => assert_eq!(seen.unwrap_err(), core_memory::words::NOT_SHOWN),
            }
        }
    }

    fn writer(id: Id, when: u64) -> WriteContext {
        WriteContext {
            writer: Writer {
                id,
                class: WriterClass::Human,
            },
            at: Moment(when),
        }
    }

    fn document_at(id: EntityId) -> DocumentAt {
        DocumentAt {
            document: DocumentId::head(id),
            at: None,
        }
    }

    fn query(words: &str, table: Name, limit: u32, place: Place) -> SearchQuery {
        SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: vec![table],
            limit,
            inside: vec![place],
        }
    }

    fn both(owner: Id, bob: Id) -> Holders {
        Holders {
            named: [owner, bob].map(core_rows::memory::Holder::Person).into(),
        }
    }

    #[test]
    fn viewer_read_and_memory_reads_enforce_all_holders_individually() {
        let mut room = Room::new();
        let owner_id = room.owner_id;
        let bob_id = room.add_member("bob", &[powers::READ, OUTER, INNER]);
        let viewer = room.owner.acting_for(bob_id);
        let mut note = |when, text, access| {
            room.note(
                owner_id,
                when,
                format!("act-rec-{when}").into_bytes(),
                text,
                access,
            )
        };
        let private = note(
            2200,
            "beryl owner readers only",
            Named(Readers::named([owner_id])),
        );
        let shared = note(
            2210,
            "beryl both readers allowed",
            Named(Readers::named([owner_id, bob_id])),
        );
        let held = note(
            2220,
            "beryl owner holder only",
            Held(Holders::of_writer(owner_id)),
        );
        let jointly_held = note(
            2230,
            "beryl both holders allowed",
            Held(both(owner_id, bob_id)),
        );
        let sealed = note(2240, "beryl owner sealed note", Sealed);
        let open = note(2245, "beryl open shared note", Open);
        let rows = [
            (&private, false),
            (&shared, true),
            (&held, false),
            (&jointly_held, true),
            (&sealed, false),
            (&open, true),
        ];

        let docs = [
            (
                "owner only doc",
                Held(Holders::of_writer(owner_id)),
                None,
                false,
            ),
            ("shared held doc", Held(both(owner_id, bob_id)), None, true),
            (
                "owner only edit doc",
                Open,
                Some(Readers::named([owner_id])),
                false,
            ),
        ];
        for (i, (text, access, edits, visible)) in docs.into_iter().enumerate() {
            let doc = room.document(owner_id, 2250 + i as u64 * 10, text, text, access, edits);
            room.check_document(room.owner, doc, Some(text));
            room.check_document(viewer, doc, visible.then_some(text));
        }
        for actor in [room.owner, viewer] {
            let seen = room.scans(actor, NOTE, TABLE_RECORD, 0);
            for (key, shared) in rows {
                let shown = actor.for_whom.is_none() || shared;
                let row = room.row(actor, key);
                assert_eq!(row.as_ref().map(|r| &r.key), shown.then_some(key));
                for (verb, keys) in &seen {
                    assert_eq!(keys.contains(key), shown, "{verb} {key:?}");
                }
                if key != &sealed {
                    assert_eq!(
                        room.call(actor, OUTER, key).map(drop),
                        if shown { Ok(()) } else { Err(NOT_VISIBLE) },
                        "viewer {key:?}"
                    );
                }
            }
        }
        // Shared named rows can be read directly, but only unrestricted notes are searchable.
        let hits = room.search(viewer, "beryl", TABLE_RECORD, 20);
        assert_eq!(
            hits.into_iter().map(|hit| hit.key).collect::<Vec<_>>(),
            [open]
        );

        // A body may claim it served a row the outer view withheld. Recheck
        // disclosure independently, including an invalid empty caller program.
        for (key, empty, expected) in [
            (&private, false, Err(core_scope::words::AUDIENCE_WIDER)),
            (&shared, true, Err(core_scope::words::AUDIENCE_WIDER)),
            (&shared, false, Ok(())),
        ] {
            let place = room.room_place;
            let time = at(3000);
            let mut req = Caller::Owner.request(
                &room.vault.gate,
                CallId::of(&[b"direct-vr"]),
                OUTER,
                args_frame(key),
                time,
            );
            req.place = place;
            req.for_whom = viewer.for_whom;
            let actual = with_nested_call(&mut room.vault.gate, req, time, None, |calls, _| {
                assert_eq!(
                    calls.caller_program.unwrap(),
                    [Holder::person(owner_id), Holder::person(bob_id)]
                );
                if empty {
                    calls.caller_program = Some(&[]);
                }
                let served = [InnerRead {
                    served: vec![key.clone()],
                    sources: Sources::Proved(Vec::new()),
                    read_bytes: false,
                    floor: None,
                    held_from_helper: false,
                }];
                enforce_served_viewer_read(
                    calls,
                    &INNER,
                    &place,
                    &[],
                    &served,
                    DisclosureProfile::MeetAllReaders,
                )
            });
            assert_eq!(actual.map_err(|err| err.word), expected);
        }
    }

    #[test]
    fn non_owner_acting_for_owner_preserves_owner_access_across_memory_reads() {
        let mut room = Room::new();
        let alice = room.add_member("alice", &[powers::READ, powers::WORK]);
        let alone = room.enrol(alice);
        let on_behalf = alone.acting_for(room.owner_id);
        let turn = room.put_private_thread_turn(alice, "alice-kept-thread", 2140);
        let mut note = |when, text, access| {
            room.note(
                alice,
                when,
                format!("alice-note-{when}").into_bytes(),
                text,
                access,
            )
        };
        let held = note(
            2200,
            "topaz alice holders row",
            Held(Holders::of_writer(alice)),
        );
        let named = note(
            2210,
            "topaz alice named readers row",
            Named(Readers::named([alice])),
        );
        let sealed = note(2220, "topaz alice sealed row", Sealed);
        let from_turn = note(2230, "topaz alice kept thread derived row", FromTurn(turn));
        let open = note(2240, "topaz alice open row", Open);
        let text = "alice private document content";
        let doc = room.document(
            alice,
            2250,
            "topaz alice doc entity",
            text,
            Named(Readers::named([alice])),
            Some(Readers::named([alice])),
        );
        let entity = core_memory::entity_key(doc);
        for key in [&held, &named, &sealed, &from_turn, &open, &entity] {
            let a = room.row(alone, key);
            let b = room.row(on_behalf, key);
            assert_eq!(a.as_ref().map(|r| &r.key), b.as_ref().map(|r| &r.key));
            if key != &sealed {
                assert_eq!(a.as_ref().map(|r| &r.key), Some(key));
            }
            if key == &entity {
                let av = a.unwrap().row.read::<EntityBody>().unwrap().text_version;
                let bv = b.unwrap().row.read::<EntityBody>().unwrap().text_version;
                assert!(av.is_some());
                assert_eq!(av, bv);
            }
        }
        for (kind, table, expected) in [
            (NOTE, TABLE_RECORD, vec![&held, &named, &from_turn, &open]),
            (PAGE, TABLE_ENTITY, vec![&entity]),
        ] {
            let solo = room.scans(alone, kind.clone(), table.clone(), 0);
            assert_eq!(room.scans(on_behalf, kind, table, 0), solo);
            for (verb, keys) in solo {
                for key in &expected {
                    assert!(keys.contains(*key), "{verb} missing {key:?}");
                }
            }
        }
        let [first, second] = [alone, on_behalf].map(|actor| {
            room.check_document(actor, doc, Some(text));
            room.search(actor, "topaz", TABLE_RECORD, 20)
                .into_iter()
                .map(|hit| hit.key)
                .collect::<BTreeSet<_>>()
        });
        assert_eq!(first, second);
        assert!(second.contains(&open) && second.contains(&from_turn));
    }

    #[test]
    fn multi_holder_limit_filters_before_cut_and_hides_primary_only_rows_from_search() {
        let mut room = Room::new();
        let owner = room.owner_id;
        let bob = room.add_member("bob", &[powers::READ]);
        let viewer = room.owner.acting_for(bob);
        let turn = room.put_private_thread_turn(owner, "owner-only-thread", 2140);

        // Put the private records first in both key order and unrestricted relevance order.
        let mut origins: Vec<_> = (0..10)
            .map(|i| format!("ordered-{i}").into_bytes())
            .collect();
        origins.sort_by_key(|origin| core_memory::shapes::record_id(&NOTE, origin).0.to_stored());
        let note = |room: &mut Room, index: usize, when, text: &str, access| {
            room.note(owner, when, origins[index].clone(), text, access)
        };
        let private = [
            note(
                &mut room,
                0,
                2200,
                "quartz quartz quartz quartz quartz owner readers",
                Named(Readers::named([owner])),
            ),
            note(
                &mut room,
                1,
                2210,
                "quartz quartz quartz quartz quartz owner holders",
                Held(Holders::of_writer(owner)),
            ),
            note(
                &mut room,
                2,
                2220,
                "quartz quartz quartz quartz quartz owner kept one",
                FromTurn(turn.clone()),
            ),
            note(
                &mut room,
                3,
                2230,
                "quartz quartz quartz quartz quartz owner kept two",
                FromTurn(turn.clone()),
            ),
        ];
        let open = [
            note(&mut room, 7, 2240, "quartz shared open alpha", Open),
            note(&mut room, 8, 2250, "quartz shared open beta", Open),
        ];
        let named = note(
            &mut room,
            9,
            2260,
            "quartz shared readers gamma",
            Named(Readers::named([owner, bob])),
        );
        let shared = BTreeSet::from([open[0].clone(), open[1].clone(), named]);
        assert!(private.iter().max().unwrap() < shared.first().unwrap());
        let top: BTreeSet<_> = room
            .search(room.owner, "quartz", TABLE_RECORD, 2)
            .into_iter()
            .map(|h| h.key)
            .collect();
        assert_eq!(
            top,
            BTreeSet::from([private[2].clone(), private[3].clone()])
        );
        for limit in [1, 2] {
            for (verb, keys) in room.scans(viewer, NOTE, TABLE_RECORD, limit) {
                assert_eq!(keys.len(), limit as usize, "{verb} limit {limit}");
                assert!(keys.is_subset(&shared));
            }
            let hits = room.search(viewer, "quartz", TABLE_RECORD, limit);
            assert_eq!(hits.len(), limit as usize);
            assert!(hits.iter().all(|hit| open.contains(&hit.key)));
        }
        let scores = |room: &mut Room| {
            room.search(viewer, "quartz", TABLE_RECORD, 2)
                .into_iter()
                .map(|h| (h.key, h.score.to_bits()))
                .collect::<Vec<_>>()
        };
        let before = scores(&mut room);
        assert_eq!(before.len(), 2);
        note(
            &mut room,
            4,
            2300,
            "quartz quartz quartz extra owner kept three",
            FromTurn(turn.clone()),
        );
        note(
            &mut room,
            5,
            2310,
            "quartz quartz quartz extra owner kept four with longer body text",
            FromTurn(turn),
        );
        note(
            &mut room,
            6,
            2320,
            "quartz quartz quartz extra owner readers five",
            Named(Readers::named([owner])),
        );
        assert_eq!(
            scores(&mut room),
            before,
            "private records changed visible BM25 scores"
        );
    }

    #[test]
    fn multi_holder_document_edit_readers_and_third_judge_withhold_text_version_and_document() {
        let mut fx = Room::new();
        let bob_id = fx.add_member("bob", &[powers::READ]);
        let carol_id = fx.add_member("carol", &[powers::READ]);
        let viewer = fx.owner.acting_for(bob_id);
        let owner_text = "amber owner only edit text";
        let shared_text = "amber two holder edit text";
        let private = fx.document(
            fx.owner_id,
            2200,
            "amber open entity owner edit",
            owner_text,
            Open,
            Some(Readers::named([fx.owner_id])),
        );
        let doc_two_holder_edit = fx.document(
            fx.owner_id,
            2220,
            "amber open entity two holders",
            shared_text,
            Open,
            Some(Readers::named([fx.owner_id, bob_id])),
        );
        let ekey_two_edit = core_memory::entity_key(doc_two_holder_edit);
        for actor in [fx.owner, viewer] {
            let hits = fx.search(actor, "amber", TABLE_ENTITY, 10);
            for (doc, text) in [(private, owner_text), (doc_two_holder_edit, shared_text)] {
                let key = core_memory::entity_key(doc);
                let version = fx
                    .row(actor, &key)
                    .unwrap()
                    .row
                    .read::<EntityBody>()
                    .unwrap()
                    .text_version;
                let hit = hits
                    .iter()
                    .find(|hit| hit.key == key)
                    .expect("open entity searchable");
                let visible = actor.for_whom.is_none() || doc == doc_two_holder_edit;
                assert_eq!(version.is_some(), visible);
                assert_eq!(hit.row.read::<EntityBody>().unwrap().text_version, version);
                fx.check_document(actor, doc, visible.then_some(text));
            }
        }

        // An open entity must not reveal an edit hidden from only the third judge.
        let t = at(3_000);
        let read = fx.vault.gate.read_state(t);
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
        let facts = core_facts(&read);
        let all_verbs = crate::core_body::all();

        let run = |verb: Name, input: Vec<u8>| {
            let body = all_verbs
                .iter()
                .find(|body| body.decl.name == verb)
                .unwrap();
            (body.run)(&cx, &three_judge_view, &input, &facts).map(|answer| answer.output)
        };
        let doc = run(READ_DOCUMENT, args_frame(&doc_two_holder_edit)).unwrap();
        assert_eq!(postcard::from_bytes::<Option<String>>(&doc).unwrap(), None);
        let denied = run(
            READ_DOCUMENT_AT,
            args_frame(&document_at(doc_two_holder_edit)),
        )
        .unwrap_err();
        assert_eq!(denied.word, core_memory::words::NOT_SHOWN);
        let bytes = run(READ_ROW, args_frame(&ekey_two_edit)).unwrap();
        let row: Option<SeenRow> = postcard::from_bytes(&bytes).unwrap();
        let bytes = run(
            SEARCH,
            args_frame(&query("amber", TABLE_ENTITY, 10, fx.room_place)),
        )
        .unwrap();
        let hits: Vec<SearchHit> = postcard::from_bytes(&bytes).unwrap();
        let hit = hits.iter().find(|hit| hit.key == ekey_two_edit).unwrap();
        for row in [&row.unwrap().row, &hit.row] {
            assert_eq!(row.read::<EntityBody>().unwrap().text_version, None);
        }
    }
}
