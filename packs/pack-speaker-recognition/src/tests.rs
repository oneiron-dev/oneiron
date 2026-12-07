//! The declaration and the pure parts. Each numbered fix of the old files is a case a property here can produce.

use crate::forms::*;
use crate::matching::{self, Candidate, Carried, VectorError};
use crate::print::{self, PrintRow};
use crate::roster::{self, RosterRow, SegmentKept};
use crate::{SpeakerBody, declaration, kinds, verbs};
use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::{Id, Purpose as IdPurpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Row, RowKey, Stamp, View};
use proptest::prelude::*;
use std::collections::BTreeSet;

const TEST: IdPurpose = IdPurpose::new("speaker.pure_test");

fn id(n: u8) -> Id {
    Id::of(TEST, &[&[n]])
}

fn space(dimension: u32) -> EmbeddingSpace {
    EmbeddingSpace { family: EmbeddingFamily::EcapaTdnn, model_id: "stand-in-model".into(), model_revision: "1".into(), sample_rate: 16_000, dimension, preprocessing: "none".into() }
}

fn sample(idn: &str, language: &str, vector: Vec<f32>) -> Sample {
    Sample { sample_id: idn.into(), source: "material-1".into(), source_sha256: "ab".repeat(32), language: language.into(), origin: SampleOrigin::OwnSoloSession { session: "s".into(), speaker_count: 1 }, duration_ms: 1_000, vector }
}

fn enrol_args(vectors: &[(&str, &str, Vec<f32>)]) -> EnrollArgs {
    EnrollArgs {
        subject: None,
        contact: None,
        relationship: None,
        purpose: Purpose::MeetingAttribution,
        space: space(vectors[0].2.len() as u32),
        samples: vectors.iter().map(|(i, l, v)| sample(i, l, v.clone())).collect(),
        jurisdiction: Jurisdiction::Unresolved,
        written_release: None,
    }
}

fn heard(segment: &str, key: &str, start: u64, vector: Vec<f32>) -> SegmentHeard {
    SegmentHeard { segment_id: segment.into(), speaker_key: key.into(), start_ms: start, end_ms: start + 10, vector }
}

#[test]
fn the_declaration_validates_and_names_what_its_code_uses() {
    let d = declaration();
    let names: BTreeSet<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    for v in [verbs::ENROLL, verbs::MATCH, verbs::ROSTER_PUT, verbs::ROSTER_ENTERED, verbs::FORGET, verbs::FORGET_OTHER, verbs::RELATIONSHIP_END, verbs::EXPIRE] {
        assert!(names.contains(&v), "{v} is declared");
    }
    // The Owner's two powers are in no role preset: the Gate gives them to nobody else until he does.
    assert!(d.words.role_presets.iter().all(|r| !r.powers.contains(&verbs::FORGET_OTHER) && !r.powers.contains(&verbs::RELATIONSHIP_END) && !r.powers.contains(&verbs::ENROLL)));
    assert!(d.kinds.iter().all(|k| k.name == kinds::PRINT || k.name == kinds::ROSTER));
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![crate::keys::ENROLL_NEEDS_YES, crate::keys::ENROLL_RELEASE_ASKED], "the two keys that guard another person's voice are risky");
    let release = d.keys.iter().find(|k| k.name == crate::keys::ENROLL_RELEASE_ASKED).expect("declared");
    assert_eq!(release.default, core_pack_api::decls::setting::Value::Absent, "no rule row is a state of its own: stored, and a release is owed");
    assert!(d.kinds.iter().all(|k| k.travels()), "a print and a roster travel with their vault");
    let print = d.kinds.iter().find(|k| k.name == crate::kinds::PRINT).expect("declared");
    assert_eq!(print.goes_with, vec![Name::new("people.person"), Name::new("memory.contact")], "a print goes with the erase of its contact or its person");
    assert!(d.jobs.iter().all(|j| j.runs_on == core_pack_api::decls::schedule::RunsOn::HomeMachine && j.may_be_taken_again), "the expiry is wanted once in the vault");
    assert!(d.words.role_presets.iter().all(|r| !r.powers.contains(&crate::verbs::RELEASE_OWED)), "the read of owed releases is the Owner's");
    let unstated = |verb: &Name| d.verbs.iter().any(|v| &v.name == verb && matches!(&v.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }));
    assert!(unstated(&crate::verbs::ROSTER_PUT) && unstated(&crate::verbs::RELATIONSHIP_END), "no undo is named that a repeat does not give");
    // The four losses: no port, no request, no guarded effect.
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    assert!(d.effects.iter().all(|e| !e.guarded));
    assert!(d.verbs.iter().find(|v| v.name == verbs::MATCH).is_some_and(|v| v.answer_not_kept));
}

