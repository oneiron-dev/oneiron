//! The gate's sentences that can pass on the core as it is, and the four tests every pack owes. Sentences 2, 5 and
//! the hook's half of 4 need G79, G87 or G91: they are NOT PASSED in NOTES.md and have no test here.

use crate::vault::{Compliance, elsewhere, home, receiver, seed_rows, sender};
use core_gate::types::CallAnswer;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::record_key;
use core_secret::KeyHandle;
use pack_compliance::forms::{AskReason, ChangeClass, Changed, RuleInForce, RuleKind, RuleRef, RuleRow, Rules, RulesChange, RulesReadArgs};
use pack_compliance::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn land_the_seed(c: &mut Compliance) -> Changed {
    let (out, _) = done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: seed_rows() }, home()), &verbs::RULES_TIGHTEN);
    decode(&out)
}

/// The rows that name a rule in force, in the closed Store; the vault is opened again after.
fn stored_rule_rows(c: &mut Compliance) -> usize {
    let n = c.vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::TABLE_RULE_IN_FORCE).count();
    c.vault.reopen();
    n
}

/// The stored rows in force of one rule (one per writer and place), each with its key; the vault is opened again.
fn rows_in_force_of(c: &mut Compliance, rule: &RuleRef) -> Vec<(RowKey, Row)> {
    let of_rule = |row: &Row| row.read_in_form::<RuleInForce>().is_ok_and(|names| &names.rule == rule);
    let rows = c.vault.stored_rows().into_iter().filter(|(key, row)| key.table == kinds::TABLE_RULE_IN_FORCE && of_rule(row)).collect();
    c.vault.reopen();
    rows
}

/// A UK source-hygiene row: an addition to a named, covered place (a tightening).
fn uk_source_row() -> RuleRow {
    let mut row = seed_rows().into_iter().find(|r| r.kind == RuleKind::SourceHygiene).unwrap();
    row.place = "UK".into();
    row.requirement = "stand-in requirement 7f3a: the list source of a UK send is recorded".into();
    row
}

fn first_reason(c: &mut Compliance, r: pack_compliance::forms::ReceiverFacts, s: pack_compliance::forms::SenderFacts) -> Option<(AskReason, Option<(String, RuleKind)>)> {
    let v = c.judge(vec![r], s, "email").remove(0);
    v.asks.first().map(|f| (f.reason, f.rule.as_ref().map(|r| (r.place.clone(), r.kind))))
}

#[test]
fn with_the_31_seed_rows_in_the_vault_judge_gives_todays_verdicts_for_place_basis_and_strictest_wins_and_names_each_row_that_decided() {
    let mut c = Compliance::installed();
    let landed = land_the_seed(&mut c);
    assert_eq!(landed, Changed { class: ChangeClass::Refresh, rows_put: 31 }, "the shipped rows land as they are");
    assert_eq!(stored_rule_rows(&mut c), 31, "the 31 rows are in the vault");
    // Strictest wins: Germany has no content-marking row, the EU floor's row decides.
    let mut no_marking = sender();
    no_marking.commercial_marking_present = false;
    assert_eq!(first_reason(&mut c, receiver(Some("EU/DE")), no_marking), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::ContentMarking)))));
    // Place: the same facts under the UK pass; a US send with an unknown list source asks on the US row.
    assert_eq!(first_reason(&mut c, receiver(Some("UK")), sender()), None);
    let mut unknown_list = receiver(Some("US"));
    unknown_list.list_source = None;
    assert_eq!(first_reason(&mut c, unknown_list, sender()), Some((AskReason::UnknownListSource, Some(("US".into(), RuleKind::SourceHygiene)))));
    // Basis: the UK's lawful basis as data: no opt-in, no business form, no soft opt-in.
    let mut no_basis = receiver(Some("UK"));
    no_basis.basis.explicit_opt_in = false;
    no_basis.legal_form = Some("sole_trader".into());
    assert_eq!(first_reason(&mut c, no_basis, sender()), Some((AskReason::MissingLawfulBasis, Some(("UK".into(), RuleKind::LawfulBasis)))));
    // Every bound row is named.
    let v = c.judge(vec![receiver(Some("EU/DE"))], sender(), "email").remove(0);
    assert!(v.bound.iter().any(|r| r.place == "EU" && r.kind == RuleKind::LawfulBasis) && v.bound.iter().any(|r| r.place == "EU/DE"));
}

