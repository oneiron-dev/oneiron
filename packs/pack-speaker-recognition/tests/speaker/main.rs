//! The pack in a real, rooted vault through the base host and the real Gate: install, call, tick. One binary. Each
//! sentence of the gate that holds on the core as it is has a test named as the sentence; the others are NOT
//! PASSED in NOTES.md with the need that blocks them, and have no test here.

use core_gate::types::{CallAnswer};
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
