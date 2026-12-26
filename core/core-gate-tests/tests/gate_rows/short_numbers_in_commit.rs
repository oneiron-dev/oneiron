//! A short number is given in the commit that puts what it names (row short-numbers-given-in-the-commit-that-owes-them).
//!
//! On the machine that gives the numbers a post is one commit: the turn, its number and the receipt that proves both
//! land together, or none of them does. Any other machine gives none, as before: what is put there gets its number from
//! the home, at the tick after the row arrived.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::powers;
use core_gate::commit::receipt_as_seen;
use core_gate::open::vault_place;
use core_gate::tick::TickBudget;
use core_gate::view::Reader;
use core_gate::words::STALE;
use core_gate::{CallAnswer, Gate, Receipt, ReceiptId};
use core_memory::index::decode_row_key;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::Answer;
use core_rows::conversation::{
    ConversationBody, ConversationId, PORT_CONVERSATION_KEEPER, SessionBody, SessionId, TurnBody,
    TurnId, conversation_key, session_key, turn_key,
};
use core_rows::memory::TABLE_RECORD;
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, ReaderRule, Row, RowKey, Shape, View};
use laboratory::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const LONG: Name = Name::new("gate.model_long");
const NUMBER: Name = Name::new("gate.model_number");
const SHORT: Name = Name::new("gate.model_short");
/// The work a commit owes for a row whose number waits for the tick.
const OWED: Name = Name::new("gate.model_ids");

const TALKER: Name = Name::new("talker");
const BEGIN: Name = Name::new("talker.begin");
const SAY: Name = Name::new("talker.say");
/// Says its turns on a row of the pack's own that nobody put: the store refuses its commit.
const SAY_ON_NOTHING: Name = Name::new("talker.say_on_nothing");
/// A record that its holders alone read.
const DIARY: Name = Name::new("talker.diary");

fn room() -> Place {
    world("a room")
}

fn conversation() -> ConversationId {
    ConversationId::of(&[b"the one conversation"])
}

fn session() -> SessionId {
    SessionId::of(&[b"the one session"])
}

fn turn(name: &str) -> TurnId {
    TurnId::of(&[name.as_bytes()])
}

fn key_of(name: &str) -> RowKey {
    turn_key(conversation(), turn(name))
}

/// `batch` with the birth of a row of the kind that is named as its table.
fn born(batch: Batch, key: RowKey, place: Place, body: &impl Serialize) -> Batch {
    let kind = key.table.clone();
    let row = Draft::in_form(key.clone(), kind, place, body).unwrap();
    batch.expect(key, Expected::Absent).put(row)
}

/// The pack that keeps the conversation. A post puts the turns it is given.
fn keeper() -> Pack {
    let mut d = declared(TALKER, &[]);
    d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    let verbs = [BEGIN, SAY, SAY_ON_NOTHING];
    d.verbs = verbs.iter().map(|verb| writes(&TALKER, verb)).collect();
    d.kinds = vec![KindDecl {
        readers: ReaderRule::Holders,
        ..KindDecl::new(DIARY, TABLE_RECORD, Shape::Record)
    }];
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    pack_of(d, |run| {
        let turns: Vec<String> = run.args();
        let (person, place, at) = (run.cx.actor.id, run.cx.place, run.cx.at);
        let level = level::PRIVATE;
        let mut batch = Batch::new();
        if *run.verb == BEGIN {
            let begun = ConversationBody {
                person,
                at,
                level,
                within: None,
                kept: Vec::new(),
            };
            let sat = SessionBody {
                conversation: conversation(),
                at,
                anchor: None,
                seated: None,
                level,
                kept: Vec::new(),
            };
            batch = born(batch, conversation_key(conversation()), place, &begun);
            batch = born(batch, session_key(conversation(), session()), place, &sat);
        }
        for name in &turns {
            let said = TurnBody {
                conversation: conversation(),
                session: session(),
                author: person,
                at,
                follows: None,
                thread: None,
                text: name.clone(),
                level,
                kept: Vec::new(),
            };
            batch = born(batch, key_of(name), place, &said);
        }
        if *run.verb == SAY_ON_NOTHING {
            let nothing = RowKey::new(Name::new("talker.nothing"), "");
            batch = batch.expect(nothing, Expected::Present);
        }
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    })
}

/// The home at rest, and then the conversation begun, in a room no row stood in before.
fn talk() -> Lab {
    let mut lab = Lab::with_packs(vec![keeper()]);
    lab.rest();
    post(&mut lab, BEGIN, &["the first"]);
    lab
}

