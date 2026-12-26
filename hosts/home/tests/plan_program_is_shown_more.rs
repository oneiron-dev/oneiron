//! A step of a plan names what more its program is shown (`Process::ProgramShownMore`): the vectors of the rows, how alike
//! they are and how they are linked, in vaults the program serves with an embedder of their own. Only an order reaches a
//! reply, so a program here says what it was shown in the scores it gives its rows ([`said`]).

use core_memory::index::{StoredVector as EncodedVector, VectorEncoding};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use pack_recall_ranking::forms::StoredVector;
use proofs_host::embedder;
use proofs_host::joined::Joined;
use proofs_host::models::id;
use proofs_host::program::{Home, read, wait_for, with, world};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard, PoisonError};

const PACKS: [&str; 3] = ["codemode", "recall", embedder::PACK];

/// The tests of this file go one after another, so that none works beside the one that measures.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A served vault with an embedder of its own, whose vectors hold `width` numbers.
fn embedding(width: usize, env: &[(&str, &str)]) -> Home {
    let mut home = Home::with_env(&PACKS, env);
    home.never_ask();
    home.embeds(width);
    home
}

fn record(words: &str) -> Value {
    json!({
        "kind": "memory.record", "text": words, "fields": {}, "source": "Observed", "level": 0,
        "written_from": [], "origin": id(words).to_hex().into_bytes(),
    })
}

/// A contact: its label is found by its words, and the vault keeps no vector of it.
fn contact(label: &str) -> Value {
    json!({
        "kind": "memory.contact", "label": label, "fields": {}, "level": 0, "written_from": [],
        "origin": id(label).to_hex().into_bytes(),
    })
}

/// The reply to an ask at medium by a plan of one round: eighty rows at the most from each of `legs`, then this step.
fn answered(home: &Home, ask: &Value, legs: &[&str], step: Value) -> Value {
    let leg = |leg: &&str| json!({"read": format!("recall.arm.{leg}"), "named": leg, "rows": 80});
    let gather: Vec<Value> = legs.iter().map(leg).collect();
    let plan = json!({"name": "mine", "rounds": [{"gather": gather, "process": step}]});
    let base = json!({
        "kinds": [], "seeds": [], "effort": "medium", "reader_tokens": 0,
        "plan": {"Written": plan},
    });
    let reply = home.owner("recall.ask", with(&base, ask.clone()));
    assert_eq!(reply["plan"]["not_run"], json!([]), "{reply}");
    reply
}

/// The step that names `more` for its program.
fn naming(more: Value) -> impl Fn(Value) -> Value {
    move |program| json!({"ProgramShownMore": {"more": more, "program": program}})
}

/// What an expression comes to in the program of an ask by the words, a text of ASCII letters, and the reply, whose rows
/// stand as the program was told them. The program reads its `input` as `told`. The text comes in the scores of its rows,
/// three letters in each, over as many asks as that takes.
fn said(
    home: &Home,
    ask: &Value,
    step: impl Fn(Value) -> Value,
    expression: &str,
) -> (String, Value) {
    let mut said = String::new();
    loop {
        let from = said.len();
        let code = format!(
            r#"const told = JSON.parse(input);
const text = {expression};
const letter = (at) => (at < text.length ? text.charCodeAt(at) : 0);
const rows = told.rows.map(({{ n }}) => {{
  const at = {from} + 3 * n;
  return {{ row: n, score: letter(at) + 256 * letter(at + 1) + 65536 * letter(at + 2) }};
}});
finish(JSON.stringify({{ operations: [{{ Order: {{ rows }} }}], next: "Return" }}));"#
        );
        let program = json!({"code": code, "values": {"most": "3"}});
        let reply = answered(home, ask, &["words"], step(program));
        let rows = reply["rows"].as_array().expect("rows");
        for row in rows {
            let score = row["score"].as_f64().expect("a score") as u32;
            let letters = score.to_le_bytes().map(char::from);
            said.extend(letters.iter().filter(|letter| **letter != '\0'));
        }
        if said.len() < from + 3 * rows.len() || rows.is_empty() {
            return (said, reply);
        }
    }
}

