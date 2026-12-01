//! The persona pack in a real, rooted vault through the base host: install, call and tick, every row written through a
//! verb, with the set-up of `proofs-host`. Each test is named as the sentence it proves.

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_persona::forms::{StandingBlock, StandingCompileArgs, StandingWritten, ClaimState, ExpressionChange, ExpressionValue, ExpressionWritten, StandingClaimArgs};
use pack_persona::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, holds, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("persona.real_vault_test");

/// A style token no other row of a test vault holds: what an erase must take.
const STYLE: &str = "zq-persona-style-token";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A vault with the pack installed by the core's verb and one tick, nothing by hand.
fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The frame of a call whose verb reads its place from the input.
fn framed<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

fn style_of(subject: Id, token: &str) -> ExpressionChange {
    ExpressionChange { subject, value: ExpressionValue::Style(token.into()), from: None, sources: Vec::new() }
}

/// Installed and used with no step by hand: a person's own word lands as a live claim of Memory's, of the pack's kind,
/// written by that person, at the person's place.
#[test]
fn the_pack_installed_by_the_cores_verb_states_a_persons_own_word_as_a_live_claim() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (out, _) = done(vault.call(None, verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), home()), home()), &verbs::EXPRESSION_SET);
    let written: ExpressionWritten = decode(&out);
    assert_eq!(written.state, ClaimState::Live);
    assert_eq!(written.claim.table, Name::new("memory.claim"));
    let rows = vault.stored_rows();
    let (_, row) = rows.iter().find(|(k, _)| k == &written.claim).expect("the claim is stored");
    assert_eq!(row.kind, kinds::EXPRESSION);
    assert_eq!(row.stamp.who, me, "the writer is the caller the Gate proved");
    assert!(row.place.is_inside(&home()));
    assert!(holds(&row.body, STYLE.as_bytes()), "the claim holds the value");
}

/// A value past the family's bound is refused and writes nothing.
#[test]
fn a_language_tag_past_its_bound_is_refused_and_writes_nothing() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let long = ExpressionChange { subject: me, value: ExpressionValue::Language(format!("en-{}", "abcdefgh-".repeat(4))), from: None, sources: Vec::new() };
    assert_eq!(refused(vault.call(None, verbs::EXPRESSION_SET, framed(&long, home()), home())).word, words::VALUE_REFUSED);
    assert!(!vault.stored_rows().iter().any(|(_, row)| row.kind == kinds::EXPRESSION), "no claim was written");
}

/// An agent proposes a standing claim about itself only: a proposal about another is refused.
#[test]
fn a_standing_proposal_about_anyone_but_the_caller_is_refused() {
    let mut vault = installed();
    let other = Id::of(TEST, &[b"another agent"]);
    let args = StandingClaimArgs { agent: other, text: "keeps the harbour log".into(), sources: Vec::new() };
    assert_eq!(refused(vault.call(None, verbs::STANDING_PROPOSE, framed(&args, home()), home())).word, words::VALUE_REFUSED);
}

/// Sentence 9, its second part: a Member cannot set either risky key and the Owner can. The member is given the
/// core's power to set a Setting at the vault, so the refusal is the risky mark's and not a missing power: the same
/// member sets a normal key of the pack.
#[test]
fn a_member_cannot_set_either_risky_key_and_the_owner_can() {
    let mut vault = installed();
    let member = vault.let_in("member", Some(home()));
    vault.give(Holder::person(member.person), None, &[Name::new("setting.set")], Reach::Vault);
    let normal = vault.set(Some(member.key), keys::SNAPSHOT_CLAIMS, Value::Int(8));
    assert!(!matches!(normal, core_gate::types::CallAnswer::Refused { .. }), "the member may change a normal key of the pack: {normal:?}");
    for key in [keys::SNAPSHOT_RESTRICTED, keys::SNAPSHOT_TOP_BAND] {
        let refusal = refused(vault.set(Some(member.key), key.clone(), Value::Bool(true)));
        assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"), "{key}: refused for the risky mark: {refusal:?}");
        assert!(refusal.why.contains(key.as_str()), "the refusal names the Setting: {}", refusal.why);
        match vault.set(None, key.clone(), Value::Bool(true)) {
            core_gate::types::CallAnswer::Done { .. } => {}
            core_gate::types::CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
            other => panic!("the Owner changes the risky Setting {key}: {other:?}"),
        }
    }
}

/// A second reader who must not see does not write: a person with no Grant is refused, and a member of one world is
/// refused in another.
#[test]
fn a_person_without_the_power_and_a_member_of_another_world_cannot_state_a_preference() {
    let mut vault = installed();
    let stranger = vault.let_in("stranger", None);
    let member = vault.let_in("member", Some(home()));
    let someone = Id::of(TEST, &[b"someone"]);
    let _ = refused(vault.call(Some(stranger.key), verbs::EXPRESSION_SET, framed(&style_of(someone, STYLE), home()), home()));
    let _ = refused(vault.call(Some(member.key), verbs::EXPRESSION_SET, framed(&style_of(someone, STYLE), elsewhere()), elsewhere()));
    assert!(!vault.stored_rows().iter().any(|(_, row)| row.kind == kinds::EXPRESSION), "no claim was written");
}

