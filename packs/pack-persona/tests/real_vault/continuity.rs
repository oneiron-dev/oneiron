//! The records a person crosses a switch of the model under them with, in a rooted vault: a history landed by the
//! import's own run, exchanges, cases and rulings written through this pack's verbs, the Owner's erase. Each test is
//! named as the sentence it proves.

use super::{confirmed, did, framed, home};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_persona::forms::{CaseArgs, CaseRef, CaseWritten, Cases, ClaimState, ExchangeArgs, ExchangeWritten, Exchanges, OfPerson, Quote, RulingArgs, RulingWritten, Rulings, Signal, TurnListArgs, TurnSeen, Turns};
use pack_persona::{PACK, body, declaration, keys, kinds, verbs, words};
use pack_source_import::forms::{Adapter, Attach, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded};
use proofs_host::{Build, LetIn, Vault, holds, refused};
use proptest::prelude::*;
use serde::Serialize;

/// What only the owner's last turn of the session holds.
const TOKEN: &[u8] = b"zq-quote-token";
const SAID: &str = "zq-quote-token start it, then tell me where the log is";

/// A vault with this pack and the import, both installed by the core's verb.
fn installed() -> Vault {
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
fn imported(vault: &mut Vault, source: Id, lines: &[&str]) -> Option<RowKey> {
    let upload = vault.owner::<_, Uploaded>(pack_source_import::verbs::UPLOAD_PUT, &UploadPut { bytes: lines.join("\n").into_bytes() }, home()).upload;
    let ran: Ran = vault.owner(pack_source_import::verbs::RUN, &Run { source, upload: Some(upload), file_stem: Some("s-1".into()), lose_unlanded: false }, home());
    let ReadAnswer::Items(items) = vault.owner(pack_source_import::verbs::READ, &Read::Items { batch: ran.batch }, home()) else { panic!("items were asked for") };
    items.first().map(|item| RowKey::by_id(TABLE_ENTITY, item.document.expect("the session stands as one document")))
}

fn attached(vault: &mut Vault) -> Id {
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

fn cases(vault: &mut Vault, person: Id) -> Vec<pack_persona::forms::CaseSeen> {
    did::<Cases>(vault, None, verbs::CASE_LIST, &OfPerson { person }).cases
}

/// An agent of the vault at the home world, holding what this pack's preset gives a delegate (the Owner's own give).
fn agent(vault: &mut Vault, label: &str) -> LetIn {
    let agent = vault.let_in_agent(label, Some(home()));
    vault.give(Holder::person(agent.person), Some(DELEGATE), &[], core_grant::Reach::At(home()));
    agent
}

/// An agent's call driven to its end, where that end is a refusal: its word.
fn agent_refused(vault: &mut Vault, agent: LetIn, verb: Name, args: &impl Serialize) -> Name {
    match vault.call(Some(agent.key), verb, framed(args, home()), home()) {
        core_gate::types::CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (_, refusals) = vault.ticks_and_refusals(8);
            refusals.into_iter().next().expect("the agent's call ends refused").word
        }
        other => refused(other).word,
    }
}

/// N1: an exchange is three references and no word: its stored row holds none of the turns' bytes, and a read after
/// a close and a reopen gives the exact bytes of its turns from the landed document. The same turns again are the
/// same record.
#[test]
fn an_exchange_holds_no_words_and_reads_back_the_exact_bytes_of_its_turns_after_a_reopen() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (_, turns) = landed(&mut vault);
    let args = exchange(me, &turns);
    let written: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &args);
    let rows = vault.stored_rows();
    vault.reopen();
    let (_, row) = rows.iter().find(|(key, _)| key == &written.exchange).expect("the exchange is stored");
    assert_eq!(row.kind, kinds::EXCHANGE);
    assert!(!holds(&row.body, TOKEN) && !holds(&row.body, b"started it") && !holds(&row.body, b"Did the build"), "the record holds no word of a turn");
    assert!(holds(&row.body, b"stand-in/a@1") && holds(&row.body, b"s-1"), "the record names the model and the session");
    let listed: Exchanges = did(&mut vault, None, verbs::EXCHANGE_LIST, &OfPerson { person: me });
    let [seen] = listed.exchanges.as_slice() else { panic!("one exchange: {listed:?}") };
    assert_eq!(seen.stored, args, "the signal, the model, the session and the moment read back");
    assert_eq!((seen.asked.as_deref(), seen.said.as_deref(), seen.next.as_deref()), (Some(turns[0].text.as_str()), Some(turns[1].text.as_str()), Some(turns[2].text.as_str())), "the exact bytes of the three turns");
    let again: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &args);
    assert_eq!(again, written, "the same turns of the same person are one record");
    // A ruling stands in for a ruling only: a row of another kind named as replaced is refused.
    let not_a_ruling = RulingArgs { person: me, words: SAID.into(), said_at: Moment(7), said_in: Some(turns[2].turn.clone()), about: Vec::new(), replaces: Some(written.exchange) };
    assert_eq!(refused(vault.call(None, verbs::RULING_ADD, framed(&not_a_ruling, home()), home())).word, words::NO_SUCH_ROW);
}

