//! The pack in a real, rooted vault through the base host and the real Gate: install, call, tick. One binary. Each
//! sentence of the gate that holds on the core as it is has a test named as the sentence; the others are NOT
//! PASSED in NOTES.md with the need that blocks them, and have no test here.

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose as IdPurpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_speaker_recognition::forms::*;
use pack_speaker_recognition::print::{PrintRow, enrolment_id};
use pack_speaker_recognition::roster::RosterRow;
use pack_speaker_recognition::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};

const TEST: IdPurpose = IdPurpose::new("speaker.real_vault_test");

/// Where the vault's own rows sit, and where every act of these tests is called: the job fires there too.
fn place() -> Place {
    core_vault::log::log_place()
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn space() -> EmbeddingSpace {
    EmbeddingSpace { family: EmbeddingFamily::EcapaTdnn, model_id: "stand-in-model".into(), model_revision: "1".into(), sample_rate: 16_000, dimension: 2, preprocessing: "none".into() }
}

/// A unit voice at `angle` radians: two voices at angle `a` and `b` have the cosine `cos(a - b)`.
fn voice(angle: f32) -> Vec<f32> {
    vec![angle.cos(), angle.sin()]
}

/// The core's verb that sets a Setting.
const SET: core_pack_api::base::register::Name = core_gate::core_body::part_a::setting::SET;

/// One day: the default cadence of the expiry job.
const DAY_MS: u64 = 86_400_000;

fn enrol(subject: Option<Id>, angle: f32, relationship: Option<Id>) -> EnrollArgs {
    EnrollArgs {
        subject,
        contact: None,
        relationship,
        purpose: Purpose::MeetingAttribution,
        space: space(),
        samples: vec![Sample {
            sample_id: "sample-1".into(),
            source: "material-1".into(),
            source_sha256: "ab".repeat(32),
            language: "en".into(),
            origin: SampleOrigin::OwnSoloSession { session: "solo-1".into(), speaker_count: 1 },
            duration_ms: 3_000,
            vector: voice(angle),
        }],
        jurisdiction: Jurisdiction::Unresolved,
        written_release: None,
    }
}

/// The enrolment of a contact's voice from an agreed diarized segment, with a release written for exactly it.
fn of_a_contact(contact: Id) -> EnrollArgs {
    let mut theirs = enrol(Some(contact), 0.0, None);
    theirs.contact = Some(contact);
    theirs.samples[0].source = "recording-1".into();
    theirs.samples[0].origin = SampleOrigin::AgreedDiarizedSegment { recording: "recording-1".into(), segment_id: "segment-1".into() };
    theirs.written_release = Some(WrittenRelease { document_ref: "release-document-0001".into(), signed_at: Moment(1), subject: contact, enrolment: enrolment_id(&contact, &theirs) });
    theirs
}

fn roster_of(session: Id, coverage: Coverage, segments: Vec<SegmentHeard>, depart: &[&str]) -> RosterPutArgs {
    RosterPutArgs { session, purpose: Purpose::MeetingAttribution, space: space(), coverage, segments, invitees: Vec::new(), entries: Vec::new(), depart: depart.iter().map(|k| (*k).into()).collect() }
}

fn heard(segment: &str, key: &str, start: u64, angle: f32) -> SegmentHeard {
    SegmentHeard { segment_id: segment.into(), speaker_key: key.into(), start_ms: start, end_ms: start + 900, vector: voice(angle) }
}

fn matching(segments: Vec<SegmentHeard>) -> MatchArgs {
    MatchArgs { purpose: Purpose::MeetingAttribution, space: space(), segments, invitees: Vec::new() }
}

/// The prints as stored, read after a close; the vault is opened again.
fn prints(vault: &mut Vault) -> Vec<PrintRow> {
    let held = vault.stored_rows().into_iter().filter(|(k, _): &(RowKey, Row)| k.table == kinds::PRINT).map(|(_, r)| r.read_in_form::<PrintRow>().expect("a print reads")).collect();
    vault.reopen();
    held
}

/// Every stored row of the tables that begin with `prefix`; the vault is opened again.
fn rows_under(vault: &mut Vault, prefix: &str) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table.as_str().starts_with(prefix)).collect();
    vault.reopen();
    rows
}

