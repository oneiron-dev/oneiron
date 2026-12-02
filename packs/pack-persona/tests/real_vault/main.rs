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
use core_pack_api::decls::grant::roles::DELEGATE;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, Source, WriterClass};
use pack_persona::forms::{Card, CardArgs, CardExportArgs, CardGetArgs, CardPreview, ClaimState, ExpressionChange, ExpressionGetArgs, ExpressionRef, ExpressionSet, ExpressionValue, ExpressionWritten, Register, SaidBy, StandingBlock, StandingClaimArgs, StandingCompileArgs, StandingRef, StandingWritten};
use pack_persona::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, holds, refused};
use serde::Serialize;

mod proposing_pack;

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

fn language_of(subject: Id, tag: &str) -> ExpressionChange {
    ExpressionChange { subject, value: ExpressionValue::Language(tag.into()), from: None, sources: Vec::new() }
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

/// Installed and used with no step by hand: a person's own word lands as a live claim of Memory's, of the pack's kind,
/// written by that person as a person's own statement, approved at birth, at the person's place.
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
    let stored = row.read::<ClaimBody>().expect("a claim of Memory's form");
    assert_eq!((stored.approval, stored.writer.class, stored.source), (ApprovalState::Approved, WriterClass::Human, Source::UserStated), "the stored claim is live: approved at birth, a person's own word");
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
/// member's change of a normal key of the pack is taken up. The value in force is read back after each step: still
/// off after the member's refusal, on after the Owner's set.
#[test]
fn a_member_cannot_set_either_risky_key_and_the_owner_can() {
    use core_gate::core_body::part_a::setting::{READ, ValueInForce};
    let mut vault = installed();
    let member = vault.let_in("member", Some(home()));
    vault.give(Holder::person(member.person), None, &[Name::new("setting.set")], Reach::Vault);
    let in_force = |vault: &mut Vault, key: &Name| -> Value { vault.owner::<_, ValueInForce>(READ, key, core_vault::log::log_place()).value };
    // The member's change of a NORMAL key is not refused: it is held (a Setting's change waits for a confirm and for
    // the member's own device to sign it, which a tick cannot ask of a device; its end is not driven here).
    let normal = vault.set(Some(member.key), keys::SNAPSHOT_CLAIMS, Value::Int(8));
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

/// Sentence 9, its third part (the owner locked out), with BOTH keys set: a reserve larger than a session is cut to the
/// session's room, whole claims from the end, and refuses no turn. The block's words are Japanese: by the count that
/// costs one token a character outside ASCII, the cut block is inside the room.
#[test]
fn a_reserve_larger_than_a_session_is_cut_and_refuses_no_turn() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    for (key, value) in [(keys::STANDING_NAME, Value::Text("the harbour keeper".into())), (keys::STANDING_RESERVE, Value::Int(4_000))] {
        let set = vault.set(None, key.clone(), value);
        vault.done_or_confirmed(set, &Name::new("setting.set"));
    }
    for (text, world) in [("港の記録を毎朝つける", home()), ("果樹園の代わりに話す", home()), ("潮の時刻を覚えている", home()), ("別の世界だけの話をする", elsewhere())] {
        let args = StandingClaimArgs { agent: me, text: text.into(), sources: Vec::new() };
        done(vault.call(None, verbs::STANDING_SET, framed(&args, world), world), &verbs::STANDING_SET);
    }
    let mut compile = |room: Option<u32>| -> StandingBlock { decode(&done(vault.call(None, verbs::STANDING_COMPILE, framed(&StandingCompileArgs { agent: me, room_tokens: room }, home()), home()), &verbs::STANDING_COMPILE).0) };
    let whole = compile(None);
    assert_eq!((whole.name.as_str(), whole.claims.len(), whole.cut, whole.tokens), ("the harbour keeper", 3, 0, 4_000), "the reserve holds every claim of this world: {whole:?}");
    assert!(!whole.text.contains("別の世界"), "a block is of one agent in ONE world: the claim of another world is not in it");
    // A session with less room than the reserve: the block is cut to it, and the read is still done. One line is 16
    // tokens (24 bytes of ASCII, ten characters outside it), two with their break are 33: over a room of 30. (At four
    // bytes a token the two lines counted 28 and stayed, three tokens past the room.)
    let cut = compile(Some(30));
    assert_eq!((cut.claims.len(), cut.cut, cut.tokens), (1, 2, 30), "one line fits a room of 30, two do not: {cut:?}");
    assert!(pack_persona::standing::tokens(&cut.text) <= 30 && whole.text.starts_with(&cut.text), "the cut block is the head of the whole one, inside the room");
    assert_eq!(compile(Some(8)).claims.len(), 0, "a room no claim fits gives an empty block, not a refusal");
    assert_eq!(compile(Some(0)), StandingBlock::default(), "no room: no block");
}

/// The old rule of the block (old `persona_snapshot/standing.rs`, lines 346 to 347): a reader who is not the block's
/// own agent is refused the standing block, whatever their role.
#[test]
fn a_reader_who_is_not_the_blocks_own_agent_is_refused_the_standing_block() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let member = vault.let_in("member", Some(home()));
    let args = StandingCompileArgs { agent: me, room_tokens: None };
    assert_eq!(refused(vault.call(Some(member.key), verbs::STANDING_COMPILE, framed(&args, home()), home())).word, words::NOT_THE_SUBJECT);
}

