//! The pack in a real, rooted vault through the base host and the real Gate: install, call, tick. One binary. Each
//! sentence of the gate that holds on the core as it is has a test named as the sentence; the others are NOT
//! PASSED in NOTES.md with the need that blocks them, and have no test here.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose as IdPurpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_speaker_recognition::forms::*;
use pack_speaker_recognition::print::PrintRow;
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

fn enrol(subject: Option<Id>, angle: f32, ends: Option<u64>) -> EnrollArgs {
    EnrollArgs {
        subject,
        contact: None,
        relationship_ends: ends.map(Moment),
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

fn heard(segment: &str, key: &str, start: u64, angle: f32) -> SegmentHeard {
    SegmentHeard { segment_id: segment.into(), label: "diarized".into(), speaker_key: key.into(), start_ms: start, end_ms: start + 900, vector: voice(angle) }
}

fn matching(segments: Vec<SegmentHeard>) -> MatchArgs {
    MatchArgs { purpose: Purpose::MeetingAttribution, space: space(), segments, invitees: Vec::new() }
}

/// The prints as stored, read after a close; the vault is opened again.
fn prints(vault: &mut Vault) -> Vec<PrintRow> {
    let held = vault.stored_rows().into_iter().filter(|(k, _): &(RowKey, Row)| k.table == kinds::TABLE_PRINT).map(|(_, r)| r.read_in_form::<PrintRow>().expect("a print reads")).collect();
    vault.reopen();
    held
}

/// Every stored row of the tables that begin with `prefix`; the vault is opened again.
fn rows_under(vault: &mut Vault, prefix: &str) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table.as_str().starts_with(prefix)).collect();
    vault.reopen();
    rows
}

fn the_owners_id(vault: &mut Vault) -> Id {
    vault.owner_person().into()
}

#[test]
fn enrolling_again_replaces_the_print_whole_with_generation_2() {
    let mut vault = installed();
    let first: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    assert_eq!(first.generation, 1);
    let second: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.5, None), place());
    assert_eq!((second.generation, second.subject), (2, first.subject));
    let held = prints(&mut vault);
    assert_eq!(held.len(), 1, "one print per subject");
    assert_eq!((held[0].generation, held[0].samples.len()), (2, 1));
    assert!((held[0].centroid[0] - 0.5f32.cos()).abs() < 1e-4, "the second enrolment's voice alone");
}

#[test]
fn after_enrolment_match_names_the_subject_at_or_above_known_and_unknown_below_no_score_is_in_the_answer_or_a_roster_and_two_unknown_voices_at_or_above_link_are_one_unknown_speaker() {
    let mut vault = installed();
    let owner = the_owners_id(&mut vault);
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    // cos(0.8) = 0.697 (at or above 0.65); cos(0.9) = 0.622 (below). Two strangers at 2.0 and 2.3: cos(0.3) = 0.955.
    let segments = vec![heard("s1", "near", 0, 0.8), heard("s2", "far", 1_000, 0.9), heard("s3", "x", 2_000, 2.0), heard("s4", "y", 3_000, 2.3)];
    let answer = vault.owner_answer(verbs::MATCH, &matching(segments), place());
    let (bytes, _) = done(answer, &verbs::MATCH);
    let matched: Matched = decode(&bytes);
    assert!(matches!(&matched.segments[0].told, ToldBy::Print { subject, generation: 1, .. } if *subject == owner), "at or above known: named");
    let unknown: Vec<&ToldBy> = matched.segments[1..].iter().map(|s| &s.told).collect();
    assert!(matches!(unknown[0], ToldBy::Unknown { .. }), "below known: unknown");
    assert!(matches!(unknown[1], ToldBy::Unknown { .. }) && unknown[1] == unknown[2], "two strangers at or above link: one unknown speaker");
    assert_ne!(unknown[0], unknown[1], "the far voice is not linked to them (cos 1.1 = 0.45)");
    // No score: the cosine of the named voice is in no byte of the answer, and none in the roster kept.
    let score = (0.8f32).cos().to_le_bytes();
    assert!(!bytes.windows(4).any(|w| w == score), "no score in the answer");
    let put = RosterPutArgs { session: Id::of(TEST, &[b"session"]), purpose: Purpose::MeetingAttribution, space: space(), coverage: Coverage::WholeRecording, segments: matched.segments, entries: Vec::new() };
    let kept: RosterPut = vault.owner(verbs::ROSTER_PUT, &put, place());
    assert_eq!((kept.revision, kept.speakers), (1, 4));
    let rows = rows_under(&mut vault, "speaker");
    let roster = rows.iter().find(|(k, _)| k.table == kinds::TABLE_ROSTER).expect("the roster is kept");
    assert!(!roster.1.body.windows(4).any(|w| w == score), "no score in the roster");
    let row: RosterRow = roster.1.read_in_form().expect("a roster reads");
    assert!(row.segments.iter().all(|s| !matches!(s.told, ToldBy::Print { .. }) || s.speaker_key == "near"));
}