/// The one roster stored; the vault is opened again.
fn the_roster(vault: &mut Vault) -> RosterRow {
    let rows = rows_under(vault, "speaker.roster");
    let [(_, row)] = rows.as_slice() else { panic!("one roster is kept: {rows:?}") };
    row.read_in_form().expect("a roster reads")
}

fn the_owners_id(vault: &mut Vault) -> Id {
    vault.owner_person().into()
}

#[test]
fn enrolling_again_replaces_the_print_whole_under_another_generation() {
    let mut vault = installed();
    let first: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let second: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.5, None), place());
    assert_eq!(second.subject, first.subject);
    assert_ne!(second.generation, first.generation, "every enrolment carries its own act's id");
    let held = prints(&mut vault);
    assert_eq!(held.len(), 1, "one print per subject");
    assert_eq!((held[0].generation, held[0].samples.len()), (second.generation, 1));
    assert!((held[0].centroid[0] - 0.5f32.cos()).abs() < 1e-4, "the second enrolment's voice alone");
}

#[test]
fn after_enrolment_match_names_the_subject_at_or_above_known_and_unknown_below_no_score_is_in_the_answer_or_a_roster_and_two_unknown_voices_at_or_above_link_are_one_unknown_speaker() {
    let mut vault = installed();
    let owner = the_owners_id(&mut vault);
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    // cos(0.8) = 0.697 (at or above 0.65); cos(0.9) = 0.622 (below). Two strangers at 2.0 and 2.3: cos(0.3) = 0.955.
    let segments = vec![heard("s1", "near", 0, 0.8), heard("s2", "far", 1_000, 0.9), heard("s3", "x", 2_000, 2.0), heard("s4", "y", 3_000, 2.3)];
    let matched: Matched = vault.owner(verbs::MATCH, &matching(segments.clone()), place());
    assert!(matches!(&matched.segments[0].told, ToldBy::Print { subject, generation, .. } if *subject == owner && *generation == enrolled.generation), "at or above known: named");
    let unknown: Vec<&ToldBy> = matched.segments[1..].iter().map(|s| &s.told).collect();
    assert!(matches!(unknown[0], ToldBy::Unknown { .. }), "below known: unknown");
    assert!(matches!(unknown[1], ToldBy::Unknown { .. }) && unknown[1] == unknown[2], "two strangers at or above link: one unknown speaker");
    assert_ne!(unknown[0], unknown[1], "the far voice is not linked to them (cos 1.1 = 0.45)");
    // No score: the answer's form (`SegmentTold`) and the roster's (`SegmentKept`) hold ids, spans and how a
    // speaker was told, and no number of a comparison. The roster's put tells the segments itself, as the match
    // did, and keeps no vector; a caller hands in no label and no word of how a speaker was told.
    let kept: RosterPut = vault.owner(verbs::ROSTER_PUT, &roster_of(Id::of(TEST, &[b"session"]), Coverage::WholeRecording, segments, &[]), place());
    assert_eq!((kept.revision, kept.speakers), (1, 4));
    let roster = the_roster(&mut vault);
    let as_matched: Vec<(&str, &ToldBy)> = matched.segments.iter().map(|s| (s.segment_id.as_str(), &s.told)).collect();
    let as_kept: Vec<(&str, &ToldBy)> = roster.segments.iter().map(|s| (s.segment_id.as_str(), &s.told)).collect();
    assert_eq!(as_kept, as_matched, "the roster keeps what the telling answered");
    // The known threshold is the Setting's: at 0.700 the voice at 0.697 is unknown.
    done(vault.set(None, keys::MATCH_KNOWN, Value::Int(700)), &SET);
    let stricter: Matched = vault.owner(verbs::MATCH, &matching(vec![heard("s1", "near", 0, 0.8)]), place());
    assert!(matches!(stricter.segments[0].told, ToldBy::Unknown { .. }), "below the known threshold the Owner set: unknown");
}

