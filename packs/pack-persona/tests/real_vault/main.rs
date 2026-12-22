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
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, Source};
use pack_persona::forms::{ExpressionChange, ExpressionGetArgs, ExpressionRef, ExpressionSet, ExpressionValue, ExpressionWritten, SaidBy};
use pack_persona::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;

mod continuity;
mod kit;
mod proposing_pack;
mod seat;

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

/// The claims of `kind` as they are stored, with their keys.
fn stored_claims(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, ClaimBody)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(_, row)| &row.kind == kind).map(|(key, row)| (key, row.read::<ClaimBody>().expect("a claim of Memory's form"))).collect()
}

/// An agent's write is held for a person's confirm, and the ask climbs Check-in's ladder: first the people who hold
/// the verb's power at the place (a member holds `persona.expression.set`), and after a day of their silence the
/// Owner, who says yes to that act; the ticks resume it and refuse nothing. The word the applied act's receipt ends
/// in: `persona.proposed` when the pack answered that the claim waits, none when it answered that it is live.
fn confirmed(vault: &mut Vault, agent: proofs_host::LetIn, verb: Name, args: &impl Serialize) -> Option<Name> {
    let answer = vault.call(Some(agent.key), verb.clone(), framed(args, home()), home());
    let seen = format!("{answer:?}");
    let core_gate::types::CallAnswer::Held { held, .. } = answer else { panic!("an agent's {verb} is held for a person's confirm: {seen}") };
    if vault.open_asks().is_empty() {
        vault.tick_after(86_400_001);
    }
    vault.answer_the_ask_of(held);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(refusals, [], "the agent's {verb} is driven to its end");
    let applied: Vec<_> = receipts.iter().filter(|r| r.verb == verb && r.end == core_gate::types::ReceiptEnd::Applied).collect();
    let [receipt] = applied.as_slice() else { panic!("the agent's {verb} is applied once: {receipts:?}") };
    receipt.word.clone()
}

/// A call at the home world that is done at once: its output. `who`: a person let in; `None`: the Owner.
fn did<O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<proofs_host::LetIn>, verb: Name, args: &impl Serialize) -> O {
    decode(&done(vault.call(who.map(|w| w.key), verb.clone(), framed(args, home()), home()), &verb).0)
}

/// The values `who` reads of `subject` at the home world: each value with who said it.
fn values(vault: &mut Vault, who: Option<proofs_host::LetIn>, subject: Id) -> Vec<(ExpressionValue, SaidBy)> {
    let got: ExpressionSet = did(vault, who, verbs::EXPRESSION_GET, &ExpressionGetArgs { subject });
    got.live.into_iter().map(|live| (live.value, live.said_by)).collect()
}

fn style_of(subject: Id, token: &str) -> ExpressionChange {
    ExpressionChange { subject, value: ExpressionValue::Style(token.into()), from: None, sources: Vec::new() }
}