/// How alike two vectors are.
fn cosine(one: &[f32], other: &[f32]) -> f64 {
    let product = |one: &[f32], other: &[f32]| -> f64 {
        let parts = one.iter().zip(other);
        parts.map(|(a, b)| f64::from(*a) * f64::from(*b)).sum()
    };
    product(one, other) / (product(one, one) * product(other, other)).sqrt()
}

/// The words of the paragraphs, or of the questions, of the talk `unicode_v3` was tested by.
fn talk(of: &str) -> Vec<String> {
    let talk = include_str!("fixtures/unicode_v3_talk.json");
    let talk: Value = serde_json::from_str(talk).expect("the talk reads");
    read(&talk[of])
}

/// A program whose step names nothing is told what it was told before a step could name anything, to the byte: the whole
/// of each row or a part of it. So is one whose step says that it names nothing. A plan of the steps there were before is
/// kept as it was, and reads back.
#[test]
fn a_plan_that_names_nothing_keeps_its_input_and_its_bytes() {
    let _alone = alone();
    let home = embedding(4, &[]);
    let words = [
        "the heron stood at the weir",
        "a heron came back in the spring",
    ];
    for (text, more) in words.iter().zip([json!({"occurred": 1_000}), json!({})]) {
        let more = with(&more, json!({"fields": {"speaker": "user"}}));
        home.owner("memory.put_record", with(&record(text), more));
    }
    let found = home.owner("recall.arm.words", json!({"question": "heron"}));
    let whole = |program: Value| json!({ "Program": program });
    let in_part = |program: Value| json!({"ProgramShown": {"characters": 9, "program": program}});
    let steps: [(&dyn Fn(Value) -> Value, usize); 3] =
        [(&whole, 99), (&in_part, 9), (&naming(json!([])), 99)];
    for (step, characters) in steps {
        let ask = json!({"question": "heron"});
        let of_any_moment = r#"input.replace(/"now_ms":\d+/, '"now_ms":0')"#;
        let (told, reply) = said(&home, &ask, step, of_any_moment);
        let row = |n: usize| {
            let (row, found) = (&reply["rows"][n], &found["rows"][n]);
            assert_eq!(row["key"], found["key"]);
            let text = row["text"].as_str().expect("its words");
            let text: String = text.chars().take(characters).collect();
            let score = found["score"].as_f64().expect("a score") as f32;
            format!(
                concat!(
                    r#"{{"n":{n},"kind":"memory.record","place":{{"world":{world},"facet":"Whole","#,
                    r#""relationship":"Whole","project":"Whole"}},"text":"{text}","#,
                    r#""fields":{{"speaker":"user"}},"occurred":{occurred},"learned":{learned},"#,
                    r#""legs":{{"words":{{"rank":{n},"score":{score}}}}}}}"#
                ),
                n = n,
                world = home.place["world"],
                text = text,
                occurred = row["occurred"],
                learned = row["learned"],
                score = serde_json::to_string(&score).expect("a number"),
            )
        };
        let as_before = format!(
            concat!(
                r#"{{"question":"heron","round":1,"now_ms":0,"values":{{"most":"3"}},"#,
                r#""rows":[{},{}],"reader_tokens":0}}"#
            ),
            row(0),
            row(1)
        );
        assert_eq!(told, as_before);
    }

    let leg = concat!(
        r#"{"read":"recall.arm.words","named":"w","question":null,"kinds":[],"inside":[],"#,
        r#""seeds":[],"window":null,"rows":80,"weight":null,"with":{}}"#
    );
    let program = r#"{"code":"finish(input)","calls":[],"values":{"most":"3"}}"#;
    let kept = format!(
        concat!(
            r#"{{"name":"kept","rounds":[{{"gather":[{leg}],"process":{{"Program":{program}}}}},"#,
            r#"{{"gather":[],"process":{{"ProgramShown":{{"characters":9,"program":{program}}}}}}}]}}"#
        ),
        leg = leg,
        program = program,
    );
    let plan: Value = serde_json::from_str(&kept).expect("a plan");
    let saved = home.owner("recall.plan.save", json!({"id": null, "plan": plan}));
    let saved = &saved["saved"];
    assert_eq!(saved["hash"], json!(file_hash(kept.as_bytes())));
    let saved = json!({"Saved": {"plan": saved["plan"], "version": null}});
    let seen = home.owner("recall.plan.get", saved);
    assert_eq!(seen["plans"][0]["plan"], plan);
}

