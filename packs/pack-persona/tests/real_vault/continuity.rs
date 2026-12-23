//! The records a person crosses a switch of the model under them with, in a rooted vault: a history landed by the
//! import's own run, exchanges, cases and rulings written through this pack's verbs, the Owner's erase. Each test is
//! named as the sentence it proves.

use super::arrange::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::{DELEGATE};
use core_pack_api::decls::setting::Value;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use pack_persona::forms::{
    CaseArgs, CaseWritten, Cases, ExchangeWritten, Exchanges, Kit, KitCompileArgs, LeavesTo,
    OfPerson, RulingArgs, Rulings, TurnListArgs, Turns,
};
use pack_persona::{body, declaration, keys, verbs, words};
use proofs_host::{Build, LetIn, Vault, holds, refused};

/// What only the owner's last turn of the session holds.
const TOKEN: &[u8] = b"zq-quote-token";

/// A vault with this pack and the import, both installed by the core's verb.
pub(super) fn installed() -> Vault {
    let import = pack_source_import::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(import.clone(), pack_source_import::body()));
    vault.install(&declaration());
    vault.install(&import);
    vault
}

pub(super) fn cases(vault: &mut Vault, person: Id) -> Vec<pack_persona::forms::CaseSeen> {
    did::<Cases>(vault, None, verbs::CASE_LIST, &OfPerson { person }).cases
}

/// An agent of the vault at the home world, holding what this pack's preset gives a delegate (the Owner's own give).
pub(super) fn agent(vault: &mut Vault, label: &str) -> LetIn {
    let agent = vault.let_in_agent(label, Some(home()));
    vault.give(Holder::person(agent.person), Some(DELEGATE), &[], core_grant::Reach::At(home()));
    agent
}

/// The ids of `who` as the Setting `persona.books.readers` names them.
fn readers(who: &[&LetIn]) -> Value {
    Value::Text(who.iter().map(|one| core_pack_api::base::hex::encode(&Id::from(one.person).to_stored())).collect::<Vec<_>>().join(" "))
}


/// N1, across a re-import: a reference reads the bytes it named or nothing, never other bytes. The same session log
/// handed in again changes nothing and the exchange reads the same bytes. After a log that GREW is imported, each
/// turn stands byte for byte in the standing document under the same segment id, and the exchange added against
/// that document reads its bytes. (Where the import lands a grown log as a new document and archives the old one,
/// the exchange of the old document reads nothing until it is added again; where it keeps one document, it reads on.)
#[test]
fn across_a_re_import_an_exchange_reads_the_bytes_it_named_or_nothing_and_added_again_reads_them() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let source = attached(&mut vault);
    let first = imported(&mut vault, source, &LOG).expect("the run landed the session");
    let turns = did::<Turns>(&mut vault, None, verbs::TURN_LIST, &TurnListArgs { document: first.clone() }).turns;
    let _: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &exchange(me, &turns));
    let read = |vault: &mut Vault| did::<Exchanges>(vault, None, verbs::EXCHANGE_LIST, &OfPerson { person: me }).exchanges.into_iter().map(|seen| seen.said).collect::<Vec<_>>();
    assert_eq!(imported(&mut vault, source, &LOG), None, "the same file again lands nothing");
    assert_eq!(read(&mut vault), [Some(turns[1].text.clone())], "after the same file again: the same bytes");
    let more = r#"{"type":"assistant","uuid":"a-2","parentUuid":"u-2","sessionId":"s-1","timestamp":"2026-12-04T10:00:12Z","message":{"role":"assistant","content":[{"type":"text","text":"Understood."}]}}"#;
    let standing = imported(&mut vault, source, &[LOG[0], LOG[1], LOG[2], more]).unwrap_or(first);
    assert!(read(&mut vault).iter().all(|said| said.is_none() || said.as_ref() == Some(&turns[1].text)), "the bytes named or nothing");
    let again = did::<Turns>(&mut vault, None, verbs::TURN_LIST, &TurnListArgs { document: standing }).turns;
    assert_eq!(again.iter().take(3).map(|turn| (turn.turn.segment, turn.text.as_str())).collect::<Vec<_>>(), turns.iter().map(|turn| (turn.turn.segment, turn.text.as_str())).collect::<Vec<_>>(), "the same bytes under the same segment ids");
    let _: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &exchange(me, &again));
    assert!(read(&mut vault).contains(&Some(turns[1].text.clone())), "added against the standing document, the exchange reads its bytes");
}