#[test]
fn a_roster_naming_a_print_that_was_enrolled_again_since_is_not_kept() {
    let mut vault = installed();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let matched: Matched = vault.owner(verbs::MATCH, &matching(vec![heard("s1", "near", 0, 0.1)]), place());
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let put = RosterPutArgs { session: Id::of(TEST, &[b"session"]), purpose: Purpose::MeetingAttribution, space: space(), coverage: Coverage::Partial, segments: matched.segments, entries: Vec::new() };
    assert_eq!(refused(vault.owner_answer(verbs::ROSTER_PUT, &put, place())).word, words::PRINT_CHANGED);
}

/// Sentence 5 is NOT PASSED (G10): the job's verb deletes for good, so it is one way and its firing asks the Owner
/// each time; a test lifts no hold. This door proves the one routine the job runs, called by the Owner by hand.
#[test]
fn the_owners_expire_by_hand_deletes_once_a_print_whose_keeping_time_ran_out_while_the_vault_was_closed() {
    let mut vault = installed();
    done(vault.set(None, keys::PRINT_KEEP_AFTER_END, Value::Int(60_000)), &core_gate::core_body::part_a::setting::SET);
    let now = vault.now();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, Some(now)), place());
    let kept: u64 = vault.owner(verbs::EXPIRE, &(), place());
    assert_eq!((kept, prints(&mut vault).len()), (0, 1), "inside its keeping time the print stays");
    // The keeping time (a minute after the relationship's end) runs out while the vault is closed.
    vault.close();
    vault.machine.later(120_000);
    vault.reopen();
    let deleted: u64 = vault.owner(verbs::EXPIRE, &(), place());
    assert_eq!(deleted, 1);
    assert!(prints(&mut vault).is_empty(), "the print whose time ran out is gone");
    let again: u64 = vault.owner(verbs::EXPIRE, &(), place());
    assert_eq!(again, 0, "a second run finds nothing");
}

#[test]
fn speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled() {
    let mut vault = installed();
    let member = vault.let_in("Mia", Some(place()));
    let contact = Id::of(TEST, &[b"a contact"]);
    let mut theirs = enrol(Some(contact), 0.0, None);
    theirs.contact = Some(contact);
    theirs.samples[0].origin = SampleOrigin::AgreedDiarizedSegment { recording: "rec-1".into(), segment_id: "seg-1".into() };
    theirs.jurisdiction = Jurisdiction::Resolved { jurisdiction: "stand-in".into(), written_release_required: false };
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::NO_YES, "on by default: no print without the subject's yes");
    // The member may change Settings: a normal key of the pack goes through, the risky one does not.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[core_gate::core_body::part_a::setting::SET], core_grant::Reach::Vault);
    let normal = vault.set(Some(member.key), keys::MATCH_KNOWN, Value::Int(700));
    let risky = vault.set(Some(member.key), keys::ENROLL_NEEDS_YES, Value::Bool(false));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "a normal key is not refused to him: {normal:?}");
    assert_eq!(refused(risky).word.as_str(), "setting.risky_needs_owner", "the risky key is the Owner's");
    let setting_rows = |vault: &mut Vault| {
        let held = vault.tables_holding(keys::ENROLL_NEEDS_YES.as_str().as_bytes()).into_iter().filter(|t| t.starts_with("setting.")).count();
        vault.reopen();
        held
    };
    let before = setting_rows(&mut vault);
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &core_gate::core_body::part_a::setting::SET);
    assert!(setting_rows(&mut vault) > before, "the Owner's change stands in a new row of Setting's");
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &theirs, place());
    assert_eq!(enrolled.subject, contact);
    // A caller's voice on a line is matched; a match writes nothing, so it enrols no one.
    let stranger: Matched = vault.owner(verbs::MATCH, &matching(vec![heard("c1", "caller", 0, 2.5)]), place());
    assert!(matches!(stranger.segments[0].told, ToldBy::Unknown { .. }));
    assert_eq!(prints(&mut vault).len(), 1, "no print of the caller");
}