/// The matrix a program is shown holds the cosine of every two rows that have a vector, and of the question and each, as
/// the vectors of the reply give them; and it says which row has none.
#[test]
fn similarities_equal_the_cosines_of_the_stored_vectors() {
    #[derive(Deserialize)]
    struct Similarities {
        unit: f64,
        rows: Vec<usize>,
        question: Vec<f64>,
        pairs: Vec<Vec<f64>>,
        without_vector: Vec<usize>,
    }
    let _alone = alone();
    let home = embedding(12, &[]);
    let rows = [
        "the heron stood at the weir",
        "a heron came back in the spring",
        "the miller saw the heron",
        "heron and owl",
        "no heron today",
    ];
    for words in rows {
        home.owner("memory.put_record", record(words));
    }
    let contact = home.owner("memory.put_entity", contact("heron keeper"));
    let space = home.embedded(5);
    let question: Vec<f32> = (0..12).map(|n| 0.5 - n as f32 / 8.0).collect();
    let ask = json!({
        "question": "heron", "vector": question, "vector_space": space, "include_vectors": true,
    });
    let step = naming(json!([{"name": "similarities"}]));
    let (told, reply) = said(&home, &ask, step, "JSON.stringify(told.similarities)");
    let told: Similarities = serde_json::from_str(&told).expect("JSON");

    let kept: Vec<Option<StoredVector>> = read(&reply["vectors"]);
    let (with_one, without): (Vec<usize>, Vec<usize>) =
        (0..kept.len()).partition(|n| kept[*n].is_some());
    assert_eq!(reply["rows"][without[0]]["key"], contact);
    assert_eq!((told.rows, told.without_vector), (with_one, without));
    let kept: Vec<Vec<f32>> = kept.into_iter().flatten().map(|kept| kept.vector).collect();
    let unit = told.unit;
    let alike = |told: &[f64], one: &[f32], others: &[Vec<f32>]| {
        assert_eq!(told.len(), others.len());
        for (told, other) in told.iter().zip(others) {
            let (told, cosine) = (told * unit, cosine(one, other));
            assert!((told - cosine).abs() < 1e-4, "{told}, and it is {cosine}");
        }
    };
    alike(&told.question, &question, &kept);
    assert_eq!(told.pairs.len(), rows.len());
    for (n, told) in told.pairs.iter().enumerate() {
        alike(told, &kept[n], &kept[n + 1..]);
    }
}