/// Close, reopen and tick: the claim is there as it was and a tick owes nothing of the pack's.
#[test]
fn after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (out, _) = done(vault.call(None, verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), home()), home()), &verbs::EXPRESSION_SET);
    let written: ExpressionWritten = decode(&out);
    let before: Vec<(RowKey, Vec<u8>)> = vault.stored_rows().into_iter().filter(|(k, _)| k == &written.claim).map(|(k, r)| (k, r.body)).collect();
    vault.reopen();
    let receipts = vault.ticks(2);
    assert!(!receipts.iter().any(|r| r.verb.is_under(&PACK)), "a tick runs nothing of the pack's: {receipts:?}");
    let after: Vec<(RowKey, Vec<u8>)> = vault.stored_rows().into_iter().filter(|(k, _)| k == &written.claim).map(|(k, r)| (k, r.body)).collect();
    assert_eq!(before.len(), 1);
    assert_eq!(before, after);
}

/// An erase reaches everything, with the body switched off: the Owner's erase of the claim leaves no row that holds
/// its words.
#[test]
fn the_owners_erase_of_a_claim_with_the_pack_switched_off_leaves_no_row_holding_its_words() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (out, _) = done(vault.call(None, verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), home()), home()), &verbs::EXPRESSION_SET);
    let written: ExpressionWritten = decode(&out);
    let holding = |vault: &mut Vault| -> Vec<String> {
        vault.stored_rows().iter().filter(|(k, row)| holds(&row.body, STYLE.as_bytes()) || holds(&k.key, STYLE.as_bytes())).map(|(k, r)| format!("{} ({})", k.table, r.kind)).collect()
    };
    let before = holding(&mut vault);
    assert!(before.iter().any(|t| t.starts_with("memory.claim")), "the claim holds the words first: {before:?}");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&written.claim, home());
    let after = holding(&mut vault);
    assert!(after.is_empty(), "rows left holding the words: {after:?}");
}

/// Sentence 9, its third part (the owner locked out): with no name set, or a reserve of 0 (the defaults), the standing
/// block is no block and the read refuses no turn, whatever room the session has.
#[test]
fn with_no_name_or_no_reserve_the_standing_block_is_empty_and_refuses_no_turn() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    for room in [None, Some(0), Some(4_000)] {
        let args = StandingCompileArgs { agent: me, room_tokens: room };
        let (out, _) = done(vault.call(None, verbs::STANDING_COMPILE, framed(&args, home()), home()), &verbs::STANDING_COMPILE);
        assert_eq!(decode::<StandingBlock>(&out), StandingBlock::default());
    }
}

/// A member's own word about themselves, at a world they are a member of, is applied with no ask: it is reversible
/// work with no guarded effect.
#[test]
fn a_members_own_word_about_themselves_lands_with_no_ask() {
    let mut vault = installed();
    let member = vault.let_in("member", Some(home()));
    let me: Id = member.person.into();
    let (out, _) = done(vault.call(Some(member.key), verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), home()), home()), &verbs::EXPRESSION_SET);
    assert_eq!(decode::<ExpressionWritten>(&out).state, ClaimState::Live);
}

/// Two values for one person (a language, then a style) both land as claims about the same subject: the subject's
/// entity is put again with each, not refused as there already.
#[test]
fn a_second_value_for_the_same_person_lands_beside_the_first() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let language = ExpressionChange { subject: me, value: ExpressionValue::Language("ja".into()), from: None, sources: Vec::new() };
    let first: ExpressionWritten = decode(&done(vault.call(None, verbs::EXPRESSION_SET, framed(&language, home()), home()), &verbs::EXPRESSION_SET).0);
    let second: ExpressionWritten = decode(&done(vault.call(None, verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), home()), home()), &verbs::EXPRESSION_SET).0);
    assert_ne!(first.claim, second.claim);
    let subjects = vault.stored_rows().iter().filter(|(_, row)| row.kind == kinds::SUBJECT).count();
    assert_eq!(subjects, 1, "one entity for one person");
}

/// A standing claim is about an agent AT A WORLD: the same agent's claims at two worlds both land, each at its own
/// world, and neither write reaches outside the place it was judged at.
#[test]
fn an_agents_standing_claims_at_two_worlds_land_each_at_its_world() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let mut written = Vec::new();
    for (world, text) in [(home(), "keeps the harbour log"), (elsewhere(), "speaks for the orchard")] {
        let args = StandingClaimArgs { agent: me, text: text.into(), sources: Vec::new() };
        let out: StandingWritten = decode(&done(vault.call(None, verbs::STANDING_SET, framed(&args, world), world), &verbs::STANDING_SET).0);
        assert_eq!(out.state, ClaimState::Live, "an Owner's set is live at once");
        written.push((world, out.claim));
    }
    let rows = vault.stored_rows();
    for (world, claim) in written {
        let (_, row) = rows.iter().find(|(k, _)| k == &claim).expect("the claim is stored");
        assert!(row.place.is_inside(&world));
    }
}