#[test]
fn no_verb_of_the_pack_names_a_route_out_money_or_a_secret_and_a_wrong_match_changes_no_grant_and_lets_nobody_in() {
    let d = declaration();
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty(), "no route out");
    assert!(d.effects.iter().all(|e| !e.guarded), "no guarded effect: no money, no secret");
    let mut vault = installed();
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), place());
    let member = vault.let_in("Mia", Some(place()));
    let rows_before = rows_under(&mut vault, "grant");
    // The member's own voice is close to the Owner's print: a wrong match names the Owner.
    let wrong: Matched = match vault.call_as(&member.key, verbs::MATCH, &matching(vec![heard("m1", "mia", 0, 0.1)]), place()) {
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
    let member = vault.let_in("Ben", Some(elsewhere));
    let seen = vault.call_as(&member.key, verbs::MATCH, &matching(vec![heard("b1", "ben", 0, 0.0)]), elsewhere);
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
    let member = vault.let_in("Mia", Some(place()));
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
    let _: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.0, None), home);
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &enrol(None, 0.5, None), place())).word, words::ROW_ELSEWHERE);
    let again: Enrolled = vault.owner(verbs::ENROLL, &enrol(None, 0.5, None), home);
    assert_eq!(again.generation, 2);
}

#[test]
fn a_speakers_first_entry_into_a_container_is_answered_from_the_roster_with_the_revision_it_entered_under() {
    let mut vault = installed();
    let (session, room, turn) = (Id::of(TEST, &[b"session"]), Id::of(TEST, &[b"room"]), Id::of(TEST, &[b"turn"]));
    let unknown = SegmentTold { segment_id: "s1".into(), label: "unknown speaker 1".into(), speaker_key: "guest".into(), start_ms: 0, end_ms: 900, told: ToldBy::Unknown { cluster: "unknown.1".into() } };
    let put = RosterPutArgs { session, purpose: Purpose::MeetingAttribution, space: space(), coverage: Coverage::Partial, segments: vec![unknown], entries: vec![FirstEntry { speaker_key: "guest".into(), container: room, turn }] };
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

#[test]
fn a_third_partys_voice_waits_for_the_written_release_its_law_asks() {
    let mut vault = installed();
    done(vault.set(None, keys::ENROLL_NEEDS_YES, Value::Bool(false)), &core_gate::core_body::part_a::setting::SET);
    let contact = Id::of(TEST, &[b"a contact"]);
    let mut theirs = enrol(Some(contact), 0.0, None);
    theirs.contact = Some(contact);
    theirs.samples[0].origin = SampleOrigin::AgreedDiarizedSegment { recording: "rec-1".into(), segment_id: "seg-1".into() };
    theirs.jurisdiction = Jurisdiction::Resolved { jurisdiction: "stand-in".into(), written_release_required: true };
    assert_eq!(refused(vault.owner_answer(verbs::ENROLL, &theirs, place())).word, words::RELEASE_OWED);
    assert!(prints(&mut vault).is_empty(), "nothing is stored before the release");
    theirs.written_release = Some(WrittenRelease { document_ref: "release-1".into(), signed_at: Moment(1) });
    let enrolled: Enrolled = vault.owner(verbs::ENROLL, &theirs, place());
    assert_eq!(enrolled.subject, contact);
}