#[test]
fn a_print_is_the_weighted_centre_in_sample_order_and_calibrated_by_languages() {
    let one = print::enrol(&enrol_args(&[("b", "en", vec![1.0, 0.0]), ("a", "ja", vec![0.0, 2.0])]), id(1), Moment(5), id(50), 2, None).expect("enrols");
    let two = print::enrol(&enrol_args(&[("a", "ja", vec![0.0, 2.0]), ("b", "en", vec![1.0, 0.0])]), id(1), Moment(5), id(50), 2, None).expect("enrols");
    assert_eq!(one.centroid, two.centroid, "the centre hangs on no order");
    assert_eq!((one.generation, one.calibration), (id(50), Calibration::Calibrated));
    let again = print::enrol(&enrol_args(&[("c", "en", vec![1.0, 1.0])]), id(1), Moment(9), id(51), 2, Some(&one)).expect("enrols again");
    assert_eq!((again.generation, again.calibration, again.first_enrolled, again.samples.len()), (id(51), Calibration::Collecting, Moment(5), 1), "replaced whole, under its own act's id");
}

/// Old fixes 10217 and 10219: a result of a print that was forgotten must not pass for the print enrolled after
/// it. Two first enrolments of one subject (a forget between them leaves no earlier print) carry two generations.
#[test]
fn a_print_enrolled_after_a_forget_carries_another_generation_than_the_print_forgotten() {
    let args = enrol_args(&[("a", "en", vec![1.0, 0.0])]);
    let before = print::enrol(&args, id(1), Moment(5), id(50), 2, None).expect("enrols");
    let after = print::enrol(&args, id(1), Moment(9), id(51), 2, None).expect("enrols after the forget");
    assert_ne!(before.generation, after.generation);
}

/// Old `storage_admission.rs`: a contact's voice only from an agreed diarized segment whose source is its
/// recording; a person's own voice only from their own solo session.
#[test]
fn a_sample_is_admitted_only_from_the_source_its_kind_of_print_takes() {
    let diarized = SampleOrigin::AgreedDiarizedSegment { recording: "rec-1".into(), segment_id: "seg-1".into() };
    let solo = SampleOrigin::OwnSoloSession { session: "s".into(), speaker_count: 1 };
    assert!(print::origin_admitted(&diarized, true, "rec-1").is_ok());
    assert!(print::origin_admitted(&diarized, false, "rec-1").is_err(), "a person's own print from a diarized segment is refused");
    assert!(print::origin_admitted(&diarized, true, "another-recording").is_err(), "a diarized sample's source names its recording");
    assert!(print::origin_admitted(&solo, false, "material-1").is_ok());
    assert!(print::origin_admitted(&solo, true, "material-1").is_err(), "a contact's sample from a solo session is refused");
    assert!(print::origin_admitted(&SampleOrigin::OwnSoloSession { session: "s".into(), speaker_count: 2 }, false, "material-1").is_err());
}

/// Old fix 10218 with `enrollment_law.rs`: a release counts only for the subject and the enrolment it names, and
/// whether one is asked is the place's rule, never the caller's word.
#[test]
fn a_release_counts_only_when_it_names_this_subject_and_this_enrolment() {
    let args = enrol_args(&[("a", "en", vec![1.0, 0.0])]);
    let enrolment = print::enrolment_id(&id(1), &args);
    let release = |subject: Id, enrolment: Id| WrittenRelease { document_ref: "release-document-0001".into(), signed_at: Moment(1), subject, enrolment };
    assert!(print::release_holds(&release(id(1), enrolment), &id(1), &enrolment));
    assert!(!print::release_holds(&release(id(2), enrolment), &id(1), &enrolment), "another subject's release");
    assert!(!print::release_holds(&release(id(1), print::enrolment_id(&id(1), &enrol_args(&[("b", "en", vec![1.0, 0.0])]))), &id(1), &enrolment), "another enrolment's release");
    assert!(!print::release_holds(&WrittenRelease { signed_at: Moment(0), ..release(id(1), enrolment) }, &id(1), &enrolment), "not signed");
    // As old `enrollment_law.rs` read a law: no rule stores and owes, a rule that asks none owes nothing, a rule
    // that asks waits; the owner's own voice and a release that holds owe nothing.
    use print::Release::{NotOwed, StoredAndOwed, Waits};
    assert_eq!([print::release(None, false, true), print::release(Some(false), false, true), print::release(Some(true), false, true)], [StoredAndOwed, NotOwed, Waits]);
    assert_eq!([print::release(Some(true), true, true), print::release(None, false, false), print::release(Some(true), false, false)], [NotOwed; 3]);
    // A release that does not hold is not kept on the print.
    let mut with_another = args.clone();
    with_another.written_release = Some(release(id(2), enrolment));
    assert_eq!(print::enrol(&with_another, id(1), Moment(1), id(50), 2, None).expect("enrols").written_release, None);
}

