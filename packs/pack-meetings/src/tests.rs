//! The pure parts and the declaration: every rule a ported file kept is a property or a case here.

use crate::brief::{Item, Section, assemble, take_words, word_count};
use crate::forms::{Basis, Evidence, MeetingReason, Outcome, OutcomeValue};
use crate::calendar_forms::{AttendeeSaid, EventSeen, OriginSaid, StatusSaid, TimeKindSaid, WallClock};
use crate::meeting_test::{brief_eligible, facts, reasons};
use crate::{declaration, keys, ladder};
use core_pack_api::base::fingerprint::{Id, Purpose};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("meetings.pure_test");

fn id(n: u8) -> Id {
    Id::of(TEST, &[&[n]])
}

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the meetings pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// A value the key's declaration cannot refuse (an hour over 23, a negative number of seconds) reads as the key's
/// default, never as a schedule of its own (old `calendar/prep/setting_keys.rs` refused them).
#[test]
fn an_invalid_value_of_a_whole_number_key_reads_as_its_default() {
    let range = crate::declaration::range_of;
    let hour = || range(&keys::OUTCOME_RE_ASK_LOCAL_HOUR);
    assert_eq!(crate::setting_secs(Some(30), 9, hour()), 9, "an hour over 23");
    assert_eq!(crate::setting_secs(Some(-1), 9, hour()), 9, "a negative hour");
    assert_eq!(crate::setting_secs(Some(23), 9, hour()), 23);
    assert_eq!(crate::setting_secs(Some(0), 9, hour()), 0, "midnight is an hour");
    let secs = || range(&keys::OUTCOME_CATCH_UP_SECS);
    assert_eq!(crate::setting_secs(Some(-5), 86_400, secs()), 86_400, "a negative catch-up");
    assert_eq!(crate::setting_secs(None, 86_400, secs()), 86_400);
    // Old `calendar/prep/setting_keys.rs` 36 to 69: a word cap of 0, a window of 0 or past 2^53 - 1 are refused.
    assert_eq!(crate::setting_secs(Some(0), 86_400, secs()), 86_400, "a catch-up of 0");
    assert_eq!(crate::setting_secs(Some(1 << 53), 86_400, range(&keys::OUTCOME_RESTED_KEEP_SECS)), 86_400, "a window past 2^53 - 1");
    assert_eq!(crate::setting_secs(Some((1 << 53) - 1), 86_400, secs()), (1 << 53) - 1, "the longest window");
    assert_eq!(crate::setting_secs(Some(0), 250, range(&keys::BRIEF_MAX_WORDS)), 250, "a word cap of 0");
    assert_eq!(crate::setting_secs(Some(1 << 32), 250, range(&keys::BRIEF_MAX_WORDS)), 250, "a word cap past u32");
    assert_eq!(crate::setting_secs(Some(0), 1_800, range(&keys::OUTCOME_GRACE_SECS)), 0, "a grace of 0 is a grace");
}

/// The owner's answer and the opt-in are the Owner's alone: no role preset of the pack holds them.
#[test]
fn no_preset_but_the_owners_holds_the_answer_or_the_opt_in() {
    let d = declaration();
    assert!(!d.words.role_presets.is_empty());
    for preset in &d.words.role_presets {
        assert!(!preset.powers.contains(&crate::verbs::OUTCOME_ANSWER) && !preset.powers.contains(&crate::verbs::OPT_IN_SET), "{}", preset.role);
    }
}

/// The verb tells the truth (fourth mend, step 1): a machine's outcome recorded by hand counts only in an Owner's own
/// hand, so no preset grants `meetings.outcome.record` to a holder whose claim would count at no head.
#[test]
fn no_preset_grants_the_record_of_an_outcome_that_would_count_at_no_head() {
    for preset in &declaration().words.role_presets {
        assert!(!preset.powers.contains(&crate::verbs::OUTCOME_RECORD), "{}", preset.role);
    }
}