/// The vector a program is shown of a row is the one the reply gives, in its space, and none where the vault keeps none.
/// The question's, where the ask hands none in, is what the vault's own embedder makes of its words: in the same space, and
/// matching the stored vector of the row with the same words under Memory's `f16` storage encoding.
#[test]
fn the_vector_shown_is_the_one_the_reply_gives() {
    #[derive(Deserialize)]
    struct Row {
        n: u32,
        vector: Option<Vec<f32>>,
        space: Option<Id>,
    }
    #[derive(Deserialize)]
    struct Vectors {
        question: StoredVector,
        rows: Vec<Row>,
    }
    let _alone = alone();
    let home = embedding(4, &[]);
    let question = "the heron at the weir";
    let same = home.owner("memory.put_record", record(question));
    home.owner("memory.put_record", record("a heron came back"));
    home.owner("memory.put_entity", contact("heron keeper"));
    home.embedded(2);
    let ask = json!({"question": question, "include_vectors": true});
    let step = naming(json!([{"name": "vectors"}]));
    // On a busy machine the embedder may take longer than an ask waits for the question's vector: then it is asked again.
    let (told, reply): (Vectors, Value) = wait_for("the question's vector", || {
        let (told, reply) = said(&home, &ask, &step, "JSON.stringify(told.vectors)");
        Some((serde_json::from_str(&told).ok()?, reply))
    });
    let kept: Vec<Option<StoredVector>> = read(&reply["vectors"]);
    let shown = told.rows.into_iter().zip(0..).map(|(row, n)| {
        assert_eq!(row.n, n);
        let shown = row.vector.zip(row.space);
        shown.map(|(vector, space)| StoredVector { vector, space })
    });
    assert_eq!(shown.collect::<Vec<_>>(), kept);
    let rows = reply["rows"].as_array().expect("rows");
    let of_the_same = rows.iter().zip(&kept).find(|(row, _)| row["key"] == same);
    let (_, of_the_same) = of_the_same.expect("the row with the question's words");
    let stored = of_the_same.as_ref().expect("the row's stored vector");
    assert_eq!(told.question.space, stored.space);
    assert_eq!(
        EncodedVector::encode(&told.question.vector, VectorEncoding::F16).decode(),
        stored.vector,
    );
}

/// An entry that says a number of rows is of the first so many of those the program is shown.
#[test]
fn an_entry_that_says_rows_is_of_the_first_so_many() {
    let _alone = alone();
    let home = embedding(4, &[]);
    for n in 0..5 {
        home.owner("memory.put_record", record(&format!("heron {n}")));
    }
    home.embedded(5);
    let more = json!([
        {"name": "links", "rows": 1}, {"name": "vectors", "rows": 2},
        {"name": "similarities", "rows": 3},
    ]);
    let numbers = "JSON.stringify([
      told.rows.length,
      told.links.map(({ n }) => n),
      told.vectors.rows.map(({ n }) => n),
      told.similarities.rows,
      told.similarities.pairs.map((row) => row.length),
    ])";
    let ask = json!({"question": "heron"});
    let (told, _) = said(&home, &ask, naming(more), numbers);
    assert_eq!(told, "[5,[0],[0,1],[0,1,2],[2,1,0]]");
}

/// Most alike to the question first, then each time the row that is least alike to those picked.
const GREEDY: &str = r#"const { rows, question, pairs } = JSON.parse(input).similarities;
const alike = (a, b) => (a < b ? pairs[a][b - a - 1] : pairs[b][a - b - 1]);
const picked = [];
const score = (row) => {
  if (picked.length === 0) return -question[row];
  return Math.max(...picked.map((other) => alike(row, other)));
};
let rest = rows.map((_, at) => at);
while (rest.length > 0) {
  const next = rest.reduce((best, row) => (score(row) < score(best) ? row : best));
  picked.push(next);
  rest = rest.filter((row) => row !== next);
}
const order = picked.map((at, place) => ({ row: rows[at], score: rows.length - place }));
finish(JSON.stringify({ operations: [{ Order: { rows: order } }], next: "Return" }));"#;

/// The same pick, reckoned from the vectors themselves: the places of `rows` in its order.
fn greedy(question: &[f32], rows: &[Vec<f32>]) -> Vec<usize> {
    let mut picked: Vec<usize> = Vec::new();
    let mut rest: Vec<usize> = (0..rows.len()).collect();
    while !rest.is_empty() {
        let score = |row: usize| {
            let to_picked = picked.iter().map(|at| cosine(&rows[row], &rows[*at]));
            let nearest = to_picked.max_by(f64::total_cmp);
            nearest.unwrap_or_else(|| -cosine(question, &rows[row]))
        };
        let best = (0..rest.len()).min_by(|a, b| score(rest[*a]).total_cmp(&score(rest[*b])));
        picked.push(rest.remove(best.expect("a row is left")));
    }
    picked
}