/// Who writes is the caller the Gate proved, with its class: a Member who states ANOTHER Member's preference is a
/// person, not an agent that noticed something, and the write is refused; nothing is stored.
#[test]
fn a_member_who_states_another_members_preference_is_refused_and_writes_nothing() {
    let mut vault = installed();
    let (ada, bo) = (vault.let_in("Ada", Some(home())), vault.let_in("Bo", Some(home())));
    let refusal = refused(vault.call(Some(ada.key), verbs::EXPRESSION_SET, framed(&style_of(bo.person.into(), STYLE), home()), home()));
    assert_eq!(refusal.word, words::NOT_THE_SUBJECT);
    // Nor does a person propose one: a person's claim is approved at birth and would act with no accept.
    let proposal = refused(vault.call(None, verbs::EXPRESSION_PROPOSE, framed(&style_of(bo.person.into(), STYLE), home()), home()));
    assert_eq!(proposal.word, words::NOT_THE_SUBJECT, "the Owner proposes no preference about a member");
    assert!(stored_claims(&mut vault, &kinds::EXPRESSION).is_empty(), "no claim was written");
}

/// Sentence 1, as far as it holds. A person states a language; an agent then observes another:
/// `persona.expression.get` gives the stated one. The agent's write is driven to its end and its stored claim read:
/// written by the agent, as observed, and HELD by Memory beside the person's word (the pack answers that it waits).
/// So after the stated value is retracted the observed one does NOT stand by itself: it stands from her accept on.
/// In the other order (the agent observed first, where no word of hers stood, and it went ahead) her stated value
/// stands over the observed one whatever their moments, and after her retract the observed one stands again.
#[test]
fn a_stated_value_stands_over_an_observed_one_and_after_its_retract_the_observed_one_stands_once_it_is_live() {
    let mut vault = installed();
    let ada = vault.let_in("Ada", Some(home()));
    let scout = vault.let_in_agent("Scout", Some(home()));
    let her: Id = ada.person.into();
    let register = |register: Register, from: u64| ExpressionChange { subject: her, value: ExpressionValue::Register(register), from: Some(core_pack_api::rows::scope::Moment(from)), sources: Vec::new() };
    let stated: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_SET, &language_of(her, "ja"));
    assert_eq!(stated.state, ClaimState::Live);

    assert_eq!(confirmed(&mut vault, scout, verbs::EXPRESSION_SET, &language_of(her, "en")), Some(words::PROPOSED), "the pack answers that the observed language waits");
    // The agent's register holds from a moment long before it was learned: a back-dated observation is still one.
    assert_eq!(confirmed(&mut vault, scout, verbs::EXPRESSION_SET, &register(Register::Formal, 2)), None, "the pack answers that the observed register is live");
    let rows = vault.stored_rows();
    vault.reopen();
    let by_value = |value: &str| rows.iter().find_map(|(key, row)| Some((key.clone(), row.stamp.who, row.read::<ClaimBody>().filter(|claim| row.kind == kinds::EXPRESSION && claim.value == value)?))).unwrap_or_else(|| panic!("the claim {value} is stored"));
    let (english, stamped_by, observed) = by_value("en");
    assert_eq!((observed.writer.id, observed.writer.class, observed.source, stamped_by), (scout.person.into(), WriterClass::Agent, Source::Observed, scout.person.into()), "the agent's write is the agent's, as observed");
    assert_eq!(observed.approval, ApprovalState::Proposed, "a model's value that differs from the person's word waits beside it");
    assert_eq!(by_value("formal").2.approval, ApprovalState::Approved, "what an agent notices where no word of the person stands goes ahead");

    let ja = (ExpressionValue::Language("ja".into()), SaidBy::Stated);
    let formal = (ExpressionValue::Register(Register::Formal), SaidBy::Observed);
    assert_eq!(values(&mut vault, Some(ada), her), [ja.clone(), formal.clone()], "the stated language stands over the observed one");

    // The other order, on the register: her word, held from an EARLIER moment than the agent's, stands over it.
    let casual: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_SET, &register(Register::Casual, 1));
    assert_eq!(values(&mut vault, Some(ada), her), [ja, (ExpressionValue::Register(Register::Casual), SaidBy::Stated)], "what she stated stands over what was observed, whatever their moments");
    let _: pack_persona::forms::ExpressionRetracted = did(&mut vault, Some(ada), verbs::EXPRESSION_RETRACT, &ExpressionRef { claim: casual.claim });
    let _: pack_persona::forms::ExpressionRetracted = did(&mut vault, Some(ada), verbs::EXPRESSION_RETRACT, &ExpressionRef { claim: stated.claim });
    assert_eq!(values(&mut vault, Some(ada), her), [formal.clone()], "after her retracts the observed register stands again; the observed language still waits for her");
    let accepted: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_ACCEPT, &ExpressionRef { claim: english.clone() });
    assert_eq!(accepted.state, ClaimState::Live);
    assert_eq!(values(&mut vault, Some(ada), her), [(ExpressionValue::Language("en".into()), SaidBy::Observed), formal], "from her accept on the observed language stands");

    // What the body's "accepted" rests on (body/mod.rs, `standing_values`): after every move of this pack, the one
    // believed claim whose row another than its writer stamped is the claim she accepted. A move that stamps a
    // believed claim again, for any other reason, turns this red.
    let rows = vault.stored_rows();
    vault.reopen();
    let stamped_by_another: Vec<RowKey> = rows
        .iter()
        .filter(|(_, row)| row.kind == kinds::EXPRESSION)
        .filter_map(|(key, row)| row.read::<ClaimBody>().filter(|claim| claim.belief == BeliefState::Believed && row.stamp.who != claim.writer.id).map(|_| key.clone()))
        .collect();
    assert_eq!(stamped_by_another, [english], "only a person's accept stamps a believed claim of another writer");
}

