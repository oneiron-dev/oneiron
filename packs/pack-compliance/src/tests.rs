//! The declaration and the pure parts: the evaluator, the direction test and the seed's validation. The cases are
//! the old `campaign/compliance/tests.rs` (evaluator and classification), ported to rows and Settings.

use crate::direction::{classify, with_change};
use crate::forms::{
    AskReason, BasisFacts, ChangeClass, BasisBranch, BasisFact, BasisRequirement, FactName, PlaceObservation, PublicationFacts, ReceiverFacts, RuleKind,
    RuleRow, SenderFacts, Verdict,
};
use crate::judge::{Dials, Send, implies, is_stale, judge, select_place};
use crate::{PACK, declaration, seed};
use proptest::prelude::*;

fn rows() -> Vec<RuleRow> {
    seed::seed_rows().expect("the shipped seed reads and validates")
}

fn dials() -> Dials {
    Dials { strict_place: "EU/DE".into(), place_floor: 700, verified_max_age_secs: 31_536_000, contact_without_recorded_objection: true }
}

/// A moment at which every shipped row is fresh.
fn fresh_now() -> u64 {
    rows().iter().map(|r| r.verified_at).max().unwrap() + 1_000
}

/// Facts that satisfy every shipped place. Each case spoils exactly one axis.
fn receiver(place: Option<&str>) -> ReceiverFacts {
    ReceiverFacts {
        places: place.map(|p| vec![PlaceObservation { place: p.into(), observed_at: 1, per_mille: 1000 }]).unwrap_or_default(),
        legal_form: Some("corporate".into()),
        list_source: Some("double_opt_in".into()),
        publication: Some(PublicationFacts { published_by_receiver: true, in_course_of_business: true, no_marketing_statement_attached: true }),
        basis: BasisFacts { recorded: true, explicit_opt_in: true, ..BasisFacts::default() },
    }
}

fn sender() -> SenderFacts {
    SenderFacts { sender_identity_present: true, physical_address_present: true, optout_mechanism_present: true, commercial_marking_present: true }
}

fn verdict_with(rows: &[RuleRow], receiver: &ReceiverFacts, sender: &SenderFacts, channel: &str, now: u64) -> Verdict {
    judge(rows, &dials(), &Send { channel, sender, receiver, now_secs: now })
}

fn verdict(receiver: &ReceiverFacts, sender: &SenderFacts, channel: &str) -> Verdict {
    verdict_with(&rows(), receiver, sender, channel, fresh_now())
}

/// The first reason and the row it names, as the old evaluator's block.
fn first(v: &Verdict) -> Option<(AskReason, Option<(String, RuleKind)>)> {
    v.asks.first().map(|f| (f.reason, f.rule.as_ref().map(|r| (r.place.clone(), r.kind))))
}

#[test]
fn the_declaration_names_only_the_packs_own_names_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let under_pack = |n: &core_pack_api::base::register::Name| n.as_str().starts_with(&format!("{}.", PACK.as_str()));
    assert!(d.verbs.iter().all(|v| under_pack(&v.name)));
    assert!(d.keys.iter().all(|k| under_pack(&k.name)));
    assert!(d.kinds.iter().all(|k| under_pack(&k.name)));
}

#[test]
fn the_losses_the_declaration_names_no_effect_that_sends_or_spends_no_login_and_no_grant() {
    let d = declaration();
    assert!(d.effects.iter().all(|e| !e.guarded), "the pack reaches no guarded effect");
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.ports.is_empty() && v.on_outcome.is_none() && !v.reads_recipients));
    assert!(d.ports_offered.is_empty() && d.requests.shapes.is_empty(), "no port and no request leaves the vault");
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "no key is risky: the pack reaches none of the four losses");
    // The Grant it asks for itself. The power of the send it stands before: the core runs a blocking hook only for
    // an act its pack's own Grant reaches; the pack sends nothing: no code of it calls a send (the next test).
    // Memory's read: the claims it reads. Nothing that writes, and no power of Grant's own.
    let asked: Vec<&str> = d.grant_asked.powers.iter().map(|p| p.as_str()).collect();
    assert_eq!(asked, ["mail.message.send", "memory.read"]);
}