#[test]
fn every_key_is_normal_and_holds_todays_number() {
    let d = declaration();
    let int = |name: core_pack_api::base::register::Name| d.keys.iter().find(|k| k.name == name).and_then(|k| k.default.as_int());
    assert_eq!(int(keys::BRIEF_LEAD_SECS), Some(2_700), "DEFAULT_PREP_LEAD_SECS, 45 minutes");
    assert_eq!(int(keys::BRIEF_MAX_WORDS), Some(250), "DEFAULT_PREP_MAX_WORDS");
    assert_eq!(int(keys::OUTCOME_GRACE_SECS), Some(1_800), "the manifest's grace");
    assert_eq!(int(keys::OUTCOME_CATCH_UP_SECS), Some(86_400), "CHECK_IN_CATCH_UP_SECS");
    assert_eq!(int(keys::OUTCOME_RE_ASK_LOCAL_HOUR), Some(9), "CHECK_IN_RE_ASK_LOCAL_HOUR");
    assert_eq!(int(keys::OUTCOME_RESTED_KEEP_SECS), Some(86_400), "the rest after the re-ask has a key of its own");
    let switch = d.keys.iter().find(|k| k.name == keys::BRIEF_EXTERNAL_ONLY).and_then(|k| k.default.as_bool());
    assert_eq!(switch, Some(true), "the registered switch is on");
    // Ruling (a) applies only to the pack's own keys.
    let owner_open: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let own_keys: Vec<_> = d
        .keys
        .iter()
        .filter(|k| !owner_open.contains(&k.name))
        .collect();
    assert!(
        own_keys
            .iter()
            .all(|k| k.set_by == core_pack_api::decls::setting::SetBy::Normal),
        "ruling (a): no key is risky"
    );
}

fn outcome() -> impl Strategy<Value = Outcome> {
    prop_oneof![Just(Outcome::Held), Just(Outcome::NoShow), Just(Outcome::CancelledPreStart), Just(Outcome::Unknown)]
}

fn basis() -> impl Strategy<Value = Basis> {
    prop_oneof![Just(Basis::Machine), Just(Basis::OwnerAttested)]
}

fn claims() -> impl Strategy<Value = Vec<(Id, OutcomeValue)>> {
    // Unique ids (Memory stores no two claims of one id), so a reversal of the list keeps the same rows.
    prop::collection::vec((outcome(), basis(), 0u64..1_000), 0..8)
        .prop_map(|v| v.into_iter().enumerate().map(|(n, (outcome, basis, recorded_at))| (id(n as u8), OutcomeValue { outcome, basis, recorded_at })).collect())
}