/// Sentence 9, its second part: a Member cannot set either risky key and the Owner can. The member is given the
/// core's power to set a Setting at the vault, so the refusal is the risky mark's and not a missing power: the same
/// member's change of a normal key of the pack is taken up. The value in force is read back after each step: still
/// off after the member's refusal, on after the Owner's set.
#[test]
fn a_member_cannot_set_either_risky_key_and_the_owner_can() {
    use core_gate::core_body::part_a::setting::{READ, ValueInForce};
    let mut vault = installed();
    let member = vault.let_in("member", Some(home()));
    vault.give(Holder::person(member.person), None, &[Name::new("setting.set")], Reach::Vault);
    let in_force = |vault: &mut Vault, key: &Name| -> Value { vault.owner::<_, ValueInForce>(READ, key, core_vault::log::log_place()).value };
    // The member's change of a NORMAL key, signed by the member's own device, is not refused.
    let normal = vault.set_signed(Some(member.key), keys::SNAPSHOT_CLAIMS, Value::Int(8));
    assert!(matches!(normal, core_gate::types::CallAnswer::Held { .. } | core_gate::types::CallAnswer::Done { .. }), "the member's change of a normal key is taken up, not refused: {normal:?}");
    for key in [keys::SNAPSHOT_RESTRICTED, keys::SNAPSHOT_TOP_BAND] {
        let refusal = refused(vault.set(Some(member.key), key.clone(), Value::Bool(true)));
        assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"), "{key}: refused for the risky mark: {refusal:?}");
        assert!(refusal.why.contains(key.as_str()), "the refusal names the Setting: {}", refusal.why);
        assert_eq!(in_force(&mut vault, &key), Value::Bool(false), "{key} is still off after the member's refusal");
        let set = vault.set(None, key.clone(), Value::Bool(true));
        vault.done_or_confirmed(set, &Name::new("setting.set"));
        assert_eq!(in_force(&mut vault, &key), Value::Bool(true), "{key} is on after the Owner's set");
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
    let no_power = refused(vault.call(Some(stranger.key), verbs::EXPRESSION_SET, framed(&style_of(someone, STYLE), home()), home()));
    assert_eq!(no_power.word, Name::new("grant.missing_power"), "refused for the power no Grant of theirs names: {no_power:?}");
    let out_of_reach = refused(vault.call(Some(member.key), verbs::EXPRESSION_SET, framed(&style_of(someone, STYLE), elsewhere()), elsewhere()));
    assert_eq!(out_of_reach.word, Name::new("grant.missing_power"), "refused for a place the member's Grant does not reach: {out_of_reach:?}");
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

/// Sentence 3. A style proposed by `persona.expression.propose` leaves the acting value unchanged until the person
/// accepts it: nobody else accepts it for them, and from the person's accept on it is the acting value.
#[test]
fn a_proposed_style_leaves_the_acting_value_unchanged_until_the_person_accepts_it() {
    let mut vault = installed();
    let (ada, bo) = (vault.let_in("Ada", Some(home())), vault.let_in("Bo", Some(home())));
    let miner = vault.let_in_agent("Miner", Some(home()));
    vault.give(Holder::person(miner.person), None, &[verbs::EXPRESSION_PROPOSE], Reach::At(home()));
    let her: Id = ada.person.into();
    let _: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_SET, &style_of(her, "plain"));
    assert_eq!(confirmed(&mut vault, miner, verbs::EXPRESSION_PROPOSE, &style_of(her, "terse")), Some(words::PROPOSED));
    let claims = stored_claims(&mut vault, &kinds::EXPRESSION);
    let (terse, stored) = claims.iter().find(|(_, claim)| claim.value == "terse").expect("the proposal is stored").clone();
    assert_eq!((stored.source, stored.approval), (Source::Inferred, ApprovalState::Proposed), "what a miner infers is a proposal");
    let plain = [(ExpressionValue::Style("plain".into()), SaidBy::Stated)];
    assert_eq!(values(&mut vault, Some(ada), her), plain, "the acting value is unchanged");

    let not_hers = refused(vault.call(Some(bo.key), verbs::EXPRESSION_ACCEPT, framed(&ExpressionRef { claim: terse.clone() }, home()), home()));
    assert_eq!(not_hers.word, words::NOT_THE_SUBJECT, "another member does not accept it for her");
    assert_eq!(values(&mut vault, Some(ada), her), plain);

    let _: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_ACCEPT, &ExpressionRef { claim: terse });
    assert_eq!(values(&mut vault, Some(ada), her), [(ExpressionValue::Style("terse".into()), SaidBy::Inferred)], "from her accept on the proposed style acts");
}

/// The port's forms are spelt again in this crate (a pack names no other pack): one request and one answer encode
/// byte for byte as the offering pack's own forms do.
#[test]
fn a_section_request_and_a_section_answer_are_byte_for_byte_the_boards_forms() {
    use pack_context_board::forms as theirs;
    use pack_persona::forms::board as ours;
    let key = RowKey::new(Name::new("memory.claim"), vec![7; 66]);
    let person = Id::of(TEST, &[b"a person"]);
    let our_request = ours::SectionRequest { part: ours::Part::State, message: Some("hello".into()), budget_tokens: 900, rows_max: 12, after: Some(key.clone()), layout: ours::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(ours::WhoFilter::Class(ours::ActorClass::Agent)), status: vec!["open".into()] } };
    let their_request = theirs::SectionRequest { part: theirs::Part::State, message: Some("hello".into()), budget_tokens: 900, rows_max: 12, after: Some(key.clone()), layout: theirs::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(theirs::WhoFilter::Class(theirs::ActorClass::Agent)), status: vec!["open".into()] } };
    assert_eq!(postcard::to_allocvec(&our_request).unwrap(), postcard::to_allocvec(&their_request).unwrap());
    let our_cells = vec![ours::Cell { label: "person".into(), value: ours::CellValue::Person(person) }, ours::Cell { label: "language".into(), value: ours::CellValue::Text("ja".into()) }];
    let their_cells = vec![theirs::Cell { label: "person".into(), value: theirs::CellValue::Person(person) }, theirs::Cell { label: "language".into(), value: theirs::CellValue::Text("ja".into()) }];
    let our_answer = ours::SectionAnswer { rows: vec![ours::TypedRow { key: key.clone(), cells: our_cells, verbs: vec![verbs::EXPRESSION_GET], pinned: true }], total: 3, counts: vec![ours::Count { label: "open".into(), count: 2, rows: vec![key.clone()] }] };
    let their_answer = theirs::SectionAnswer { rows: vec![theirs::TypedRow { key: key.clone(), cells: their_cells, verbs: vec![verbs::EXPRESSION_GET], pinned: true }], total: 3, counts: vec![theirs::Count { label: "open".into(), count: 2, rows: vec![key] }] };
    assert_eq!(postcard::to_allocvec(&our_answer).unwrap(), postcard::to_allocvec(&their_answer).unwrap());
}