#[test]
fn a_looser_row_through_tighten_is_refused_a_tighter_row_lands_at_once_and_a_looser_row_is_in_force_only_after_the_owners_loosen() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    // A tighter row lands at once, by a member's call too.
    let member = c.vault.let_in("a member", Some(home()));
    let (out, _) = done(c.call(Some(&member.key), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::Tightening, rows_put: 1 });
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    assert_eq!(first_reason(&mut c, unknown_list.clone(), sender()).map(|f| f.0), Some(AskReason::UnknownListSource));
    // Memory's archive and delete, asked by the member who put the row, leave it in force. NOT PASSED and not
    // asked here: `memory.delete_own`. The core deletes a row its caller wrote, also in a pack's own table, so a
    // member takes his own tighter row back with it (need COMP-CC3; the test named for it below shows the door).
    let own_row = rows_in_force_of(&mut c, &uk_source_row().rule_ref()).remove(0).0;
    for verb in ["memory.archive", "memory.delete"] {
        let _ = memory_verb(&mut c, &member.key, verb, &own_row);
        c.vault.ticks(1);
    }
    assert_eq!(first_reason(&mut c, unknown_list.clone(), sender()).map(|f| f.0), Some(AskReason::UnknownListSource), "the member's own tighter row is still in force");
    // The looser row: the UK lane's source row taken back to a requirement that names no prohibited source.
    let mut looser = uk_source_row();
    looser.prohibited_list_sources.clear();
    looser.version += 1;
    let refusal = refused(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![looser.clone()] }, home()));
    assert_eq!(refusal.word, words::NOT_TIGHTER);
    // A member holds no power to loosen (it is in no role's preset): refused, and nothing of it is in force.
    let mut harvested = receiver(Some("UK"));
    harvested.list_source = Some("harvested".into());
    assert_eq!(refused(c.call(Some(&member.key), verbs::RULES_LOOSEN, &RulesChange { rows: vec![looser.clone()] }, home())).word.as_str(), "grant.missing_power");
    assert_eq!(first_reason(&mut c, harvested.clone(), sender()).map(|f| f.0), Some(AskReason::RuleViolation), "the looser row is in force nowhere before the Owner's word");
    // The Owner gives that member the power by name: the member's loosen WAITS for an Owner (it is held), and the
    // looser row is in force nowhere while it waits.
    c.vault.give(core_grant::Holder::person(member.person), None, &[verbs::RULES_LOOSEN], core_grant::Reach::Vault);
    let waits = c.call(Some(&member.key), verbs::RULES_LOOSEN, &RulesChange { rows: vec![looser.clone()] }, home());
    assert!(matches!(waits, CallAnswer::Held { .. }), "a member's loosen is held for an Owner's yes: {waits:?}");
    c.vault.ticks(2);
    assert_eq!(first_reason(&mut c, harvested.clone(), sender()).map(|f| f.0), Some(AskReason::RuleViolation), "held, the looser row is not in force");
    // The Owner's yes, and the ticks that run the held act: now it is in force.
    c.vault.answer_the_one_open_ask();
    c.vault.ticks(2);
    assert_eq!(first_reason(&mut c, harvested, sender()), None, "after the Owner's yes the looser row is in force");
    // The Owner's own loosen is his yes (by Check-in's shipped table his own act goes with no ask).
    looser.version += 1;
    looser.prohibited_list_sources.push("stand_in_source_o".into());
    let mut back = looser.clone();
    back.version += 1;
    back.prohibited_list_sources.clear();
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![looser] }, home()), &verbs::RULES_TIGHTEN);
    let (out, _) = done(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![back] }, home()), &verbs::RULES_LOOSEN);
    assert_eq!(decode::<Changed>(&out).class, ChangeClass::LooseningOrUnordered);
}

#[test]
fn a_receiver_of_unknown_place_is_judged_by_the_rows_of_compliance_strict_place_not_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    let v = c.judge(vec![receiver(None)], sender(), "email").remove(0);
    assert_eq!(v.place_judged, "EU/DE");
    assert!(v.passes(), "an unknown place with facts the strict place's rows accept passes");
    let mut no_way_out = sender();
    no_way_out.optout_mechanism_present = false;
    assert_eq!(first_reason(&mut c, receiver(None), no_way_out), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::OptoutMechanism)))));
}

#[test]
fn installed_with_the_cores_verb_its_verbs_answer_with_no_step_by_hand() {
    let mut c = Compliance::installed();
    // Before any row is landed the shipped rows are in force (the old rule: the seed while the vault holds none).
    assert!(c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].passes());
    let (out, _) = done(c.call(None, verbs::RULES_READ, &RulesReadArgs { place: Some("eu/de".into()), channel: Some("email".into()) }, home()), &verbs::RULES_READ);
    let rows = decode::<Rules>(&out).rows;
    assert!(!rows.is_empty() && rows.iter().all(|r| r.place == "EU" || r.place == "EU/DE"));
}