/// Sentence 2. An agent proposes a standing claim about itself: it waits, `persona.standing.compile` does not show it,
/// and the agent's own accept is refused; after the Owner's accept it shows; a claim the Owner set shows at once.
#[test]
fn an_agents_own_standing_claim_waits_its_own_accept_is_refused_and_an_owners_accept_shows_it() {
    let mut vault = installed();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let agent: Id = scout.person.into();
    vault.give(Holder::person(scout.person), Some(DELEGATE), &[], Reach::At(home()));
    for (key, value) in [(keys::STANDING_NAME, Value::Text("Scout at the harbour".into())), (keys::STANDING_RESERVE, Value::Int(400))] {
        let set = vault.set(None, key.clone(), value);
        vault.done_or_confirmed(set, &Name::new("setting.set"));
    }
    let word = confirmed(&mut vault, scout, verbs::STANDING_PROPOSE, &StandingClaimArgs { agent, text: "keeps the harbour log".into(), sources: Vec::new() });
    assert_eq!(word, Some(words::PROPOSED), "the pack's answer says the claim waits, read from what Memory did");
    let claims = stored_claims(&mut vault, &kinds::STANDING);
    let [(claim, stored)] = claims.as_slice() else { panic!("one standing claim is stored: {claims:?}") };
    assert_eq!((stored.writer.class, stored.source, stored.approval), (WriterClass::Agent, Source::Generated, ApprovalState::Proposed), "an agent's claim about itself waits at birth");

    let block = |vault: &mut Vault| -> StandingBlock { did(vault, Some(scout), verbs::STANDING_COMPILE, &StandingCompileArgs { agent, room_tokens: None }) };
    assert_eq!(block(&mut vault).text, "", "a claim that waits is not in the block");
    // The agent is given the accept's power by hand: what refuses its own accept is then Memory's door (a claim held
    // for approval is accepted by a person), not a power the agent lacks.
    vault.give(Holder::person(scout.person), None, &[verbs::STANDING_ACCEPT], Reach::At(home()));
    let own_accept = match vault.call(Some(scout.key), verbs::STANDING_ACCEPT, framed(&StandingRef { claim: claim.clone() }, home()), home()) {
        core_gate::types::CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (_, refusals) = vault.ticks_and_refusals(8);
            refusals.into_iter().next().expect("the agent's own accept is refused when it is applied")
        }
        answer => refused(answer),
    };
    assert_eq!(own_accept.word, Name::new("memory.model_over_person"), "the agent's own accept is refused by Memory: {own_accept:?}");
    assert_eq!(block(&mut vault).text, "");

    let accepted: StandingWritten = did(&mut vault, None, verbs::STANDING_ACCEPT, &StandingRef { claim: claim.clone() });
    assert_eq!(accepted.state, ClaimState::Live);
    assert_eq!(block(&mut vault).text, "persona.standing.holds: keeps the harbour log", "after the Owner's accept it shows");

    let set: StandingWritten = did(&mut vault, None, verbs::STANDING_SET, &StandingClaimArgs { agent, text: "answers in short lines".into(), sources: Vec::new() });
    assert_eq!(set.state, ClaimState::Live, "a claim the Owner set is live at once");
    let both = block(&mut vault);
    assert!(both.claims.contains(&set.claim) && both.text.contains("answers in short lines") && both.claims.len() == 2, "it shows at once: {both:?}");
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