/// Old fixes 10217 and 10219, the forget-then-enrol case: a roster segment told by a print that was forgotten
/// does not pass for the print the subject enrolled afterwards. And old fix 1522: the departure of one speaker.
#[test]
fn a_roster_segment_told_by_a_forgotten_print_leaves_when_the_subject_enrols_again_and_a_departed_speaker_leaves() {
    let mut vault = installed();
    let session = Id::of(TEST, &[b"session"]);
    let first: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let kept: RosterPut = vault.owner(verbs::ROSTER_PUT, &roster_of(session, Coverage::Partial, vec![heard("s1", "near", 0, 0.1)], &[]), place());
    assert_eq!((kept.revision, kept.speakers), (1, 1));
    let _: Forgotten = vault.owner(verbs::FORGET, &ForgetArgs { subject: None }, place());
    let second: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    assert_ne!(first.generation, second.generation, "the print enrolled after the forget is of another generation");
    // A partial run that hears a stranger only: the earlier speaker would be carried if their print still stood.
    let later: RosterPut = vault.owner(verbs::ROSTER_PUT, &roster_of(session, Coverage::Partial, vec![heard("s2", "stranger", 1_000, 2.5)], &[]), place());
    assert_eq!((later.revision, later.speakers), (2, 1), "the segment of the forgotten print left");
    assert!(the_roster(&mut vault).segments.iter().all(|s| s.speaker_key == "stranger"));
    // A session with no roster departs no one and nothing is written; then the stranger departs this one.
    let nobody: RosterPut = vault.owner(verbs::ROSTER_PUT, &roster_of(Id::of(TEST, &[b"no such session"]), Coverage::Partial, Vec::new(), &["stranger"]), place());
    assert_eq!((nobody.revision, nobody.departed), (0, 0));
    let departed: RosterPut = vault.owner(verbs::ROSTER_PUT, &roster_of(session, Coverage::Partial, Vec::new(), &["stranger"]), place());
    assert_eq!((departed.revision, departed.speakers, departed.departed), (3, 0, 1), "the speaker leaves and the revision moves");
    assert!(the_roster(&mut vault).segments.is_empty(), "one roster stands, with no segment of the departed speaker");
}

/// Sentence 5 with the Owner's own row "reversible work never asks", written with the core's verb before the
/// install: the job's firing after a close and a reopen deletes the print whose keeping time ran out, once. The
/// print sits at a place that is not the vault's own, where the job fires: the job's own act expires the prints
/// of every place, and a call by hand only those of the place it is called at.
#[test]
fn after_a_close_a_reopen_and_a_tick_a_print_whose_keeping_time_ran_out_while_closed_is_deleted_once_and_a_second_run_finds_nothing() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.never_ask_for_reversible_work();
    vault.install(&declaration());
    done(vault.set(None, keys::PRINT_KEEP_AFTER_END, Value::Int(60_000)), &SET);
    let relationship = Id::of(TEST, &[b"a relationship"]);
    let home = Place::whole_world(Id::of(TEST, &[b"home world"]));
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, Some(relationship)), home);
    let ended: Ended = vault.owner(verbs::RELATIONSHIP_END, &EndArgs { subject: None, relationship, ended: true }, home);
    assert!(ended.relationship_ends.is_some());
    let inside: Expired = vault.owner(verbs::EXPIRE, &(), home);
    assert_eq!((inside, prints(&mut vault).len()), (Expired { deleted: 0, unreadable: 0 }, 1), "inside its keeping time the print stays");
    // The keeping time (a minute after the relationship's end) runs out, and the job comes due, while closed.
    vault.close();
    vault.machine.later(DAY_MS);
    vault.reopen();
    // One firing is three receipts of the job's verb (its try opened, the act, its try closed): the act alone
    // changes a print.
    let runs_and_deletions = |reports: &[core_gate::tick::TickReport]| {
        let of_the_job: Vec<_> = reports.iter().flat_map(|r| &r.receipts).filter(|r| r.verb == verbs::EXPIRE).collect();
        assert!(reports.iter().all(|r| r.refused.is_empty()) && of_the_job.iter().all(|r| r.end == ReceiptEnd::Applied), "nothing refused or held: {reports:?}");
        (!of_the_job.is_empty(), of_the_job.iter().filter(|r| r.changed.iter().any(|k| k.table == kinds::PRINT)).count())
    };
    let first = vault.tick_reports(8);
    assert_eq!(runs_and_deletions(&first), (true, 1), "the job's firing deleted the print, once");
    assert!(prints(&mut vault).is_empty(), "no row of the print is left");
    vault.machine.later(DAY_MS);
    let second = vault.tick_reports(8);
    assert_eq!(runs_and_deletions(&second), (true, 0), "a second run finds nothing");
}