/// The pack sends nothing: no code of it calls a send. Its body calls no verb at all and no port: a claim is
/// withdrawn by Memory's own move, inside the caller's act.
#[test]
fn the_body_calls_no_send_verb_no_other_verb_and_no_port() {
    let sources = [include_str!("body.rs"), include_str!("judge.rs"), include_str!("direction.rs"), include_str!("seed.rs"), include_str!("forms.rs")];
    let count = |text: &str| sources.iter().map(|source| source.matches(text).count()).sum::<usize>();
    assert_eq!(count("call_verb(") + count("call_port("), 0, "no nested call and no port");
    assert_eq!(count("sends::") + count("MAIL_SEND") + count("CHANNELS_SEND"), 0, "no send verb is named outside the declaration");
    assert_eq!(count(".withdraw_claim("), 2, "Memory's move withdraws a claim: a changed basis and an unmark");
}

#[test]
fn the_shipped_seed_holds_the_31_rows_by_place() {
    let rows = rows();
    let count = |p: &str| rows.iter().filter(|r| r.place == p).count();
    assert_eq!(rows.len(), 31);
    assert_eq!([count("UK"), count("JP"), count("EU"), count("EU/DE"), count("EU/FR"), count("US"), count("none")], [6, 6, 5, 3, 2, 8, 1]);
    assert!(seed::shipped().unwrap().warning.contains("not legal advice"));
}

#[test]
fn a_set_of_rows_that_cannot_be_applied_the_same_way_every_time_is_refused() {
    let mut duplicated = rows();
    duplicated.push(duplicated[0].clone());
    assert!(seed::validate(&duplicated, "EU/DE").is_err(), "two rows of one identity");
    let mut no_disposition = rows();
    no_disposition.retain(|r| r.place != "none");
    assert!(seed::validate(&no_disposition, "EU/DE").is_err());
    let mut unbound = rows();
    for r in unbound.iter_mut().filter(|r| r.place == "JP") {
        r.exemption_evidence = None;
    }
    assert!(seed::validate(&unbound, "EU/DE").is_err(), "a conditional row with no evidence cannot be applied");
    assert!(seed::validate(&rows(), "ZZ").is_err(), "the strict place must have rows");
    let mut empty_branch = rows();
    empty_branch[0].basis_requirement = Some(BasisRequirement { any_of: vec![BasisBranch { all_of: vec![] }] });
    assert!(seed::validate(&empty_branch, "EU/DE").is_err(), "an empty branch would always hold");
}

#[test]
fn the_strictest_matching_rows_win() {
    let mut s = sender();
    s.commercial_marking_present = false;
    // Germany has no content-marking row of its own; the EU floor's row still governs.
    assert_eq!(first(&verdict(&receiver(Some("EU/DE")), &s, "email")), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::ContentMarking)))));
    assert_eq!(first(&verdict(&receiver(Some("UK")), &s, "email")), Some((AskReason::MissingMessageElement, Some(("UK".into(), RuleKind::ContentMarking)))));
    // A place with no postal-address row inherits none.
    let mut no_address = sender();
    no_address.physical_address_present = false;
    assert!(verdict(&receiver(Some("UK")), &no_address, "email").passes());
}

#[test]
fn an_unknown_place_is_judged_by_the_strict_places_rows_not_refused() {
    assert!(verdict(&receiver(None), &sender(), "email").passes(), "unknown place with good facts passes");
    let mut s = sender();
    s.optout_mechanism_present = false;
    let v = verdict(&receiver(None), &s, "email");
    assert_eq!(v.place_judged, "EU/DE");
    assert_eq!(first(&v), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::OptoutMechanism)))));
    assert!(verdict(&receiver(Some("ZZ")), &sender(), "email").passes(), "a place no row names takes the same road");
    let mut low = receiver(Some("US"));
    low.places[0].per_mille = 100;
    low.list_source = None;
    assert!(verdict(&low, &sender(), "email").passes(), "a distrusted US observation does not apply the US source row");
}

