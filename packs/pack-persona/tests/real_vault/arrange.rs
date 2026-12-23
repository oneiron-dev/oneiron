//! What the tests of the persona pack share: the frame of a call at the home world, and a session's turns landed by
//! the import's own run, with an exchange and a case of them.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::base::hex;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use pack_persona::forms::{CaseArgs, ExchangeArgs, Quote, Signal, TurnListArgs, TurnSeen, Turns};
use pack_persona::verbs;
use pack_source_import::forms::{Adapter, Attach, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded};
use proofs_host::{LetIn, Vault, decode, done};
use serde::Serialize;

pub const TEST: Purpose = Purpose::new("persona.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// The frame of a call whose verb reads its place from the input.
pub fn framed<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// A call at the home world that is done at once: its output. `who`: a person let in; `None`: the Owner.
pub fn did<O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<proofs_host::LetIn>, verb: Name, args: &impl Serialize) -> O {
    decode(&done(vault.call(who.map(|w| w.key), verb.clone(), framed(args, home()), home()), &verb).0)
}

pub const SAID: &str = "zq-quote-token start it, then tell me where the log is";

/// A session log in the form of a coding agent's session file: three turns, the owner's last one holding [`SAID`].
pub const LOG: [&str; 3] = [
    r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:00Z","message":{"role":"user","content":"Did the build start on the build machine?"}}"#,
    r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"I started it and wrote down where the log is."}]}}"#,
    r#"{"type":"user","uuid":"u-2","parentUuid":"a-1","sessionId":"s-1","timestamp":"2026-12-04T10:00:09Z","message":{"role":"user","content":"Good: zq-quote-token start it, then tell me where the log is."}}"#,
];

/// One run of the import over a session log handed in: the key of the document it stands as.
pub fn imported(vault: &mut Vault, source: Id, lines: &[&str]) -> Option<RowKey> {
    let upload = vault.owner::<_, Uploaded>(pack_source_import::verbs::UPLOAD_PUT, &UploadPut { bytes: lines.join("\n").into_bytes() }, home()).upload;
    let ran: Ran = vault.owner(pack_source_import::verbs::RUN, &Run { source, upload: Some(upload), file_stem: Some("s-1".into()), lose_unlanded: false }, home());
    let ReadAnswer::Items(items) = vault.owner(pack_source_import::verbs::READ, &Read::Items { batch: ran.batch }, home()) else { panic!("items were asked for") };
    items.first().map(|item| RowKey::by_id(TABLE_ENTITY, item.document.expect("the session stands as one document")))
}

pub fn attached(vault: &mut Vault) -> Id {
    vault.owner::<_, SourceStated>(pack_source_import::verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::ClaudeCodeLog), standing: false }, home()).source
}

/// The session log landed by the import's own run: the document's key and its turns as this pack reads them for the
/// Owner.
pub fn landed(vault: &mut Vault) -> (RowKey, Vec<TurnSeen>) {
    let source = attached(vault);
    let document = imported(vault, source, &LOG).expect("the run landed the session");
    let turns: Turns = did(vault, None, verbs::TURN_LIST, &TurnListArgs { document: document.clone() });
    assert_eq!(turns.turns.len(), 3, "one block for each turn: {turns:?}");
    assert!(turns.turns[2].text.contains(SAID));
    (document, turns.turns)
}

pub fn exchange(person: Id, turns: &[TurnSeen]) -> ExchangeArgs {
    ExchangeArgs { person, asked: turns[0].turn.clone(), said: turns[1].turn.clone(), next: Some(turns[2].turn.clone()), signal: Signal::Approved, model: "stand-in/a@1".into(), session: "s-1".into(), at: Moment(1_796_378_402_000) }
}

/// A case of `person` about `situation`, with `said` as the words quoted from the owner's last turn.
pub fn case_of(person: Id, situation: &str, said: &str, turns: &[TurnSeen]) -> CaseArgs {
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

/// A record of one of the pack's kinds in the book of `of`, put by an agent with Memory's own verb and not the pack's,
/// the Owner named as its author.
pub fn forged(vault: &mut Vault, by: LetIn, of: Id, kind: Name, text: &str, fields: &[(&str, String)]) -> RowKey {
    let hex_of = |id: Id| hex::encode(&id.to_stored());
    let named = [("person", hex_of(of)), ("author", hex_of(vault.owner_person().0))];
    let fields = named.iter().chain(fields).map(|(field, value)| (field.to_string(), value.clone())).collect();
    let put = PutRecordInput {
        text: text.into(),
        fields,
        source: Source::Observed,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: kind.as_str().as_bytes().to_vec(),
        kind,
        occurred: None,
    };
    let answer = vault.call(Some(by.key), PUT_RECORD, framed(&put, home()), home());
    let (_, receipt) = vault.settled(answer).expect("Memory takes the record");
    receipt.changed.into_iter().find(|key| key.table == TABLE_RECORD).expect("a record is written")
}