/// Sentence 3, a PACK as the proposer. A pack's job proposes a style under the pack's own Grant: it does not act
/// before the person's accept, and from her accept on it acts (the accept is the person's act, whoever proposed).
#[test]
fn a_style_a_pack_proposed_acts_from_the_persons_accept_on_and_not_before() {
    let (proposer, proposer_body, subject) = proposing_pack::proposing("terse", home());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(proposer.clone(), proposer_body));
    vault.install(&declaration());
    let ada = vault.let_in("Ada", Some(home()));
    let her: Id = ada.person.into();
    // NOT here: a value of her own first. The pack is not shown her entity, and its write of the entity again is
    // refused `gate.stale` (LEAD.md, PERSONA-PACK-ENTITY).
    // The Owner's row "reversible work never asks": a pack (an actor with no role) is otherwise always asked.
    vault.never_ask_for_reversible_work();
    vault.install(&proposer);
    // Told after the install's own tick, so the job's one firing below is its only proposal.
    subject.set(her).expect("told once");
    let fired = vault.tick_after(proposing_pack::EVERY_MS + 1);
    let asks = vault.open_asks();
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert_eq!(refusals, [], "the pack's proposal lands: {fired:?} {asks:?} {receipts:?}");
    let claims = stored_claims(&mut vault, &kinds::EXPRESSION);
    let (terse, stored) = claims.iter().find(|(_, claim)| claim.value == "terse").unwrap_or_else(|| panic!("the pack's proposal is stored: {fired:?} {asks:?} {receipts:?}")).clone();
    assert_eq!(stored.approval, ApprovalState::Proposed, "a pack's proposal waits: {stored:?}");
    assert_eq!(stored.source, Source::ToolOutput, "a pack's proposal is labelled a tool's output");
    assert_eq!(values(&mut vault, Some(ada), her), [], "before her accept it does not act");
    let _: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_ACCEPT, &ExpressionRef { claim: terse });
    assert_eq!(values(&mut vault, Some(ada), her), [(ExpressionValue::Style("terse".into()), SaidBy::Inferred)], "from her accept on the pack's proposal acts");
}

