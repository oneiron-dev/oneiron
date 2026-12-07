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
    // Every class, effect, power and port it names is its own or the core's, but the six verbs of mail's that an
    // invitation calls from inside its act (the sixth sets the draft of the invitation before aside): the pack's
    // own Grant asks for them, and they are mail's to declare.
    let of_mail = { use forms::mail::*; [ACCOUNT_LIST, DRAFT_DISCARD, DRAFT_PUT, DRAFT_PUT_PARTS, DRAFT_READ, MESSAGE_SEND] };
    let unresolved: Vec<Name> = decl.unresolved(&TheCore).into_iter().map(|used| used.name).collect();
    assert_eq!(unresolved, of_mail.to_vec(), "the only names of another pack are mail's six verbs");
    // The undos, said truly: no verb names an undo that does not write back what it changed. A first put of an
    // event has no put before it, a detach drops the cursor an attach cannot bring back, and what a push or an
    // invitation sent is not taken back (a correcting send is a fresh act with its own approval).
    let undo_of = |verb: &Name| decl.verbs.iter().find(|declared| &declared.name == verb).and_then(|declared| if let core_pack_api::Access::Write { undo, .. } = &declared.access { Some(undo.clone()) } else { None });
    for verb in [verbs::EVENT_PUT, verbs::ACCOUNT_DETACH] {
        assert_eq!(undo_of(&verb), Some(core_pack_api::Undo::Unstated), "{verb} states no undo");
    }
    for verb in [verbs::PUSH, verbs::INVITE_SEND] {
        assert_eq!(undo_of(&verb), Some(core_pack_api::Undo::OneWay), "{verb} is one-way");
    }
    for word in words::ERROR_WORDS {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// What the declaration promises of the pack's doors: the pull and the look-up of a push are the two jobs, each
/// armed for a row, reversible work that is not one-way and reaches no guarded effect (so it fires with no ask),
/// and each calls only members the port offers; every member of the port answers inside the vault; the push and
/// the invitation are the two sends, each with the guarded effect and in no role preset, and the pack asks for
/// neither power for itself; no key is declared that no code reads.
#[test]
fn the_port_its_six_members_and_the_two_jobs_are_declared_as_the_gate_reads_them_and_the_two_sends_are_held_by_grant() {
    use core_pack_api::{Access, Reach, Undo};
    let decl = declaration();
    let port = &decl.ports_offered[0];
    let members = [ports::DISCOVER, ports::LIST, ports::FETCH, ports::PUT, ports::REMOVE, ports::LOOK_UP];
    assert!(port.name == ports::WIRE && members.iter().all(|member| port.operation(member).is_some_and(|operation| operation.reach == Reach::Inside)));
    let pull = decl.verbs.iter().find(|verb| verb.name == verbs::PULL).expect("declared");
    assert!(matches!(&pull.access, Access::Write { class, undo } if class == &classes::REVERSIBLE_WORK && *undo != Undo::OneWay));
    assert!(pull.ports.iter().all(|call| call.port == ports::WIRE && port.operation(&call.operation).is_some()));
    // The pull reads the far calendar through the port: its effects say so (the reading's line 30), and the effect
    // is not guarded, so the job still fires with no ask.
    assert!(pull.effects.contains(&effects::WIRE_READ) && decl.effects.iter().any(|effect| effect.name == effects::WIRE_READ && !effect.guarded));
    let guarded = |verb: &core_pack_api::VerbDecl| verb.effects.iter().any(|effect| decl.effects.iter().any(|declared| &declared.name == effect && declared.guarded));
    let jobs: Vec<_> = decl.jobs.iter().map(|job| job.name.clone()).collect();
    assert_eq!(jobs, vec![verbs::PULL, verbs::PUSH_SETTLE]);
    for job in &jobs {
        let verb = decl.verbs.iter().find(|verb| &verb.name == job).expect("a job's verb is declared");
        assert!(matches!(&verb.access, Access::Write { class, undo } if class == &classes::REVERSIBLE_WORK && *undo != Undo::OneWay) && !guarded(verb) && decl.grant_asked.powers.contains(job), "{job} fires with no ask");
        assert!(verb.ports.iter().all(|call| call.port == ports::WIRE && port.operation(&call.operation).is_some()));
    }
    let sends: Vec<_> = decl.verbs.iter().filter(|verb| matches!(&verb.access, Access::Write { class, .. } if class == &classes::OUTBOUND_SEND)).map(|verb| verb.name.clone()).collect();
    assert_eq!(sends, vec![verbs::PUSH, verbs::INVITE_SEND], "the push and the invitation are the sends of this build");
    let invite = decl.verbs.iter().find(|verb| verb.name == verbs::INVITE_SEND).expect("declared");
    assert!(guarded(invite) && invite.reads_recipients && matches!(&invite.access, Access::Write { undo, .. } if *undo == Undo::OneWay) && decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::INVITE_SEND)));
    let push = decl.verbs.iter().find(|verb| verb.name == verbs::PUSH).expect("declared");
    assert!(guarded(push) && !decl.grant_asked.powers.contains(&verbs::PUSH) && decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::PUSH)), "a push is held by a Grant that names it");
    let keys: Vec<_> = decl.keys.iter().map(|key| key.name.clone()).collect();
    assert_eq!(keys, vec![keys::PULL_EVERY_SECS_MIN, keys::PULL_EVERY_SECS_MAX, keys::INVITE_REQUIRES_AGREEMENT, keys::IMPORT_SETTLES]);
    let import = decl.keys.iter().find(|key| key.name == keys::IMPORT_SETTLES).expect("declared");
    assert!(core_pack_api::decls::setting::is_import_settles_key(import), "the import Setting is declared as the core admits it");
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
        /// word, for every predicate of an event; and a value that does not keep the rules of its claim (an empty
        /// text, one with a control character) does not read at all.
        #[test]
        fn the_text_of_a_claim_reads_back_as_the_fact_that_wrote_it(fact in fact()) {
            let read = Fact::read(&fact.predicate(), &fact.text());
            prop_assert_eq!(read, fact.keeps_its_rules().then_some(fact));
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

    /// What was added to the answer of `calendar.occurrences` stands at its end: the bytes of the answer as it is now
    /// read as the form that was first published (another pack holds a copy of that form).
    #[test]
    fn the_answer_of_calendar_occurrences_still_reads_as_the_form_first_published() {
        use crate::forms::*;
        #[derive(Debug, PartialEq, serde::Deserialize)]
        struct OccurrencesFirstPublished {
            zone: String,
            items: Vec<OccurrenceSeen>,
            next: Option<Vec<u8>>,
        }
        let id = Id::of(Purpose::new("calendar.property_test"), &[b"an event"]);
        let instant = |utc: u64| InstantSeen { utc, wall: WallClock { y: 2026, mo: 3, d: 2, h: 0, mi: 0, s: 0 }, offset_minutes: 60 };
        let item = OccurrenceSeen { event: id, start: instant(1_772_406_000), end: instant(1_772_492_399), all_day: true };
        let now = Occurrences { zone: "Europe/Berlin".into(), items: vec![item], next: Some(vec![1, 2, 3]), civil: vec![CivilSeen { item: 0, time_kind: "all_day".into(), start: "2026-03-02".into(), end: "2026-03-03".into() }] };
        let bytes = postcard::to_allocvec(&now).expect("plain data");
        let (first, rest): (OccurrencesFirstPublished, &[u8]) = postcard::take_from_bytes(&bytes).expect("the first form reads the new bytes");
        assert_eq!((first.zone.as_str(), &first.items, &first.next), (now.zone.as_str(), &now.items, &now.next));
        assert!(!rest.is_empty(), "what was added follows the first form");
    }

    /// What was added to the answer of `calendar.read` stands at its end: the bytes of the answer as it is now
    /// read as the form that was first published, field for field (another pack holds a copy of that form).
    #[test]
    fn the_answer_of_calendar_read_still_reads_as_the_form_first_published() {
        use crate::forms::*;
        #[derive(Debug, PartialEq, serde::Deserialize)]
        struct EventSeenFirstPublished {
            event: Id,
            version: Id,
            uid: String,
            revision: u32,
            origin: OriginSaid,
            summary: String,
            description: String,
            time_kind: TimeKindSaid,
            free: bool,
            start: WallClock,
            end: Option<WallClock>,
            span_utc: Option<(u64, u64)>,
            zone: Option<String>,
            rrule: Option<String>,
            exception_of: Option<ExceptionOf>,
            attendees: Vec<AttendeeSaid>,
            meeting_link: Option<String>,
            status: StatusSaid,
            status_basis: Option<StatusBasis>,
            proposed: bool,
            passports: Vec<PassportSeen>,
        }
        let id = Id::of(Purpose::new("calendar.property_test"), &[b"an event"]);
        let clock = WallClock { y: 2026, mo: 3, d: 4, h: 10, mi: 0, s: 0 };
        let guest = AttendeeSaid { who: "mailto:guest-0001@example.com".into(), role: "REQ-PARTICIPANT".into(), partstat: "ACCEPTED".into() };
        let passport = PassportSeen { system: "caldav:team-0001".into(), uid: "review-0001@example.com".into(), revision: 2, content_hash: [7; 32], outbound: false, seen_at: 9, present: true, admitted: true };
        let now = EventSeen {
            event: id,
            version: id,
            uid: "review-0001@example.com".into(),
            revision: 3,
            origin: OriginSaid::Imported,
            summary: "quarterly review".into(),
            description: "bring the figures".into(),
            time_kind: TimeKindSaid::Zoned,
            free: false,
            start: clock,
            end: Some(clock),
            span_utc: Some((1, 2)),
            zone: Some("Europe/Berlin".into()),
            rrule: None,
            exception_of: None,
            attendees: vec![guest.clone()],
            meeting_link: Some("https://meet.example.com/stand-in-0001".into()),
            status: StatusSaid::Cancelled,
            status_basis: Some(StatusBasis::Owner),
            proposed: true,
            passports: vec![passport.clone()],
            attendee_outside: vec![true],
            status_said_at: Some(1_772_614_800),
        };
        let bytes = postcard::to_allocvec(&now).expect("plain data");
        let (first, rest): (EventSeenFirstPublished, &[u8]) = postcard::take_from_bytes(&bytes).expect("the first form reads the prefix");
        assert!(!rest.is_empty(), "what was added stands after the first form's last field");
        assert_eq!((first.event, first.uid.as_str(), first.revision, first.attendees, first.passports, first.proposed, first.status_basis), (id, "review-0001@example.com", 3, vec![guest], vec![passport], true, Some(StatusBasis::Owner)));
        assert_eq!((first.summary.as_str(), first.span_utc, first.zone.as_deref(), first.meeting_link.as_deref(), first.status), ("quarterly review", Some((1, 2)), Some("Europe/Berlin"), Some("https://meet.example.com/stand-in-0001"), StatusSaid::Cancelled));
        assert_eq!(postcard::from_bytes::<EventSeen>(&bytes).expect("the form as it is now"), now);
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
        assert!(page(100, 200, Some(&50u64.to_be_bytes())).is_err() && page(100, 200, Some(&201u64.to_be_bytes())).is_err() && page(100, 200, Some(b"short")).is_err() && page(200, 100, None).is_err());        // A cursor given for one window names a second INSIDE another window too: it is refused there all the same.
        let (_, next) = page(1_000_000, 4_000_000_000, None).expect("a long window");
        let next = next.expect("a long window has a second page");
        assert!(page(1_000_000, 4_000_000_000, Some(&next)).is_ok(), "the window it was given for takes it");
        assert!(page(999_999, 4_000_000_000, Some(&next)).is_err() && page(1_000_000, 4_000_000_001, Some(&next)).is_err(), "another window refuses it");
    }
}

