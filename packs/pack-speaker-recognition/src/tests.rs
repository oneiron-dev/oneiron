//! The declaration and the pure parts. Each numbered fix of the old files is a case a property here can produce.

use crate::forms::*;
use crate::matching::{self, Candidate, VectorError};
use crate::print::{self, PrintRow};
use crate::roster::{self, PutRefused};
use crate::{declaration, kinds, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose as IdPurpose};
use core_pack_api::rows::scope::Moment;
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
        relationship_ends: None,
        purpose: Purpose::MeetingAttribution,
        space: space(vectors[0].2.len() as u32),
        samples: vectors.iter().map(|(i, l, v)| sample(i, l, v.clone())).collect(),
        jurisdiction: Jurisdiction::Unresolved,
        written_release: None,
    }
}

fn heard(segment: &str, key: &str, start: u64, vector: Vec<f32>) -> SegmentHeard {
    SegmentHeard { segment_id: segment.into(), label: "d".into(), speaker_key: key.into(), start_ms: start, end_ms: start + 10, vector }
}

#[test]
fn the_declaration_validates_and_names_what_its_code_uses() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
    let names: BTreeSet<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    for v in [verbs::ENROLL, verbs::MATCH, verbs::ROSTER_PUT, verbs::ROSTER_ENTERED, verbs::FORGET, verbs::EXPIRE] {
        assert!(names.contains(&v), "{v} is declared");
    }
    assert!(d.kinds.iter().all(|k| k.name == kinds::PRINT || k.name == kinds::ROSTER));
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![crate::keys::ENROLL_NEEDS_YES], "one risky key");
    // The four losses: no port, no request, no guarded effect.
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    assert!(d.effects.iter().all(|e| !e.guarded));
    assert!(d.verbs.iter().find(|v| v.name == verbs::MATCH).is_some_and(|v| v.answer_not_kept));
}

#[test]
fn a_print_is_the_weighted_centre_in_sample_order_and_calibrated_by_languages() {
    let one = print::enrol(&enrol_args(&[("b", "en", vec![1.0, 0.0]), ("a", "ja", vec![0.0, 2.0])]), id(1), Moment(5), 2, None).expect("enrols");
    let two = print::enrol(&enrol_args(&[("a", "ja", vec![0.0, 2.0]), ("b", "en", vec![1.0, 0.0])]), id(1), Moment(5), 2, None).expect("enrols");
    assert_eq!(one.centroid, two.centroid, "the centre hangs on no order");
    assert_eq!((one.generation, one.calibration), (1, Calibration::Calibrated));
    let again = print::enrol(&enrol_args(&[("c", "en", vec![1.0, 1.0])]), id(1), Moment(9), 2, Some(&one)).expect("enrols again");
    assert_eq!((again.generation, again.calibration, again.first_enrolled, again.samples.len()), (2, Calibration::Collecting, Moment(5), 1), "replaced whole, next generation");
}

#[test]
fn a_contacts_sample_from_a_solo_session_and_a_third_partys_voice_with_no_release_are_refused() {
    let mut args = enrol_args(&[("a", "en", vec![1.0, 0.0])]);
    args.contact = Some(id(9));
    assert!(print::enrol(&args, id(1), Moment(1), 2, None).is_err());
    assert!(print::release_owed(&Jurisdiction::Unresolved, None, true), "fix 10218: unresolved law, third party, no release");
    assert!(!print::release_owed(&Jurisdiction::Unresolved, None, false), "the own voice is recorded only");
    assert!(!print::release_owed(&Jurisdiction::Resolved { jurisdiction: "x".into(), written_release_required: false }, None, true));
    let release = WrittenRelease { document_ref: "doc".into(), signed_at: Moment(1) };
    assert!(!print::release_owed(&Jurisdiction::Unresolved, Some(&release), true));
}

fn print_row(subject: Id, purpose: Purpose, ends: Option<u64>) -> PrintRow {
    let mut p = print::enrol(&enrol_args(&[("a", "en", vec![1.0, 0.0])]), subject, Moment(1), 2, None).expect("enrols");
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
    Candidate { subject, contact: None, space: s, centroid: unit(angle), calibration: Calibration::Collecting, generation: 1 }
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
        let a = matching::tell(&s, &matching::admit_segments(&segments, 2).unwrap(), &[], 0.65, 0.7, &[]).unwrap();
        let b = matching::tell(&s, &matching::admit_segments(&shuffled, 2).unwrap(), &[], 0.65, 0.7, &[]).unwrap();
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
        let told = matching::tell(&s, &matching::admit_segments(&[heard("g", "k", 0, unit(offset))], 2).unwrap(), &c, 0.65, 0.7, &[]).unwrap();
        let named = matches!(told[0].told, ToldBy::Print { .. });
        prop_assert_eq!(named, offset.cos() >= 0.65 + 1e-4 || (named && offset.cos() >= 0.65 - 1e-4));
    }
}

