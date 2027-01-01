//! Public declaration, frame and wire compatibility.

use crate::forms::*;
use crate::{axis, body, declaration, target, words};
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};
use proofs_host::{
    frame,
    models::{encode as encoded, id},
};

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_word_is_declared() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    let mut seen = std::collections::BTreeSet::new();
    for word in decl.words.error_words.iter().chain(&decl.words.receipt_words) {
        assert!(
            word.as_str().starts_with("experiment.") && seen.insert(word.clone()),
            "{word} is declared once, under the pack's name"
        );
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
            assert!(
                decl.verbs.iter().any(|other| &other.name == undone_by),
                "{} is undone by a declared verb",
                verb.name
            );
        }
    }
    for job in &decl.jobs {
        assert!(
            decl.verbs.iter().any(|verb| verb.name == job.name)
                && decl.grant_asked.powers.contains(&job.name)
        );
    }
}

#[test]
fn a_frame_whose_arguments_do_not_read_as_the_verbs_input_form_is_not_one_the_body_reads() {
    let of_a_campaign = encoded(&CampaignRef { campaign: id("campaign") });
    let body = body();
    assert!(body.reads_input(&crate::verbs::CLOSE, &frame(of_a_campaign.clone())));
    assert!(body.reads_input(&crate::verbs::SELECT, &frame(of_a_campaign.clone())));
    for verb in [
        crate::verbs::OPEN,
        crate::verbs::FORK,
        crate::verbs::CONFIRM,
        crate::verbs::CASES_AUTHOR,
        crate::verbs::PICK_RECORD,
    ] {
        assert!(
            !body.reads_input(&verb, &frame(vec![0xff; 3])),
            "{verb} does not read three bytes of no form"
        );
        assert!(!body.reads_input(&verb, &[0xff; 3]), "{verb} does not read a frame that is none");
    }
    assert!(
        !body.reads_input(&crate::verbs::HEARD, &frame(of_a_campaign)),
        "the entry that hears reads the core's own frame of changes"
    );
}

#[test]
fn the_key_of_a_verdicts_ask_is_made_from_the_campaign_and_the_verdict_and_nothing_a_caller_chooses() {
    use crate::tasks_forms::tradeoff_ask_key;
    let (campaign, verdict, other) = (id("campaign"), id("verdict"), id("other"));
    let key = tradeoff_ask_key(campaign, verdict);
    assert!(key.starts_with(b"experiment.tradeoff.ask/"));
    for (a, b) in [(campaign, other), (other, verdict), (verdict, campaign)] {
        assert_ne!(key, tradeoff_ask_key(a, b));
    }
    assert!(key.len() <= 256, "{}", key.len());
}

#[test]
fn the_published_forms_keep_their_bytes_and_every_enum_its_order() {
    assert_eq!(encoded(&AxisValue { value: Some(250_000), basis: 3 }), [0x01, 0x90, 0xA1, 0x0F, 0x03]);
    assert_eq!(encoded(&AxisValue { value: None, basis: 0 }), [0x00, 0x00]);
    assert_eq!(encoded(&CompareBytes { bytes: vec![7, 8, 9] }), [0x03, 7, 8, 9]);
    assert_eq!(
        encoded(&RunMeasure { axis: "cost".into(), value: MILLION }),
        [0x04, b'c', b'o', b's', b't', 0xC0, 0x84, 0x3D]
    );
    assert_eq!(encoded(&[5u8; 32] as &VersionHash), [5u8; 32]);
    fn ordinal<T: serde::Serialize, const N: usize>(values: [T; N]) {
        for (n, value) in values.iter().enumerate() {
            assert_eq!(encoded(value), [n as u8]);
        }
    }
    ordinal([AxisKind::Primary, AxisKind::Floor, AxisKind::Cost]);
    ordinal([AxisFrom::Cases, AxisFrom::Run, AxisFrom::Filler]);
    ordinal([VerdictWord::Better, VerdictWord::NotBetter, VerdictWord::Tradeoff, VerdictWord::Unknown]);
    ordinal([CasePurpose::Development, CasePurpose::HeldOut, CasePurpose::Reference]);
    use CandidateStateWord::*;
    ordinal([Made, Measured, Ready, Pruned, Invalid]);
    use MarkReason::*;
    ordinal([Lost, Duplicate, Broken, RuleBroken, Withdrawn]);
    ordinal([PickedBy::Rule, PickedBy::Judgment, PickedBy::Person]);
    ordinal([Scorer::Digest]);
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.9.0 2b79fdcaed5c607e38a530193768a52afb9511484ac108e9258371a9b8dd64ca",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
