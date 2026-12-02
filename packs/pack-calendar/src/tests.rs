//! The pack's own tests, run alone: the declaration and the text of a claim. The pack in a real vault is under
//! `tests/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the calendar pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// What the declaration promises of the pack's doors: the pull is the one job, armed for a row, reversible work
/// that is not one-way (so it fires with no ask) and calls only members the port offers; every member of the
/// port answers inside the vault; no verb is a send and no key is declared that no code reads.
#[test]
fn the_port_its_six_members_and_the_one_job_are_declared_as_the_gate_reads_them() {
    use core_pack_api::{Access, Reach, Undo};
    let decl = declaration();
    let port = &decl.ports_offered[0];
    let members = [ports::DISCOVER, ports::LIST, ports::FETCH, ports::PUT, ports::REMOVE, ports::LOOK_UP];
    assert!(port.name == ports::WIRE && members.iter().all(|member| port.operation(member).is_some_and(|operation| operation.reach == Reach::Inside)));
    let pull = decl.verbs.iter().find(|verb| verb.name == verbs::PULL).expect("declared");
    assert!(matches!(&pull.access, Access::Write { class, undo } if class == &classes::REVERSIBLE_WORK && *undo != Undo::OneWay));
    assert!(pull.ports.iter().all(|call| call.port == ports::WIRE && port.operation(&call.operation).is_some()));
    assert!(decl.jobs.len() == 1 && decl.jobs[0].name == verbs::PULL && decl.grant_asked.powers.contains(&verbs::PULL));
    assert!(decl.verbs.iter().all(|verb| !matches!(&verb.access, Access::Write { class, .. } if class == &classes::OUTBOUND_SEND)), "nothing of this build sends");
    let keys: Vec<_> = decl.keys.iter().map(|key| key.name.clone()).collect();
    assert_eq!(keys, vec![keys::PULL_EVERY_SECS_MIN, keys::PULL_EVERY_SECS_MAX]);
}

mod properties {
    use crate::body::window::page;
    use crate::claim_text::{Fact, PassportValue};
    use crate::claim_values::*;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::EntityId;
    use proptest::prelude::*;

    fn wall() -> impl Strategy<Value = CalendarWallTimeValue> {
        (-9999i32..9999, 1u8..13, 1u8..29, 0u8..24, 0u8..60, 0u8..60).prop_map(|(y, mo, d, h, mi, s)| CalendarWallTimeValue { y, mo, d, h, mi, s })
    }

    /// A text of a claim: any characters but a line break (a passport keeps one field a line).
    fn text() -> impl Strategy<Value = String> {
        "[^\\r\\n]{0,40}"
    }

    /// A single word of a claim: no `;`, which parts the fields of a value.
    fn word() -> impl Strategy<Value = String> {
        "[A-Za-z0-9/_+-]{1,20}"
    }

    fn entity() -> impl Strategy<Value = EntityId> {
        any::<[u8; 8]>().prop_map(|seed| EntityId(Id::of(Purpose::new("calendar.property_test"), &[&seed])))
    }