/// N1: the Owner's erase of the landed document takes its exchanges and the quotes of its cases. Before the erase
/// the token sits in the document's rows and in no row of this pack; after it no stored row holds it, and neither
/// list serves a row that was written from the document.
#[test]
fn an_erased_turn_takes_its_exchanges_and_the_quotes_of_its_cases() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (document, turns) = landed(&mut vault);
    let _: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &exchange(me, &turns));
    let written: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &case_of(me, "a long build was asked for in one message", SAID, &turns));
    assert_eq!(written.state, ClaimState::Live, "a person's own case is live at birth");
    let [seen] = cases(&mut vault, me).try_into().expect("one case");
    assert!(seen.text.starts_with("SITUATION: a long build") && seen.text.lines().last().is_some_and(|line| line.starts_with("RULE: ")), "the situation first, the rule last: {}", seen.text);
    assert!(seen.text.contains(&format!("\"{SAID}\"")) && seen.quotes_gone == 0, "the words are read from the turn: {}", seen.text);
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(_, row)| holds(&row.body, TOKEN)), "the landed document holds the words");
    assert!(!rows.iter().any(|(_, row)| [kinds::CASE, kinds::EXCHANGE].contains(&row.kind) && holds(&row.body, TOKEN)), "no row of this pack holds them");
    vault.erase(&document, home());
    let held = vault.tables_holding(TOKEN);
    vault.reopen();
    assert!(held.is_empty(), "rows that still hold the words: {held:?}");
    // Memory seals a row with the erase of a source it was written from: the exchange and the case are served no more.
    let exchanges: Exchanges = did(&mut vault, None, verbs::EXCHANGE_LIST, &OfPerson { person: me });
    assert_eq!((exchanges, cases(&mut vault, me)), (Exchanges::default(), Vec::new()), "the exchange and the case went with the turn");
}

/// N2: only the core's erase removes a ruling, and it reaches everything with the body switched off: the Owner's
/// erase of the ruling leaves no row that holds its words.
#[test]
fn the_owners_erase_of_a_ruling_with_the_pack_switched_off_leaves_no_row_holding_its_words() {
    let mut vault = super::installed();
    let me: Id = vault.owner_person().into();
    let written: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &RulingArgs { person: me, words: "zq-ruling-token: never wait for the build".into(), said_at: Moment(7), said_in: None, about: Vec::new(), replaces: None });
    let before = vault.tables_holding(b"zq-ruling-token");
    vault.reopen();
    assert!(before.iter().any(|table| table.starts_with("memory.record")), "the ruling holds the words first: {before:?}");
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&written.ruling, home());
    let after = vault.tables_holding(b"zq-ruling-token");
    assert!(after.is_empty(), "rows left holding the words: {after:?}");
}