/// Old `vault.rs`, `end_voice_relationship`: the end is set on the standing print, for the relationship the print
/// is kept for and no other, with no new enrolment; and it can be cleared.
#[test]
fn ending_the_relationship_a_print_is_kept_for_sets_the_end_on_the_standing_print_and_the_end_can_be_cleared() {
    let mut vault = installed();
    let (relationship, another) = (Id::of(TEST, &[b"a relationship"]), Id::of(TEST, &[b"another relationship"]));
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, Some(relationship)), place());
    let end = |relationship: Id, ended: bool| EndArgs { subject: None, relationship, ended };
    assert_eq!(refused(vault.owner_answer(verbs::RELATIONSHIP_END, &end(another, true), place())).word, words::NOT_THAT_RELATIONSHIP);
    assert_eq!(refused(vault.owner_answer(verbs::RELATIONSHIP_END, &EndArgs { subject: Some(another), relationship, ended: true }, place())).word, words::NO_PRINT);
    let ended: Ended = vault.owner(verbs::RELATIONSHIP_END, &end(relationship, true), place());
    let held = prints(&mut vault);
    assert_eq!((held[0].relationship_ends, held[0].generation, held[0].samples.len()), (ended.relationship_ends, enrolled.generation, 1), "the same print, its end set");
    assert!(ended.relationship_ends.is_some());
    let again: Ended = vault.owner(verbs::RELATIONSHIP_END, &end(relationship, true), place());
    assert_eq!(again.relationship_ends, ended.relationship_ends, "an end that stands is not moved");
    let cleared: Ended = vault.owner(verbs::RELATIONSHIP_END, &end(relationship, false), place());
    assert_eq!((cleared.relationship_ends, prints(&mut vault)[0].relationship_ends), (None, None));
    let member = vault.let_in("member-1", Some(place()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::RELATIONSHIP_END, &end(relationship, true), place())).word, core_grant::words::MISSING_POWER, "in no role preset");
}

#[test]
fn speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled() {
    let mut vault = installed();
    let member = vault.let_in("member-1", Some(place()));
    let contact = Id::of(TEST, &[b"a contact"]);
    let theirs = of_a_contact(contact);
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::NO_YES, "on by default: no print without the subject's yes");
    // The member may change Settings: a normal key of the pack goes through, the risky one does not.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[SET], core_grant::Reach::Vault);
    let normal = vault.set_signed(Some(member.key), keys::MATCH_KNOWN, Value::Int(700));
    let risky = vault.set(Some(member.key), keys::ENROLL_NEEDS_YES, Value::Bool(false));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "a normal key is not refused to him: {normal:?}");
    assert_eq!(refused(risky).word.as_str(), "setting.risky_needs_owner", "the risky key is the Owner's");
    let rule = vault.set(Some(member.key), keys::ENROLL_RELEASE_ASKED, Value::Bool(false));
    assert_eq!(refused(rule).word.as_str(), "setting.risky_needs_owner", "a member does not switch off the rule that makes a third party's voice wait");
    let setting_rows = |vault: &mut Vault| {
        let held = vault.tables_holding(keys::ENROLL_NEEDS_YES.as_str().as_bytes()).into_iter().filter(|t| t.starts_with("setting.")).count();
        vault.reopen();
        held
    };
    let before = setting_rows(&mut vault);
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &SET);
    assert!(setting_rows(&mut vault) > before, "the Owner's change stands in a new row of Setting's");
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &theirs, place());
    assert_eq!(enrolled.subject, contact);
    // What this proves of "a caller is matched and never enrolled": through the base host a match of a voice no
    // print names answers unknown and writes nothing, so it enrols no one. It is the Owner's own call; what a
    // caller on a line can do is the calling pack's (`voice`, `phone-line`) to prove.
    let stranger: Matched = vault.owner(verbs::MATCH, &matching(vec![heard("c1", "caller", 0, 2.5)]), place());
    assert!(matches!(stranger.segments[0].told, ToldBy::Unknown { .. }));
    assert_eq!(prints(&mut vault).len(), 1, "no print of the caller");
}

