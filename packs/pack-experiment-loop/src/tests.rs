//! The declaration, and the pack's own pure parts.

use crate::body::scoring::{Scored, word_of};
use crate::forms::*;
use crate::{axis, body, declaration, target, words};
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};
use proptest::prelude::*;

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_word_is_declared() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    // No word is declared twice, and each is the pack's own.
    let mut seen = std::collections::BTreeSet::new();
    for word in decl.words.error_words.iter().chain(&decl.words.receipt_words) {
        assert!(word.as_str().starts_with("experiment.") && seen.insert(word.clone()), "{word} is declared once, under the pack's name");
    }
    assert_eq!(decl.words.receipt_words, words::RECEIPTS.to_vec());
}

#[test]
fn both_ports_stay_inside_the_vault_and_every_undo_names_a_declared_verb() {
    let decl = declaration();
    let [targets, axes] = decl.ports_offered.as_slice() else { panic!("two ports") };
    assert_eq!((targets.name.clone(), targets.operations.len()), (target::PORT, 3));
    assert_eq!((axes.name.clone(), axes.operations.len()), (axis::PORT, 1));
    for operation in targets.operations.iter().chain(&axes.operations) {
        assert_eq!(operation.reach, Reach::Inside, "{} stays inside the vault", operation.name);
    }
    for verb in &decl.verbs {
        if let core_pack_api::Access::Write { undo: Undo::ByVerb { verb: undone_by }, .. } = &verb.access {
            assert!(decl.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
    }
    // The job is a declared write of the same name, and its power is in the Grant the pack asks for itself.
    for job in &decl.jobs {
        assert!(decl.verbs.iter().any(|verb| verb.name == job.name) && decl.grant_asked.powers.contains(&job.name));
    }
}

/// The Gate asks the body whether a frame reads before it holds an act: a frame whose arguments do not read as the
/// verb's input form is not held, and the one reader is the body's own.
#[test]
fn a_frame_whose_arguments_do_not_read_as_the_verbs_input_form_is_not_one_the_body_reads() {
    let frame = |args: Vec<u8>| core_pack_api::ActInput { args, ..core_pack_api::ActInput::default() }.encode();
    let of_a_campaign = encoded(&CampaignRef { campaign: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.frame_test"), &[b"a campaign"]) });
    let body = body();
    assert!(body.reads_input(&crate::verbs::CLOSE, &frame(of_a_campaign.clone())));
    assert!(body.reads_input(&crate::verbs::SELECT, &frame(of_a_campaign.clone())));
    for verb in [crate::verbs::OPEN, crate::verbs::FORK, crate::verbs::CONFIRM, crate::verbs::CASES_AUTHOR, crate::verbs::PICK_RECORD] {
        assert!(!body.reads_input(&verb, &frame(vec![0xff; 3])), "{verb} does not read three bytes of no form");
        assert!(!body.reads_input(&verb, &[0xff; 3]), "{verb} does not read a frame that is none");
    }
    assert!(!body.reads_input(&crate::verbs::HEARD, &frame(of_a_campaign)), "the entry that hears reads the core's own frame of changes");
}

/// Nothing takes a void back: the verb that voids a verdict declares no undo.
#[test]
fn the_void_of_a_verdict_declares_that_nothing_takes_it_back() {
    let decl = declaration();
    let void = decl.verbs.iter().find(|verb| verb.name == crate::verbs::VERDICT_VOID).expect("declared");
    assert!(matches!(&void.access, core_pack_api::Access::Write { undo: Undo::OneWay, .. }));
}

/// Sentence 7, its first half: the pack's own table of outside requests is empty, and no operation of its ports
/// leaves the vault.
#[test]
fn the_packs_own_table_of_outside_requests_is_empty() {
    let decl = declaration();
    assert!(decl.requests.shapes.is_empty());
    assert!(decl.ports_offered.iter().flat_map(|port| &port.operations).all(|operation| !operation.leaves_vault()));
}

/// The ask of a verdict is known by its question, put to people the pack would ask today: an Owner added since
/// the ask leaves it the verdict's ask; an ask that reached anyone else, or that names another verdict, is not it.
#[test]
fn the_ask_of_a_verdict_is_known_by_its_question_when_an_owner_was_added_since_and_never_when_it_reached_someone_the_pack_would_not_ask() {
    use crate::tasks_forms::{AskSpecFirst, is_the_ask_of, tradeoff_ask};
    let id = |n: u8| core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.ask_test"), &[&[n][..]]);
    let (verdict, first_owner, added_owner, writer) = (id(1), id(2), id(3), id(4));
    let seen = |verdict, who: Vec<core_pack_api::base::fingerprint::Id>| {
        let spec = tradeoff_ask(verdict, who);
        AskSpecFirst { what: spec.what, options: spec.options, rec: spec.rec, who: spec.who, need: spec.need, decide: spec.decide, until: spec.until, default: spec.default, consult: spec.consult }
    };
    let today = tradeoff_ask(verdict, vec![first_owner, added_owner]);
    assert!(is_the_ask_of(&seen(verdict, vec![first_owner]), &today), "an Owner was added since the ask");
    assert!(is_the_ask_of(&seen(verdict, vec![added_owner, first_owner]), &today), "the order of those asked says nothing");
    assert!(!is_the_ask_of(&seen(verdict, vec![first_owner, writer]), &today), "it reached the candidate's writer");
    assert!(!is_the_ask_of(&seen(verdict, Vec::new()), &today), "it reached nobody");
    assert!(!is_the_ask_of(&seen(id(9), vec![first_owner]), &today), "the ask of another verdict");
}

fn encoded<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The published bytes: a filler spells the forms again in its own crate and must meet these.
#[test]
fn the_published_forms_keep_their_bytes_and_every_enum_its_order() {
    assert_eq!(encoded(&AxisValue { value: Some(250_000), basis: 3 }), [0x01, 0x90, 0xA1, 0x0F, 0x03]);
    assert_eq!(encoded(&AxisValue { value: None, basis: 0 }), [0x00, 0x00]);
    assert_eq!(encoded(&CompareBytes { bytes: vec![7, 8, 9] }), [0x03, 7, 8, 9]);
    assert_eq!(encoded(&RunMeasure { axis: "cost".into(), value: MILLION }), [0x04, b'c', b'o', b's', b't', 0xC0, 0x84, 0x3D]);
    // A version's hash is its 32 bytes with no length before them.
    assert_eq!(encoded(&[5u8; 32] as &VersionHash), [5u8; 32]);
    assert_eq!([encoded(&AxisKind::Primary), encoded(&AxisKind::Floor), encoded(&AxisKind::Cost)], [[0], [1], [2]]);
    assert_eq!([encoded(&AxisFrom::Cases), encoded(&AxisFrom::Run), encoded(&AxisFrom::Filler)], [[0], [1], [2]]);
    assert_eq!([encoded(&VerdictWord::Better), encoded(&VerdictWord::NotBetter), encoded(&VerdictWord::Tradeoff), encoded(&VerdictWord::Unknown)], [[0], [1], [2], [3]]);
    assert_eq!([encoded(&CasePurpose::Development), encoded(&CasePurpose::HeldOut), encoded(&CasePurpose::Reference)], [[0], [1], [2]]);
    assert_eq!([encoded(&CandidateStateWord::Made), encoded(&CandidateStateWord::Measured), encoded(&CandidateStateWord::Ready), encoded(&CandidateStateWord::Pruned), encoded(&CandidateStateWord::Invalid)], [[0], [1], [2], [3], [4]]);
    assert_eq!([encoded(&MarkReason::Lost), encoded(&MarkReason::Duplicate), encoded(&MarkReason::Broken), encoded(&MarkReason::RuleBroken), encoded(&MarkReason::Withdrawn)], [[0], [1], [2], [3], [4]]);
    assert_eq!([encoded(&PickedBy::Rule), encoded(&PickedBy::Judgment), encoded(&PickedBy::Person)], [[0], [1], [2]]);
    assert_eq!(encoded(&Scorer::Digest), [0]);
}

fn an_axis() -> impl Strategy<Value = (u8, PartsPerMillion, PartsPerMillion)> {
    (0u8..3, 0..=4u32, 0..=4u32).prop_map(|(kind, before, after)| (kind, before * 250_000, after * 250_000))
}

fn scored(axes: &[(u8, PartsPerMillion, PartsPerMillion)], families: u32, unknown: bool) -> Scored {
    let kind = |index: u8| [AxisKind::Primary, AxisKind::Floor, AxisKind::Cost][usize::from(index)];
    let axes = axes.iter().enumerate().map(|(n, (index, before, after))| AxisMeasured { name: format!("axis{n}"), kind: kind(*index), before: *before, after: *after }).collect();
    Scored { cases: families, families, axes, unknown: if unknown { vec![("unmeasured".into(), AxisKind::Primary)] } else { Vec::new() } }
}

proptest! {
    /// The rules of a verdict's word (the brief's section 3, "kept"): better is better on one axis and worse on
    /// none; a tie is not better; a floor is not traded; and nothing better is said on too few families or with
    /// an axis that has no value.
    #[test]
    fn the_word_of_a_verdict_keeps_the_rules_of_dominance(axes in prop::collection::vec(an_axis(), 1..5), families in 0u32..12, min_families in 0u64..12, unknown in any::<bool>()) {
        let word = word_of(&scored(&axes, families, unknown), min_families);
        let gained = axes.iter().any(|(_, before, after)| after > before);
        let lost = axes.iter().any(|(_, before, after)| after < before);
        let floor_lost = axes.iter().any(|(kind, before, after)| *kind == 1 && after < before);
        let enough = !unknown && u64::from(families) >= min_families;
        if !gained && !lost {
            prop_assert_eq!(word, VerdictWord::NotBetter, "a tie on every axis is not better");
        }
        if floor_lost || (lost && !gained) {
            prop_assert_eq!(word, VerdictWord::NotBetter, "a floor is not traded, and a loss with no gain is not better");
        }
        prop_assert_eq!(word == VerdictWord::Better, gained && !lost && enough);
        prop_assert_eq!(word == VerdictWord::Tradeoff, gained && lost && !floor_lost && enough);
        prop_assert_eq!(word == VerdictWord::Unknown, gained && !floor_lost && !enough);
    }
}