/// NO NUMBER CUTS A KIT UNTIL SOMEBODY NAMES ONE: nine long cases, over the old eight and the old 8,000 tokens, are all
/// served to a caller that names no room. The Owner's count and his room, once set, cut the same kit and name every
/// row left out.
#[test]
fn a_kit_holds_the_whole_book_until_its_count_or_its_room_is_set() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (_, turns) = landed(&mut vault);
    let told = "The far machine built it and the log was read there. ".repeat(80);
    for n in 0..9 {
        let situation = format!("a long build, number {n}. {told}");
        let one = CaseArgs {
            quotes: Vec::new(),
            ..case_of(me, &situation, SAID, &turns)
        };
        let _: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &one);
    }
    let compiled = |vault: &mut Vault| -> Kit {
        let asked = KitCompileArgs {
            person: me,
            situation: "a long build".into(),
            room_tokens: u32::MAX,
            reader: "stand-in/a@1".into(),
            leaves_to: LeavesTo::Home,
        };
        did(vault, None, verbs::KIT_COMPILE, &asked)
    };
    let whole = compiled(&mut vault);
    assert_eq!((whole.parts.len(), whole.cut.len()), (9, 0));
    assert!(pack_persona::standing::tokens(&whole.text) > 8_000);
    for (key, most, why, served) in [
        (keys::KIT_CASES, 2, words::KIT_CUT_MOST, 2),
        (keys::KIT_ROOM, 1_500, words::KIT_CUT_ROOM, 1),
    ] {
        vault.put_setting(key.clone(), Value::Int(most));
        let kit = compiled(&mut vault);
        assert_eq!((kit.parts.len(), kit.cut.len()), (served, 9 - served));
        assert!(kit.cut.iter().any(|cut| cut.why == why), "{key}: {kit:?}");
    }
}

/// The home world narrowed to one room of it.
fn room() -> Place {
    Place { relationship: Axis::One(Id::of(Purpose::new("persona.real_vault_test"), &[b"a room"])), ..home() }
}