proptest! {
    /// The claim's value is read back as it was written; any other text reads as none (the old exact key set).
    #[test]
    fn an_outcome_value_reads_back_and_nothing_else_reads(outcome in outcome(), basis in basis(), at in any::<u64>(), junk in ".{0,40}") {
        let value = OutcomeValue { outcome, basis, recorded_at: at };
        prop_assert_eq!(OutcomeValue::decode(&value.encode()), Some(value));
        prop_assert_eq!(OutcomeValue::decode(&format!("{};extra", value.encode())), None);
        if let Some(read) = OutcomeValue::decode(&junk) {
            prop_assert_eq!(read.encode(), junk);
        }
    }

    /// MEET-I2: an owner's answer other than unknown is the head over every machine claim, whatever its moment.
    #[test]
    fn the_owners_answer_stands_over_every_machine_claim(claims in claims()) {
        let answers: Vec<_> = claims.iter().filter(|(_, v)| ladder::is_owner_answer(v)).collect();
        match ladder::head(&claims) {
            None => prop_assert!(claims.is_empty()),
            Some((_, head)) => prop_assert_eq!(ladder::is_owner_answer(&head), !answers.is_empty()),
        }
        // The disputing claims are machine claims that disagree with an owner's answer at the head, oldest first.
        let disputing = ladder::disputing(&claims);
        if let Some((_, head)) = ladder::head(&claims).filter(|(_, v)| ladder::is_owner_answer(v)) {
            prop_assert!(disputing.iter().all(|(_, v)| v.basis == Basis::Machine && v.outcome != head.outcome));
            prop_assert!(disputing.windows(2).all(|w| (w[0].1.recorded_at, w[0].0) <= (w[1].1.recorded_at, w[1].0)));
        } else {
            prop_assert!(disputing.is_empty());
        }
    }

    /// The same rows give the same head in any order (the contest is total: rank, moment, then the id).
    #[test]
    fn the_head_does_not_hang_on_the_order_of_arrival(mut claims in claims()) {
        let head = ladder::head(&claims);
        claims.reverse();
        prop_assert_eq!(ladder::head(&claims), head);
    }

    /// A cancellation earns cancelled_pre_start only before the start; time alone earns nothing.
    #[test]
    fn a_cancellation_earns_an_outcome_only_before_the_start(start in any::<u64>(), at in any::<u64>()) {
        let earned = ladder::earned(start, Evidence::CancelReceived, at);
        prop_assert_eq!(earned.map(|v| v.outcome), (at < start).then_some(Outcome::CancelledPreStart));
        prop_assert_eq!(ladder::earned(start, Evidence::Transcript, at).map(|v| (v.outcome, v.basis)), Some((Outcome::Held, Basis::Machine)));
        prop_assert_eq!(ladder::earned(start, Evidence::ExplicitNoShow, at).map(|v| v.outcome), Some(Outcome::NoShow));
    }

    /// The re-ask lands on the next local day at the hour, after the first ask, for any fixed offset.
    #[test]
    fn the_re_ask_is_the_next_local_mornings_hour(asked in 0u64..4_000_000_000, hour in 0u8..24, offset in -720i16..=840) {
        let at = ladder::re_ask_secs(asked, hour, |_| offset);
        let local = |t: u64| i64::try_from(t).unwrap() + i64::from(offset) * 60;
        prop_assert!(at > asked);
        prop_assert_eq!(local(at).rem_euclid(86_400), i64::from(hour) * 3_600);
        prop_assert_eq!(local(at).div_euclid(86_400), local(asked).div_euclid(86_400) + 1);
    }

    /// The word ceiling is spent top-down: never more words than the ceiling, promises before anything else.
    #[test]
    fn the_brief_holds_at_most_the_ceiling_promises_first(texts in prop::collection::vec(("[a-z ]{0,30}", 0u8..3, any::<u8>()), 0..10), max in 0usize..40) {
        let items: Vec<Item> = texts.iter().enumerate().map(|(n, (text, section, at))| Item {
            section: [Section::PriorCommitment, Section::AttendeeThread, Section::DossierDelta][usize::from(*section)],
            observed_at: u64::from(*at),
            id: id(n as u8),
            text: text.clone(),
        }).collect();
        match assemble(items.clone(), max) {
            None => prop_assert!(max < 3 || items.iter().all(|i| word_count(&i.text) == 0)),
            Some(brief) => {
                prop_assert!(brief.words <= max && brief.words > 0);
                prop_assert_eq!(word_count(&brief.text), brief.words, "the whole delivered text is counted");
                let kept: Vec<&Item> = brief.kept.iter().map(|k| items.iter().find(|i| &i.id == k).unwrap()).collect();
                prop_assert!(kept.windows(2).all(|w| w[0].section <= w[1].section));
            }
        }
    }
}

#[test]
fn a_row_that_only_partly_fits_is_cut_to_the_words_that_remain() {
    let item = |section, at, n, text: &str| Item { section, observed_at: at, id: id(n), text: text.into() };
    let items = vec![item(Section::AttendeeThread, 9, 1, "attendee-a at the orchard"), item(Section::PriorCommitment, 1, 2, "send the lease back")];
    let brief = assemble(items.clone(), 9).unwrap();
    assert_eq!(brief.text, "Promises:\n- send the lease back\n\nWith:\n- attendee-a\n", "headings and markers count");
    assert_eq!((brief.words, word_count(&brief.text)), (9, 9), "the cap counts the whole delivered text");
    assert_eq!(assemble(items.clone(), 2), None, "a heading and a marker leave no word of a row");
    assert_eq!(assemble(items, 1), None);
    assert_eq!(take_words("  a  b c ", 2), "a b");
}