/// THE QUOTE DOOR: a quote that is not a byte-for-byte part of the turn it names refuses the call and writes
/// nothing: one word more, another case of one letter, for a case and for a ruling; an agent's ruling that names no
/// turn is refused the same; the exact words pass.
#[test]
fn a_reworded_quote_is_refused_and_writes_nothing() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let wren = agent(&mut vault, "Wren");
    let (_, turns) = landed(&mut vault);
    for reworded in [SAID.replace("then tell", "and then tell"), SAID.replace("start", "Start"), format!("{SAID}!")] {
        let refusal = refused(vault.call(None, verbs::CASE_PROPOSE, framed(&case_of(me, "a long build", &reworded, &turns), home()), home()));
        assert_eq!(refusal.word, words::QUOTE_NOT_VERBATIM, "{reworded}: {refusal:?}");
    }
    let mut stale = case_of(me, "a long build", SAID, &turns);
    stale.quotes[0].said_in.version = turns[2].turn.segment;
    assert_eq!(refused(vault.call(None, verbs::CASE_PROPOSE, framed(&stale, home()), home())).word, words::TURN_NOT_SHOWN, "a turn named at a version the document does not have");
    let ruling = |words: &str, named: bool| RulingArgs { person: wren.person.into(), words: words.into(), said_at: Moment(1_796_378_409_000), said_in: named.then(|| turns[2].turn.clone()), about: vec![Name::new("build.log")], replaces: None };
    assert_eq!(agent_refused(&mut vault, wren, verbs::RULING_ADD, &ruling(&SAID.replace("where", "that"), true)), words::QUOTE_NOT_VERBATIM, "an agent's reworded ruling");
    assert_eq!(agent_refused(&mut vault, wren, verbs::RULING_ADD, &ruling(SAID, false)), words::QUOTE_NOT_VERBATIM, "an agent's ruling that names no turn");
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(!rows.iter().any(|(_, row)| [kinds::CASE, kinds::RULING].contains(&row.kind)), "nothing was written");
    assert_eq!(confirmed(&mut vault, wren, verbs::RULING_ADD, &ruling(SAID, true)), None, "the exact words pass the door");
    let listed: Rulings = did(&mut vault, None, verbs::RULING_LIST, &OfPerson { person: wren.person.into() });
    let [seen] = listed.rulings.as_slice() else { panic!("one ruling: {listed:?}") };
    assert_eq!((seen.stored.words.as_str(), &seen.stored.said_in, seen.stored.about.as_slice()), (SAID, &Some(turns[2].turn.clone()), [Name::new("build.log")].as_slice()));
}

/// N1: a case another agent proposes waits: Memory holds it as proposed, which no read of Memory builds on, and this
/// pack lists it as waiting. A person's accept makes it live; a strike takes it out of the casebook.
#[test]
fn a_case_is_not_served_before_its_accept() {
    let mut vault = installed();
    let wren = agent(&mut vault, "Wren");
    let scout = agent(&mut vault, "Scout");
    let person: Id = wren.person.into();
    let (_, turns) = landed(&mut vault);
    assert_eq!(confirmed(&mut vault, scout, verbs::CASE_PROPOSE, &case_of(person, "a long build", SAID, &turns)), Some(words::PROPOSED), "another agent's case waits");
    let [waiting] = cases(&mut vault, person).try_into().expect("one case");
    assert_eq!(waiting.state, ClaimState::Proposed);
    let approval = |vault: &mut Vault| super::stored_claims(vault, &kinds::CASE).into_iter().map(|(_, claim): (RowKey, ClaimBody)| claim.approval).collect::<Vec<_>>();
    assert_eq!(approval(&mut vault), [ApprovalState::Proposed], "Memory holds it as proposed");
    let accepted: CaseWritten = did(&mut vault, None, verbs::CASE_ACCEPT, &CaseRef { claim: waiting.claim.clone() });
    assert_eq!((accepted.claim.clone(), accepted.state), (waiting.claim.clone(), ClaimState::Live));
    assert_eq!(approval(&mut vault), [ApprovalState::Approved]);
    assert_eq!(cases(&mut vault, person).iter().map(|case| case.state).collect::<Vec<_>>(), [ClaimState::Live]);
    let _: CaseRef = did(&mut vault, None, verbs::CASE_STRIKE, &CaseRef { claim: accepted.claim });
    assert_eq!(cases(&mut vault, person), [], "a struck case is out of the casebook");
}