#[test]
fn closed_reopened_and_ticked_the_rows_and_verdicts_are_the_same_once() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    let before = c.judge(vec![unknown_list.clone()], sender(), "email");
    c.vault.close();
    c.vault.reopen();
    c.vault.ticks(4);
    assert_eq!(stored_rule_rows(&mut c), 32, "no row twice, none lost");
    assert_eq!(c.judge(vec![unknown_list], sender(), "email"), before);
}

#[test]
fn a_reader_at_another_place_sees_no_row_of_this_place_and_a_person_without_the_power_is_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    // The row is there for a reader at home.
    let read = |c: &mut Compliance, place| {
        let (out, _) = done(c.call(None, verbs::RULES_READ, &RulesReadArgs { place: Some("UK".into()), channel: None }, place), &verbs::RULES_READ);
        decode::<Rules>(&out).rows
    };
    assert!(read(&mut c, home()).iter().any(|r| r.kind == RuleKind::SourceHygiene));
    // At another place the home rows are not in force: only the shipped ones, without it.
    assert!(!read(&mut c, elsewhere()).iter().any(|r| r.kind == RuleKind::SourceHygiene && r.place == "UK"));
    // A person let in with no role reads nothing.
    let stranger = c.vault.let_in("no role", None).key;
    assert!(matches!(c.call(Some(&stranger), verbs::RULES_READ, &RulesReadArgs::default(), home()), CallAnswer::Refused { .. }));
}

#[test]
fn an_erase_of_a_rule_row_with_the_pack_switched_off_leaves_no_row_that_holds_its_words() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let words = b"stand-in requirement 7f3a";
    let before = c.vault.tables_holding(words);
    c.vault.reopen();
    assert!(before.iter().any(|t| t.starts_with("memory.record")), "the words sit in a Record of Memory's first: {before:?}");
    assert!(!before.iter().any(|t| t.starts_with("compliance.")), "no table of the pack's own holds a rule's words: {before:?}");
    // The core's search finds the rule by a word of its requirement.
    let found = |c: &mut Compliance| {
        use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
        let query = SearchQuery { words: Some("7f3a".into()), vector: None, tables: Vec::new(), limit: 0 };
        let (out, _) = done(c.call(None, SEARCH, &query, home()), &SEARCH);
        decode::<Vec<SearchHit>>(&out).into_iter().filter(|hit| hit.row.kind == kinds::RULE).count()
    };
    assert_eq!(found(&mut c), 1, "the core's search finds the rule's record");
    // The record of the rule in force, from the row of ids that names it.
    let names = rows_in_force_of(&mut c, &uk_source_row().rule_ref()).remove(0).1;
    let key = core_pack_api::rows::memory::record_key(names.read_in_form::<pack_compliance::forms::RuleInForce>().expect("it reads").record);
    // A later revision of the rule is a new record that names the first as its source.
    let mut revised = uk_source_row();
    revised.version += 1;
    revised.penalty_note = "stand-in note 9c1d".into();
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![revised] }, home()), &verbs::RULES_TIGHTEN);
    let later = c.vault.tables_holding(b"stand-in note 9c1d");
    c.vault.reopen();
    assert!(later.iter().any(|t| t.starts_with("memory.record")) && !later.iter().any(|t| t.starts_with("compliance.")), "{later:?}");
    // The pack switched off: the erase of the FIRST record is the core's alone, and it takes the revision too.
    done(c.call(None, core_pack::verbs::SWITCH_OFF, &pack_compliance::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    c.vault.erase_confirmed(&key, home());
    c.vault.ticks(8);
    assert_eq!(c.vault.tables_holding(words), Vec::<String>::new(), "no stored row keeps the erased row's words");
    c.vault.reopen();
    assert_eq!(c.vault.tables_holding(b"stand-in note 9c1d"), Vec::<String>::new(), "nor the words of the revision that named it as its source");
    c.vault.reopen();
    assert_eq!(found(&mut c), 0, "and the core's search no longer finds it");
    // Memory's side rows of the record went with it: no lineage row and no record still names its id.
    let naming = c.vault.tables_holding(&key.key);
    c.vault.reopen();
    assert!(!naming.iter().any(|t| t.contains("lineage") || t.contains("archive") || t.starts_with("memory.record")), "{naming:?}");
}


#[test]
fn a_row_older_than_compliance_verified_max_age_secs_makes_judge_ask_and_after_rules_verify_the_same_judgement_passes() {
    use pack_compliance::forms::{RowVerification, Verified, VerifyArgs};
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    // A year and a day later every shipped row is stale.
    c.vault.machine.later(366 * 86_400_000);
    let v = c.judge(vec![receiver(Some("UK"))], sender(), "email").remove(0);
    assert!(v.asks.iter().any(|f| f.reason == AskReason::StaleRule), "a stale row asks: {v:?}");
    let today = c.vault.now() / 1_000;
    let rows: Vec<RowVerification> = seed_rows()
        .into_iter()
        .filter(|r| v.bound.contains(&r.rule_ref()))
        .map(|r| RowVerification { rule: r.rule_ref(), expected_version: r.version, source: r.source.clone(), verified_at: today })
        .collect();
    let (out, _) = done(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows }, home()), &verbs::RULES_VERIFY);
    assert!(decode::<Verified>(&out).rows_verified > 0);
    assert!(c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].passes(), "after the verify the same judgement passes");
    // A verified date after now is refused.
    let r = seed_rows().remove(0);
    let future = RowVerification { rule: r.rule_ref(), expected_version: r.version, source: r.source, verified_at: today + 86_400 };
    assert_eq!(refused(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows: vec![future] }, home())).word, words::VERIFIED_IN_FUTURE);
}