#[test]
fn a_channels_rows_reach_only_the_lanes_they_name() {
    let mut jp_email = receiver(Some("JP"));
    jp_email.publication = None;
    assert_eq!(first(&verdict(&jp_email, &sender(), "email")).map(|f| f.0), Some(AskReason::MissingPublicationContext));
    assert!(verdict(&jp_email, &sender(), "linkedin").passes());
    let mut no_form = receiver(Some("UK"));
    no_form.legal_form = None;
    no_form.basis.explicit_opt_in = false;
    assert_eq!(first(&verdict(&no_form, &sender(), "linkedin")).map(|f| f.0), Some(AskReason::MissingLawfulBasis));
    let mut us_no_form = receiver(Some("US"));
    us_no_form.legal_form = None;
    assert!(verdict(&us_no_form, &sender(), "linkedin").passes());
    // Germany's platform lane is bound by the EU floor's lawful basis (the old case named another seed's row).
    let mut de = receiver(Some("EU/DE"));
    de.legal_form = None;
    de.basis.explicit_opt_in = false;
    assert_eq!(first(&verdict(&de, &sender(), "linkedin")), Some((AskReason::MissingLawfulBasis, Some(("EU".into(), RuleKind::LawfulBasis)))));
    let mut fr = receiver(Some("EU/FR"));
    fr.legal_form = None;
    assert_eq!(first(&verdict(&fr, &sender(), "linkedin")).map(|f| f.0), Some(AskReason::UnknownLegalForm));
    let mut us_unknown_list = receiver(Some("US"));
    us_unknown_list.list_source = None;
    assert!(verdict(&us_unknown_list, &sender(), "linkedin").passes());
    // A channel no lawful-basis row covers cannot be judged: it asks.
    assert_eq!(first(&verdict(&receiver(Some("JP")), &sender(), "whatsapp")).map(|f| f.0), Some(AskReason::RuleViolation));
}

#[test]
fn each_of_the_three_publication_facts_is_needed() {
    for spoil in 0..3 {
        let mut r = receiver(Some("JP"));
        let p = r.publication.as_mut().unwrap();
        match spoil {
            0 => p.published_by_receiver = false,
            1 => p.in_course_of_business = false,
            _ => p.no_marketing_statement_attached = false,
        }
        assert_eq!(first(&verdict(&r, &sender(), "email")).map(|f| f.0), Some(AskReason::MissingPublicationContext));
    }
}

#[test]
fn an_unknown_list_source_asks_and_a_prohibited_one_is_a_violation() {
    let mut unknown = receiver(Some("US"));
    unknown.list_source = None;
    assert_eq!(first(&verdict(&unknown, &sender(), "email")), Some((AskReason::UnknownListSource, Some(("US".into(), RuleKind::SourceHygiene)))));
    let mut harvested = receiver(Some("US"));
    harvested.list_source = Some("harvested".into());
    assert_eq!(first(&verdict(&harvested, &sender(), "email")).map(|f| f.0), Some(AskReason::RuleViolation));
}

#[test]
fn a_stale_row_asks_and_one_second_earlier_it_does_not() {
    let rows = rows();
    let us_newest = rows.iter().filter(|r| r.place == "US" && r.channel != "linkedin").map(|r| r.verified_at).max().unwrap();
    let us_oldest = rows.iter().filter(|r| r.place == "US" && r.channel != "linkedin").map(|r| r.verified_at).min().unwrap();
    let edge = us_oldest + 31_536_000;
    assert!(edge >= us_newest);
    assert!(verdict_with(&rows, &receiver(Some("US")), &sender(), "email", edge).passes());
    let v = verdict_with(&rows, &receiver(Some("US")), &sender(), "email", edge + 1);
    assert_eq!(first(&v).map(|f| f.0), Some(AskReason::StaleRule));
}