fn seen(time_kind: TimeKindSaid, attendees: &[&str], status: StatusSaid) -> EventSeen {
    let wall = WallClock { y: 1970, mo: 1, d: 1, h: 0, mi: 0, s: 0 };
    let attendees: Vec<AttendeeSaid> = attendees.iter().map(|who| AttendeeSaid { who: who.to_string(), role: "req-participant".into(), partstat: "accepted".into() }).collect();
    let attendee_outside = vec![false; attendees.len()];
    EventSeen {
        event: id(9), version: id(8), uid: "uid".into(), revision: 1, origin: OriginSaid::Native, summary: String::new(), description: String::new(),
        time_kind, free: false, start: wall, end: None, span_utc: Some((100, 200)), zone: None, rrule: None, exception_of: None, attendees,
        meeting_link: None, status, status_basis: None, proposed: false, passports: Vec::new(), attendee_outside, status_said_at: None,
    }
}

/// MEET-N4, failing closed: the owner alone, people of the vault and an outside address are all attendees no
/// fact of `calendar.read` shows to be outside the vault, so none of them makes a meeting; the opt-in does.
#[test]
fn the_test_says_why_and_a_cancelled_untimed_or_backward_event_is_none() {
    let (timed, all_day) = (TimeKindSaid::Zoned, TimeKindSaid::AllDay);
    for attendees in [&["owner@example.com"][..], &["owner@example.com", "partner@example.com"], &["ada@example.org"]] {
        let none = facts(&seen(timed, attendees, StatusSaid::Confirmed), false);
        assert!(reasons(&none, 100, 200).is_empty(), "no attendee is shown external: {attendees:?}");
        assert!(!brief_eligible(&none, 100, 200, true), "external only: no brief for {attendees:?}");
    }
    let mut outside = seen(timed, &["owner@example.com", "ada@example.org"], StatusSaid::Confirmed);
    outside.attendee_outside = vec![false, true];
    assert_eq!(reasons(&facts(&outside, false), 100, 200), vec![MeetingReason::Attendee], "an attendee calendar shows outside makes a meeting");
    assert!(brief_eligible(&facts(&outside, false), 100, 200, true), "external only: the attendee shown outside arms the brief");
    let opted = facts(&seen(timed, &["ada@example.org"], StatusSaid::Confirmed), true);
    assert_eq!(reasons(&opted, 100, 200), vec![MeetingReason::OptedIn]);
    assert!(reasons(&opted, 200, 100).is_empty(), "an end before the start");
    assert!(reasons(&opted, 0, 100).is_empty(), "a start at the epoch");
    assert!(reasons(&facts(&seen(all_day, &[], StatusSaid::Confirmed), true), 100, 200).is_empty(), "all day is no meeting");
    assert!(reasons(&facts(&seen(timed, &[], StatusSaid::Cancelled), true), 100, 200).is_empty(), "a cancelled event is no meeting");
    let solo = facts(&seen(timed, &[], StatusSaid::Confirmed), false);
    assert!(brief_eligible(&solo, 100, 200, false), "external only off: every timed event gets one, as the old policy had it");
}

proptest! {
    /// The owner's NEWEST answer is his answer (`calendar/outcome/conditional.rs` 189 to 215): each answer withdraws
    /// his earlier ones, so a later `unknown` clears a `no_show` and opens the event to evidence again.
    #[test]
    fn the_owners_newest_answer_is_his_answer_and_his_unknown_opens_the_event_to_evidence(machine in claims(), answers in prop::collection::vec(outcome(), 1..5)) {
        let machine: Vec<_> = machine.into_iter().map(|(id, v)| (id, OutcomeValue { basis: Basis::Machine, ..v })).collect();
        let mut live = machine.clone();
        for (n, outcome) in answers.iter().enumerate() {
            live = ladder::after_answer(&live, (id(200 + n as u8), OutcomeValue { outcome: *outcome, basis: Basis::OwnerAttested, recorded_at: 1_000 + n as u64 }));
        }
        let newest = *answers.last().unwrap();
        prop_assert_eq!(live.iter().filter(|(_, v)| v.basis == Basis::OwnerAttested).count(), 1, "one live answer of the owner");
        if newest == Outcome::Unknown {
            let later = (id(250), OutcomeValue { outcome: Outcome::Held, basis: Basis::Machine, recorded_at: 2_000 });
            live.push(later);
            prop_assert_eq!(ladder::head_outcome(&live), Outcome::Held, "later evidence settles it");
        } else {
            prop_assert_eq!(ladder::head_outcome(&live), newest);
        }
    }
}

