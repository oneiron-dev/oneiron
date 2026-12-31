//! A leg of a plan narrows by fields, and an arm or an order says which part of a row it means, in a real vault through
//! the base host and the Gate. The arm of another pack is the one read of the laboratory's pack of links, which answers
//! what a test hands it (`proofs_host::Steps`); a program is run by Code Mode with the host's own JavaScript guest. The
//! calls are those of the shared harness (`set_up.rs`).

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{
    PUT_EDGE, PUT_ENTITY, PUT_RECORD, PutEdgeInput, PutEntityInput, PutRecordInput,
};
use core_memory::contact::KIND_CONTACT;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, hex};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Version};
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use host_node::shape::schema;
use pack_recall_ranking::forms::{
    ArmAsked, ArmFinds, ArmRow, ArmRows, AskArgs, Clock, Cut, CutWhy, Mark, Reply, ServedText,
    TimeWindow,
};
use pack_recall_ranking::plan::{LegMade, NotRun, PlanRan, Span};
use pack_recall_ranking::turn_fold::{MESSAGE, TURN};
use pack_recall_ranking::{arms, body, declaration, words};
use proofs_host::linking_pack::{WALK, linking};
use proofs_host::openings::at;
use proofs_host::{Build, Reach, Steered, Steps, Vault, decode, done, holds};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;
const HOUR: u64 = 3_600_000;
/// When the first turn of a [`conversation`] was learned.
const SAID: u64 = TODAY - DAY;

/// A vault with recall, Code Mode and its JavaScript guest, and the pack of links, whose read answers as an arm what
/// [`hands_in`] says next: each installed by the core's verb.
fn opened_with_an_arm() -> (Vault, Steps) {
    let steps = Steps::default();
    let (links, their_body) = linking();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(links.clone(), Steered::new(their_body, steps.clone()))
        .opening_with(|opening| {
            let core = core_gate::tables::core_decl().expect("the core's declaration");
            let forms = Forms::of(
                &core,
                &opening.compiled,
                &[pack_recall_ranking::forms, pack_code_mode::forms],
            );
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
        });
    let mut vault = Vault::open(build);
    for pack in [declaration(), pack_code_mode::declaration(), links] {
        vault.install(&pack);
    }
    vault.machine.at(TODAY);
    (vault, steps)
}

/// The next time it is asked the arm finds these rows, best first, each by the part of its text beside it.
fn hands_in(steps: &Steps, rows: &[(&RowKey, Option<Span>)]) {
    let scored = rows.iter().zip(1_u8..).map(|((key, _), place)| ArmRow {
        key: (*key).clone(),
        score: 1.0 / f32::from(place),
    });
    let found = ArmFinds {
        rows: scored.collect(),
        stopped_at_limit: false,
        spans: Some(rows.iter().map(|(_, span)| *span).collect()),
    };
    let output = postcard::to_allocvec(&found).expect("plain data");
    steps.next(WALK, move |_| {
        Ok(Answer {
            output,
            ..Answer::default()
        })
    });
}

/// A call of the Owner's at `place` that is done: its output, read as its form.
fn owner<T: Serialize, O: DeserializeOwned>(
    vault: &mut Vault,
    verb: Name,
    args: &T,
    place: Place,
) -> O {
    let answer = vault.call(None, verb.clone(), at(place, args), place);
    decode(&done(answer, &verb).0)
}

fn owned(fields: &[(&str, &str)]) -> BTreeMap<String, String> {
    let owned = |(field, value): &(&str, &str)| ((*field).into(), (*value).into());
    fields.iter().map(owned).collect()
}

/// A record with these fields, put by the Owner: its key.
fn turn(
    vault: &mut Vault,
    origin: &str,
    text: &str,
    fields: &[(&str, &str)],
    place: Place,
) -> RowKey {
    let new = PutRecordInput {
        kind: KIND_RECORD,
        text: text.into(),
        fields: owned(fields),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.into(),
        occurred: None,
    };
    owner(vault, PUT_RECORD, &new, place)
}

/// The kinds of a turn and of a message, in a pack with no body: the Owner puts their rows with the core's own verb.
fn talk() -> Declaration {
    let kind = |name| {
        let shape = Shape::Entity { document: None };
        let mut kind = KindDecl::new(Name::new(name), TABLE_ENTITY, shape);
        kind.indexed.words = true;
        kind
    };
    let mut talk = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
    talk.kinds = vec![kind(TURN), kind(MESSAGE)];
    talk
}

/// A vault with recall, the kinds of [`talk`] and the pack of links, whose read answers as an arm.
fn opened_with_talk() -> (Vault, Steps) {
    let steps = Steps::default();
    let (links, their_body) = linking();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(links.clone(), Steered::new(their_body, steps.clone()))
        .with_declaration(talk());
    let mut vault = Vault::open(build);
    for pack in [declaration(), links, talk()] {
        vault.install(&pack);
    }
    (vault, steps)
}