#[test]
fn a_row_verified_after_now_is_stale_and_no_change_of_the_rows_moves_a_rows_verification_or_skips_a_version() {
    let base = rows();
    let mut future = base.clone();
    for r in &mut future {
        r.verified_at = u64::MAX;
    }
    assert_eq!(first(&verdict_with(&future, &receiver(Some("US")), &sender(), "email", fresh_now())).map(|f| f.0), Some(AskReason::StaleRule));
    // The date decides no verdict's direction, so the direction test cannot hold it back: `replaces` does.
    assert_eq!(classify(&base, &future), ChangeClass::Refresh);
    let held = &base[0];
    let next = |edit: &dyn Fn(&mut crate::forms::RuleRow)| {
        let mut row = held.clone();
        row.version += 1;
        row.penalty_note.push_str(" (stand-in note)");
        edit(&mut row);
        crate::direction::replaces(held, &row, true)
    };
    assert_eq!(next(&|_| {}), Ok(()), "the next version with the verification kept replaces the row");
    assert!(next(&|row| row.verified_at += 1).unwrap_err().contains("compliance.rules.verify"));
    assert!(next(&|row| row.source.citation.push('x')).unwrap_err().contains("compliance.rules.verify"));
    // The same version again (written against an older row), a version skipped, and the last version there is.
    assert!(next(&|row| row.version -= 1).is_err() && next(&|row| row.version += 1).is_err());
    let mut last = held.clone();
    last.version = u32::MAX;
    assert!(crate::direction::replaces(&last, &last, true).is_err());
}

#[test]
fn a_row_whose_place_or_channel_is_not_in_normal_form_is_refused() {
    let spelt = |edit: &dyn Fn(&mut crate::forms::RuleRow)| {
        let mut rows = rows();
        edit(&mut rows[0]);
        crate::seed::validate(&rows, "EU/DE")
    };
    assert_eq!(spelt(&|_| {}), Ok(()));
    assert!(spelt(&|row| row.place = row.place.to_ascii_lowercase()).unwrap_err().contains("normal form"));
    assert!(spelt(&|row| row.channel = "Email".into()).unwrap_err().contains("normal form"));
}

/// What the row in force stores holds no free text: every field of it is a token, a state, a number or a moment.
#[test]
fn a_list_source_or_a_legal_form_that_is_no_token_is_refused_so_the_row_in_force_holds_no_free_text() {
    let with_source = |source: &str| {
        let mut rows = rows();
        rows[0].prohibited_list_sources.push(source.into());
        crate::seed::validate(&rows, "EU/DE")
    };
    assert_eq!(with_source("stand_in_source_7"), Ok(()));
    for free_text in ["a sentence of words", "Purchased-List", "", &"a".repeat(crate::seed::MOST_TOKEN_BYTES + 1)] {
        assert!(with_source(free_text).unwrap_err().contains("token"), "{free_text:?} is no token");
    }
    let mut rows = rows();
    let with_forms = rows.iter_mut().find_map(|row| row.basis_requirement.as_mut()?.any_of.iter_mut().flat_map(|branch| &mut branch.all_of).find(|fact| !fact.tokens.is_empty())).expect("a shipped row names legal forms");
    with_forms.tokens.push("not a token".into());
    assert!(crate::seed::validate(&rows, "EU/DE").unwrap_err().contains("token"));
    // The stored form of a rule in force and the rule's words split the row with nothing lost and no word kept.
    let row = self::rows().remove(0);
    let stored = crate::forms::RuleInForce::of(&row, core_pack_api::rows::memory::RecordId(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("test.compliance"), &[b"a record"])));
    assert_eq!(stored.row(Some(&row.words())), row);
    let encoded = serde_json::to_string(&stored).unwrap();
    assert!(!encoded.contains(&row.requirement) && !encoded.contains(&row.penalty_note) && !encoded.contains(&row.source.citation), "the row in force holds no word of the rule");
}

#[test]
fn contact_without_recorded_objection_off_asks_for_a_recorded_opt_in() {
    let mut d = dials();
    d.contact_without_recorded_objection = false;
    let mut r = receiver(Some("US"));
    r.basis.explicit_opt_in = false;
    let v = judge(&rows(), &d, &Send { channel: "email", sender: &sender(), receiver: &r, now_secs: fresh_now() });
    assert!(v.asks.iter().any(|f| f.reason == AskReason::NoRecordedOptIn));
}