fn print_row(subject: Id, purpose: Purpose, ends: Option<u64>) -> PrintRow {
    let mut p = print::enrol(&enrol_args(&[("a", "en", vec![1.0, 0.0])]), subject, Moment(1), id(50), 2, None).expect("enrols");
    p.purpose = purpose;
    p.relationship_ends = ends.map(Moment);
    p
}

#[test]
fn fix_10217_a_print_takes_part_only_for_its_purpose_and_space_and_fix_10219_not_past_its_time() {
    let p = print_row(id(1), Purpose::MeetingAttribution, Some(100));
    let s = print::space_id(&space(2));
    assert!(print::candidate(&p, &s, Purpose::MeetingAttribution, Some(50), Moment(149)).is_some());
    assert!(print::candidate(&p, &s, Purpose::LiveInterlocutor, Some(50), Moment(1)).is_none(), "another purpose");
    assert!(print::candidate(&p, &print::space_id(&space(3)), Purpose::MeetingAttribution, None, Moment(1)).is_none(), "another space");
    assert!(print::candidate(&p, &s, Purpose::MeetingAttribution, Some(50), Moment(150)).is_none(), "its time ran out");
    assert!(print::candidate(&p, &s, Purpose::MeetingAttribution, None, Moment(u64::MAX)).is_some(), "no keeping time: no clock drops it");
}

#[test]
fn a_cross_space_comparison_is_an_error_never_a_low_score() {
    assert_eq!(matching::cosine_in_space(&id(1), &[1.0], &id(2), &[1.0]), Err(VectorError::CrossSpace));
}

fn unit(angle: f32) -> Vec<f32> {
    vec![angle.cos(), angle.sin()]
}

fn candidate(subject: Id, s: Id, angle: f32) -> Candidate {
    Candidate { subject, contact: None, space: s, centroid: unit(angle), calibration: Calibration::Collecting, generation: id(50) }
}

proptest! {
    /// Fix 10216: any number of unknown voices is joined whole, in tiles, as the components of the linked graph,
    /// each labelled by its earliest member whatever order the segments came in.
    #[test]
    fn fix_10216_unknown_voices_join_as_the_linked_components_whatever_the_order(angles in prop::collection::vec(0.0f32..6.28, 1..40), seed in any::<u64>()) {
        let s = Id::of(TEST, &[b"space"]);
        let segments: Vec<SegmentHeard> = angles.iter().enumerate().map(|(i, a)| heard(&format!("g{i:03}"), &format!("k{i}"), i as u64 * 20, unit(*a))).collect();
        let mut shuffled = segments.clone();
        let n = shuffled.len();
        for i in 0..n { shuffled.swap(i, (seed as usize).wrapping_add(i * 7) % n); }
        let a = matching::tell(&s, &matching::admit_segments(&segments, 2).unwrap(), &[], 0.65, 0.7, &[], &Carried::default()).unwrap();
        let b = matching::tell(&s, &matching::admit_segments(&shuffled, 2).unwrap(), &[], 0.65, 0.7, &[], &Carried::default()).unwrap();
        prop_assert_eq!(&a, &b);
        // Two segments in one cluster exactly when a chain of links at 0.7 joins them.
        let vectors: Vec<Vec<f32>> = matching::admit_segments(&segments, 2).unwrap().into_iter().map(|s| s.vector).collect();
        let mut parent: Vec<usize> = (0..n).collect();
        fn root(p: &mut Vec<usize>, mut x: usize) -> usize { while p[x] != x { x = p[x]; } x }
        for i in 0..n { for j in i + 1..n { if matching::cosine_similarity(&vectors[i], &vectors[j]).unwrap() >= 0.7 { let (ri, rj) = (root(&mut parent, i), root(&mut parent, j)); parent[ri.max(rj)] = ri.min(rj); } } }
        for i in 0..n { for j in 0..n {
            let same = root(&mut parent, i) == root(&mut parent, j);
            prop_assert_eq!(same, a[i].told == a[j].told);
        } }
    }

    /// A voice is named at or above the known threshold and never below; no candidate's centre joins the unknown.
    #[test]
    fn a_voice_is_named_at_or_above_known_and_unknown_below(offset in 0.0f32..1.6) {
        let s = Id::of(TEST, &[b"space"]);
        let c = [candidate(id(1), s, 0.0)];
        let told = matching::tell(&s, &matching::admit_segments(&[heard("g", "k", 0, unit(offset))], 2).unwrap(), &c, 0.65, 0.7, &[], &Carried::default()).unwrap();
        let named = matches!(told[0].told, ToldBy::Print { .. });
        prop_assert_eq!(named, offset.cos() >= 0.65 + 1e-4 || (named && offset.cos() >= 0.65 - 1e-4));
    }
}