#[test]
fn a_tie_names_the_lower_subject_and_one_left_invitee_is_named_only_alone() {
    let s = Id::of(TEST, &[b"space"]);
    let (low, high) = if id(1) < id(2) { (id(1), id(2)) } else { (id(2), id(1)) };
    let c = vec![candidate(low, s, 0.0), candidate(high, s, 0.0)];
    let told = matching::tell(&s, &matching::admit_segments(&[heard("g", "k", 0, unit(0.0))], 2).unwrap(), &c, 0.65, 0.7, &[]).unwrap();
    assert!(matches!(told[0].told, ToldBy::Print { subject, .. } if subject == low));
    let one = matching::invite_remainder(&[id(3), low], &BTreeSet::from([low]), 1);
    assert_eq!(one, Some(id(3)));
    assert_eq!(matching::invite_remainder(&[id(3), id(4)], &BTreeSet::new(), 1), None, "two left: nobody named");
    assert_eq!(matching::invite_remainder(&[id(3)], &BTreeSet::new(), 2), None, "two unknown speakers: nobody named");
}

fn told(segment: &str, key: &str, by: ToldBy) -> SegmentTold {
    SegmentTold { segment_id: segment.into(), label: "l".into(), speaker_key: key.into(), start_ms: 0, end_ms: 10, told: by }
}

fn put_args(segments: Vec<SegmentTold>, coverage: Coverage) -> RosterPutArgs {
    RosterPutArgs { session: id(7), purpose: Purpose::MeetingAttribution, space: space(2), coverage, segments, entries: Vec::new() }
}

#[test]
fn fix_1522_a_partial_run_keeps_the_unheard_and_a_whole_run_rules_and_the_revision_moves_only_with_a_placement() {
    let s = print::space_id(&space(2));
    let unknown = ToldBy::Unknown { cluster: "unknown.1".into() };
    let first = roster::put(&put_args(vec![told("a", "ann", unknown.clone()), told("b", "bob", unknown.clone())], Coverage::Partial), s, None, |_, _| true).unwrap();
    assert_eq!(first.revision, 1);
    let partial = roster::put(&put_args(vec![told("c", "ann", unknown.clone())], Coverage::Partial), s, Some(&first), |_, _| true).unwrap();
    assert_eq!((partial.revision, partial.segments.len()), (1, 2), "bob is carried; no placement moved");
    let whole = roster::put(&put_args(vec![told("c", "ann", unknown.clone())], Coverage::WholeRecording), s, Some(&partial), |_, _| true).unwrap();
    assert_eq!((whole.revision, whole.segments.len()), (2, 1), "bob is ruled out; the revision moves");
}

#[test]
fn fix_10217_a_roster_naming_a_print_that_changed_is_not_kept_and_a_carried_one_leaves() {
    let s = print::space_id(&space(2));
    let by_print = ToldBy::Print { subject: id(1), generation: 1, calibration: Calibration::Collecting };
    let refused = roster::put(&put_args(vec![told("a", "ann", by_print.clone())], Coverage::Partial), s, None, |_, g| g == 2);
    assert_eq!(refused, Err(PutRefused::PrintChanged));
    let first = roster::put(&put_args(vec![told("a", "ann", by_print)], Coverage::Partial), s, None, |_, _| true).unwrap();
    let later = roster::put(&put_args(vec![told("b", "bob", ToldBy::Unknown { cluster: "unknown.1".into() })], Coverage::Partial), s, Some(&first), |_, _| false).unwrap();
    assert!(later.segments.iter().all(|t| t.speaker_key == "bob"), "ann's print no longer holds: she leaves");
}

#[test]
fn fix_3634_an_entry_is_kept_once_with_the_revision_it_entered_under() {
    let s = print::space_id(&space(2));
    let mut args = put_args(vec![told("a", "ann", ToldBy::Unknown { cluster: "unknown.1".into() })], Coverage::Partial);
    args.entries = vec![FirstEntry { speaker_key: "ann".into(), container: id(5), turn: id(6) }];
    let first = roster::put(&args, s, None, |_, _| true).unwrap();
    args.segments.push(told("b", "bob", ToldBy::Unknown { cluster: "unknown.2".into() }));
    let second = roster::put(&args, s, Some(&first), |_, _| true).unwrap();
    assert_eq!(second.entries.len(), 1, "an entry is not taken twice");
    assert_eq!(second.entries[0].revision, 1, "it keeps the revision it entered under");
}

#[test]
fn what_a_caller_hands_in_is_bounded() {
    assert!(print::space_holds(&space(matching::MAX_DIMENSION + 1)).is_err());
    let long = "x".repeat(129);
    assert!(matching::admit_segments(&[heard("g", &long, 0, vec![1.0])], 1).is_err());
    assert!(matching::admit_segments(&[heard("g", "k", 5, vec![1.0]), heard("g", "k", 6, vec![1.0])], 1).is_err(), "ids are distinct");
    assert!(matching::admit_segments(&[heard("g", "k", 0, vec![0.0])], 1).is_err(), "a zero vector has no direction");
    assert!(matching::admit_segments(&[heard("g", "k", 0, vec![f32::NAN])], 1).is_err());
}