/// The rows of these words are served as the pick orders them.
fn a_greedy_pick_orders(paragraphs: &[String], question: &str) {
    let _alone = alone();
    let home = embedding(256, &[]);
    // A reply gives no vector of a question: the vault keeps the same one of a row with its words, in a world apart.
    let apart = world();
    home.owner_at(&apart, "memory.put_record", record(question));
    for words in paragraphs {
        home.owner("memory.put_record", record(words));
    }
    home.embedded(paragraphs.len() as u64 + 1);
    let step = naming(json!([{"name": "similarities"}]))(json!({"code": GREEDY}));
    let served = |inside: &Value, rows: usize| -> Vec<Vec<f32>> {
        let ask = json!({"question": question, "inside": [inside], "include_vectors": true});
        // An ask whose question got no vector in time finds nothing by it: it is asked again.
        let reply = wait_for("the rows by the question's vector", || {
            let reply = answered(&home, &ask, &["vector"], step.clone());
            let served = reply["rows"].as_array().map_or(0, Vec::len);
            (served == rows).then_some(reply)
        });
        let kept: Vec<StoredVector> = read(&reply["vectors"]);
        kept.into_iter().map(|kept| kept.vector).collect()
    };
    let question = served(&apart, 1).remove(0);
    let rows = served(&home.place, paragraphs.len());
    let as_served: Vec<usize> = (0..rows.len()).collect();
    assert_eq!(greedy(&question, &rows), as_served);
    let by_the_question = |a: &usize, b: &usize| {
        let [a, b] = [a, b].map(|row| cosine(&question, &rows[*row]));
        b.total_cmp(&a)
    };
    let mut without_the_matrix = as_served.clone();
    without_the_matrix.sort_by(by_the_question);
    assert_ne!(without_the_matrix, as_served);
}

#[test]
fn a_program_orders_by_a_greedy_pick_over_the_matrix() {
    a_greedy_pick_orders(&talk("english"), &talk("questions")[0]);
}

#[test]
fn a_greedy_pick_over_the_matrix_orders_japanese_rows() {
    a_greedy_pick_orders(&talk("japanese"), &talk("questions")[1]);
}

/// The id at the end of a key, in hex: an entity's own, a claim's behind its subject's.
fn id_of(key: &Value) -> String {
    let key: Vec<u8> = read(&key["key"]);
    hex::encode(&key[key.len() - 33..])
}

/// A person's claim about the entity at `subject`.
fn claim(subject: &Value, predicate: &str, says: &str) -> Value {
    json!({
        "kind": "memory.claim", "subject": id_of(subject), "predicate": predicate, "value": says,
        "holds": {"from": null, "until": null}, "source": "UserStated", "stake": "Ordinary",
        "level": 0, "written_from": [], "origin": id(says).to_hex().into_bytes(),
    })
}