#[test]
fn a_tie_names_the_lower_subject_and_one_left_invitee_is_named_only_alone() {
    let s = Id::of(TEST, &[b"space"]);
    let (low, high) = if id(1) < id(2) { (id(1), id(2)) } else { (id(2), id(1)) };
    let c = vec![candidate(low, s, 0.0), candidate(high, s, 0.0)];
    let told = matching::tell(&s, &matching::admit_segments(&[heard("g", "k", 0, unit(0.0))], 2).unwrap(), &c, 0.65, 0.7, &[], &Carried::default()).unwrap();
    assert!(matches!(told[0].told, ToldBy::Print { subject, .. } if subject == low));
    let one = matching::invite_remainder(&[id(3), low], &BTreeSet::from([low]), 1);
    assert_eq!(one, Some(id(3)));
    assert_eq!(matching::invite_remainder(&[id(3), id(4)], &BTreeSet::new(), 1), None, "two left: nobody named");
    assert_eq!(matching::invite_remainder(&[id(3)], &BTreeSet::new(), 2), None, "two unknown speakers: nobody named");
}

fn unknown() -> ToldBy {
    ToldBy::Unknown { cluster: "unknown.1".into() }
}

/// One put of the roster of session 7: `segments` as `(segment id, speaker key, how the put told it)`.
fn put(segments: &[(&str, &str, ToldBy)], coverage: Coverage, depart: &[&str], entries: Vec<FirstEntry>, prior: Option<&RosterRow>, current: impl Fn(&Id, &Id) -> bool) -> Result<(RosterRow, u32), &'static str> {
    let heard_now = segments.iter().map(|(segment, key, _)| heard(segment, key, 0, vec![1.0, 0.0])).collect();
    let told = segments.iter().map(|(segment, key, by)| SegmentTold { segment_id: (*segment).into(), speaker_key: (*key).into(), start_ms: 0, end_ms: 10, told: by.clone() }).collect();
    let args = RosterPutArgs { session: id(7), purpose: Purpose::MeetingAttribution, space: space(2), coverage, segments: heard_now, invitees: Vec::new(), entries, depart: depart.iter().map(|k| (*k).into()).collect() };
    let space = print::space_id(&space(2));
    let carried = roster::carried(&args, &space, prior, current)?;
    roster::put(&args, told, space, prior, &carried)
}