/// WHO-PROMOTES-A-CASE is one Setting. Under `owner` (the default) a case the person states about itself waits, an
/// admin's accept and an admin's own case are refused with the Setting's name, and the Owner's accept makes it live.
/// Once the Owner sets `person`, the same call of the person is live at once.
#[test]
fn who_makes_a_case_live_is_the_setting_accept_by() {
    let mut vault = installed();
    let wren = agent(&mut vault, "Wren");
    let admin = vault.let_in("admin", Some(home()));
    vault.give(Holder::person(admin.person), Some(ADMIN), &[], core_grant::Reach::Vault);
    let person: Id = wren.person.into();
    let (_, turns) = landed(&mut vault);
    assert_eq!(confirmed(&mut vault, wren, verbs::CASE_PROPOSE, &case_of(person, "a long build", SAID, &turns)), Some(words::PROPOSED), "under `owner`, the default, its own case waits");
    let [waiting] = cases(&mut vault, person).try_into().expect("one case");
    assert_eq!(waiting.state, ClaimState::Proposed);
    let refusal = refused(vault.call(Some(admin.key), verbs::CASE_ACCEPT, framed(&CaseRef { claim: waiting.claim.clone() }, home()), home()));
    assert_eq!(refusal.word, words::ACCEPT_IS_THE_OWNERS);
    assert!(refusal.why.contains(keys::CASE_ACCEPT_BY.as_str()), "the refusal names the Setting: {}", refusal.why);
    let stated = refused(vault.call(Some(admin.key), verbs::CASE_PROPOSE, framed(&case_of(person, "a third long build", SAID, &turns), home()), home()));
    assert_eq!(stated.word, words::ACCEPT_IS_THE_OWNERS, "a person's word would be live at birth: under `owner` only he states a case");
    let accepted: CaseWritten = did(&mut vault, None, verbs::CASE_ACCEPT, &CaseRef { claim: waiting.claim });
    assert_eq!(accepted.state, ClaimState::Live);
    let set = vault.set(None, keys::CASE_ACCEPT_BY, Value::Text("person".into()));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    assert_eq!(confirmed(&mut vault, wren, verbs::CASE_PROPOSE, &case_of(person, "a second long build", SAID, &turns)), None, "under `person` its own case is live at once");
    assert_eq!(cases(&mut vault, person).iter().map(|case| case.state).collect::<Vec<_>>(), [ClaimState::Live, ClaimState::Live]);
}

/// NOT BUILT, by name (need CASE-ACCEPT-AGENT): under `person` the person itself would accept a case another
/// proposed. Memory takes an accept from a human alone, so this pack refuses the agent at its own door with the word
/// that names the need, and the case goes on waiting until a person accepts it or strikes it.
#[test]
fn under_person_an_agents_accept_of_anothers_case_is_refused_as_not_built_and_the_case_waits() {
    let mut vault = installed();
    let wren = agent(&mut vault, "Wren");
    let scout = agent(&mut vault, "Scout");
    let person: Id = wren.person.into();
    let (_, turns) = landed(&mut vault);
    let set = vault.set(None, keys::CASE_ACCEPT_BY, Value::Text("person".into()));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    assert_eq!(confirmed(&mut vault, scout, verbs::CASE_PROPOSE, &case_of(person, "a long build", SAID, &turns)), Some(words::PROPOSED));
    let [waiting] = cases(&mut vault, person).try_into().expect("one case");
    assert_eq!(agent_refused(&mut vault, wren, verbs::CASE_ACCEPT, &CaseRef { claim: waiting.claim.clone() }), words::AGENT_ACCEPT_NOT_BUILT);
    assert_eq!(cases(&mut vault, person).iter().map(|case| case.state).collect::<Vec<_>>(), [ClaimState::Proposed], "the case still waits");
    let _: CaseRef = did(&mut vault, None, verbs::CASE_STRIKE, &CaseRef { claim: waiting.claim });
    assert_eq!(cases(&mut vault, person), [], "the Owner strikes a case that waits as he strikes a live one");
}