/// Sentence 4, the part that holds by two verbs: `speaker.forget` is the caller's own print; a print of another
/// subject goes by `speaker.forget.other`, which is in no role preset. (The agent's logged notice is need G82.)
#[test]
fn a_members_forget_naming_another_subject_is_refused_and_the_owners_forget_of_another_subjects_print_passes() {
    let mut vault = installed();
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &SET);
    let contact = Id::of(TEST, &[b"a contact"]);
    let _: Enrolled = vault.owner(verbs::ENROLL, &of_a_contact(contact), place());
    let member = vault.let_in("member-1", Some(place()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::FORGET, &ForgetArgs { subject: Some(contact) }, place())).word, words::SUBJECT_NOT_CALLER);
    assert_eq!(refused(vault.call_as(&member.key, verbs::FORGET_OTHER, &ForgetOtherArgs { subject: contact }, place())).word, core_grant::words::MISSING_POWER, "the Owner's power until he gives it");
    assert_eq!(refused(vault.owner_answer(verbs::FORGET, &ForgetArgs { subject: Some(contact) }, place())).word, words::SUBJECT_NOT_CALLER, "speaker.forget is the caller's own print, the Owner's too");
    assert_eq!(prints(&mut vault).len(), 1, "the contact's print stands");
    let forgotten = vault.owner_answer(verbs::FORGET_OTHER, &ForgetOtherArgs { subject: contact }, place());
    vault.done_or_confirmed(forgotten, &verbs::FORGET_OTHER);
    assert!(prints(&mut vault).is_empty(), "the Owner removed the print he enrolled");
}

#[test]
fn no_verb_of_the_pack_names_a_route_out_money_or_a_secret_and_a_wrong_match_changes_no_grant_and_lets_nobody_in() {
    let d = declaration();
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty(), "no route out");
    assert!(d.effects.iter().all(|e| !e.guarded), "no guarded effect: no money, no secret");
    let mut vault = installed();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let member = vault.let_in("member-1", Some(place()));
    let rows_before = rows_under(&mut vault, "grant");
    // The member's own voice is close to the Owner's print: a wrong match names the Owner.
    let wrong: Matched = match vault.call_as(&member.key, verbs::MATCH, &matching(vec![heard("m1", "member-1", 0, 0.1)]), place()) {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the member's match: {other:?}"),
    };
    assert!(matches!(wrong.segments[0].told, ToldBy::Print { .. }), "the wrong match is made");
    let rows_after = rows_under(&mut vault, "grant");
    assert_eq!(rows_before, rows_after, "no row of Grant changed");
    // And it lets nobody in: the member still may not enrol (the Owner's power by default).
    let enrol_by_member = vault.call_as(&member.key, verbs::ENROLL, &enrol(None, 0.1, None), place());
    assert_eq!(refused(enrol_by_member).word, core_grant::words::MISSING_POWER);
}

#[test]
fn a_member_in_another_place_is_told_no_print_and_a_persons_own_forget_deletes_the_print_and_its_samples() {
    let mut vault = installed();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let member = vault.let_in("member-2", Some(elsewhere));
    let seen = vault.call_as(&member.key, verbs::MATCH, &matching(vec![heard("b1", "member-2", 0, 0.0)]), elsewhere);
    let told: Matched = match seen {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the member's match: {other:?}"),
    };
    assert!(matches!(told.segments[0].told, ToldBy::Unknown { .. }), "a print outside his place names no one to him");
    let other = Id::of(TEST, &[b"someone"]);
    assert_eq!(refused(vault.owner_answer(verbs::FORGET, &ForgetArgs { subject: Some(other) }, place())).word, words::SUBJECT_NOT_CALLER);
    let gone: Forgotten = vault.owner(verbs::FORGET, &ForgetArgs { subject: None }, place());
    assert!(gone.deleted);
    assert!(prints(&mut vault).is_empty());
    assert!(vault.tables_holding(b"sample-1").is_empty(), "no stored row holds the sample's id: {:?}", vault.tables_holding(b"sample-1"));
}