/// A message of the turn `of`, else a turn, put by the Owner: its key.
fn says(vault: &mut Vault, origin: &str, words: &str, of: Option<&RowKey>, place: Place) -> RowKey {
    let of = of.map(|turn| hex::encode(&turn.key));
    let new = PutEntityInput {
        kind: Name::new(if of.is_some() { MESSAGE } else { TURN }),
        origin: origin.into(),
        label: words.into(),
        fields: of.into_iter().map(|turn| ("turn".into(), turn)).collect(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    owner(vault, PUT_ENTITY, &new, place)
}

/// A turn at `place`; then at home two messages of it, the next turn, and a message of that. The first message is of the
/// millisecond of its turn and each row after it 10 ms later. The messages of the first turn say `heron` the most.
fn conversation(vault: &mut Vault, place: Place) -> [RowKey; 5] {
    // A call is made 10 ms after the clock is set.
    vault.machine.at(SAID - 10);
    let turn = says(vault, "t1", "what came by", None, place);
    vault.machine.at(SAID - 10);
    let first = says(vault, "m1", "heron heron heron", Some(&turn), home());
    let second = says(vault, "m2", "heron heron", Some(&turn), home());
    let words = "of all days a heron came by on this one too";
    let next = says(vault, "t2", words, None, home());
    let of_the_next = says(vault, "m3", "a heron by the weir", Some(&next), home());
    vault.machine.at(TODAY);
    [turn, first, second, next, of_the_next]
}

/// `question` asked at medium by a plan of one round: this leg, then this process.
fn by(question: &str, leg: Value, process: Value) -> AskArgs {
    let rounds = json!([{ "gather": [leg], "process": process }]);
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    AskArgs {
        effort: Some("medium".into()),
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..light(question)
    }
}

/// These operations, and the answer.
fn fixed(operations: Value) -> Value {
    json!({ "Fixed": { "operations": operations, "next": "Return" } })
}

fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|row| &row.key).collect()
}

fn texts(reply: &Reply) -> Vec<&str> {
    reply.rows.iter().map(|row| row.text.as_str()).collect()
}

fn ran(reply: &Reply) -> &PlanRan {
    let ran = reply.plan.as_ref();
    ran.expect("the reply names the plan it was asked by")
}

fn made(leg: &str, hits: u32) -> LegMade {
    let (round, leg) = (1, leg.into());
    LegMade { round, leg, hits }
}

/// The span of `part` in `text`, which holds it.
fn span_of(text: &str, part: &str) -> Span {
    let from = text.find(part).expect("the text holds it") as u32;
    let to = from + part.len() as u32;
    Span { from, to }
}

/// Beside a hundred long turns of the assistant, which hold all that is asked, stand thirty short ones of the user, which
/// hold a word of it; another place holds the thirty alone. Of the user's a ranked leg hands on the same twenty-five in
/// the same order as of that place. A leg that names no field answers as the ask does, with no turn of the user's.
#[test]
fn a_ranked_leg_by_a_field_answers_as_a_place_that_holds_only_those_turns() {
    let mut vault = opened();
    let mut put = |n: usize, speaker: &str, text: &str, places: &[Place]| {
        for place in places {
            vault.machine.at(TODAY - (130 - n as u64) * HOUR);
            let origin = format!("{n} at {place:?}");
            turn(&mut vault, &origin, text, &[("speaker", speaker)], *place);
        }
    };
    for n in 0..130 {
        // Of every thirteen turns the first three are the user's.
        if n % 13 >= 3 {
            let text = format!("The heron count at the weir stands at {n}. ").repeat(20);
            put(n, "assistant", &text, &[home()]);
        } else {
            // Each is of a length of its own, and the shorter are not the later.
            let more = 11 * (n / 13 * 3 + n % 13) % 30;
            let text = format!("I saw the heron{}.", " again".repeat(more));
            put(n, "user", &text, &[home(), elsewhere()]);
        }
    }
    vault.machine.at(TODAY);
    let ranked = |leg: Value| AskArgs {
        rows: Some(25),
        reader_tokens: Some(0),
        ..by("heron count at the weir", leg, fixed(json!([])))
    };
    let read = arms::RANKED;
    let of_the_user = json!({
        "read": read, "rows": 25, "inside": [home()], "fields": { "speaker": "user" }
    });
    let of_the_place = json!({ "read": read, "rows": 25, "inside": [elsewhere()] });
    let of_all = ranked(json!({ "read": read, "rows": 25 }));
    let own = AskArgs {
        plan: None,
        ..of_all.clone()
    };
    let asked = [ranked(of_the_user), ranked(of_the_place), of_all, own];
    let [of_the_user, of_the_place, of_all, own] = asked.map(|asked| ask(&mut vault, &asked));

    let is_the_users = |text: &&str| text.starts_with("I saw");
    let said = texts(&of_the_user);
    assert_eq!(said, texts(&of_the_place));
    assert!(said.iter().all(is_the_users), "{said:?}");
    assert_eq!(ran(&of_the_user).legs, [made(read.as_str(), 25)]);
    assert_eq!(served(&of_all), served(&own));
    assert_eq!(ran(&of_all).legs, [made(read.as_str(), 25)]);
    assert!(!texts(&of_all).iter().any(is_the_users), "{of_all:?}");
}