/// Sentence 3, a PACK as the proposer, about a person who ALREADY has a value at the place: the pack's proposal is
/// stored beside her value and waits, her value keeps acting until she accepts, then the proposal acts.
#[test]
fn a_style_a_pack_proposed_about_a_person_with_a_value_waits_beside_it_until_her_accept() {
    let (proposer, proposer_body, subject) = proposing_pack::proposing("terse", home());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(proposer.clone(), proposer_body));
    vault.install(&declaration());
    let ada = vault.let_in("Ada", Some(home()));
    let her: Id = ada.person.into();
    let _: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_SET, &style_of(her, "plain"));
    vault.never_ask_for_reversible_work();
    vault.install(&proposer);
    subject.set(her).expect("told once");
    let fired = vault.tick_after(proposing_pack::EVERY_MS + 1);
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert_eq!(refusals, [], "the pack's proposal about a person with a value lands: {fired:?} {receipts:?}");
    let claims = stored_claims(&mut vault, &kinds::EXPRESSION);
    let (terse, stored) = claims.iter().find(|(_, claim)| claim.value == "terse").unwrap_or_else(|| panic!("the pack's proposal is stored: {fired:?} {receipts:?}")).clone();
    assert_eq!(stored.approval, ApprovalState::Proposed, "a pack's proposal waits: {stored:?}");
    let plain = [(ExpressionValue::Style("plain".into()), SaidBy::Stated)];
    assert_eq!(values(&mut vault, Some(ada), her), plain, "before her accept her own value acts");
    let _: ExpressionWritten = did(&mut vault, Some(ada), verbs::EXPRESSION_ACCEPT, &ExpressionRef { claim: terse });
    assert_eq!(values(&mut vault, Some(ada), her), [(ExpressionValue::Style("terse".into()), SaidBy::Inferred)], "from her accept on the pack's proposal acts");
}

/// Sentence 4, against the REAL board. The section for a room with a guest: the board builds a frame for the guest and
/// calls this pack's entry through the port `board.section`; a claim from a world the guest may not see is in
/// neither the words nor the list of sources of the frame the guest is handed, and the claim of the room is in both.
#[test]
fn the_section_for_a_room_with_a_guest_holds_no_claim_of_a_world_the_guest_may_not_see() {
    use pack_context_board::forms::{BuildArgs, Frame, Part};
    let mut vault = Vault::open(Build::default().with_pack(pack_context_board::declaration(), pack_context_board::body()).with_pack(declaration(), body()));
    vault.install(&pack_context_board::declaration());
    vault.install(&declaration());
    let me: Id = vault.owner_person().into();
    let guest = vault.let_in("guest", Some(home()));
    let in_the_room: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &language_of(me, "ja"));
    let hidden: ExpressionWritten = decode(&done(vault.call(None, verbs::EXPRESSION_SET, framed(&style_of(me, STYLE), elsewhere()), elsewhere()), &verbs::EXPRESSION_SET).0);
    let build = |step: &[u8]| BuildArgs { run: Id::of(TEST, &[b"run"]), step: Id::of(TEST, &[step]), turn: None, part: Part::State, message: None, budget_tokens: None, base: None, filler: Some(PACK) };

    let frame: Frame = vault.done_by(Some(guest.key), pack_context_board::verbs::FRAME_BUILD, &build(b"the guest's step"), home());
    let section = frame.sections.iter().find(|section| section.key == PACK.as_str()).unwrap_or_else(|| panic!("the frame has this pack's section: {frame:?}"));
    let sources: Vec<&RowKey> = section.lines.iter().filter_map(|line| line.row.as_ref()).collect();
    assert_eq!(sources, [&in_the_room.claim], "the section's sources are the room's claim and no other");
    assert!(section.lines.iter().any(|line| line.text.contains("ja")), "the room's value is in the words: {section:?}");
    assert!(!format!("{frame:?}").contains(STYLE), "no word of the other world's claim is in the frame");
    assert!(frame.sections.iter().flat_map(|section| &section.lines).all(|line| line.row.as_ref() != Some(&hidden.claim)), "nor is it a source");

    let no_reach = refused(vault.call(Some(guest.key), verbs::EXPRESSION_GET, framed(&ExpressionGetArgs { subject: me }, elsewhere()), elsewhere()));
    assert_eq!(no_reach.word, Name::new("grant.missing_power"), "the other world is one the guest may not see: {no_reach:?}");
    // The same entry, for a reader of the other world, at that world: the claim is there to be shown.
    let owners: Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &build(b"the owner's step"), elsewhere());
    assert!(format!("{owners:?}").contains(STYLE), "the Owner, at that world, is shown it: {owners:?}");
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