#[test]
fn a_members_own_forget_of_their_own_print_is_not_held_once_the_owner_said_yes_to_their_enrolment() {
    let mut vault = installed();
    let member = vault.let_in("member-1", Some(place()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::ENROLL], core_grant::Reach::At(place()));
    let enrolled = vault.call_as(&member.key, verbs::ENROLL, &enrol(None, 0.0, None), place());
    vault.done_or_confirmed(enrolled, &verbs::ENROLL);
    let forgotten = vault.call_as(&member.key, verbs::FORGET, &ForgetArgs { subject: None }, place());
    let CallAnswer::Done { output, .. } = forgotten else { panic!("the member's own way out is not held: {forgotten:?}") };
    assert!(decode::<Forgotten>(&output).deleted);
    assert!(prints(&mut vault).is_empty());
}

#[test]
fn with_the_pack_switched_off_the_owners_erase_of_a_print_leaves_no_row_holding_its_samples() {
    let mut vault = installed();
    let owner = the_owners_id(&mut vault);
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    assert!(!vault.tables_holding(b"sample-1").is_empty(), "the sample's id sits in the print before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_speaker_recognition::PACK, place()), &core_pack::verbs::SWITCH_OFF);
    assert_eq!(refused(vault.owner_answer(verbs::MATCH, &matching(vec![heard("s", "k", 0, 0.0)]), place())).word.as_str(), "gate.no_such_verb", "switched off");
    vault.erase(&pack_speaker_recognition::print::print_key(&owner), place());
    let left = vault.tables_holding(b"sample-1");
    assert!(left.is_empty(), "no stored row holds the sample's id: {left:?}");
}

#[test]
fn a_print_that_sits_at_another_place_is_not_replaced_from_this_one() {
    let mut vault = installed();
    let home = Place::whole_world(Id::of(TEST, &[b"home world"]));
    let first: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), home);
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &enrol(None, 0.5, None), place())).word, words::ROW_ELSEWHERE);
    let again: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.5, None), home);
    assert_ne!(again.generation, first.generation);
    // The caller's own forget from a place that does not hold their print says where it is not, as the enrolment does.
    assert_eq!(refused(vault.owner_answer(verbs::FORGET, &ForgetArgs { subject: None }, place())).word, words::ROW_ELSEWHERE);
    assert_eq!(prints(&mut vault).len(), 1, "the print stands where it sits");
    let gone: Forgotten = vault.owner(verbs::FORGET, &ForgetArgs { subject: None }, home);
    assert!(gone.deleted);
}

#[test]
fn a_speakers_first_entry_into_a_container_is_answered_from_the_roster_with_the_revision_it_entered_under() {
    let mut vault = installed();
    let (session, room, turn) = (Id::of(TEST, &[b"session"]), Id::of(TEST, &[b"room"]), Id::of(TEST, &[b"turn"]));
    let mut put = roster_of(session, Coverage::Partial, vec![heard("s1", "guest", 0, 2.5)], &[]);
    put.entries = vec![FirstEntry { speaker_key: "guest".into(), container: room, turn }];
    let kept: RosterPut = vault.owner(verbs::ROSTER_PUT, &put, place());
    assert_eq!(kept.revision, 1);
    let found: Entered = vault.owner(verbs::ROSTER_ENTERED, &EnteredArgs { container: room, session: None, speaker_key: None }, place());
    assert_eq!(found.entries, vec![EntrySeen { session, speaker_key: "guest".into(), turn, revision: 1 }]);
    let elsewhere: Entered = vault.owner(verbs::ROSTER_ENTERED, &EnteredArgs { container: Id::of(TEST, &[b"another room"]), session: None, speaker_key: None }, place());
    assert!(elsewhere.entries.is_empty(), "no entry into a container nobody entered");
    let other_place = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let outside: Entered = vault.owner(verbs::ROSTER_ENTERED, &EnteredArgs { container: room, session: Some(session), speaker_key: None }, other_place);
    assert!(outside.entries.is_empty(), "a roster outside the call's place answers nothing");
}