/// The Owner posts these turns.
fn posted(lab: &mut Lab, verb: Name, turns: &[&str]) -> CallAnswer {
    lab.call_at(OWNER, verb, &turns, room())
}

/// The same, done: the receipt of its commit.
fn post(lab: &mut Lab, verb: Name, turns: &[&str]) -> Receipt {
    done(posted(lab, verb, turns)).1
}

/// The number of `id` on this machine, which names it back.
fn number(gate: &Gate, id: Id) -> Option<String> {
    let view = gate.store_snapshot();
    let word = Gate::model_id(&view, id)?;
    assert_eq!(Gate::resolve_model_id(&view, &word), Some(id), "{word}");
    Some(word)
}

/// How many turns had a number once the turn `name` had its own.
fn nth(gate: &Gate, name: &str) -> u64 {
    let word = number(gate, turn(name).0).unwrap();
    word.strip_prefix("tn").unwrap().parse().unwrap()
}

/// The rows of the numbers on this machine.
fn numbers(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let view = gate.store_snapshot();
    let rows = [LONG, NUMBER, SHORT].into_iter().flat_map(|table| {
        let rows = view.scan(&table, b"").into_iter();
        rows.map(move |(key, row)| (RowKey::new(table.clone(), key), row))
    });
    rows.collect()
}

/// The rows whose numbers wait for a tick of this machine.
fn owed(gate: &Gate) -> Vec<RowKey> {
    let markers = gate.store.markers(&OWED).into_iter();
    markers
        .map(|marker| decode_row_key(&marker.key).unwrap())
        .collect()
}

/// Ten posts are ten commits. Each turn has a number of its own from the commit that put it, and no tick has to come.
#[test]
fn ten_posts_issue_short_numbers_in_ten_commits() {
    let mut lab = talk();
    let before = lab.gate.seq();
    let mut given = BTreeSet::new();
    for name in (1..=10).map(|n| format!("post {n}")) {
        let commits = lab.gate.seq();
        let receipt = post(&mut lab, SAY, &[&name]);
        assert_eq!(lab.gate.seq(), commits + 1, "{name}");
        let nth = nth(&lab.gate, &name);
        assert!(nth > 0 && given.insert(nth), "tn{nth} is given twice");
        let (rows, token) = (lab.rows(), RowKey::new(LONG, format!("tn{nth}")));
        let put_by = [&token, &key_of(&name)].map(|key| rows.get(key).unwrap().stamp.basis);
        assert_eq!(put_by, [receipt.id.0; 2], "the turn's own commit gave it");
        assert!(receipt.changed.contains(&token));
    }
    assert_eq!((lab.gate.seq(), given.len()), (before + 10, 10));

    assert_eq!(owed(&lab.gate), []);
    let numbered = numbers(&lab.gate);
    lab.rest();
    assert_eq!(numbers(&lab.gate), numbered, "a tick gives none of them");
}

/// One commit numbers all that its rows name for the first time, each once, whichever of the rows name it.
#[test]
fn one_commit_numbers_all_that_its_rows_name() {
    let mut lab = talk();
    let first = [
        conversation().0,
        session().0,
        turn("the first").0,
        room().world,
    ];
    for id in first {
        assert!(number(&lab.gate, id).is_some(), "{id}");
    }
    assert!(Gate::model_place(&lab.rows(), room()).is_some());

    let last = nth(&lab.gate, "the first");
    let commits = lab.gate.seq();
    post(&mut lab, SAY, &["one", "two", "three"]);
    assert_eq!(lab.gate.seq(), commits + 1);
    let given = ["one", "two", "three"].map(|name| nth(&lab.gate, name));
    assert_eq!(given, [last + 1, last + 2, last + 3]);
    let high = lab.rows().get(&RowKey::new(NUMBER, "tn")).unwrap();
    assert_eq!(high.read_in_form::<u64>().unwrap(), last + 3);
    assert_eq!(owed(&lab.gate), []);
}

/// The numbers are the machine's own upkeep, in the commit of a post as at a tick. The receipt names them, for they
/// changed; the measure of the post is taken over what the post wrote.
#[test]
fn a_posts_measure_is_taken_over_its_own_rows() {
    let mut lab = talk();
    let receipt = post(&mut lab, SAY, &["measured"]);
    let measure = lab.gate.measure_for_receipt(&receipt.id).unwrap();
    let sources = measure.dependencies.into_iter().map(|source| source.key);
    let sources: BTreeSet<RowKey> = sources.collect();
    let numbers: BTreeSet<RowKey> = numbers(&lab.gate).into_keys().collect();
    assert!(receipt.changed.iter().any(|key| numbers.contains(key)));
    assert!(sources.contains(&key_of("measured")));
    assert!(sources.is_disjoint(&numbers));
}