/// Of five turns, and of three people a walk reaches, one holds both fields asked for, and each arm of the pack has it
/// past the two rows it is asked for. By the fields it hands on that one alone; by a field no row has, nothing, which is
/// no error; and nothing again where that row is one it is asked from.
#[test]
fn every_arm_narrows_by_fields_before_it_cuts_and_never_answers_a_seed() {
    let mut vault = opened();
    let both = [("speaker", "user"), ("channel", "mail")];
    let [user, mail] = both;
    vault.machine.at(TODAY - 20 * DAY);
    let people = [
        ("p0", &[][..]),
        ("p1", &[user]),
        ("p2", &[mail]),
        ("p3", &both),
    ];
    let [first, near, other, far]: [RowKey; 4] = people.map(|(origin, fields)| {
        let new = PutEntityInput {
            kind: KIND_CONTACT,
            origin: origin.into(),
            label: format!("person {origin}"),
            fields: owned(fields),
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        owner(&mut vault, PUT_ENTITY, &new, home())
    });
    let id = |person: &RowKey| EntityId(Id::from_stored(&person.key).expect("its key is its id"));
    for (from, to, weight) in [
        (&first, &near, Some(10.0)),
        (&first, &other, Some(10.0)),
        (&near, &far, Some(1.0)),
    ] {
        let new = PutEdgeInput {
            from: id(from),
            to: id(to),
            relation: Name::new("tests.knows"),
            weight,
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        owner::<_, RowKey>(&mut vault, PUT_EDGE, &new, home());
    }
    let of_a_robot = [("speaker", "assistant"), mail];
    let turns = [
        ("t1", "heron heron heron", &[][..]),
        ("t2", "heron heron heron", &[user]),
        ("t3", "of all days a heron came by on this one too", &both),
        ("t4", "heron heron heron", &[mail]),
        ("t5", "heron heron heron", &of_a_robot),
    ];
    let mut days = 7;
    let turns = turns.map(|(origin, text, fields)| {
        days -= 1;
        vault.machine.at(TODAY - days * DAY);
        turn(&mut vault, origin, text, fields, home())
    });
    vault.machine.at(TODAY - DAY);
    // The first two turns are behind two notes each, the third behind one.
    let notes = [("n1", 0), ("n2", 0), ("n3", 1), ("n4", 1), ("n5", 2)];
    let notes = notes.map(|(origin, of)| derived(&mut vault, origin, "a note", &turns[of]));
    vault.machine.at(TODAY);

    let week = json!({ "from_ms": TODAY - 7 * DAY, "until_ms": TODAY - DAY, "clock": "Learned" });
    let holds_both = &turns[2];
    for (leg, held) in [
        (
            json!({ "read": "recall.arm.words", "question": "heron" }),
            holds_both,
        ),
        (
            json!({ "read": "recall.arm.time", "window": week }),
            holds_both,
        ),
        (
            json!({ "read": "recall.arm.time", "window": week, "with": { "take": "first" } }),
            holds_both,
        ),
        (
            json!({ "read": "recall.arm.walk", "seeds": [first], "with": { "links": "2" } }),
            &far,
        ),
        (
            json!({ "read": "recall.arm.sources", "seeds": notes }),
            holds_both,
        ),
        (
            json!({ "read": "recall.arm.ranked", "question": "heron" }),
            holds_both,
        ),
        // With nothing asked for: the rows nearest now.
        (
            json!({ "read": "recall.arm.ranked", "kinds": [KIND_RECORD] }),
            holds_both,
        ),
    ] {
        let mut asks = |fields: &[(&str, &str)], seed: Option<&RowKey>| {
            let mut leg = leg.clone();
            leg["rows"] = json!(2);
            leg["fields"] = json!(owned(fields));
            if let Some(seed) = seed {
                let mut seeds = leg["seeds"].as_array().cloned().unwrap_or_default();
                seeds.push(json!(seed));
                leg["seeds"] = json!(seeds);
            }
            let read = leg["read"].as_str().expect("a name").to_owned();
            let reply = ask(&mut vault, &by("", leg, fixed(json!([]))));
            let hits = reply.rows.len() as u32;
            assert_eq!(ran(&reply).legs, [made(&read, hits)]);
            assert!(ran(&reply).not_run.is_empty(), "{reply:?}");
            let keys = reply.rows.into_iter().map(|row| row.key);
            keys.collect::<Vec<RowKey>>()
        };
        let any = asks(&[], None);
        assert!(any.len() == 2 && !any.contains(held), "{leg}: {any:?}");
        assert_eq!(asks(&both, None), [held.clone()], "{leg}");
        let of_no_row = asks(&[user, ("mood", "calm")], None);
        assert!(of_no_row.is_empty(), "{leg}: {of_no_row:?}");
        let from_itself = asks(&both, Some(held));
        assert!(from_itself.is_empty(), "{leg}: {from_itself:?}");
    }
}

/// The read of another pack knows of no field: recall holds each row it reads again to them, and the leg's hits say what
/// was left.
#[test]
fn the_rows_another_pack_finds_are_held_to_the_fields_of_their_leg() {
    let (mut vault, steps) = opened_with_an_arm();
    let (user, assistant) = ([("speaker", "user")], [("speaker", "assistant")]);
    let turns = [
        ("t1", &user[..]),
        ("t2", &assistant),
        ("t3", &[]),
        ("t4", &user),
    ];
    let text = "a heron by the weir";
    let turns = turns.map(|(origin, said)| turn(&mut vault, origin, text, said, home()));
    hands_in(&steps, &turns.each_ref().map(|key| (key, None)));
    let leg = json!({ "read": WALK, "fields": owned(&user) });
    let reply = ask(&mut vault, &by("", leg, fixed(json!([]))));
    let [first, _, _, last] = &turns;
    assert_eq!(served(&reply), [first, last], "{reply:?}");
    assert_eq!(ran(&reply).legs, [made(WALK.as_str(), 2)]);
}

#[test]
fn recall_ask_renders_all_five_formats_and_preserves_critical_rows() {
    use core_pack_api::decls::setting::Value::Int;
    use pack_recall_ranking::keys::PASSAGE_TOKENS;

    let (mut vault, steps) = opened_with_an_arm();
    let ordinary = turn(
        &mut vault,
        "ordinary",
        "spare",
        &[("pinned", "false")],
        home(),
    );
    let words = "map, \"inlet\": #2\\bank\nnext\tline";
    let pinned = turn(&mut vault, "pin", words, &[("pinned", "true")], home());
    let high = turn(
        &mut vault,
        "note",
        "keep",
        &[("importance", "high")],
        home(),
    );
    let subject = person(&mut vault, "pilot");
    let warning = claim(&mut vault, subject, "critical.allergy", "nuts", "warning");
    let ranked = [&ordinary, &pinned, &high, &warning];
    let finds = ranked.map(|row| (row, None));
    let mut asked = by("", json!({ "read": WALK }), fixed(json!([])));
    asked.rows = Some(0);
    asked.reader_tokens = Some(0);
    hands_in(&steps, &finds);
    let all = ask(&mut vault, &asked);
    assert_eq!(served(&all), ranked);
    // Exactly the cost of the three marked rows. The ordinary row fits on its own and
    // outranks them all. In passage mode only it would be prepared in the first batch.
    let tokenizer = tiktoken_rs::o200k_base_singleton();
    let ranked_texts = texts(&all);
    let marked = &ranked_texts[1..];
    let costs = marked.iter().map(|s| tokenizer.count_ordinary(s) as u64);
    asked.reader_tokens = Some(costs.sum());
    let encoded = serde_json::to_string(words).expect("quoted words");
    for form in [
        "toon",
        "yaml",
        "openai-compat",
        "anthropic-messages",
        "gemini",
    ] {
        if form == "yaml" {
            vault.put_setting(PASSAGE_TOKENS, Int(0));
        }
        asked.form = Some(form.into());
        hands_in(&steps, &finds);
        let reply = ask(&mut vault, &asked);
        assert_eq!(served(&reply), [&pinned, &high, &warning], "{form}");
        assert_eq!(reply.cut.len(), 1);
        assert_eq!(reply.cut[0].key, ordinary);
        assert_eq!(reply.cut[0].why, CutWhy::ReaderBudget);
        let text = reply.text.expect("the requested form");
        assert!(!text.contains("spare"));
        match form {
            "toon" => {
                let mut lines = text.lines();
                assert_eq!(lines.next(), Some("rows[3]{id,kind,score,whole,text}:"));
                let first = lines.next().expect("first row");
                assert_eq!(first.splitn(5, ',').nth(4), Some(encoded.as_str()));
                assert_eq!(lines.count(), 2);
            }
            "yaml" => {
                let values = text
                    .lines()
                    .filter_map(|line| line.strip_prefix("    text: "));
                let decoded = values.map(|s| serde_json::from_str::<String>(s).expect("scalar"));
                assert_eq!(decoded.collect::<Vec<_>>(), marked);
            }
            _ => {
                let wire: Value = serde_json::from_str(&text).expect("message JSON");
                let content = match form {
                    "openai-compat" => &wire["messages"][0]["content"],
                    "anthropic-messages" => {
                        let block = &wire["messages"][0]["content"][0];
                        assert_eq!(block["type"], "text");
                        &block["text"]
                    }
                    _ => &wire["contents"][0]["parts"][0]["text"],
                };
                let message = content.as_str().expect("text content");
                assert!(marked.iter().all(|row| message.contains(*row)));
            }
        }
    }
}

/// Of a row longer than any passage exactly the part is served by which an arm found it, or in its place the one an order
/// says; and the reader's budget counts the tokens of the parts: one fewer than theirs has no room for the second.
#[test]
fn the_part_an_arm_found_and_the_part_an_order_says_are_served_and_counted() {
    let (mut vault, steps) = opened_with_an_arm();
    let (weir, gate) = ("a grey heron by the weir", "the orchard gate stood open");
    let field = " Water stood in the lower field.".repeat(60);
    let text = format!("{field} We saw {weir}, and {gate}.{field}");
    let [one, other] = ["r1", "r2"].map(|origin| record(&mut vault, origin, &text));
    let found = Some(span_of(&text, weir));
    let order = json!([
        { "row": 0, "score": 1 },
        { "row": 1, "score": 0.5, "span": span_of(&text, gate) }
    ]);
    let process = fixed(json!([{ "Order": { "rows": order } }]));
    let asked = by("", json!({ "read": WALK }), process);
    let mut asks = |reader_tokens: usize| {
        hands_in(&steps, &[(&one, found), (&other, found)]);
        let reader_tokens = Some(reader_tokens as u64);
        let asked = AskArgs {
            reader_tokens,
            ..asked.clone()
        };
        ask(&mut vault, &asked)
    };
    let tokens = |text: &str| tiktoken_rs::o200k_base_singleton().count_ordinary(text);
    let of_both = tokens(weir) + tokens(gate);

    let reply = asks(of_both);
    assert_eq!(texts(&reply), [weir, gate]);
    assert_eq!((reply.mark, &ran(&reply).not_run), (Mark::Full, &vec![]));
    let told = &reply.served_as.as_ref().expect("a part is told").texts;
    let is_a_part = |text: &ServedText| matches!(text, ServedText::Passage { .. });
    assert!(told.iter().all(is_a_part), "{told:?}");
    let reply = asks(of_both - 1);
    assert_eq!(texts(&reply), [weir]);
    let why = CutWhy::ReaderBudget;
    assert_eq!(reply.cut, [Cut { key: other, why }]);
}

/// A part may be longer than any passage, and one that finds no room does not end the list: with no number of rows said
/// those after it are served while a passage has room, however many stand before them.
#[test]
fn a_part_that_finds_no_room_does_not_end_a_list_that_fills_the_budget() {
    let (mut vault, steps) = opened_with_an_arm();
    let long = ["Water stood in the lower field."; 90].join(" ");
    let all_of_it = Some(span_of(&long, &long));
    let mut found = Vec::new();
    for n in 0..25 {
        let (text, span) = if n < 2 {
            (long.clone(), all_of_it)
        } else {
            (format!("a heron, number {n}"), None)
        };
        found.push((record(&mut vault, &format!("r{n}"), &text), span));
    }
    let by_the_arm: Vec<_> = found.iter().map(|(key, span)| (key, *span)).collect();
    hands_in(&steps, &by_the_arm);
    let tokens = tiktoken_rs::o200k_base_singleton().count_ordinary(&long) as u64;
    let asked = AskArgs {
        reader_tokens: Some(2 * tokens - 1),
        ..by("", json!({ "read": WALK }), fixed(json!([])))
    };
    let reply = ask(&mut vault, &asked);
    let mut fit = found.iter().map(|(key, _)| key).collect::<Vec<_>>();
    let key = fit.remove(1).clone();
    assert_eq!(served(&reply), fit, "{reply:?}");
    let why = CutWhy::ReaderBudget;
    assert_eq!(reply.cut, [Cut { key, why }]);
}

/// A span that cuts a character, is empty or reversed or passes the end is no part of a text. The row falls back to the
/// passage rule, as if nobody had said one, though an arm found it by a part that is one; and the reply names the leg or
/// the step that said it.
#[test]
fn a_row_with_a_span_that_is_no_part_of_its_text_is_served_by_the_passage_rule() {
    let (mut vault, steps) = opened_with_an_arm();
    let text = "水車小屋の裏で青鷺を見た。𠮷野の🦉も鳴いた。".repeat(20);
    let row = record(&mut vault, "r1", &text);
    let mut asks = |of_the_arm: Option<Span>, of_an_order: Option<Span>| {
        hands_in(&steps, &[(&row, of_the_arm)]);
        let order = json!([{ "row": 0, "score": 1, "span": of_an_order }]);
        let process = fixed(json!([{ "Order": { "rows": order } }]));
        let asked = AskArgs {
            reader_tokens: Some(60),
            ..by("", json!({ "read": WALK }), process)
        };
        ask(&mut vault, &asked)
    };
    let by_the_rule = asks(None, None);
    let [passage] = texts(&by_the_rule)[..] else {
        panic!("{by_the_rule:?}")
    };
    assert!(text.contains(passage) && passage.len() < text.len());

    let (mill, heron) = (span_of(&text, "車"), span_of(&text, "青鷺"));
    let (owl, end) = (span_of(&text, "🦉"), text.len() as u32);
    for (from, to) in [
        (mill.from, mill.to - 1),
        (mill.from + 1, heron.to),
        // The half of it that one UTF-16 unit is.
        (owl.from, owl.from + 2),
        (owl.from + 2, owl.to),
        (mill.from, mill.from),
        (heron.to, heron.from),
        (heron.from, end + 1),
        (end, end + 3),
    ] {
        let unfit = Some(Span { from, to });
        for (of_the_arm, of_an_order, step) in [
            (unfit, None, WALK.as_str()),
            (Some(heron), unfit, "process"),
        ] {
            let mut reply = asks(of_the_arm, of_an_order);
            let not_run = NotRun {
                round: 1,
                step: step.into(),
                word: words::SPAN_UNFIT,
            };
            let ran = reply.plan.as_mut().expect("the plan is named");
            assert_eq!(std::mem::take(&mut ran.not_run), [not_run], "{unfit:?}");
            assert_eq!(std::mem::take(&mut reply.mark), Mark::Degraded);
            assert_eq!(reply, by_the_rule, "{unfit:?}");
        }
    }
}

/// An arm hands in the key of a row the asker may not see, with a span that is a part of its text and with one that is
/// none: neither leaves a row, a word or a count in the reply. Whoever may see the row is served the part.
#[test]
fn a_span_over_a_row_the_asker_may_not_see_leaves_no_trace() {
    let (mut vault, steps) = opened_with_an_arm();
    let text = "a page of the neighbour's";
    let hidden = record_at(&mut vault, "r1", text, elsewhere());
    let own = record(&mut vault, "r2", "a heron by the weir");
    let who = vault.let_in("ida", Some(home()));
    vault.give(Holder::person(who.person), None, &[WALK], Reach::At(home()));
    let asked = by("", json!({ "read": WALK }), fixed(json!([])));
    let page = span_of(text, "page");
    for span in [page, Span { from: 3, to: 1_000 }] {
        hands_in(&steps, &[(&hidden, Some(span)), (&own, None)]);
        let reply = ask_by(&mut vault, Some(who.key), &asked);
        assert_eq!((served(&reply), reply.mark), (vec![&own], Mark::Full));
        assert_eq!(ran(&reply).legs, [made(WALK.as_str(), 1)]);
        assert!(ran(&reply).not_run.is_empty(), "{reply:?}");
        let bytes = postcard::to_allocvec(&reply).expect("plain data");
        assert!(!holds(&bytes, &hidden.key), "{reply:?}");
    }
    hands_in(&steps, &[(&hidden, Some(page))]);
    assert_eq!(texts(&ask(&mut vault, &asked)), ["page"]);
}

/// The first turn after one of two of a millisecond is the other, whichever is asked from: a leg never answers its seed,
/// and the turn after both waits. Claims that hold from one moment stand as the vault learned them, in either way the arm
/// by time answers, and not as their keys do.
#[test]
fn rows_of_one_moment_stand_as_the_vault_learned_them_and_the_seed_is_none_of_them() {
    let mut vault = opened();
    let moment = TODAY - DAY;
    let twins = ["t1", "t2"].map(|origin| {
        // A call is made 10 ms after the clock is set.
        vault.machine.at(moment - 10);
        record(&mut vault, origin, "a heron")
    });
    record(&mut vault, "t3", "a heron again");
    for (seed, after) in [(0, 1), (1, 0)] {
        let leg = json!({
            "read": arms::TIME, "rows": 1, "with": { "take": "first" }, "seeds": [twins[seed]],
            "window": { "from_ms": moment, "until_ms": null, "clock": "Learned" }
        });
        let reply = ask(&mut vault, &by("", leg, fixed(json!([]))));
        assert_eq!(served(&reply), [&twins[after]], "{reply:?}");
        assert_eq!(reply.rows[0].learned, Moment(moment));
    }

    let miller = person(&mut vault, "p1");
    let spring = TODAY - 200 * DAY;
    let since_spring = Window {
        from: Some(Moment(spring)),
        until: None,
    };
    // In one second: the nearest are scored by the second.
    vault.machine.at(TODAY);
    let learned = ["c1", "c2", "c3", "c4", "c5", "c6"].map(|origin| {
        let seen = format!("a heron, {origin}");
        claim_that_holds(&mut vault, miller, "seen.bird", &seen, origin, since_spring)
    });
    assert!(!learned.is_sorted(), "their keys are in another order");
    for with in [&[("take", "first")][..], &[]] {
        let asked = ArmAsked {
            window: Some(TimeWindow {
                from_ms: Some(spring - DAY),
                until_ms: Some(spring + DAY),
                clock: Clock::Occurred,
            }),
            with: owned(with),
            ..ArmAsked::default()
        };
        let found: ArmRows = owner(&mut vault, arms::TIME, &asked, home());
        let keys: Vec<RowKey> = found.rows.into_iter().map(|row| row.key).collect();
        assert_eq!(keys, learned, "{with:?}");
    }
}

/// The first row after a turn is the next turn. The messages of the turn itself would come back as it, and are passed over
/// before the cut to the one row asked: by a leg, and by the arm asked by itself, whose rows another ask may fold.
#[test]
fn the_first_row_after_a_turn_is_the_next_turn_and_no_message_of_the_first() {
    let (mut vault, _) = opened_with_talk();
    let [seed, _, _, next, _] = conversation(&mut vault, home());
    let window = TimeWindow {
        from_ms: Some(SAID),
        until_ms: None,
        clock: Clock::Learned,
    };
    for kinds in [vec![], vec![Name::new(TURN)]] {
        let leg = json!({
            "read": arms::TIME, "rows": 1, "with": { "take": "first" }, "seeds": [seed],
            "window": window
        });
        let asked = AskArgs {
            kinds: kinds.clone(),
            ..by("", leg, fixed(json!([])))
        };
        let reply = ask(&mut vault, &asked);
        assert_eq!(served(&reply), [&next], "{kinds:?}: {reply:?}");
        assert_eq!(ran(&reply).legs, [made(arms::TIME.as_str(), 1)]);

        let asked = ArmAsked {
            kinds,
            seeds: vec![seed.clone()],
            window: Some(window),
            rows: Some(1),
            with: owned(&[("take", "first")]),
            ..ArmAsked::default()
        };
        let found: ArmRows = owner(&mut vault, arms::TIME, &asked, home());
        let keys: Vec<&RowKey> = found.rows.iter().map(|row| &row.key).collect();
        assert_eq!(keys, [&next], "{asked:?}");
    }
}

/// Every arm finds a message of the turn it is asked from before the next turn, and hands on the next turn: the message
/// takes no place of the one row asked. A ranked leg that names messages alone finds each as itself, in one of the rows
/// it is asked for, and hands none of that turn's on.
#[test]
fn no_arm_answers_a_turn_it_is_asked_from_through_a_message_of_it() {
    let (mut vault, steps) = opened_with_talk();
    let [seed, first, second, next, _] = conversation(&mut vault, home());
    let id = |row: &RowKey| EntityId(Id::from_stored(&row.key).expect("its key is its id"));
    for (from, to) in [(&seed, &first), (&first, &next)] {
        let new = PutEdgeInput {
            from: id(from),
            to: id(to),
            relation: Name::new("tests.leads_to"),
            weight: None,
            level: level::PRIVATE,
            written_from: Vec::new(),
        };
        owner::<_, RowKey>(&mut vault, PUT_EDGE, &new, home());
    }
    let notes = [("n1", &first), ("n2", &first), ("n3", &next)];
    let [n1, n2, n3] = notes.map(|(origin, of)| derived(&mut vault, origin, "a note", of));
    let that_second = json!({ "from_ms": SAID, "until_ms": SAID + 1_000, "clock": "Learned" });
    for mut leg in [
        json!({ "read": arms::WORDS, "question": "heron" }),
        json!({ "read": arms::TIME, "window": that_second }),
        json!({ "read": arms::WALK, "with": { "links": "2" } }),
        json!({ "read": arms::SOURCES, "seeds": [seed, n1, n2, n3] }),
        json!({ "read": arms::RANKED, "question": "heron" }),
        json!({ "read": arms::RANKED, "question": "heron", "kinds": [MESSAGE], "rows": 3 }),
        json!({ "read": WALK }),
    ] {
        let said = leg.as_object_mut().expect("a leg is an object");
        said.entry("rows").or_insert(json!(1));
        said.entry("seeds").or_insert(json!([seed]));
        let read = leg["read"].as_str().expect("a name").to_owned();
        hands_in(&steps, &[(&first, None), (&second, None), (&next, None)]);
        let reply = ask(&mut vault, &by("", leg, fixed(json!([]))));
        assert_eq!(served(&reply), [&next], "{read}: {reply:?}");
        assert_eq!(ran(&reply).legs, [made(&read, 1)]);
    }
}

/// A message comes back as its turn by the kinds of the ask, whatever its leg names, and for a reader who is given that
/// turn. Where it comes back as itself, a leg asked from the turn answers it like any other row.
#[test]
fn a_message_that_comes_back_as_itself_is_answered_by_a_leg_asked_from_its_turn() {
    let (mut vault, _) = opened_with_talk();
    let [seed, first, _, next, _] = conversation(&mut vault, elsewhere());
    let ida = vault.let_in("ida", Some(home()));
    let messages = || vec![Name::new(MESSAGE)];
    for (who, of_the_ask, of_the_leg, answered) in [
        (None, vec![], vec![], &next),
        (None, vec![], messages(), &next),
        (None, messages(), vec![], &first),
        (Some(ida.key), vec![], vec![], &first),
    ] {
        let leg = json!({
            "read": arms::WORDS, "question": "heron", "rows": 1, "seeds": [seed],
            "kinds": of_the_leg
        });
        let asked = AskArgs {
            kinds: of_the_ask,
            ..by("", leg, fixed(json!([])))
        };
        let reply = ask_by(&mut vault, who, &asked);
        assert_eq!(served(&reply), [answered], "{asked:?}: {reply:?}");
    }
}

/// An arm names no more rows than it is asked for, and twenty messages of the turn it is asked from before the next turn.
/// It is asked on until it names that one: the others are no part of the most rows a leg takes from an arm, which is four
/// times those it wants.
#[test]
fn an_arm_is_asked_on_past_every_message_of_the_turn_it_is_asked_from() {
    /// Asked for `most` rows the arm names as many of these; then, as recall asks again, twice as many.
    fn names(steps: &Steps, rows: Vec<RowKey>, most: usize) {
        let again = steps.clone();
        steps.next(WALK, move |_| {
            let named = rows.iter().take(most).cloned();
            let found = ArmFinds {
                rows: named.map(|key| ArmRow { key, score: 1.0 }).collect(),
                stopped_at_limit: most < rows.len(),
                spans: None,
            };
            names(&again, rows, 2 * most);
            Ok(Answer {
                output: postcard::to_allocvec(&found).expect("plain data"),
                ..Answer::default()
            })
        });
    }
    let (mut vault, steps) = opened_with_talk();
    let seed = says(&mut vault, "t1", "what came by", None, home());
    let of_it = (0..20).map(|n| format!("m{n}"));
    let of_it = of_it.map(|origin| says(&mut vault, &origin, "a heron", Some(&seed), home()));
    let mut rows: Vec<RowKey> = of_it.collect();
    let next = says(&mut vault, "t2", "a heron again", None, home());
    rows.push(next.clone());
    names(&steps, rows, 1);
    let leg = json!({ "read": WALK, "rows": 1, "seeds": [seed] });
    let reply = ask(&mut vault, &by("", leg, fixed(json!([]))));
    assert_eq!(served(&reply), [&next], "{reply:?}");
    assert_eq!(ran(&reply).legs, [made(WALK.as_str(), 1)]);
}

/// A string of a program counts UTF-16 units and a span counts bytes. The lines PACK.md gives for it, word for word, make
/// the right one over a Japanese text and over one with characters outside the basic plane; and of each row the program is
/// told the part a leg found it by: it serves what stands before that part.
#[test]
fn a_program_makes_the_span_of_the_part_it_means_whatever_the_text() {
    let (mut vault, steps) = opened_with_an_arm();
    let seen = "a heron at noon, by the weir";
    let rows = [
        ("r1", "水車小屋の裏で「青鷺を見た」と粉屋が言った。"),
        ("r2", "𠮷野の🦉が「😀と🐦が来た」と鳴いた。"),
        ("r3", seen),
    ];
    let [japanese, outside, by_the_weir] =
        rows.map(|(origin, text)| record(&mut vault, origin, text));
    let found = Some(span_of(seen, "by the weir"));
    hands_in(
        &steps,
        &[(&japanese, None), (&outside, None), (&by_the_weir, found)],
    );
    let given = include_str!("../../PACK.md").split("```").nth(3);
    let given = given.and_then(|lines| lines.strip_prefix("js"));
    let code = r#"
        const { rows } = JSON.parse(input);
        const order = rows.map(({ n, text, legs }) => {
            const { span: found } = legs["links.walk"];
            const quoted = text.split(/[「」]/)[1];
            const span = found ? { from: 0, to: found.from } : spanOf(text, quoted);
            return { row: n, score: 1 / (1 + n), span };
        });
        finish(JSON.stringify({ operations: [{ Order: { rows: order } }], next: "Return" }));"#;
    let code = [given.expect("the lines of a span"), code].concat();
    let process = json!({ "Program": { "code": code } });
    let reply = ask(&mut vault, &by("", json!({ "read": WALK }), process));
    assert!(ran(&reply).not_run.is_empty(), "{reply:?}");
    let parts = ["青鷺を見た", "😀と🐦が来た", "a heron at noon, "];
    assert_eq!((&texts(&reply)[..], reply.mark), (&parts[..], Mark::Full));
}

/// Both forms in which a span is said tell what each of its two numbers counts: the ask, whose order says one, and the
/// answer of an arm.
#[test]
fn the_help_of_a_form_says_what_a_span_counts() {
    for help in [schema::<AskArgs>(), schema::<ArmFinds>()] {
        let unit = "bytes of the row's text in UTF-8";
        assert_eq!(help.to_string().matches(unit).count(), 2, "{help}");
    }
}
