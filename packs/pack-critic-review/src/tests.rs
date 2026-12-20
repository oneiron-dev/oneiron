//! The declaration and the pure rules on a bench: every ported rule is a case a property produces.

use crate::forms::{Anchor, CriticAsked, FindingArgs, FindingBody, Flaw, FlawPlace, ReviewArgs, Scores, Scoring, Severity, TaskOutcome, Verdict, WeightSource};
use crate::rules::{
    AUTO_RESOLVE_PER_MILLE, Bounds, Read, check_anchor, check_finding, check_flaw, check_review, check_token, check_whole, flaw_fits, flaw_id, join,
    scoring_of, soft_verdict, spawn_key, triage, weights,
};
use crate::{body, declaration, keys, words};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;
use std::collections::BTreeMap;

const BOUNDS: Bounds = Bounds { ref_bytes: 256, id_bytes: 128, flaw_kind_bytes: 64, lens_bytes: 64, edit_bytes: 8192 };

fn id(n: u8) -> Id {
    Id::of(Purpose::new("critic.test"), &[&[n]])
}

fn subject() -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id(200))
}

fn finding(lens: &str, flaw: Option<Flaw>, verdict: Verdict, severity: Severity) -> FindingBody {
    FindingBody {
        review: id(100),
        run: id(101),
        lens: lens.into(),
        flaw,
        verdict,
        severity,
        hard_check_passed: None,
        out_of_scope: false,
        evidence: vec!["evidence-a".into()],
        suggested_edit: None,
    }
}

fn flaw(kind: &str) -> Option<Flaw> {
    Some(Flaw { kind: kind.into(), place: FlawPlace::BodyBytes { start: 0, end: 4 } })
}

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let d = declaration();
    core_pack::validate(&d).expect("the critic pack's declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(declaration().pin(), d.pin(), "the pin is stable");
}

#[test]
fn the_declaration_has_no_verb_that_leaves_the_store_and_no_request_with_a_secret() {
    let d = declaration();
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty() && verb.on_outcome.is_none() && verb.fills.is_none()));
    assert_eq!(d.requests, Default::default(), "no outside request is declared");
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    assert!(
        d.keys
            .iter()
            .filter(|key| !owner_open.contains(&key.name))
            .all(|key| key.set_by != core_pack_api::decls::setting::SetBy::Risky),
        "ruling (a): every key is NORMAL"
    );
}

#[test]
fn a_token_is_a_lowercase_letter_then_letters_digits_and_underscores() {
    for ok in ["a", "off_by_one", "x9"] {
        assert!(check_token(ok, 64, "flaw kind", &keys::FLAW_KIND_BYTES_MAX).is_ok(), "{ok}");
    }
    for bad in ["", "9a", "_a", "Ab", "a-b", "a b"] {
        assert_eq!(check_token(bad, 64, "flaw kind", &keys::FLAW_KIND_BYTES_MAX).unwrap_err().word, words::INPUT_UNREADABLE, "{bad:?}");
    }
    let long = "a".repeat(65);
    let refusal = check_token(&long, 64, "flaw kind", &keys::FLAW_KIND_BYTES_MAX).unwrap_err();
    assert_eq!(refusal.word, words::INPUT_TOO_LARGE);
    assert!(refusal.why.contains("critic.flaw_kind_bytes_max"), "the refusal names the key that would let it through");
}