/// CHOICE[SPKR-6] with old fix 10218 and old `enrollment_law.rs`: whether a release is asked is the rule row of the
/// place (the Setting `speaker.enroll.release_asked`, the Owner's). With no rule row a third party's print is stored
/// and owes a release, which the Owner's read shows; a row that says none is asked clears it; with a row that asks,
/// the enrolment waits, and a release counts only for the subject and the enrolment it names; what the call says
/// of the law lifts nothing. The release is the caller's statement of a document: no document is read here.
#[test]
fn a_third_partys_voice_with_no_rule_row_is_stored_and_owes_a_release_and_where_the_places_rule_asks_one_it_waits_for_a_release_that_names_the_subject_and_the_enrolment() {
    let mut vault = installed();
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &SET);
    let contact = Id::of(TEST, &[b"a contact"]);
    let holding = of_a_contact(contact);
    let release = holding.written_release.clone().expect("the helper writes one");
    let mut theirs = holding.clone();
    theirs.written_release = None;
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.5, None), place());
    // No rule row at the place: the print is stored and a release is owed; the Owner's own print owes none.
    let unasked: Enrolled = vault.owner(verbs::ENROLL, &theirs, place());
    let owed = |vault: &mut Vault| vault.owner::<_, ReleasesOwed>(verbs::RELEASE_OWED, &(), place()).subjects;
    assert_eq!(owed(&mut vault), vec![contact], "the Owner is shown whose print owes a release");
    assert!(prints(&mut vault).iter().all(|p| p.release_owed == (p.subject == contact)), "the stored print carries it");
    let member = vault.let_in("member-1", Some(place()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::RELEASE_OWED, &(), place())).word, core_grant::words::MISSING_POWER, "in no role preset");
    // A rule row that says none is asked: nothing is owed.
    done(vault.set(None, keys::ENROLL_RELEASE_ASKED, Value::Bool(false)), &SET);
    assert!(owed(&mut vault).is_empty(), "the rule row cleared it");
    // The Owner's rule row that asks: from now a third party's enrolment waits.
    done(vault.set(None, keys::ENROLL_RELEASE_ASKED, Value::Bool(true)), &SET);
    assert_eq!(owed(&mut vault), vec![contact], "the print stored before the rule still owes its release");
    theirs.jurisdiction = Jurisdiction::Resolved { jurisdiction: "stand-in".into(), written_release_required: false };
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::RELEASE_OWED, "the caller's word of the law lifts nothing");
    theirs.written_release = Some(WrittenRelease { subject: Id::of(TEST, &[b"someone else"]), ..release.clone() });
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::RELEASE_OWED, "a release that names another subject");
    theirs.written_release = Some(WrittenRelease { enrolment: Id::of(TEST, &[b"another enrolment"]), ..release });
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::RELEASE_OWED, "a release that names another enrolment");
    let standing: Vec<PrintRow> = prints(&mut vault).into_iter().filter(|p| p.subject == contact).collect();
    assert_eq!((standing.len(), standing[0].generation), (1, unasked.generation), "nothing is stored while the release is owed");
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &holding, place());
    assert_ne!(enrolled.generation, unasked.generation);
    let kept: Vec<PrintRow> = prints(&mut vault).into_iter().filter(|p| p.subject == contact).collect();
    assert!(kept[0].written_release.is_some() && !kept[0].release_owed, "the release that holds is kept on the print, and nothing is owed");
    assert!(owed(&mut vault).is_empty());
}

/// ON TWO MACHINES, turned round now that a body's delete travels (the name is the baseline's and stays): a print
/// travels with its vault, a forget deletes it on the machine it is called on, and after the next exchange it is gone
/// on the other machine too and no exchange brings it back. (The second machine's copy crosses the delete on the way
/// once and is refused by the machine that forgot: `exchange_after_an_erase_with`.)
#[test]
fn on_two_machines_a_print_travels_and_a_forgotten_print_comes_back_at_the_next_exchange_until_a_bodys_delete_travels() {
    let mut vault = installed();
    let mut second = vault.pair_a_second_machine();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    vault.exchange_with(&mut second);
    vault.exchange_with(&mut second);
    assert_eq!((prints(&mut vault).len(), prints(&mut second).len()), (1, 1), "the print is on both machines");
    let gone: Forgotten = vault.owner(verbs::FORGET, &ForgetArgs { subject: None }, place());
    assert!(gone.deleted);
    assert!(prints(&mut vault).is_empty(), "gone on the machine that forgot");
    vault.exchange_after_an_erase_with(&mut second);
    vault.exchange_with(&mut second);
    assert_eq!((prints(&mut vault).len(), prints(&mut second).len()), (0, 0), "the forgotten print is gone on both machines, and stays gone");
}