/// The keys of the kept cards, as they are stored.
fn kept_cards(vault: &mut Vault) -> Vec<RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::SNAPSHOT && !row.body.is_empty()).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// Sentence 5. Preview, then a source changes, then export: the export is refused as stale and keeps no card; after a
/// new preview a struck row is in neither rendering of the kept card, and the copy with the refs left out has none.
#[test]
fn an_export_after_a_source_changed_is_refused_as_stale_and_a_struck_row_is_in_neither_rendering() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let language: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &language_of(me, "ja"));
    let _: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, "plain"));
    let card = |strike: &[RowKey]| CardArgs { subject: me, for_contact: None, add: Vec::new(), strike: strike.to_vec() };
    let first: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &card(&[]));
    assert_eq!((first.rows.len(), first.copy_line.as_str()), (2, pack_persona::card::COPY_LINE), "the language and the style, and the line that a copy is a copy");

    // A source changes: another style stands now.
    let _: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, STYLE));
    let stale = refused(vault.call(None, verbs::SNAPSHOT_EXPORT, framed(&CardExportArgs { card: card(&[]), stamp: first.stamp }, home()), home()));
    assert_eq!(stale.word, words::STALE_STAMP);
    assert!(kept_cards(&mut vault).is_empty(), "the refused export kept no card");

    // A new preview, the language struck; its stamp is the yes the export is bound to.
    let struck = [language.claim.clone()];
    let second: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &card(&struck));
    assert_ne!(second.stamp, first.stamp);
    let export = vault.call(None, verbs::SNAPSHOT_EXPORT, framed(&CardExportArgs { card: card(&struck), stamp: second.stamp }, home()), home());
    vault.done_or_confirmed(export, &verbs::SNAPSHOT_EXPORT);
    let cards = kept_cards(&mut vault);
    let [kept] = cards.as_slice() else { panic!("one card is kept: {cards:?}") };
    let got: Card = did(&mut vault, None, verbs::SNAPSHOT_GET, &CardGetArgs { card: kept.clone() });
    assert_eq!((got.stamp, got.subject, got.exported_by), (second.stamp, me, me));
    assert!(got.rows.iter().any(|row| row.struck && row.claim == language.claim), "the record keeps which row was struck");
    for rendering in [&got.with_refs, &got.without_refs] {
        assert!(rendering.contains(STYLE) && !rendering.contains(": ja"), "the struck row is in neither rendering: {rendering}");
    }
    assert!(got.with_refs.contains("memory.claim/") && !got.without_refs.contains("memory.claim/"), "the copy with the refs left out has the same rows and no ref");
}

/// Sentence 5, the struck words. A card exported with one row and its identity line struck: no stored row holds the
/// struck value or the identity line as rendered, and `persona.snapshot.get` answers neither, to the Owner or to a
/// Member, in `rows[].value` or in a rendering; the struck row keeps its key and predicate, the identity line its
/// placeholder (old `types.rs` lines 47 to 50 and 143 to 144).
#[test]
fn a_struck_row_and_a_struck_identity_line_leave_no_word_in_the_kept_record_or_its_reads() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let bo = vault.let_in("Bo", Some(home()));
    let _: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &language_of(me, "ja"));
    let style: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, STYLE));
    let identity = format!("person {}", me.short());
    let card = CardArgs { subject: me, for_contact: None, add: Vec::new(), strike: vec![style.claim.clone(), pack_persona::card::identity_key(me)] };
    let preview: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &card);
    let export = vault.call(None, verbs::SNAPSHOT_EXPORT, framed(&CardExportArgs { card, stamp: preview.stamp }, home()), home());
    vault.done_or_confirmed(export, &verbs::SNAPSHOT_EXPORT);
    let cards = kept_cards(&mut vault);
    let [kept] = cards.as_slice() else { panic!("one card is kept: {cards:?}") };
    let snapshots: Vec<String> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::SNAPSHOT).map(|(_, row)| String::from_utf8_lossy(&row.body).into_owned()).collect();
    vault.reopen();
    for bytes in &snapshots {
        assert!(!bytes.contains(STYLE) && !bytes.contains(&identity), "the stored record holds no struck word: {bytes}");
    }
    for reader in [None, Some(bo)] {
        let got: Card = did(&mut vault, reader, verbs::SNAPSHOT_GET, &CardGetArgs { card: kept.clone() });
        let struck = got.rows.iter().find(|row| row.claim == style.claim).expect("the struck row keeps its key");
        assert!(struck.struck && struck.value.is_empty() && struck.sources.is_empty() && struck.predicate == pack_persona::forms::predicates::STYLE, "a struck row keeps its key and predicate only: {struck:?}");
        assert!(got.rows.iter().all(|row| !row.value.contains(STYLE)), "no row's value holds the struck word");
        for rendering in [&got.with_refs, &got.without_refs] {
            assert!(rendering.contains(": ja") && !rendering.contains(STYLE) && !rendering.contains(&identity) && rendering.contains(pack_persona::card::STRUCK_IDENTITY), "neither rendering holds a struck word: {rendering}");
        }
    }
}