proptest! {
    #[test]
    fn a_token_passes_exactly_when_the_old_rule_says_so(text in "[a-zA-Z0-9_ -]{0,70}") {
        let old = !text.is_empty() && text.len() <= 64 && text.as_bytes()[0].is_ascii_lowercase()
            && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        prop_assert_eq!(check_token(&text, 64, "lens id", &keys::LENS_BYTES_MAX).is_ok(), old);
    }

    #[test]
    fn a_byte_range_fits_only_inside_the_text_and_on_character_boundaries(start in 0u64..12, end in 0u64..12) {
        let text = "aé日bc";
        let f = Flaw { kind: "k".into(), place: FlawPlace::BodyBytes { start, end } };
        let (s, e) = (start as usize, end as usize);
        let old = s < e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e);
        prop_assert_eq!(flaw_fits(&f, Some(text)), old);
        prop_assert!(!flaw_fits(&f, None), "with no text a range names no place");
    }

    #[test]
    fn the_most_cautious_verdict_wins_a_join_and_a_mix_is_a_conflict(verdicts in prop::collection::vec(0u8..3, 1..6)) {
        let verdict = |n: u8| [Verdict::Accept, Verdict::Revise, Verdict::Discard][n as usize];
        let bodies: Vec<FindingBody> = verdicts.iter().map(|n| finding("lens", flaw("same_flaw"), verdict(*n), Severity::Low)).collect();
        let reads: Vec<Read<'_>> = bodies.iter().enumerate().map(|(i, b)| Read { id: id(i as u8), definition: id(50 + i as u8), hard_check: false, body: b }).collect();
        let joined = join(&subject(), &reads, &BTreeMap::new());
        prop_assert_eq!(joined.len(), 1, "one flaw at one place is one finding");
        let most = verdicts.iter().copied().max().map(verdict).unwrap();
        prop_assert_eq!(joined[0].verdict, most);
        prop_assert_eq!(joined[0].conflict, verdicts.iter().any(|n| verdict(*n) != most));
        prop_assert_eq!(joined[0].findings.len(), verdicts.len(), "the join keeps who raised it");
    }
}

#[test]
fn an_empty_byte_range_is_refused() {
    let empty = Flaw { kind: "k".into(), place: FlawPlace::BodyBytes { start: 3, end: 3 } };
    assert_eq!(check_flaw(&empty, &BOUNDS).unwrap_err().word, words::INPUT_UNREADABLE);
    assert!(check_flaw(&Flaw { kind: "k".into(), place: FlawPlace::WholeTarget }, &BOUNDS).is_ok());
}

#[test]
fn findings_join_on_the_flaw_and_place_and_out_of_scope_ones_are_left_out() {
    let a = finding("one", flaw("off_by_one"), Verdict::Revise, Severity::High);
    let b = finding("two", flaw("off_by_one"), Verdict::Revise, Severity::Low);
    let c = finding("three", flaw("missing_test"), Verdict::Accept, Severity::Info);
    let mut d = finding("three", None, Verdict::Discard, Severity::Blocking);
    d.out_of_scope = true;
    let reads = [(1, &a), (2, &b), (3, &c), (4, &d)].map(|(n, body)| Read { id: id(n), definition: id(50 + n), hard_check: false, body });
    let joined = join(&subject(), &reads, &BTreeMap::new());
    assert_eq!(joined.len(), 2, "the two doubles are one; the out of scope one is left out");
    assert_eq!(joined[0].key, flaw_id(&subject(), a.flaw.as_ref().unwrap()));
    assert_eq!(joined[0].severity, Severity::High, "ranked by severity first, and a joined finding takes the highest");
    assert_eq!(joined[0].confidence, 500, "two critics with no record: Beta(2, 2), mean one half");
    assert!(!joined[0].auto_resolved, "below the threshold of {AUTO_RESOLVE_PER_MILLE}");
}

#[test]
fn a_joined_finding_holds_ids_and_counts_and_no_word_of_its_findings() {
    let mut a = finding("one", flaw("off_by_one"), Verdict::Revise, Severity::High);
    a.evidence = vec!["evidence-words-a".into(), "evidence-words-b".into()];
    a.suggested_edit = Some("edit words of the finding".into());
    let b = finding("two", flaw("off_by_one"), Verdict::Revise, Severity::Low);
    let reads = [(1, &a), (2, &b)].map(|(n, body)| Read { id: id(n), definition: id(50 + n), hard_check: false, body });
    let joined = join(&subject(), &reads, &BTreeMap::new());
    assert_eq!((joined[0].evidence, joined[0].edit_of), (3, Some(id(1))), "evidence-a, -b and the shared evidence-a of b's form");
    let bytes = postcard::to_allocvec(&joined).unwrap();
    for words in [&b"evidence-words-a"[..], b"edit words of the finding"] {
        assert!(!bytes.windows(words.len()).any(|w| w == words), "a triage keeps no word of a finding (CRIT-DERIVED-SOURCE)");
    }
}

#[test]
fn a_finding_that_names_no_flaw_joins_no_other() {
    let a = finding("one", None, Verdict::Revise, Severity::Low);
    let b = finding("two", None, Verdict::Revise, Severity::Low);
    let reads = [(1, &a), (2, &b)].map(|(n, body)| Read { id: id(n), definition: id(50 + n), hard_check: false, body });
    assert_eq!(join(&subject(), &reads, &BTreeMap::new()).len(), 2);
}