/// The claims' typed decoder keeps the old codec's refusals (old `crates/oneiron/src/calendar/claims/codec.rs`,
/// `wall_fields` and `validate_bounded_text`): a wall time out of its ranges, an empty text and a text with no bound
/// or with a control character do not read as a fact (a reader then treats the claim as unreadable, never as absent
/// and never as a value). What the pack writes reads back.
#[test]
fn the_claims_decoder_refuses_a_wall_time_out_of_range_and_an_empty_or_unbounded_text_and_reads_back_what_the_pack_writes() {
    use crate::claim_text::Fact;
    for wall in ["2026-13-05T10:00:00", "2026-00-05T10:00:00", "2026-03-32T10:00:00", "2026-03-05T24:00:00", "2026-03-05T10:60:00", "2026-03-05T10:00:61", "2026-03-05T10:00:00/2026-03-05T25:00:00"] {
        assert_eq!(Fact::read(&kinds::WALL_TIME, wall), None, "{wall} is no wall time");
    }
    let endless = "x".repeat(1 << 20);
    for (kind, text) in [(kinds::TZ, ""), (kinds::TZ, endless.as_str()), (kinds::TZ, "Europe/Ber\u{7}lin"), (kinds::RRULE, ""), (kinds::RRULE, endless.as_str()), (kinds::MEETING_LINK, ""), (kinds::MEETING_LINK, endless.as_str())] {
        assert_eq!(Fact::read(&kind, text), None, "{kind} does not read a text of {} bytes", text.len());
    }
    for (kind, text) in [(kinds::WALL_TIME, "2026-03-05T14:00:00/2026-03-05T15:00:00"), (kinds::WALL_TIME, "2016-12-31T23:59:60"), (kinds::TZ, "Europe/Berlin"), (kinds::RRULE, "FREQ=WEEKLY;BYDAY=MO"), (kinds::MEETING_LINK, "https://meet.example.com/room-0001")] {
        let fact = Fact::read(&kind, text).unwrap_or_else(|| panic!("{kind} reads {text}"));
        assert_eq!(fact.text(), text, "and writes it back word for word");
    }
}