/// A program is shown which claim supersedes which, what a row was written from and which claims are about one thing, each
/// by the numbers of the rows it is shown. A row the asker is not given stands nowhere in its input: a claim that was
/// replaced, and one of another place than those asked. Of a claim that was replaced and of its replacement the asker is
/// given both only where another machine, which had not heard of the replacement, stated the first once more.
#[test]
fn links_show_supersedes_written_from_and_subject_and_nothing_withheld() {
    let _alone = alone();
    let mut pair = Joined::with(&PACKS);
    pair.first.never_ask();
    pair.first.embeds(4);
    let mia = pair.member("mia");
    let (first, second) = (&pair.first, &pair.second);
    let is_there = |key: &Value| {
        wait_for("a row of the second machine at the first", || {
            let row = first.owner("memory.read_row", key.clone());
            (!row.is_null()).then_some(())
        });
    };
    let put = |row: Value| first.owner("memory.put_record", row);
    let state = |claim: Value| first.owner("memory.state_claim", claim);
    let from = |words: &str, source: &Value| {
        let from = json!({"written_from": [source]});
        with(&record(words), from)
    };

    let weir = second.by(&mia, "memory.put_entity", contact("the weir"));
    is_there(&weir);
    pair.cut();
    let old = claim(&weir, "garden.birds", "one heron by the weir");
    let a = second.by(&mia, "memory.state_claim", old.clone());
    let new = claim(&weir, "garden.birds", "two of them, a heron and its mate");
    let new = json!({"old": id_of(&a), "claim": new});
    let b = second.by(&mia, "memory.supersede_claim", new);
    assert_eq!(first.by(&mia, "memory.state_claim", old), a);
    pair.mend();
    is_there(&b);
    let c = put(from("the heron was counted from the bank", &a));
    let d = state(claim(
        &weir,
        "garden.fish",
        "the heron takes the small ones",
    ));

    let mill = first.owner("memory.put_entity", contact("the mill"));
    let was = "a heron on the roof";
    let gone = state(claim(&mill, "garden.birds", was));
    let e = put(from("the heron left a feather", &gone));
    let is = claim(&mill, "garden.birds", "no heron since the storm");
    let is = json!({"old": id_of(&gone), "claim": is});
    let f = first.owner("memory.supersede_claim", is);

    // What a program is told of the links of so many rows. Its input holds the word of each, and nothing of `hidden`.
    let linked = |ask: Value, rows: usize, hidden: &[&str]| {
        let step = naming(json!([{"name": "links"}]));
        let texts = json!([&["heron"][..], hidden].concat());
        let found = format!("{texts}.filter((text) => input.includes(text))");
        let both = format!("JSON.stringify([told.links, {found}])");
        let ([links, found], keys) = wait_for("all of the rows", || {
            let (told, reply) = said(first, &ask, &step, &both);
            let served = reply["rows"].as_array()?;
            let keys: Vec<Value> = served.iter().map(|row| row["key"].clone()).collect();
            let told: [Value; 2] = serde_json::from_str(&told).ok()?;
            (served.len() == rows).then_some((told, keys))
        });
        assert_eq!(found, json!(["heron"]));
        (links, keys)
    };

    let ask = json!({"question": "heron"});
    let (weir_id, mill_id, gone_id) = (id_of(&weir), id_of(&mill), id_of(&gone));
    let hidden = [was, &gone["key"].to_string(), &gone_id, &weir_id, &mill_id];
    let (links, keys) = linked(ask, 6, &hidden);
    let n = |key: &Value| keys.iter().position(|shown| shown == key);
    let subject = |key: &Value| links[n(key).expect("it is shown")]["subject"].as_u64();
    let (of_the_weir, of_the_mill) = (subject(&a), subject(&f));
    assert!(of_the_weir.is_some() && of_the_mill.is_some() && of_the_weir != of_the_mill);
    let link = |key: &Value, subject: Option<u64>, supersedes: Option<&Value>, from: Vec<_>| {
        json!({
            "n": n(key), "subject": subject, "supersedes": supersedes.map(n), "written_from": from,
        })
    };
    let mut facts = [
        link(&a, of_the_weir, None, vec![]),
        link(&b, of_the_weir, Some(&a), vec![]),
        link(&c, None, None, vec![n(&a)]),
        link(&d, of_the_weir, None, vec![]),
        link(&e, None, None, vec![]),
        link(&f, of_the_mill, None, vec![]),
    ];
    facts.sort_by_key(|link| link["n"].as_u64());
    assert_eq!(links, json!(facts));

    // Asked of a room, a program is told nothing of the rows outside it that those inside hang on.
    let room = with(&first.place, json!({"relationship": {"One": id("a room")}}));
    let words = "the heron stood in the reeds";
    let outside = put(record(words));
    let inside = from("the heron of the reeds is back", &outside);
    first.owner_at(&room, "memory.put_record", inside);
    let inside = claim(&weir, "garden.reeds", "the heron hides there");
    first.owner_at(&room, "memory.state_claim", inside);
    let ask = json!({"question": "heron", "inside": [room]});
    let hidden = [
        words,
        &outside["key"].to_string(),
        &id_of(&outside),
        &weir_id,
    ];
    let (links, _) = linked(ask, 2, &hidden);
    let nothing = |n| json!({"n": n, "subject": null, "supersedes": null, "written_from": []});
    assert_eq!(links, json!([nothing(0), nothing(1)]));
}