#[test]
fn the_soft_verdict_follows_the_old_order() {
    let s = |accept, revise, discard| soft_verdict(&Scores { accept, revise, discard });
    assert_eq!(s(0, 0, 0), Verdict::Accept);
    assert_eq!(s(1, 1, 1), Verdict::Discard, "a tie goes to the most cautious");
    assert_eq!(s(2, 2, 1), Verdict::Revise);
    assert_eq!(s(3, 2, 1), Verdict::Accept);
}

#[test]
fn a_hard_check_not_passed_vetoes_and_a_repeated_opinion_counts_once() {
    let mut vetoed = finding("strict", flaw("ungrounded"), Verdict::Accept, Severity::Info);
    vetoed.hard_check_passed = Some(false);
    let accept = finding("soft", None, Verdict::Accept, Severity::Info);
    let reads = [Read { id: id(1), definition: id(51), hard_check: true, body: &vetoed }, Read { id: id(2), definition: id(52), hard_check: false, body: &accept }];
    let w = weights(&[(id(51), None), (id(52), None)], 350);
    let made = triage(&subject(), &reads, &BTreeMap::new(), &w);
    assert_eq!(made.verdict, Verdict::Discard);
    assert_eq!(made.hard_vetoes, vec![id(1)]);

    let revise = finding("soft", None, Verdict::Revise, Severity::Medium);
    let twice = [Read { id: id(3), definition: id(52), hard_check: false, body: &revise }, Read { id: id(4), definition: id(52), hard_check: false, body: &revise }];
    let made = triage(&subject(), &twice, &BTreeMap::new(), &w);
    assert_eq!(made.scores.revise, 500, "one critic's same opinion twice counts once, at weight one half times one");
}

#[test]
fn with_no_record_every_critic_weighs_the_same_and_says_so() {
    let used = weights(&[(id(1), None), (id(2), None), (id(3), None)], 350);
    assert!(used.iter().all(|w| w.weight == 500 && w.source == WeightSource::Equal), "{used:?}");
}

#[test]
fn the_hard_check_is_answered_exactly_when_the_lens_has_one() {
    let lens = CriticAsked { definition: id(1), lens: "strict".into(), hard_check: true };
    let mut args = FindingArgs { review: id(2), flaw: None, verdict: Verdict::Accept, severity: Severity::Low, hard_check_passed: None, out_of_scope: false, evidence: vec![], suggested_edit: None, served: vec![] };
    assert_eq!(check_finding(&args, &lens, &BOUNDS).unwrap_err().word, words::INPUT_UNREADABLE);
    args.hard_check_passed = Some(true);
    assert!(check_finding(&args, &lens, &BOUNDS).is_ok());
    // FIX 9939: the count of evidence references refuses nothing; each is checked.
    args.evidence = vec!["e".into(); 2000];
    assert!(check_finding(&args, &lens, &BOUNDS).is_ok());
    args.evidence.push(String::new());
    assert_eq!(check_finding(&args, &lens, &BOUNDS).unwrap_err().word, words::INPUT_UNREADABLE);
}

#[test]
fn a_review_asks_each_lens_once() {
    let critic = |lens: &str| CriticAsked { definition: id(1), lens: lens.into(), hard_check: false };
    let mut args = ReviewArgs { subject: subject(), critics: vec![critic("a"), critic("b")], prompt: "prompt-artifact-1".into() };
    assert!(check_review(&args, &BOUNDS).is_ok());
    args.critics.push(critic("a"));
    assert_eq!(check_review(&args, &BOUNDS).unwrap_err().word, words::INPUT_UNREADABLE);
    args.critics.clear();
    assert!(check_review(&args, &BOUNDS).is_err(), "a review asks at least one critic");
}

#[test]
fn a_spawn_key_is_made_from_the_review_and_the_critic() {
    let critic = CriticAsked { definition: id(1), lens: "a".into(), hard_check: false };
    assert_eq!(spawn_key(&id(9), &critic), spawn_key(&id(9), &critic), "the same review sends the same key");
    assert_ne!(spawn_key(&id(9), &critic), spawn_key(&id(8), &critic));
}

#[test]
fn a_triage_shown_fewer_findings_than_were_written_is_refused_critic_triage_not_whole_with_the_two_numbers() {
    let refusal = check_whole(2, 3).unwrap_err();
    assert_eq!(refusal.word, words::TRIAGE_NOT_WHOLE);
    assert!(refusal.why.contains('2') && refusal.why.contains('3'), "the refusal says both numbers: {}", refusal.why);
    assert!(check_whole(3, 3).is_ok() && check_whole(0, 0).is_ok());
}