/// A post whose commit the store refuses takes no number with it: the next one gets the number it would have had.
#[test]
fn a_refused_commit_consumes_no_number() {
    let mut lab = talk();
    let (stood, last) = (numbers(&lab.gate), nth(&lab.gate, "the first"));
    let refusal = refused(posted(&mut lab, SAY_ON_NOTHING, &["lost"]));
    assert_eq!(refusal.word, STALE);
    assert_eq!(numbers(&lab.gate), stood);
    assert_eq!(owed(&lab.gate), []);

    post(&mut lab, SAY, &["kept"]);
    assert_eq!(nth(&lab.gate, "kept"), last + 1);
}

/// A number that cannot be told yet is never guessed. While its high water is missing beside the tokens given from it, as
/// when a hand-over comes in by parts, a commit owes the number, and the first tick after the high water came gives it.
#[test]
fn a_number_that_cannot_be_told_yet_is_owed() {
    let mut lab = talk();
    let (high, last) = (RowKey::new(NUMBER, "tn"), nth(&lab.gate, "the first"));
    lab.plant(Batch::new().delete(high.clone()));
    post(&mut lab, SAY, &["early"]);
    lab.rest();
    assert_eq!(number(&lab.gate, turn("early").0), None);
    assert_eq!(owed(&lab.gate), [key_of("early")]);

    let came = Draft::in_form(high, NUMBER, vault_place(), &last).unwrap();
    lab.plant(Batch::new().put(came));
    lab.rest();
    assert_eq!(nth(&lab.gate, "early"), last + 1);
    assert_eq!(owed(&lab.gate), []);
}

/// The pair of a private thing is read by its holders alone, and so are the lines of the receipt that name it. The high
/// water, which stands at the vault's own place, is told with the token to whoever reads that.
#[test]
fn a_private_things_number_goes_to_its_holders_alone() {
    let mut lab = talk();
    let diary = lab.keep(OWNER, DIARY, "mine alone", room());
    let rows = lab.rows();
    let (_, id) = Gate::model_subject(&lab.gate.tables, &DIARY, &diary).unwrap();
    let word = number(&lab.gate, id).expect("numbered by its own commit");
    let pair = rows.get(&RowKey::new(LONG, word)).unwrap();
    assert_eq!(pair.readers, Some(Readers::named([lab.owner.0])));

    let receipt = ReceiptId(rows.get(&diary).unwrap().stamp.basis);
    let named_to = |reader: Id| {
        let (at, window) = (Moment(lab.clock), Window::ALWAYS);
        let sight = Sight {
            place: room(),
            window,
            floor: level::PRIVATE,
        };
        let sights = vec![sight];
        let reader = Reader::Value(ScopeValue { reader, at, sights });
        let seen = receipt_as_seen(&rows, &receipt, &reader).unwrap();
        let of_it = |key: &RowKey| [LONG, NUMBER, SHORT].contains(&key.table) || *key == diary;
        seen.changed.into_iter().filter(of_it).count()
    };
    let a_holder_and_another = [lab.owner.0, self::id("a member of the room")].map(named_to);
    assert_eq!(a_holder_and_another, [4, 0]);
}

/// Another machine than the home gives no number to what it puts, whether it ticks or not, and owes none. What it put
/// has its number once the home was handed the row, ticked, and handed the number back.
#[test]
fn a_machine_that_gives_no_numbers_waits_for_the_home() {
    let mut lab = talk();
    let owner = lab.next_owner_device();
    let mut peer = lab.pair_in_full();
    lab.rest();
    lab.exchange(&mut peer);
    let stood = numbers(&peer);
    assert_eq!(stood, numbers(&lab.gate));

    let ms = lab.next().recording.0;
    let key = keep_on(&mut peer, &owner, KIND_RECORD, "kept there", ms);
    peer.tick(lab.next(), TickBudget::default());
    let (_, id) = Gate::model_subject(&peer.tables, &KIND_RECORD, &key).unwrap();
    assert_eq!(number(&peer, id), None);
    assert_eq!((numbers(&peer), owed(&peer)), (stood, vec![]));

    lab.exchange(&mut peer);
    assert_eq!(number(&lab.gate, id), None);
    assert!(owed(&lab.gate).contains(&key));
    lab.rest();
    assert_eq!(owed(&lab.gate), []);
    let word = number(&lab.gate, id);
    assert!(word.is_some());
    lab.exchange(&mut peer);
    assert_eq!(number(&peer, id), word);
    assert_eq!(numbers(&peer), numbers(&lab.gate));
}