/// One invitee is one speaker across the carried segments of a roster: two partial runs with the same one
/// invitee, each hearing one unknown speaker, name the invitee once.
#[test]
fn two_partial_runs_of_a_roster_with_one_invitee_name_the_invitee_once_and_the_second_unknown_speaker_stays_unknown() {
    let mut vault = installed();
    let (session, invitee) = (Id::of(TEST, &[b"session"]), Id::of(TEST, &[b"an invitee"]));
    let run = |segment: &str, key: &str, angle: f32| {
        let mut put = roster_of(session, Coverage::Partial, vec![heard(segment, key, 0, angle)], &[]);
        put.invitees = vec![invitee];
        put
    };
    let _: RosterPut = vault.owner(verbs::ROSTER_PUT, &run("s1", "k1", 2.0), place());
    let second: RosterPut = vault.owner(verbs::ROSTER_PUT, &run("s2", "k2", 4.0), place());
    assert_eq!(second.speakers, 2);
    let roster = the_roster(&mut vault);
    let told = |key: &str| roster.segments.iter().find(|s| s.speaker_key == key).map(|s| s.told.clone());
    assert_eq!(told("k1"), Some(ToldBy::Invitation { attendee: invitee }), "the first unknown speaker is the one invitee");
    assert!(matches!(told("k2"), Some(ToldBy::Unknown { .. })), "the invitee is placed already: {:?}", told("k2"));
}

/// Sentence 7, its first half: the print kind goes with the erase of the person it is keyed by. With the pack
/// switched off the Owner erases a member with the core's own verb: a scan of every stored row finds nothing of
/// that member's print, and the Owner's own print stands.
#[test]
fn with_the_pack_switched_off_the_erase_of_a_person_takes_their_print_and_its_samples_and_another_persons_print_stands() {
    let mut vault = installed();
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &SET);
    let member: Id = vault.let_in("member-1", Some(place())).person.0;
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(Some(member), 0.0, None), place());
    let mut own = enrol(None, 0.5, None);
    own.samples[0].sample_id = "sample-of-the-owner".into();
    let _: Enrolled = vault.owner(verbs::ENROLL, &own, place());
    assert_eq!(prints(&mut vault).len(), 2);
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_speaker_recognition::PACK, place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, member), place());
    let (theirs, others) = (vault.tables_holding(b"sample-1"), vault.tables_holding(b"sample-of-the-owner"));
    assert!(theirs.is_empty(), "no stored row holds the erased member's sample: {theirs:?}");
    assert!(others.iter().any(|t| t.starts_with("speaker.print")), "the Owner's own print stands: {others:?}");
}

/// The same for a contact, the core's `memory.contact`: a third party enrolled as a contact is keyed by the
/// contact's id, and the erase of the contact takes the print (old `lifetime.rs` took an erased contact's prints).
#[test]
fn with_the_pack_switched_off_the_erase_of_a_contact_takes_the_print_enrolled_for_it_and_its_samples() {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
    let mut vault = installed();
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &SET);
    let new = PutEntityInput { kind: core_pack_api::base::register::Name::new("memory.contact"), origin: b"counterparty-0001".to_vec(), label: "a third party".into(), fields: Default::default(), level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(place()), args: postcard::to_allocvec(&new).expect("plain data"), ..Default::default() };
    let row: RowKey = decode(&done(vault.owner_frame(PUT_ENTITY, frame, place()), &PUT_ENTITY).0);
    let contact = Id::from_stored(&row.key).expect("an entity is keyed by its id");
    let _: Enrolled = vault.owner(verbs::ENROLL, &of_a_contact(contact), place());
    let mut own = enrol(None, 0.5, None);
    own.samples[0].sample_id = "sample-of-the-owner".into();
    let _: Enrolled = vault.owner(verbs::ENROLL, &own, place());
    assert_eq!(prints(&mut vault).len(), 2);
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_speaker_recognition::PACK, place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&row, place());
    let (theirs, others) = (vault.tables_holding(b"sample-1"), vault.tables_holding(b"sample-of-the-owner"));
    assert!(theirs.is_empty(), "no stored row holds the erased contact's sample: {theirs:?}");
    assert!(others.iter().any(|t| t.starts_with("speaker.print")), "the Owner's own print stands: {others:?}");
}