#[test]
fn a_member_cannot_make_a_stale_row_fresh_through_tighten_and_only_rules_verify_moves_a_rows_verification() {
    use pack_compliance::forms::{RowVerification, VerifyArgs};
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    c.vault.machine.later(366 * 86_400_000);
    let member = c.vault.let_in("a member", Some(home())).key;
    let today = c.vault.now() / 1_000;
    let stale = |c: &mut Compliance| c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].asks.iter().any(|f| f.reason == AskReason::StaleRule);
    assert!(stale(&mut c), "a year and a day later the shipped rows are stale");
    // The date alone, and the date dressed as the next version with another penalty note: neither lands.
    let held = seed_rows().into_iter().find(|r| r.place == "UK" && r.kind == RuleKind::LawfulBasis).unwrap();
    let mut dated = held.clone();
    dated.verified_at = today;
    let mut dressed = dated.clone();
    dressed.version += 1;
    dressed.penalty_note.push_str(" (stand-in note)");
    for rows in [vec![dated], vec![dressed]] {
        let refusal = refused(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows }, home()));
        assert_eq!(refusal.word, words::ROWS_INVALID);
        assert!(refusal.why.contains("compliance.rules.verify"), "the refusal names the verb that moves a verification: {}", refusal.why);
    }
    // A row that is new to the rows cannot carry a date after now either.
    let mut ahead = uk_source_row();
    ahead.verified_at = today + 86_400;
    assert_eq!(refused(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![ahead] }, home())).word, words::VERIFIED_IN_FUTURE);
    // The verb that moves it is in no preset: the member holds no power to verify.
    let checked = RowVerification { rule: held.rule_ref(), expected_version: held.version, source: held.source.clone(), verified_at: today };
    assert_eq!(refused(c.call(Some(&member), verbs::RULES_VERIFY, &VerifyArgs { rows: vec![checked] }, home())).word.as_str(), "grant.missing_power");
    assert!(stale(&mut c), "the rows are as stale as before");
    // The Owner verifies a rule whose row a MEMBER put: the verification is the Owner's own row beside the
    // member's, which stays as it was, and the rule is fresh (the row verified earlier does not ask beside it).
    let rule = uk_source_row().rule_ref();
    done(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let members = rows_in_force_of(&mut c, &rule);
    let stale_source = |c: &mut Compliance| c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].asks.iter().any(|f| f.reason == AskReason::StaleRule && f.rule.as_ref() == Some(&rule));
    assert!(stale_source(&mut c), "the member's row carries the old verification");
    let checked = RowVerification { rule: rule.clone(), expected_version: uk_source_row().version, source: uk_source_row().source, verified_at: today };
    done(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows: vec![checked] }, home()), &verbs::RULES_VERIFY);
    assert!(!stale_source(&mut c), "verified by the Owner, the rule is fresh");
    let both = rows_in_force_of(&mut c, &rule);
    assert!(both.len() == 2 && both.contains(&members[0]), "the member's row and its stamp are as they were");
}

#[test]
fn a_change_of_a_row_carries_the_next_version_and_one_written_against_an_older_row_is_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    // One more prohibited source is stricter; the direction test passes it, the version decides.
    let mut stricter = uk_source_row();
    stricter.prohibited_list_sources.push("stand_in_source_a".into());
    let put = |c: &mut Compliance, row: &RuleRow| c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![row.clone()] }, home());
    assert_eq!(refused(put(&mut c, &stricter)).word, words::ROWS_INVALID, "the same version again is refused");
    stricter.version += 2;
    assert_eq!(refused(put(&mut c, &stricter)).word, words::ROWS_INVALID, "a version skipped is refused");
    stricter.version -= 1;
    let (out, _) = done(put(&mut c, &stricter), &verbs::RULES_TIGHTEN);
    assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::Tightening, rows_put: 1 });
    // A second writer who read the row before that change writes against the older version: refused.
    // It is a superset of the held sources, so the direction test passes it and the version rule alone refuses.
    let mut late = stricter.clone();
    late.prohibited_list_sources.push("stand_in_source_b".into());
    assert_eq!(refused(put(&mut c, &late)).word, words::ROWS_INVALID, "the older version plus one is the held version, not the next");
    // The row as it stands, sent again, writes nothing.
    let (out, _) = done(put(&mut c, &stricter), &verbs::RULES_TIGHTEN);
    assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::Refresh, rows_put: 0 });
}