/// A card for a contact is refused with its own word, preview and export alike, and none is kept: no declared read
/// answers the contact's Scope, and a card that says it is for a contact must be narrowed by it (old `compile.rs`).
#[test]
fn a_card_for_a_contact_is_refused_as_not_built_and_none_is_kept() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let _: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, STYLE));
    let mine = CardArgs { subject: me, for_contact: None, add: Vec::new(), strike: Vec::new() };
    let preview: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &mine);
    let for_contact = CardArgs { for_contact: Some(Id::of(TEST, &[b"a contact"])), ..mine };
    let previewed = refused(vault.call(None, verbs::SNAPSHOT_PREVIEW, framed(&for_contact, home()), home()));
    let exported = refused(vault.call(None, verbs::SNAPSHOT_EXPORT, framed(&CardExportArgs { card: for_contact, stamp: preview.stamp }, home()), home()));
    assert_eq!((previewed.word, exported.word), (words::CONTACT_CARD_NOT_BUILT, words::CONTACT_CARD_NOT_BUILT));
    assert!(kept_cards(&mut vault).is_empty(), "no card for a contact is kept");
}

/// Sentence 8, its first part: an erase of a source seals the kept card. A member of the place reads the kept card;
/// after the Owner's erase of the claim it was compiled from, the same member is shown no card.
#[test]
fn an_erase_of_a_source_seals_the_kept_card() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let bo = vault.let_in("Bo", Some(home()));
    let style: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, STYLE));
    let card = CardArgs { subject: me, for_contact: None, add: Vec::new(), strike: Vec::new() };
    let preview: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &card);
    let export = vault.call(None, verbs::SNAPSHOT_EXPORT, framed(&CardExportArgs { card, stamp: preview.stamp }, home()), home());
    vault.done_or_confirmed(export, &verbs::SNAPSHOT_EXPORT);
    let cards = kept_cards(&mut vault);
    let [kept] = cards.as_slice() else { panic!("one card is kept: {cards:?}") };
    let before: Card = did(&mut vault, Some(bo), verbs::SNAPSHOT_GET, &CardGetArgs { card: kept.clone() });
    assert!(before.without_refs.contains(STYLE), "a member of the place reads the kept card first");

    vault.erase(&style.claim, home());
    let sealed = refused(vault.call(Some(bo.key), verbs::SNAPSHOT_GET, framed(&CardGetArgs { card: kept.clone() }, home()), home()));
    assert_eq!(sealed.word, words::NO_SUCH_ROW, "after the erase of its source the card is sealed from the member");
}

/// Sentence 7, its second part: a replay of an export under the same call id answers the first result and writes no
/// second record. (Its first part is `after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`.)
#[test]
fn a_replay_of_an_export_answers_the_first_result_and_writes_no_second_record() {
    use core_gate::types::{CallAnswer, CallId};
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let _: ExpressionWritten = did(&mut vault, None, verbs::EXPRESSION_SET, &style_of(me, STYLE));
    let card = CardArgs { subject: me, for_contact: None, add: Vec::new(), strike: Vec::new() };
    let preview: CardPreview = did(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &card);
    let input = framed(&CardExportArgs { card, stamp: preview.stamp }, home()).encode();
    let call = CallId::of(&[b"the one export of this test"]);
    let tell = |vault: &mut Vault| vault.host().call_with_this_machines_key(call, verbs::SNAPSHOT_EXPORT, input.clone(), home()).expect("this machine signs with the Owner's key");
    let first = tell(&mut vault);
    vault.done_or_confirmed(first, &verbs::SNAPSHOT_EXPORT);
    let cards = kept_cards(&mut vault);
    let [kept] = cards.as_slice() else { panic!("one card is kept: {cards:?}") };
    let CallAnswer::Done { output, .. } = tell(&mut vault) else { panic!("the replay is answered as done") };
    assert_eq!(decode::<pack_persona::forms::CardWritten>(&output).card, *kept, "the replay answers the first result");
    vault.ticks(2);
    assert_eq!(kept_cards(&mut vault), cards, "and writes no second record");
}