#[test]
fn only_the_owners_verdict_scores_a_held_out_run_or_an_audit_is_stated_and_a_tasks_result_scores_none() {
    let row = RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id(3));
    assert_eq!(scoring_of(Some(&Anchor::OwnerVerdict { by: id(1) })), Scoring::Scores);
    assert_eq!(scoring_of(Some(&Anchor::HeldOutRun { run: row.clone() })), Scoring::StatedScoresNone);
    assert_eq!(scoring_of(Some(&Anchor::Audit { audit: row })), Scoring::StatedScoresNone);
    let result = Anchor::TaskResult { task: id(4), result: id(5), outcome: TaskOutcome::Done, by: id(6), judged: None };
    assert_eq!(scoring_of(Some(&result)), Scoring::ScoresNone);
    assert_eq!(scoring_of(Some(&Anchor::World { reference: "world-reference-0002".into() })), Scoring::ScoresNone);
    assert_eq!(scoring_of(None), Scoring::ScoresNone);
}

#[test]
fn an_outcome_without_an_anchor_is_refused_while_the_key_is_on() {
    let refusal = check_anchor(None, true, &BOUNDS).unwrap_err();
    assert_eq!(refusal.word, words::NO_ANCHOR);
    assert!(refusal.why.contains("critic.outcome.needs_anchor"), "the refusal names the key");
    assert!(check_anchor(None, false, &BOUNDS).is_ok());
    assert!(check_anchor(Some(&Anchor::OwnerVerdict { by: id(9) }), true, &BOUNDS).is_ok());
}

/// The reading's MED (the triage's readers): a triage is written from the reviewed row AND from every finding it
/// read, so a reader barred from one served row of one finding is not given that finding's id, verdict and severity
/// in it, and an erase of one finding takes it. The proof through the host waits for a finding that can be written (G76, G31).
#[test]
fn a_triage_is_written_from_the_reviewed_row_and_from_every_finding_it_read() {
    let subject = RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, id(1));
    let review = id(2);
    let sources = body::triage_sources(&subject, &review, &[id(3), id(4)]);
    let finding = |n| body::part_key(crate::kinds::FINDING, &review, &id(n));
    assert_eq!(sources, vec![subject.clone(), finding(3), finding(4)]);
    assert_eq!(body::triage_sources(&subject, &review, &[]), vec![subject], "with no finding, the reviewed row alone");
}

/// The reading's second MED: the count of findings is the review's ids-only rows of `critic.finding_id`, one for each
/// finding, never a field of the review's row (merged by the later stamp, two findings written on two machines left
/// a count of 1, and a reader shown 1 of them passed). A finding written through the host waits for G76, G31.
#[test]
fn the_findings_written_for_a_review_are_its_ids_only_rows_and_a_triage_shown_fewer_is_refused() {
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{Row, Stamp, View};
    struct Rows(Vec<(RowKey, Row)>);
    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.iter().find(|(at, _)| at == key).map(|(_, row)| row.clone())
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0.iter().filter(|(at, _)| &at.table == table && at.key.starts_with(prefix)).map(|(at, row)| (at.key.clone(), row.clone())).collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    let review = id(2);
    let stamp = Stamp { who: id(8), when: Moment(1), basis: id(9), machine: id(10) };
    let row = |of: &Id, own: u8| {
        let body = postcard::to_allocvec(&id(own)).expect("an id encodes");
        (body::part_key(crate::kinds::FINDING_ID, of, &id(own)), Row::new(crate::kinds::FINDING_ID, Place::whole_world(id(7)), stamp, body))
    };
    // Two findings written on two machines are two rows after the exchange; a row of another review is not counted.
    let view = Rows(vec![row(&review, 3), row(&review, 4), row(&id(6), 5)]);
    let written = body::findings_written(&view, &review);
    assert_eq!(written, 2);
    assert_eq!(check_whole(1, written).unwrap_err().word, words::TRIAGE_NOT_WHOLE, "a triage shown one of the two is not whole");
    assert!(check_whole(2, written).is_ok());
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 25d19a7cbe85a2e9ae64ce7a3b47f612decfb52ab835f68802b2021440139804",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