/// Old `vault.rs`, `depart_voice_speaker` (fix 1522): a departure is the act of a session and a speaker key. A put
/// that hears nothing, whatever space and purpose its call names, drops the departed speaker and nothing else; a
/// partial run that hears a voice in another space than the roster's is refused and drops nothing.
#[test]
fn fix_1522_a_departure_named_in_another_space_or_for_another_purpose_drops_only_the_departed_speaker() {
    let by_print = ToldBy::Print { subject: id(1), generation: id(50), calibration: Calibration::Collecting };
    let (first, _) = put(&[("a", "speaker-1", by_print), ("b", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), None, |_, _| true).unwrap();
    let other = print::space_id(&space(3));
    let mut args = RosterPutArgs { session: id(7), purpose: Purpose::LiveInterlocutor, space: space(3), coverage: Coverage::Partial, segments: Vec::new(), invitees: Vec::new(), entries: Vec::new(), depart: vec!["speaker-2".into()] };
    // No print stands for the call's purpose in the call's space: the segment told by a print stays all the same.
    let carried = roster::carried(&args, &other, Some(&first), |_, _| false).unwrap();
    let (left, departed) = roster::put(&args, Vec::new(), other, Some(&first), &carried).unwrap();
    assert_eq!((departed, left.space, left.revision), (1, first.space, 2), "one speaker left; the roster keeps its own space");
    assert_eq!(left.segments.iter().map(|s| s.speaker_key.as_str()).collect::<Vec<_>>(), vec!["speaker-1"]);
    args.depart.clear();
    args.segments = vec![heard("c", "speaker-3", 0, vec![1.0, 0.0, 0.0])];
    assert!(roster::carried(&args, &other, Some(&first), |_, _| true).is_err(), "a partial run in another space is refused");
}

/// One invitee is one speaker across the carried segments of a roster: a person a carried segment places is not
/// left to be named again, a carried unknown speaker counts among the unknown ones, and this run's unknown
/// speakers are numbered after the carried ones.
#[test]
fn an_invitee_a_carried_segment_places_is_not_named_again_and_unknown_speakers_are_numbered_after_the_carried_ones() {
    let s = print::space_id(&space(2));
    let tell = |key: &str, angle: f32, invitees: &[Id], carried: &Carried| {
        matching::tell(&s, &matching::admit_segments(&[heard("g", key, 0, unit(angle))], 2).unwrap(), &[], 0.65, 0.7, invitees, carried).unwrap().remove(0).told
    };
    let first = tell("k1", 0.0, &[id(3)], &Carried::default());
    assert_eq!(first, ToldBy::Invitation { attendee: id(3) }, "one invitee, one unknown speaker: named");
    let kept = SegmentKept { segment_id: "g".into(), speaker_key: "k1".into(), start_ms: 0, end_ms: 10, told: first };
    let second = tell("k2", 2.0, &[id(3)], &roster::settled(&[&kept], &[]));
    assert_eq!(second, ToldBy::Unknown { cluster: "unknown.1".into() }, "the invitee is placed already: the second speaker is unknown");
    let stranger = SegmentKept { told: second, speaker_key: "k2".into(), ..kept.clone() };
    let third = tell("k3", 4.0, &[], &roster::settled(&[&kept, &stranger], &[]));
    assert_eq!(third, ToldBy::Unknown { cluster: "unknown.2".into() }, "numbered after the carried unknown speaker");
    let fourth = tell("k4", 4.0, &[id(4)], &roster::settled(&[&stranger], &[]));
    assert!(matches!(fourth, ToldBy::Unknown { .. }), "two unknown speakers and one invitee: nobody is named");
    // A carried print places its contact too (old `vault.rs`, placements): the invitee who is that contact is not
    // named a second time by an invitation.
    let of_contact = Candidate { subject: id(7), contact: Some(id(8)), space: s, centroid: unit(0.0), calibration: Calibration::Collecting, generation: id(9) };
    let by_print = SegmentKept { told: ToldBy::Print { subject: id(7), generation: id(9), calibration: Calibration::Collecting }, speaker_key: "k5".into(), ..kept.clone() };
    let settled = roster::settled(&[&by_print], std::slice::from_ref(&of_contact));
    assert!(settled.placed.contains(&id(7)) && settled.placed.contains(&id(8)), "the subject and the contact are placed");
    assert!(matches!(tell("k6", 4.0, &[id(8)], &settled), ToldBy::Unknown { .. }), "the contact is not named again");
}

#[test]
fn fix_1522_a_partial_run_keeps_the_unheard_and_a_whole_run_rules_and_the_revision_moves_only_with_a_placement() {
    let (first, _) = put(&[("a", "speaker-1", unknown()), ("b", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), None, |_, _| true).unwrap();
    assert_eq!(first.revision, 1);
    let (partial, _) = put(&[("c", "speaker-1", unknown())], Coverage::Partial, &[], Vec::new(), Some(&first), |_, _| true).unwrap();
    assert_eq!((partial.revision, partial.segments.len()), (1, 2), "speaker-2 is carried; no placement moved");
    let (whole, _) = put(&[("c", "speaker-1", unknown())], Coverage::WholeRecording, &[], Vec::new(), Some(&partial), |_, _| true).unwrap();
    assert_eq!((whole.revision, whole.segments.len()), (2, 1), "speaker-2 is ruled out; the revision moves");
}

/// Old `vault.rs`, `depart_voice_speaker` (fix 1522): every earlier segment of the departed speaker leaves and the
/// revision moves; a speaker the roster does not hold departs no one; a later run that hears the speaker places
/// them again.
#[test]
fn fix_1522_a_departed_speaker_leaves_the_roster_and_a_later_run_that_hears_them_places_them_again() {
    let (first, _) = put(&[("a", "speaker-1", unknown()), ("b", "speaker-2", unknown()), ("c", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), None, |_, _| true).unwrap();
    let (nobody, departed) = put(&[], Coverage::Partial, &["speaker-9"], Vec::new(), Some(&first), |_, _| true).unwrap();
    assert_eq!((departed, &nobody), (0, &first), "a speaker it holds no segment of departs no one: the roster stands as it was");
    let (left, departed) = put(&[], Coverage::Partial, &["speaker-2"], Vec::new(), Some(&first), |_, _| true).unwrap();
    assert_eq!((departed, left.revision), (2, 2), "both segments leave and the revision moves");
    assert!(left.segments.iter().all(|s| s.speaker_key == "speaker-1"));
    let (back, _) = put(&[("d", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), Some(&left), |_, _| true).unwrap();
    assert_eq!((back.revision, back.segments.len()), (3, 2), "heard again: placed again");
    assert!(put(&[], Coverage::Partial, &[" "], Vec::new(), Some(&first), |_, _| true).is_err(), "a departure names a speaker key that holds");
}

#[test]
fn fix_10217_an_earlier_segment_told_by_a_print_that_is_not_the_subjects_print_now_leaves_the_roster() {
    let by_print = ToldBy::Print { subject: id(1), generation: id(50), calibration: Calibration::Collecting };
    let (first, _) = put(&[("a", "speaker-1", by_print)], Coverage::Partial, &[], Vec::new(), None, |_, _| true).unwrap();
    let (kept, _) = put(&[("b", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), Some(&first), |_, g| *g == id(50)).unwrap();
    assert_eq!(kept.segments.len(), 2, "the print of that enrolment still stands: carried");
    let (later, _) = put(&[("b", "speaker-2", unknown())], Coverage::Partial, &[], Vec::new(), Some(&first), |_, g| *g == id(51)).unwrap();
    assert!(later.segments.iter().all(|t| t.speaker_key == "speaker-2"), "the subject's print is of another enrolment now: the earlier segment leaves");
}

#[test]
fn fix_3634_an_entry_is_kept_once_with_the_revision_it_entered_under_and_the_entries_kept_have_one_ceiling() {
    let entry = |n: u32| FirstEntry { speaker_key: "speaker-1".into(), container: Id::of(TEST, &[b"container", &n.to_be_bytes()]), turn: id(6) };
    let (first, _) = put(&[("a", "speaker-1", unknown())], Coverage::Partial, &[], vec![entry(0)], None, |_, _| true).unwrap();
    let (second, _) = put(&[("a", "speaker-1", unknown()), ("b", "speaker-2", unknown())], Coverage::Partial, &[], vec![entry(0), entry(0)], Some(&first), |_, _| true).unwrap();
    assert_eq!(second.entries.len(), 1, "an entry is not taken twice");
    assert_eq!((second.revision, second.entries[0].revision), (2, 1), "it keeps the revision it entered under");
    let many = (1..=roster::MAX_ENTRIES_KEPT as u32).map(entry).collect();
    let refused = put(&[("a", "speaker-1", unknown())], Coverage::Partial, &[], many, Some(&first), |_, _| true);
    assert!(refused.is_err_and(|why| why.contains("MAX_ENTRIES_KEPT")), "one more than the ceiling is refused, and the refusal names the ceiling");
}

/// The rows a stand-in view gives: exactly these, to anyone.
struct Rows(Vec<(RowKey, Row)>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, r)| r.clone())
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(k, _)| &k.table == table && k.key.starts_with(prefix)).map(|(k, r)| (k.key.clone(), r.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// A row of the print kind whose bytes are no print (another build's form, a damaged row) still holds a voice.
#[test]
fn a_print_row_that_does_not_read_is_deleted_by_a_forget_and_counted_by_an_expiry() {
    let actor = Holder { kind: HolderKind::Person, id: id(1) };
    let place = Place::whole_world(id(2));
    let mut settings: std::collections::BTreeMap<_, _> = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
    settings.insert(crate::keys::PRINT_KEEP_AFTER_END, core_pack_api::decls::setting::Value::Int(0));
    let cx = ActContext { actor, for_whom: actor, place, settings, at: Moment(9), act: id(3), scope: ScopeValue::nothing(actor.id, Moment(9)) };
    let stamp = Stamp { who: actor.id, when: Moment(1), basis: id(4), machine: id(5) };
    let view = Rows(vec![(print::print_key(&actor.id), Row::new(kinds::PRINT, place, stamp, b"not the stored form of a print".to_vec()))]);
    let body = SpeakerBody::new();
    let forgotten = body.delete_print(&cx, &view, actor.id).expect("the forget is answered");
    assert!(postcard::from_bytes::<Forgotten>(&forgotten.output).expect("reads").deleted && !forgotten.batch.is_empty(), "the row at the key goes");
    let expired = body.expire(&cx, &view).expect("the expiry is answered");
    assert_eq!(postcard::from_bytes::<Expired>(&expired.output).expect("reads"), Expired { deleted: 0, unreadable: 1 });
    // An expired print the scan gives and a read at its key does not: counted, never read as "nothing was due".
    struct ScanOnly(Rows);
    impl View for ScanOnly {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0.scan(table, prefix)
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    let mut due = print::enrol(&enrol_args(&[("a", "en", vec![1.0, 0.0])]), actor.id, Moment(1), id(50), 2, None).expect("enrols");
    due.relationship_ends = Some(Moment(1));
    let draft = core_pack_api::rows::store::Draft::in_form(print::print_key(&actor.id), kinds::PRINT, place, &due).expect("a print is written");
    let hidden = ScanOnly(Rows(vec![(draft.key.clone(), Row::new(kinds::PRINT, place, stamp, draft.body))]));
    let passed = body.expire(&cx, &hidden).expect("the expiry is answered");
    assert_eq!((postcard::from_bytes::<Expired>(&passed.output).expect("reads"), passed.batch.is_empty()), (Expired { deleted: 0, unreadable: 1 }, true));
}

#[test]
fn what_a_caller_hands_in_is_bounded() {
    assert!(print::space_holds(&space(matching::MAX_DIMENSION + 1)).is_err());
    let long = "x".repeat(129);
    assert!(matching::admit_segments(&[heard("g", &long, 0, vec![1.0])], 1).is_err());
    assert!(matching::admit_segments(&[heard("g", "k", 5, vec![1.0]), heard("g", "k", 6, vec![1.0])], 1).is_err(), "ids are distinct");
    assert!(matching::admit_segments(&[heard("g", "k", 0, vec![0.0])], 1).is_err(), "a zero vector has no direction");
    assert!(matching::admit_segments(&[heard("g", "k", 0, vec![f32::NAN])], 1).is_err());
    // The texts an enrolment stores on the print have a ceiling each, named in the refusal.
    let long_origin = SampleOrigin::OwnSoloSession { session: long.clone(), speaker_count: 1 };
    assert_eq!(print::origin_admitted(&long_origin, false, "material-1"), Err(VectorError::Invalid("a sample's session, recording and segment id are at most 128 bytes (MAX_SESSION_KEY_BYTES)")));
    let mut args = enrol_args(&[("a", "en", vec![1.0, 0.0])]);
    args.jurisdiction = Jurisdiction::Resolved { jurisdiction: "x".repeat(matching::MAX_REFERENCE_BYTES + 1), written_release_required: true };
    assert!(print::enrol(&args, id(1), Moment(1), id(50), 2, None).is_err_and(|e| matches!(e, VectorError::Invalid(why) if why.contains("MAX_REFERENCE_BYTES"))));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 259a1132e9693012e95972788e8f29ff50006be6051f2f6a01c67e8edb1418e6");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