/// A SECOND READER OF THE HOME WORLD WHO MUST NOT SEE (the fourth finding): the history is landed at the whole home
/// world; a member of ONE ROOM of that world is not shown it. The Owner writes an exchange, a case and a ruling of
/// their own in that room, each naming turns of the document. The member holds every read of this pack in the room
/// and asks there, where the lists' own narrowing by place lets the rows through: what stops the words is the VIEW.
#[test]
fn a_member_of_one_room_of_the_home_world_reads_no_word_of_a_document_the_view_does_not_give() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (document, turns) = landed(&mut vault);
    let at_room = |vault: &mut Vault, who: Option<LetIn>, verb: Name, args: Vec<u8>| proofs_host::done(vault.call(who.map(|w| w.key), verb.clone(), core_pack_api::ActInput { place: Some(room()), args, ..Default::default() }, room()), &verb).0;
    let bytes = |args: &dyn erased::Args| args.bytes();
    let _ = at_room(&mut vault, None, verbs::EXCHANGE_ADD, bytes(&exchange(me, &turns)));
    let _ = at_room(&mut vault, None, verbs::CASE_PROPOSE, bytes(&case_of(me, "a long build", SAID, &turns)));
    let _ = at_room(&mut vault, None, verbs::RULING_ADD, bytes(&RulingArgs { person: me, words: SAID.into(), said_at: Moment(7), said_in: turns[2].turn.clone(), about: Vec::new(), replaces: None }));
    let of_me = bytes(&OfPerson { person: me });
    // The Owner reads all three in the room, words and all: the rows are there for the lists to give.
    let owners: Vec<Vec<u8>> = [verbs::EXCHANGE_LIST, verbs::CASE_LIST, verbs::RULING_LIST].into_iter().map(|verb| at_room(&mut vault, None, verb, of_me.clone())).collect();
    assert!(owners.iter().all(|answer| holds(answer, TOKEN)), "the Owner reads the words in the room");
    // The control: a case of the room that names no turn. The member reads it, so the room's rows do reach them.
    let unsourced = CaseArgs { quotes: Vec::new(), ..case_of(me, "a case that quotes nobody", SAID, &turns) };
    let _ = at_room(&mut vault, None, verbs::CASE_PROPOSE, bytes(&unsourced));
    let member = vault.let_in("roommate", Some(room()));
    // The Owner names the member a reader of his book: what stops the words below is then the VIEW alone.
    let set = vault.set(None, keys::BOOKS_READERS, readers(&[&member]));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    let shown = proofs_host::decode::<Turns>(&at_room(&mut vault, Some(member), verbs::TURN_LIST, bytes(&TurnListArgs { document: document.clone() })));
    assert_eq!(shown, Turns::default(), "the view gives a member of the room no turn of the whole world's document");
    let exchanges = proofs_host::decode::<Exchanges>(&at_room(&mut vault, Some(member), verbs::EXCHANGE_LIST, of_me.clone()));
    let cases = proofs_host::decode::<Cases>(&at_room(&mut vault, Some(member), verbs::CASE_LIST, of_me.clone()));
    let rulings = proofs_host::decode::<Rulings>(&at_room(&mut vault, Some(member), verbs::RULING_LIST, of_me.clone()));
    assert_eq!((exchanges, rulings), (Exchanges::default(), Rulings::default()), "a row written from a document the member is not shown is not given");
    let [control] = cases.cases.as_slice() else { panic!("the member reads the one case that names no turn: {cases:?}") };
    assert!(control.text.starts_with("SITUATION: a case that quotes nobody") && !control.text.contains("zq-quote-token"), "{}", control.text);
    // THE KIT is read through the same view: the Owner's kit in the room holds the owner's words (the quoted case, the
    // ruling, the exchange); the member's kit holds the one case that names no turn and no word of the document.
    let kit_of = |vault: &mut Vault, who: Option<LetIn>| proofs_host::decode::<Kit>(&at_room(vault, who, verbs::KIT_COMPILE, bytes(&KitCompileArgs { person: me, situation: "a long build".into(), room_tokens: 100_000, reader: "stand-in/a@1".into(), leaves_to: LeavesTo::Home })));
    let (owners_kit, members_kit) = (kit_of(&mut vault, None), kit_of(&mut vault, Some(member)));
    assert!(owners_kit.text.contains("zq-quote-token") && owners_kit.parts.len() == 4, "the Owner's kit: {owners_kit:?}");
    assert_eq!(members_kit.parts.iter().map(|part| &part.row).collect::<Vec<_>>(), [&control.claim], "the member's kit serves the one row the view gives");
    assert!(!members_kit.text.contains("zq-quote-token") && !members_kit.text.contains("Did the build") && !members_kit.text.contains("I started it"), "{}", members_kit.text);
    // A stranger whom the Owner gives the four reads BY NAME at the whole home world holds the verbs and no sight of a
    // row: the view gives nothing.
    let named = vault.let_in("named", None);
    vault.give(Holder::person(named.person), None, &[verbs::TURN_LIST, verbs::EXCHANGE_LIST, verbs::CASE_LIST, verbs::RULING_LIST], core_grant::Reach::At(home()));
    let of = OfPerson { person: me };
    assert_eq!(did::<Turns>(&mut vault, Some(named), verbs::TURN_LIST, &TurnListArgs { document: document.clone() }), Turns::default());
    let book = [verbs::EXCHANGE_LIST, verbs::CASE_LIST, verbs::RULING_LIST];
    for verb in &book {
        let ans = vault.call(Some(named.key), verb.clone(), framed(&of, home()), home());
        let core_gate::types::CallAnswer::Held { held, .. } = ans else {
            panic!("a power by name without act power must hold for {verb}: {ans:?}");
        };
        let snap = vault.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
        vault.deny_power_ask(hrow.ask);
        vault.tick_after(86_400_001);
        vault.ticks(4);
    }
    // Under Design's ruling (23 Dec 06:04), the book reads are open in `member`, answering
    // exactly the rows the core's own view gives the member; turning them off on `member` via
    // `grant.set_power` closes them again until `persona.books.readers` names the reader.
    let whole = vault.let_in("of the whole world", Some(home()));
    assert_eq!(did::<Turns>(&mut vault, Some(whole), verbs::TURN_LIST, &TurnListArgs { document: document.clone() }).turns.len(), 3, "the world's document is the world's");
    for verb in [verbs::EXCHANGE_LIST, verbs::CASE_LIST, verbs::RULING_LIST, verbs::KIT_COMPILE] {
        vault.set_role_power(
            &verb,
            core_pack_api::decls::grant::roles::MEMBER,
            core_grant::Reach::Vault,
            false,
        );
    }
    for verb in &book {
        let ans = vault.call(Some(whole.key), verb.clone(), framed(&of, home()), home());
        let core_gate::types::CallAnswer::Held { held, .. } = ans else {
            panic!("{verb} closed on member must hold: {ans:?}");
        };
        let snap = vault.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
        vault.deny_power_ask(hrow.ask);
        vault.tick_after(86_400_001);
        vault.ticks(4);
    }
    let kit = KitCompileArgs { person: me, situation: "a long build".into(), room_tokens: 100_000, reader: "stand-in/a@1".into(), leaves_to: LeavesTo::Home };
    let kit_ans = vault.call(Some(whole.key), verbs::KIT_COMPILE, framed(&kit, home()), home());
    let core_gate::types::CallAnswer::Held { held, .. } = kit_ans else {
        panic!("kit.compile closed on member must hold: {kit_ans:?}");
    };
    let snap = vault.host().gate().store.snapshot();
    let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
    vault.deny_power_ask(hrow.ask);
    vault.tick_after(86_400_001);
    vault.ticks(4);
    // Once the Owner names them in `persona.books.readers`, Grant evidence admits them at their scope.
    let set = vault.set(None, keys::BOOKS_READERS, readers(&[&member, &whole]));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    let theirs = (did::<Exchanges>(&mut vault, Some(whole), verbs::EXCHANGE_LIST, &of).exchanges.len(), did::<Cases>(&mut vault, Some(whole), verbs::CASE_LIST, &of).cases.len(), did::<Rulings>(&mut vault, Some(whole), verbs::RULING_LIST, &of).rulings.len());
    assert_eq!(theirs, (1, 2, 1), "a reader the Owner names is shown the exchange, the two cases and the ruling");
}

mod erased {
    /// Any form of this pack as the bytes of a frame's arguments.
    pub trait Args {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Args for T {
        fn bytes(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}