#[test]
fn rows_landed_at_a_narrow_place_and_later_at_a_wider_one_leave_tighten_loosen_verify_and_judge_working_at_both() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Axis;
    use pack_compliance::forms::{RowVerification, VerifyArgs};
    let narrow = core_pack_api::rows::scope::Place { facet: Axis::One(Id::of(Purpose::new("test.compliance"), &[b"a facet"])), ..home() };
    let mut c = Compliance::installed();
    let land = |c: &mut Compliance, place| decode::<Changed>(&done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: seed_rows() }, place), &verbs::RULES_TIGHTEN).0);
    assert_eq!(land(&mut c, narrow).rows_put, 31);
    assert_eq!(land(&mut c, home()).rows_put, 31, "at the wider place nothing was stored: the seed lands there too");
    assert_eq!(stored_rule_rows(&mut c), 62);
    for place in [narrow, home()] {
        // Judge names each bound row once.
        let v = c.judge_at(place, vec![receiver(Some("UK"))], sender(), "email").remove(0);
        let once: std::collections::BTreeSet<_> = v.bound.iter().collect();
        assert!(v.passes() && once.len() == v.bound.len(), "one row of each identity is in force: {v:?}");
        // Tighten, verify and loosen each land.
        let mut row = uk_source_row();
        done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![row.clone()] }, place), &verbs::RULES_TIGHTEN);
        let checked = RowVerification { rule: row.rule_ref(), expected_version: row.version, source: row.source.clone(), verified_at: row.verified_at + 1 };
        done(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows: vec![checked] }, place), &verbs::RULES_VERIFY);
        row.verified_at += 1;
        row.version += 1;
        row.prohibited_list_sources.clear();
        let (out, _) = done(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![row] }, place), &verbs::RULES_LOOSEN);
        assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::LooseningOrUnordered, rows_put: 1 });
    }
    assert_eq!(stored_rule_rows(&mut c), 64, "each place holds its own 32 rows, none twice");
}

/// A send of mail's, asked for with one receiver in the frame. The draft it names does not exist: what is proved
/// is who judges the send, not what mail then does with it.
fn a_send_of_mails(vault: &mut proofs_host::Vault, who: Option<core_secret::KeyHandle>) -> CallAnswer {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::{ActInput, Recipient, RecipientRole};
    let id = Id::of(Purpose::new("test.compliance"), &[b"a draft"]);
    let args = postcard::to_allocvec(&pack_mail::forms::SendArgs { outgoing: id, version: id, draft_version: id }).unwrap();
    let recipients = vec![Recipient { role: RecipientRole::To, address: "bob@example.org".into() }];
    vault.call(who, pack_mail::verbs::MESSAGE_SEND, ActInput { args, recipients, ..ActInput::default() }, home())
}

/// Sentence 9, second half (COMP-I4): the hook's pass replaces neither the sender's Grant nor Check-in.
#[test]
fn a_send_that_passes_the_hook_is_still_refused_without_the_senders_power_and_is_asked_and_held_as_it_is_without_this_pack() {
    use proofs_host::{Build, Vault};
    // The same send in a vault without this pack: what mail's send answers on its own.
    let mut alone = Vault::open(Build::default().with_pack(pack_mail::declaration(), pack_mail::body()));
    alone.install(&pack_mail::declaration());
    let member_alone = alone.let_in("a member", Some(home())).key;
    let without = a_send_of_mails(&mut alone, Some(member_alone));
    // With this pack installed its hook stands before the send and goes on (no receiver is known to be governed).
    let mut c = Compliance::installed();
    c.vault.install(&pack_mail::declaration());
    let stranger = c.vault.let_in("no role", None).key;
    assert_eq!(refused(a_send_of_mails(&mut c.vault, Some(stranger))).word.as_str(), "grant.missing_power", "the hook's pass gives no power to send");
    let member = c.vault.let_in("a member", Some(home())).key;
    let with = a_send_of_mails(&mut c.vault, Some(member));
    assert!(matches!(with, CallAnswer::Held { .. }), "a member's send is held for its confirm, hook or no hook: {with:?}");
    assert!(matches!(without, CallAnswer::Held { .. }), "as it is without this pack: {without:?}");
    assert_eq!(c.vault.open_asks().len(), 1, "one ask, the send's: nothing leaves on the hook's pass alone");
    // Was the hook left out? The Gate writes a note on an act's measurement row for every hook it does not run
    // (its pack's own Grant does not reach the act). The Owner's yes and the ticks end the send (mail refuses the
    // draft that is not there), and no measurement row of this vault holds a note of this pack's hook. A hook
    // that ran and went on leaves no row of its own: that it ran is shown only by this absence (COMP-CC2).
    c.vault.answer_the_one_open_ask();
    let _ = c.vault.ticks_and_refusals(3);
    let rows = c.vault.stored_rows();
    c.vault.reopen();
    let measured = rows.iter().filter(|(key, _)| key.table.as_str() == "gate.measurement").filter_map(|(_, row)| row.read::<core_gate::call::Measurement>());
    let left_out = measured.filter(|m| m.hooks.iter().any(|note| note.hook == pack_compliance::HOOK_BEFORE_SEND)).count();
    assert_eq!(left_out, 0, "the Gate noted no run of compliance.before_send that it left out");
}