/// The fifth run's piece B. The brief's row for `calendar.invite.send` says it "calls mail's send verb", and the
/// Gate asks every holder on the way of a nested call for the verb's power: so the pack's own Grant names mail's
/// verbs, and of them ONLY the six the invitation's nested calls need. They give the pack's own jobs and work
/// nothing: the one entry that calls a verb of mail's is the invitation, a verb a person calls (no job, no kind of
/// work, no entry only the core calls), and no other module of the body names a verb of mail's at all.
#[test]
fn the_packs_grant_names_of_mails_verbs_only_the_six_an_invitation_calls_and_no_job_and_no_work_of_the_pack_calls_one() {
    let decl = declaration();
    let asked: Vec<&Name> = decl.grant_asked.powers.iter().filter(|power| power.as_str().starts_with("mail.")).collect();
    let mut six = { use forms::mail::*; [ACCOUNT_LIST, DRAFT_DISCARD, DRAFT_PUT, DRAFT_PUT_PARTS, DRAFT_READ, MESSAGE_SEND] };
    six.sort();
    assert_eq!(asked, six.iter().collect::<Vec<_>>(), "of mail's verbs the Grant names the six of the invitation");
    let own_work: Vec<&Name> = decl.jobs.iter().map(|job| &job.name).chain(decl.work.iter().map(|work| &work.name)).collect();
    assert_eq!(own_work, vec![&verbs::PULL, &verbs::PUSH_SETTLE, &verbs::PUSH_WRITE, &verbs::PULL_SETTLE], "the pack's jobs and its kinds of work");
    let invitation = decl.verbs.iter().find(|verb| verb.name == verbs::INVITE_SEND).expect("the invitation is declared");
    assert!(invitation.callers != core_pack_api::Callers::CoreOnly && !own_work.contains(&&verbs::INVITE_SEND), "a person calls the invitation: it is no job and no work");
    // The body: mail's verbs are named in the invitation's module alone, and the body reaches that module for the
    // invitation's verb alone.
    for (module, source) in [("event", include_str!("body/event.rs")), ("import", include_str!("body/import.rs")), ("push", include_str!("body/push.rs")), ("wire", include_str!("body/wire.rs")), ("window", include_str!("body/window.rs")), ("mod", include_str!("body/mod.rs"))] {
        assert!(!source.contains("mail::") && !source.contains("\"mail."), "body/{module}.rs names no verb of mail's");
    }
    let dispatch = include_str!("body/mod.rs");
    assert_eq!((dispatch.matches("invite::").count(), dispatch.contains("} else if name == &verbs::INVITE_SEND {\n            invite::send(")), (1, true), "only the invitation's verb reaches the invitation's module");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 321dadd0fa2dd26e008c77219e6acd10803c7794f6e08a898c9a85c6c9a2b240");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