/// A second reader who must not see does not see: a person with no Grant is refused at the home world, and a member
/// of another world, with the reads' power there, is given no turn of the document, no exchange, no case and no
/// ruling of the home world.
#[test]
fn a_member_of_another_world_is_shown_no_turn_no_exchange_no_case_and_no_ruling() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let (document, turns) = landed(&mut vault);
    let _: ExchangeWritten = did(&mut vault, None, verbs::EXCHANGE_ADD, &exchange(me, &turns));
    let _: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &case_of(me, "a long build", SAID, &turns));
    let _: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &RulingArgs { person: me, words: SAID.into(), said_at: Moment(7), said_in: Some(turns[2].turn.clone()), about: Vec::new(), replaces: None });
    let stranger = vault.let_in("stranger", None);
    let no_power = refused(vault.call(Some(stranger.key), verbs::CASE_LIST, framed(&OfPerson { person: me }, home()), home()));
    assert_eq!(no_power.word, Name::new("grant.missing_power"), "a person with no Grant reads nothing at home: {no_power:?}");
    let outsider = vault.let_in("outsider", Some(super::elsewhere()));
    let mut there = |verb: Name, args: Vec<u8>| proofs_host::done(vault.call(Some(outsider.key), verb.clone(), core_pack_api::ActInput { place: Some(super::elsewhere()), args, ..Default::default() }, super::elsewhere()), &verb).0;
    let of_me = postcard::to_allocvec(&OfPerson { person: me }).expect("plain data");
    assert_eq!(proofs_host::decode::<Turns>(&there(verbs::TURN_LIST, postcard::to_allocvec(&TurnListArgs { document }).expect("plain data"))), Turns::default());
    assert_eq!(proofs_host::decode::<Exchanges>(&there(verbs::EXCHANGE_LIST, of_me.clone())), Exchanges::default());
    assert_eq!(proofs_host::decode::<Cases>(&there(verbs::CASE_LIST, of_me.clone())), Cases::default());
    assert_eq!(proofs_host::decode::<Rulings>(&there(verbs::RULING_LIST, of_me)), Rulings::default());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 6, ..ProptestConfig::default() })]

    /// N2: rulings are append-only. Over any sequence of adds, some naming an earlier ruling as replaced and some
    /// saying the same words at the same moment again: every earlier ruling lists exactly as it was first added,
    /// each names the later ones that stand in for it, and its stored row keeps its bytes.
    #[test]
    fn any_sequence_of_add_and_replace_leaves_every_earlier_ruling_byte_identical(ops in proptest::collection::vec((0usize..4, 0u64..3, proptest::option::of(0usize..8)), 1..9)) {
        let mut vault = super::installed();
        let me: Id = vault.owner_person().into();
        let mut added: Vec<(RowKey, RulingArgs)> = Vec::new();
        let mut stored: Vec<(RowKey, Vec<u8>)> = Vec::new();
        let rulings_stored = |vault: &mut Vault| {
            let rows: Vec<(RowKey, Vec<u8>)> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RULING).map(|(key, row)| (key, row.body)).collect();
            vault.reopen();
            rows
        };
        for (n, (words, at, replaces)) in ops.iter().enumerate() {
            let replaces = replaces.and_then(|earlier| added.get(earlier)).map(|(key, _)| key.clone());
            let args = RulingArgs { person: me, words: format!("zq-ruling-{words}: keep the log open"), said_at: Moment(1_000 + at), said_in: None, about: vec![Name::new("build.log")], replaces };
            let written: RulingWritten = did(&mut vault, None, verbs::RULING_ADD, &args);
            if !added.iter().any(|(key, _)| key == &written.ruling) {
                added.push((written.ruling, args));
            }
            let listed: Rulings = did(&mut vault, None, verbs::RULING_LIST, &OfPerson { person: me });
            prop_assert_eq!(listed.rulings.len(), added.len());
            for (key, first) in &added {
                let seen = listed.rulings.iter().find(|ruling| &ruling.ruling == key).expect("an earlier ruling is listed");
                prop_assert_eq!(&seen.stored, first);
                let mut later: Vec<&RowKey> = added.iter().filter(|(_, args)| args.replaces.as_ref() == Some(key)).map(|(key, _)| key).collect();
                later.sort();
                prop_assert_eq!(seen.replaced_by.iter().collect::<Vec<_>>(), later);
            }
            if n == ops.len() / 2 {
                stored = rulings_stored(&mut vault);
            }
        }
        let at_the_end = rulings_stored(&mut vault);
        prop_assert_eq!(at_the_end.len(), added.len());
        prop_assert!(stored.iter().all(|row| at_the_end.contains(row)), "a stored ruling changed its bytes");
    }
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