/// One of Memory's own verbs that take a row's key; they read their place from the input's frame.
fn memory_verb(c: &mut Compliance, who: &KeyHandle, verb: &'static str, key: &RowKey) -> CallAnswer {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(key).unwrap(), ..ActInput::default() };
    c.vault.call(Some(who.clone()), Name::new(verb), frame, home())
}

/// The door of the rules in force: what decides a send is the pack's own row, which only the pack's verbs write.
#[test]
fn a_member_archives_a_rules_record_with_the_cores_verb_and_judge_gives_the_same_verdict_and_rules_read_marks_its_words_as_not_shown() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    let member = c.vault.let_in("a member", Some(home())).key;
    let us_source = seed_rows().into_iter().find(|r| r.place == "US" && r.kind == RuleKind::SourceHygiene).unwrap();
    let mut unknown_list = receiver(Some("US"));
    unknown_list.list_source = None;
    let receivers = vec![unknown_list, receiver(Some("UK")), receiver(Some("EU/DE"))];
    let before = c.judge(receivers.clone(), sender(), "email");
    assert_eq!(before[0].asks.first().map(|f| (f.reason, f.rule.clone())), Some((AskReason::UnknownListSource, Some(us_source.rule_ref()))), "the US source row decides the first verdict");
    let read = |c: &mut Compliance| decode::<Rules>(&done(c.call(None, verbs::RULES_READ, &RulesReadArgs::default(), home()), &verbs::RULES_READ).0);
    let whole = read(&mut c);
    assert_eq!((whole.rows.len(), whole.words_not_shown.len()), (31, 0), "every rule's words show first");
    // The row in force of the US source rule, and the record of its words that the row names.
    let row_key = rows_in_force_of(&mut c, &us_source.rule_ref()).remove(0).0;
    let row_in_force = |c: &mut Compliance| {
        let row = c.vault.stored_rows().into_iter().find(|(key, _)| key == &row_key).expect("the row in force").1.read_in_form::<RuleInForce>().expect("it reads");
        c.vault.reopen();
        row
    };
    let in_force = row_in_force(&mut c);
    // A member archives that record with Memory's own verb: it is taken, and the rule stays in force.
    done(memory_verb(&mut c, &member, "memory.archive", &record_key(in_force.record)), &Name::new("memory.archive"));
    c.vault.ticks(2);
    assert_eq!(c.judge(receivers.clone(), sender(), "email"), before, "the same verdicts as before the archive");
    let after = read(&mut c);
    assert_eq!((after.rows.len(), &after.words_not_shown), (31, &vec![us_source.rule_ref()]), "the rule is answered, its words marked as not shown");
    let row = after.rows.iter().find(|r| r.rule_ref() == us_source.rule_ref()).unwrap();
    assert!(row.requirement.is_empty() && row.penalty_note.is_empty() && row.source.citation.is_empty(), "its words read as empty");
    assert_eq!((row.version, row.verified_at, &row.prohibited_list_sources), (us_source.version, us_source.verified_at, &us_source.prohibited_list_sources), "what decides a send is all there");
    // A rule whose words do not show blocks no change of ANOTHER rule at the place: a shipped UK row is refreshed
    // (the next version, another penalty note) and then verified again.
    let mut other = seed_rows().into_iter().find(|r| r.place == "UK").unwrap();
    other.version += 1;
    other.penalty_note = "stand-in note 4b2e".into();
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![other.clone()] }, home()), &verbs::RULES_TIGHTEN);
    let checked = pack_compliance::forms::RowVerification { rule: other.rule_ref(), expected_version: other.version, source: other.source.clone(), verified_at: other.verified_at + 1 };
    done(c.call(None, verbs::RULES_VERIFY, &pack_compliance::forms::VerifyArgs { rows: vec![checked] }, home()), &verbs::RULES_VERIFY);
    // The twin: Memory's verbs asked with the key of the ROW in force itself take no rule out of force either,
    // for a row the member did not write (a row the member wrote: need COMP-CC3).
    for verb in ["memory.archive", "memory.delete_own", "memory.delete"] {
        let _ = memory_verb(&mut c, &member, verb, &row_key);
        c.vault.ticks(1);
    }
    assert_eq!(c.judge(receivers.clone(), sender(), "email"), before, "a member's archive or delete of the row in force changes no verdict");
    // A row whose words do not show cannot be ordered against: a member's tighten does not replace it.
    let mut next = us_source.clone();
    next.version += 1;
    next.prohibited_list_sources.push("stand_in_source_c".into());
    assert_eq!(refused(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![next.clone()] }, home())).word, words::NOT_TIGHTER);
    // The same version put again is refused; the Owner's loosen with the next version replaces the row, and the
    // rule's words show again (a new record: its id is made with the id of the record it replaces).
    assert_eq!(refused(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![us_source.clone()] }, home())).word, words::ROWS_INVALID, "the same version again does not replace a row whose words do not show");
    done(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![next.clone()] }, home()), &verbs::RULES_LOOSEN);
    let replaced = read(&mut c);
    assert_eq!((replaced.rows.len(), replaced.words_not_shown.len()), (31, 0));
    assert!(replaced.rows.contains(&next), "the row in force is the Owner's, whole");
    // An ERASE of the record now in force (the Owner's, confirmed) changes no verdict either; the rule is put
    // again with the next version and its words show: the new record's id is no id used before.
    let judged = c.judge(receivers.clone(), sender(), "email");
    let erased = row_in_force(&mut c).record;
    assert_ne!(erased, in_force.record, "the Owner's row names a record of its own");
    c.vault.erase(&record_key(erased), home());
    assert_eq!(c.judge(receivers, sender(), "email"), judged, "the same verdicts as before the erase");
    assert_eq!(read(&mut c).words_not_shown, vec![us_source.rule_ref()], "the erased words are marked as not shown");
    let mut again = next.clone();
    again.version += 1;
    done(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![again.clone()] }, home()), &verbs::RULES_LOOSEN);
    let put_again = row_in_force(&mut c).record;
    assert!(put_again != erased && put_again != in_force.record, "a record id of its own");
    assert!(read(&mut c).rows.contains(&again), "the rule put again is in force, whole");
}

