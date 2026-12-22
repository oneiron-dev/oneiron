//! The records a person crosses a switch of the model under them with, in a rooted vault: a history landed by the
//! import's own run, exchanges, cases and rulings written through this pack's verbs, the Owner's erase. Each test is
//! named as the sentence it proves.

use super::{did, framed, home};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::{DELEGATE};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY};
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_persona::forms::{Kit, KitCompileArgs, LeavesTo, CaseArgs, Cases, ExchangeArgs, ExchangeWritten, Exchanges, OfPerson, Quote, RulingArgs, Rulings, Signal, TurnListArgs, TurnSeen, Turns};
use pack_persona::{body, declaration, keys, verbs, words};
use pack_source_import::forms::{Adapter, Attach, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded};
use proofs_host::{Build, LetIn, Vault, holds, refused};
use proptest::prelude::*;

/// What only the owner's last turn of the session holds.
const TOKEN: &[u8] = b"zq-quote-token";
const SAID: &str = "zq-quote-token start it, then tell me where the log is";

/// A vault with this pack and the import, both installed by the core's verb.
pub(super) fn installed() -> Vault {
    let import = pack_source_import::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(import.clone(), pack_source_import::body()));
    vault.install(&declaration());
    vault.install(&import);
    vault
}

/// A session log in the form of a coding agent's session file: three turns, the owner's last one holding [`SAID`].
const LOG: [&str; 3] = [
    r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:00Z","message":{"role":"user","content":"Did the build start on the build machine?"}}"#,
    r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I started it and wrote down where the log is."}]}}"#,
    r#"{"type":"user","uuid":"u-2","parentUuid":"a-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:09Z","message":{"role":"user","content":"Good: zq-quote-token start it, then tell me where the log is."}}"#,
];

/// One run of the import over a session log handed in: the key of the document it stands as.
pub(super) fn imported(vault: &mut Vault, source: Id, lines: &[&str]) -> Option<RowKey> {
    let upload = vault.owner::<_, Uploaded>(pack_source_import::verbs::UPLOAD_PUT, &UploadPut { bytes: lines.join("\n").into_bytes() }, home()).upload;
    let ran: Ran = vault.owner(pack_source_import::verbs::RUN, &Run { source, upload: Some(upload), file_stem: Some("s-1".into()), lose_unlanded: false }, home());
    let ReadAnswer::Items(items) = vault.owner(pack_source_import::verbs::READ, &Read::Items { batch: ran.batch }, home()) else { panic!("items were asked for") };
    items.first().map(|item| RowKey::by_id(TABLE_ENTITY, item.document.expect("the session stands as one document")))
}

pub(super) fn attached(vault: &mut Vault) -> Id {
    vault.owner::<_, SourceStated>(pack_source_import::verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::ClaudeCodeLog), standing: false }, home()).source
}

/// The session log landed by the import's own run: the document's key and its turns as this pack reads them for the
/// Owner.
fn landed(vault: &mut Vault) -> (RowKey, Vec<TurnSeen>) {
    let source = attached(vault);
    let document = imported(vault, source, &LOG).expect("the run landed the session");
    let turns: Turns = did(vault, None, verbs::TURN_LIST, &TurnListArgs { document: document.clone() });
    assert_eq!(turns.turns.len(), 3, "one block for each turn: {turns:?}");
    assert!(turns.turns[2].text.contains(SAID));
    (document, turns.turns)
}

fn exchange(person: Id, turns: &[TurnSeen]) -> ExchangeArgs {
    ExchangeArgs { person, asked: turns[0].turn.clone(), said: turns[1].turn.clone(), next: Some(turns[2].turn.clone()), signal: Signal::Approved, model: "stand-in/a@1".into(), session: "s-1".into(), at: Moment(1_796_378_402_000) }
}

/// A case of `person` about `situation`, with `said` as the words quoted from the owner's last turn.
fn case_of(person: Id, situation: &str, said: &str, turns: &[TurnSeen]) -> CaseArgs {
    CaseArgs {
        person,
        situation: situation.into(),
        tempting: "wait for the build to end and report then".into(),
        call: "started the build detached and said at once where its log is".into(),
        quotes: vec![Quote { words: said.into(), said_in: turns[2].turn.clone(), said_at: Moment(1_796_378_409_000) }],
        why: "the owner waits for the answer, not for the build".into(),
        rule: "start long work so that it outlives the turn, then answer".into(),
    }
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

proptest! {
    #![proptest_config(ProptestConfig { cases: 6, ..ProptestConfig::default() })]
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
        assert_eq!(refused(vault.call(Some(named.key), verb.clone(), framed(&of, home()), home())).word, words::NOT_THE_SUBJECT, "a power by name reads no person's book: {verb}");
    }
    // A member of the WHOLE home world is shown the world's document, and NOT the Owner's book: no exchange, case,
    // ruling or kit (the reading of the second run; this pinned (3, 1, 2, 1) before).
    let whole = vault.let_in("of the whole world", Some(home()));
    assert_eq!(did::<Turns>(&mut vault, Some(whole), verbs::TURN_LIST, &TurnListArgs { document: document.clone() }).turns.len(), 3, "the world's document is the world's");
    for verb in &book {
        assert_eq!(refused(vault.call(Some(whole.key), verb.clone(), framed(&of, home()), home())).word, words::NOT_THE_SUBJECT, "{verb}");
    }
    let kit = KitCompileArgs { person: me, situation: "a long build".into(), room_tokens: 100_000, reader: "stand-in/a@1".into(), leaves_to: LeavesTo::Home };
    assert_eq!(refused(vault.call(Some(whole.key), verbs::KIT_COMPILE, framed(&kit, home()), home())).word, words::NOT_THE_SUBJECT, "nor the Owner's kit");
    // Once the Owner names them, they read it.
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