    fn fact() -> impl Strategy<Value = Fact> {
        let kinds = prop_oneof![Just(CalendarTimeKind::Absolute), Just(CalendarTimeKind::Zoned), Just(CalendarTimeKind::Floating), Just(CalendarTimeKind::AllDay)];
        let origins = prop_oneof![Just(CalendarOrigin::Dreamer), Just(CalendarOrigin::Native), Just(CalendarOrigin::Imported)];
        let bases = prop_oneof![Just(CalendarStatusBasis::ImportedCancel), Just(CalendarStatusBasis::ImportedAbsence), Just(CalendarStatusBasis::Owner), Just(CalendarStatusBasis::Booking)];
        prop_oneof![
            origins.prop_map(Fact::Origin),
            (kinds, any::<bool>()).prop_map(|(kind, free)| Fact::TimeKind(CalendarTimeKindValue { kind, busy_transparency: if free { CalendarBusyTransparency::Free } else { CalendarBusyTransparency::Busy } })),
            (wall(), proptest::option::of(wall())).prop_map(|(start, end)| Fact::WallTime(start, end)),
            text().prop_map(Fact::Tz),
            text().prop_map(Fact::Rrule),
            (text(), any::<u64>(), word()).prop_map(|(rrule, dtstart_utc, tz)| Fact::SeriesMaster(CalendarSeriesMasterValue { rrule, dtstart_utc, tz })),
            (entity(), text(), any::<u64>()).prop_map(|(master_ref, uid, original_start_utc)| Fact::SeriesException(CalendarSeriesExceptionValue { master_ref, uid, original_start_utc })),
            entity().prop_map(|predecessor_ref| Fact::Successor(CalendarSuccessorValue { predecessor_ref })),
            (text(), text(), text()).prop_map(|(who, role, partstat)| Fact::Attendee(CalendarAttendeeValue { who, role, partstat })),
            text().prop_map(Fact::MeetingLink),
            (any::<bool>(), bases, any::<u64>()).prop_map(|(cancelled, basis, recorded_at)| Fact::Status(CalendarStatusValue { status: if cancelled { CalendarStatus::Cancelled } else { CalendarStatus::Confirmed }, basis, recorded_at })),
            (text(), text(), any::<u32>(), any::<[u8; 32]>(), any::<bool>(), any::<u64>(), any::<bool>()).prop_map(|(system, uid, revision, content_hash, outbound, seen_at, present)| Fact::Passport(PassportValue { system, uid, revision, content_hash, outbound, seen_at, present })),
        ]
    }

    proptest! {
        /// Time is kept as it was said: what a claim's text reads back as is the fact that wrote it, word for
        /// word, for every predicate of an event.
        #[test]
        fn the_text_of_a_claim_reads_back_as_the_fact_that_wrote_it(fact in fact()) {
            prop_assert_eq!(Fact::read(&fact.predicate(), &fact.text()), Some(fact));
        }

        /// A window is never answered short without saying so: the pages of a window, each asked with the cursor
        /// of the one before, tile it from its first second to its last with no gap and no second told twice.
        #[test]
        fn the_pages_of_a_window_tile_it_whole(from in 0u64..4_000_000_000, length in 0u64..400_000_000) {
            let to = from + length;
            let (mut next_start, mut cursor) = (from, None::<Vec<u8>>);
            loop {
                let (slices, next) = page(from, to, cursor.as_deref()).expect("a window inside the supported range");
                for slice in &slices {
                    prop_assert_eq!(slice.start, next_start);
                    prop_assert!(slice.end >= slice.start && slice.end <= to);
                    next_start = slice.end + 1;
                }
                match next {
                    Some(bytes) => cursor = Some(bytes),
                    None => break,
                }
            }
            prop_assert_eq!(next_start, to + 1);
        }
    }

    /// A series master's text parts its fields with `;` and its zone stands before its rule: a zone that holds one
    /// is refused before it is written, so no zone shifts the rule.
    #[test]
    fn a_series_masters_zone_with_a_field_separator_is_refused() {
        let master = |tz: &str| CalendarSeriesMasterValue { rrule: "FREQ=DAILY".into(), dtstart_utc: 0, tz: tz.into() };
        assert!(crate::claim_checks::check_series_master(&master("Europe/Berlin")).is_ok() && crate::claim_checks::check_series_master(&master("Europe/Berlin;FREQ=SECONDLY")).is_err());
    }

    /// A cursor this read did not give for this window is refused, never read as a place in it.
    #[test]
    fn a_cursor_of_another_window_is_refused() {
        assert!(page(100, 200, Some(&50u64.to_be_bytes())).is_err() && page(100, 200, Some(&201u64.to_be_bytes())).is_err() && page(100, 200, Some(b"short")).is_err() && page(200, 100, None).is_err());
    }
}