/// Strictest wins across places (sentence 1): a row at a narrow place never hides a stricter wider row.
#[test]
fn a_stricter_row_landed_at_a_wider_place_after_a_narrow_one_binds_a_send_at_the_narrow_place_and_only_the_changed_row_is_stored() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Axis, Place};
    let narrow = Place { facet: Axis::One(Id::of(Purpose::new("test.compliance"), &[b"a facet"])), ..home() };
    let mut c = Compliance::installed();
    let put = |c: &mut Compliance, row: &RuleRow, place: Place| decode::<Changed>(&done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![row.clone()] }, place), &verbs::RULES_TIGHTEN).0);
    // The first change at the narrow place stores that one row; nothing copies the seed there, and it still binds.
    let mut row = uk_source_row();
    assert_eq!(put(&mut c, &row, narrow).rows_put, 1);
    assert_eq!(stored_rule_rows(&mut c), 1, "only the changed row is stored");
    let mut no_basis = receiver(Some("UK"));
    no_basis.basis.explicit_opt_in = false;
    no_basis.legal_form = Some("sole_trader".into());
    assert_eq!(c.judge_at(narrow, vec![no_basis], sender(), "email")[0].asks.first().map(|f| f.reason), Some(AskReason::MissingLawfulBasis), "the shipped rows still bind at the narrow place");
    // A refresh of the narrow row: the next version, another penalty note.
    row.version += 1;
    row.penalty_note = "stand-in note 4b2e".into();
    assert_eq!(put(&mut c, &row, narrow).rows_put, 1);
    assert!(c.judge_at(narrow, vec![receiver(Some("UK"))], sender(), "email")[0].passes(), "a send from a double opt-in list passes the narrow row");
    // Later a stricter row of the same identity lands at the wider place: it prohibits that list source.
    let mut wide = uk_source_row();
    wide.prohibited_list_sources.push("double_opt_in".into());
    assert_eq!(put(&mut c, &wide, home()).rows_put, 1);
    for place in [home(), narrow] {
        let v = c.judge_at(place, vec![receiver(Some("UK"))], sender(), "email").remove(0);
        assert!(v.asks.iter().any(|f| f.rule.as_ref() == Some(&wide.rule_ref())), "the stricter wider row binds at the wide and at the narrow place: {v:?}");
        assert_eq!(v.bound.iter().filter(|r| **r == wide.rule_ref()).count(), 1, "and the rule is named once: {v:?}");
    }
    // A row stored ONLY at the wider place binds from there: a verification or a looser row at the narrow place
    // would change no verdict, and each is refused (no answer says "verified" or "put" for it).
    let mut only_wide = uk_source_row();
    only_wide.place = "EU/DE".into();
    assert_eq!(put(&mut c, &only_wide, home()).rows_put, 1);
    let checked = pack_compliance::forms::RowVerification { rule: only_wide.rule_ref(), expected_version: only_wide.version, source: only_wide.source.clone(), verified_at: only_wide.verified_at + 1 };
    assert_eq!(refused(c.call(None, verbs::RULES_VERIFY, &pack_compliance::forms::VerifyArgs { rows: vec![checked] }, narrow)).word, words::NO_SUCH_RULE);
    only_wide.version += 1;
    only_wide.prohibited_list_sources.clear();
    assert_eq!(refused(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![only_wide] }, narrow)).word, words::NO_SUCH_RULE);
    assert_eq!(stored_rule_rows(&mut c), 3, "nothing was stored at the narrow place for it");
}