#[test]
fn a_row_added_to_a_named_place_tightens_and_lands() {
    let base = rows();
    let mut added = base.iter().find(|r| r.kind == RuleKind::SourceHygiene).unwrap().clone();
    added.place = "UK".into();
    assert_eq!(classify(&base, &with_change(&base, &[added])), ChangeClass::Tightening);
}

#[test]
fn a_reworded_requirement_a_dropped_source_and_a_new_place_are_not_tighter() {
    let base = rows();
    let mut reworded = base[0].clone();
    reworded.requirement.push_str(" This is now mandatory.");
    assert_eq!(classify(&base, &with_change(&base, &[reworded])), ChangeClass::LooseningOrUnordered);
    let mut fewer_sources = base.iter().find(|r| r.kind == RuleKind::SourceHygiene).unwrap().clone();
    fewer_sources.prohibited_list_sources.pop();
    assert_eq!(classify(&base, &with_change(&base, &[fewer_sources])), ChangeClass::LooseningOrUnordered);
    let mut zz = base.iter().find(|r| r.place == "US" && r.kind == RuleKind::LawfulBasis).unwrap().clone();
    zz.place = "ZZ".into();
    let seeded_zz = with_change(&base, &[zz]);
    assert_eq!(classify(&base, &seeded_zz), ChangeClass::LooseningOrUnordered, "a row that names a NEW place is not additive");
    let mut s = sender();
    s.optout_mechanism_present = false;
    assert!(!verdict_with(&base, &receiver(Some("ZZ")), &s, "email", fresh_now()).passes());
    assert!(verdict_with(&seeded_zz, &receiver(Some("ZZ")), &s, "email", fresh_now()).passes(), "the new place governs itself");
}

#[test]
fn a_lawful_basis_that_admits_fewer_sends_is_stricter_and_a_wider_one_is_not() {
    let base = rows();
    let uk = base.iter().find(|r| r.place == "UK" && r.channel == "email" && r.kind == RuleKind::LawfulBasis).unwrap().clone();
    let mut narrower = uk.clone();
    narrower.basis_requirement.as_mut().unwrap().any_of.truncate(2);
    assert_eq!(classify(&base, &with_change(&base, &[narrower.clone()])), ChangeClass::Tightening);
    // Back again is a loosening.
    let after = with_change(&base, &[narrower]);
    assert_eq!(classify(&after, &with_change(&after, &[uk])), ChangeClass::LooseningOrUnordered);
}

fn fact_strategy() -> impl Strategy<Value = BasisFact> {
    let forms = prop::collection::vec(prop::sample::select(vec!["company", "individual", "sole_trader", "partnership"]), 1..3)
        .prop_map(|v| v.into_iter().map(String::from).collect::<Vec<_>>());
    prop_oneof![
        Just(BasisFact { fact: FactName::ExplicitOptIn, tokens: vec![] }),
        Just(BasisFact { fact: FactName::NoObjection, tokens: vec![] }),
        Just(BasisFact { fact: FactName::ObtainedInSale, tokens: vec![] }),
        Just(BasisFact { fact: FactName::ObtainedInSaleOrNegotiation, tokens: vec![] }),
        Just(BasisFact { fact: FactName::LegalFormRecorded, tokens: vec![] }),
        forms.clone().prop_map(|tokens| BasisFact { fact: FactName::LegalFormIn, tokens }),
        forms.prop_map(|tokens| BasisFact { fact: FactName::LegalFormNotIn, tokens }),
    ]
}

fn requirement_strategy() -> impl Strategy<Value = BasisRequirement> {
    prop::collection::vec(prop::collection::vec(fact_strategy(), 1..4).prop_map(|all_of| BasisBranch { all_of }), 1..4).prop_map(|any_of| BasisRequirement { any_of })
}