/// What the middle step that names `similarities` over eighty rows takes, and what the same step takes with nothing named.
/// The bar, in release at most 5 ms more, is not asserted here: one run on a busy machine answers it neither way, so the
/// row's done command judges it by the median of five. A step is what the host says of it (`host.guest`): its input made,
/// the vectors read and compared there too, and its program run. Both plans read by the words and by the vector, so the
/// embedder is asked for the question's vector before either step.
#[test]
fn similarities_named_stay_within_the_speed_bar() {
    const ROWS: usize = 80;
    const WARMUP: usize = 8;
    const ASKS: usize = 100;
    let _alone = alone();
    let mut home = embedding(1_024, &[("ONEIRON_STEP_PROFILE", "1")]);
    let paragraphs = talk("english");
    for n in 0..ROWS {
        let words = format!("Heron {n}. {}", paragraphs[n % paragraphs.len()]);
        home.owner("memory.put_record", record(&words));
    }
    home.embedded(ROWS as u64);
    // Its scores say how many pairs it was shown.
    let code = r#"const { rows, similarities } = JSON.parse(input);
const pairs = similarities ? similarities.pairs : [];
const score = pairs.reduce((sum, row) => sum + row.length, 0);
const order = rows.map(({ n }) => ({ row: n, score }));
finish(JSON.stringify({ operations: [{ Order: { rows: order } }], next: "Return" }));"#;
    let nothing = json!({"ProgramShown": {"characters": 1200, "program": {"code": code}}});
    let named = json!({"ProgramShownMore": {
        "characters": 1200, "more": [{"name": "similarities"}], "program": {"code": code}
    }});
    let steps = [(nothing, 0), (named, ROWS * (ROWS - 1) / 2)];
    // Each is asked first as often as the other.
    let order: Vec<usize> = (0..WARMUP + ASKS)
        .flat_map(|n| [n % 2, 1 - n % 2])
        .collect();
    let ask = json!({"question": "Where was the heron by the canal?"});
    for which in &order {
        let (step, pairs) = &steps[*which];
        let reply = answered(&home, &ask, &["words", "vector"], step.clone());
        let rows = reply["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), ROWS);
        assert_eq!(rows[0]["score"].as_f64(), Some(*pairs as f64));
    }
    home.stop();

    let log = std::fs::read_to_string(home.file("host.log")).expect("host.log");
    let steps = log.lines();
    let steps = steps.filter_map(|line| line.strip_prefix("host.guest: recall.ask runs=1 "));
    let took = |record: &str| -> f64 {
        let us = |phase: &str| {
            let mut phases = record.split(' ').filter_map(|told| told.split_once('='));
            let (_, us) = phases.find(|(name, _)| *name == phase).expect("its time");
            us.parse::<f64>().expect("microseconds")
        };
        (us("view_call") + us("pack_input")) / 1_000.0
    };
    let took: Vec<f64> = steps.map(took).collect();
    assert_eq!(took.len(), order.len(), "one step in each ask");
    let p50 = |which: usize| {
        let its = order.iter().zip(&took).skip(2 * WARMUP);
        let its = its.filter(|(asked, _)| **asked == which);
        let mut its: Vec<f64> = its.map(|(_, ms)| *ms).collect();
        its.sort_by(f64::total_cmp);
        its[its.len() / 2]
    };
    let (nothing, named) = (p50(0), p50(1));
    println!("nothing named      p50 {nothing:.2} ms");
    println!("similarities named p50 {named:.2} ms");
}