/// COMP-CC3. The rows in force of one rule at one place are kept one per writer, so a member's tighten or refresh
/// writes beside the Owner's row and never over it: the Owner's row stands with its stamp and binds. And the core's
/// `memory.delete_own` takes no row of the pack's own table, the member's own tightening included: the core
/// refuses it with its word and leaves the row to the pack's verbs, so nobody takes a tightening back past
/// `compliance.rules.loosen`. Both rows stay in force and judge answers as after the tightening.
#[test]
fn comp_cc3_a_member_tightens_and_refreshes_beside_the_owners_row_and_the_cores_memory_delete_own_leaves_both_rows_in_force() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    let rule = uk_source_row().rule_ref();
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    let mut named_source = receiver(Some("UK"));
    named_source.list_source = Some("stand_in_source_m".into());
    let receivers = vec![unknown_list, named_source, receiver(Some("EU/DE"))];
    let before = c.judge(receivers.clone(), sender(), "email");
    let owners = rows_in_force_of(&mut c, &rule);
    assert_eq!(owners.len(), 1, "the Owner's row is the one row of the rule");
    // A member tightens (the next version, one more prohibited source), then refreshes (another penalty note).
    let member = c.vault.let_in("a member", Some(home())).key;
    let mut tighter = uk_source_row();
    tighter.version += 1;
    tighter.prohibited_list_sources.push("stand_in_source_m".into());
    done(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![tighter.clone()] }, home()), &verbs::RULES_TIGHTEN);
    let tightened = c.judge(receivers.clone(), sender(), "email");
    assert_ne!(tightened, before, "the member's tighter row binds beside the Owner's");
    tighter.version += 1;
    tighter.penalty_note = "stand-in note 4b2e".into();
    let (out, _) = done(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![tighter] }, home()), &verbs::RULES_TIGHTEN);
    assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::Refresh, rows_put: 1 });
    let both = rows_in_force_of(&mut c, &rule);
    assert_eq!(both.len(), 2, "one row per writer: the Owner's and the member's");
    assert!(both.contains(&owners[0]), "the Owner's row is as it was, with its stamp: neither the tighten nor the refresh wrote over it");
    let members = both.into_iter().find(|row| row != &owners[0]).unwrap();
    assert_ne!(members.1.stamp.who, owners[0].1.stamp.who, "the member's row carries the member's stamp");
    // Asked with the key of the Owner's row, the member's delete_own takes nothing; with his own key the core
    // refuses too: a row of the pack's own table is the pack's verbs' to remove.
    let _ = memory_verb(&mut c, &member, "memory.delete_own", &owners[0].0);
    c.vault.ticks(2);
    assert_eq!(c.judge(receivers.clone(), sender(), "email"), tightened, "a member's delete_own of the Owner's row takes nothing");
    let answer = memory_verb(&mut c, &member, "memory.delete_own", &members.0);
    let CallAnswer::Refused { refusal, .. } = &answer else { panic!("the core leaves a row of the pack's own table to the pack's verbs: {answer:?}") };
    assert_eq!(refusal.word.as_str(), "gate.row_of_a_packs_kind", "{refusal}");
    c.vault.ticks(2);
    let in_force = rows_in_force_of(&mut c, &rule);
    assert!(in_force.len() == 2 && in_force.contains(&owners[0]) && in_force.contains(&members), "the member's tighter row stays in force beside the Owner's");
    assert_eq!(c.judge(receivers, sender(), "email"), tightened, "judge gives the tighter verdicts still");
}