fn receiver_strategy() -> impl Strategy<Value = ReceiverFacts> {
    (any::<[bool; 4]>(), prop::option::of(prop::sample::select(vec!["company", "individual", "sole_trader", "partnership", "other"]))).prop_map(|(b, form)| ReceiverFacts {
        legal_form: form.map(String::from),
        basis: BasisFacts { recorded: true, explicit_opt_in: b[0], no_objection: b[1], obtained_in_sale: b[2], obtained_in_sale_negotiation: b[3], ..BasisFacts::default() },
        ..ReceiverFacts::default()
    })
}

proptest! {
    /// `implies` is a proof: whenever it says the stricter requirement implies the weaker one, every receiver the
    /// stricter admits, the weaker admits too (the old FIX 9657 classification).
    #[test]
    fn implies_never_claims_an_order_a_receiver_disproves(a in requirement_strategy(), b in requirement_strategy(), r in receiver_strategy()) {
        if implies(&a, &b) && crate::judge::holds(&a, &r, &sender()) {
            prop_assert!(crate::judge::holds(&b, &r, &sender()));
        }
    }

    /// The same observations give the same place, in any order (the old ranking: the newest, then the token).
    #[test]
    fn the_place_chosen_does_not_depend_on_the_order_handed_in(obs in prop::collection::vec((0u64..4, prop::sample::select(vec!["UK", "eu/de", "US", "none"]), 0u16..1200), 0..6)) {
        let list: Vec<PlaceObservation> = obs.iter().map(|(at, p, m)| PlaceObservation { place: (*p).into(), observed_at: *at, per_mille: *m }).collect();
        let mut reversed = list.clone();
        reversed.reverse();
        prop_assert_eq!(select_place(&list), select_place(&reversed));
    }

    /// A row is fresh only inside its window, which opens at its verification.
    #[test]
    fn a_row_is_fresh_only_inside_its_window(verified in 1u64..u64::MAX / 2, now in 0u64..u64::MAX / 2, age in 0u64..100_000_000) {
        let mut row = rows()[0].clone();
        row.verified_at = verified;
        prop_assert_eq!(is_stale(&row, now, age), !(verified <= now && now <= verified + age));
    }

    /// No row can make a pass of a send another row asks for: adding a row never turns an ask into a pass when
    /// the place was already named (strictest wins, COMP-I1).
    #[test]
    fn adding_a_row_to_a_named_place_never_turns_an_ask_into_a_pass(i in 0usize..31, place in prop::sample::select(vec!["UK", "JP", "EU", "EU/DE", "US"]), r in receiver_strategy()) {
        let base = rows();
        let mut added = base[i].clone();
        added.place = place.into();
        prop_assume!(!base.iter().any(|r| r.rule_ref() == added.rule_ref()));
        let next = with_change(&base, &[added]);
        let mut receiver = r;
        receiver.places = vec![PlaceObservation { place: place.into(), observed_at: 1, per_mille: 1000 }];
        let before = verdict_with(&base, &receiver, &sender(), "email", fresh_now());
        let after = verdict_with(&next, &receiver, &sender(), "email", fresh_now());
        prop_assert!(before.passes() || !after.passes());
    }
}

#[test]
fn the_hook_goes_on_with_no_note_when_no_receiver_is_governed_and_asks_naming_each_failed_row_when_one_fails() {
    use core_pack_api::HookOutcome;
    assert_eq!(crate::body::before_send(&[]), vec![HookOutcome::Continue]);
    let mut r = receiver(Some("US"));
    r.list_source = None;
    let failing = verdict(&r, &sender(), "email");
    let passing = verdict(&receiver(Some("UK")), &sender(), "email");
    assert_eq!(crate::body::before_send(std::slice::from_ref(&passing)), vec![HookOutcome::Continue]);
    match crate::body::before_send(&[passing, failing]).as_slice() {
        [HookOutcome::Ask { question }] => assert!(question.contains("UnknownListSource") && (question.contains("US * source_hygiene") || question.contains("US email source_hygiene")), "{question}"),
        other => panic!("one ask: {other:?}"),
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 e185058df5b618b9646ba25da209cd4a9fc5aa00d193fd8249bc5fc18dc71558");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