#[test]
fn the_question_is_due_only_for_a_meeting_not_cancelled_with_no_outcome() {
    let answer = vec![(id(1), OutcomeValue { outcome: Outcome::Unknown, basis: Basis::OwnerAttested, recorded_at: 1 })];
    assert!(ladder::ask_is_due(true, false, &[]));
    assert!(!ladder::ask_is_due(false, false, &[]));
    assert!(!ladder::ask_is_due(true, true, &[]));
    assert!(!ladder::ask_is_due(true, false, &answer), "a reschedule's unknown answers the question");
    assert!(!ladder::is_owner_answer(&answer[0].1), "and stands over no evidence");
    assert_eq!(ladder::brief_due_secs(100, 2_700), None, "a moment before the epoch is none");
    assert!(ladder::ask_lapsed(100, 10, 111) && !ladder::ask_lapsed(100, 10, 110));
}

/// HIGH 9 of the second reading: `calendar.read`'s `proposed` is the review's projection of an import not yet
/// approved: such an event is no meeting and gets no brief, opted in or not, with external only off or on; the same
/// event approved is one.
#[test]
fn a_proposed_event_is_no_meeting_and_gets_no_brief_until_it_is_approved() {
    let mut event = seen(TimeKindSaid::Zoned, &["ada@example.org"], StatusSaid::Confirmed);
    event.proposed = true;
    let proposed = facts(&event, true);
    assert!(reasons(&proposed, 100, 200).is_empty(), "a proposed event is no meeting");
    assert!(!brief_eligible(&proposed, 100, 200, false) && !brief_eligible(&proposed, 100, 200, true), "and gets no brief");
    event.proposed = false;
    assert_eq!(reasons(&facts(&event, true), 100, 200), vec![MeetingReason::OptedIn], "approved, it is one");
}

/// HIGH 8 of the second reading, PORT of old `calendar/outcome/conditional.rs` 219 to 245 with no expected head: a
/// heard lifecycle cancel is stated over silence or an OLDER unknown (the Owner's or a machine's), never over a held
/// or a no show, a newer claim, or the same cancel already there (the cited status is written once).
#[test]
fn a_heard_cancel_goes_over_silence_or_an_older_unknown_only() {
    let cancel = OutcomeValue { outcome: Outcome::CancelledPreStart, basis: Basis::Machine, recorded_at: 50 };
    let claim = |outcome, basis, recorded_at| vec![(id(1), OutcomeValue { outcome, basis, recorded_at })];
    assert!(ladder::lifecycle_may_state(&[], &cancel), "over silence");
    assert!(ladder::lifecycle_may_state(&claim(Outcome::Unknown, Basis::OwnerAttested, 40), &cancel), "over the Owner's older unknown");
    assert!(ladder::lifecycle_may_state(&claim(Outcome::Unknown, Basis::Machine, 50), &cancel), "over an unknown of the same moment");
    assert!(!ladder::lifecycle_may_state(&claim(Outcome::Unknown, Basis::OwnerAttested, 60), &cancel), "not over a newer unknown");
    for outcome in [Outcome::Held, Outcome::NoShow] {
        for basis in [Basis::Machine, Basis::OwnerAttested] {
            assert!(!ladder::lifecycle_may_state(&claim(outcome, basis, 10), &cancel), "{outcome:?} by {basis:?} never loses");
        }
    }
    assert!(!ladder::lifecycle_may_state(&claim(Outcome::CancelledPreStart, Basis::Machine, 50), &cancel), "the same cancel is written once");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 c1bfe735379341bfd501c458a82cc9fa1a07fa652557a1adef36ea10c42be6f7",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
