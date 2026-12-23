//! A deadline ends the core's reads on their way, and not once they are through (row
//! an-acts-deadline-cuts-the-cores-reads). What a cut read gives is told on a clock that moves a millisecond with each
//! look at it, so a deadline meets every look of a read in turn, on a fast machine and on a slow one. That the answer
//! comes in time is measured at the door of the program itself, over ten thousand long turns.

use core_gate::core_body::part_a::memory::{
    PUT_RECORD, PutRecordInput, SEARCH, SearchHit, SearchQuery,
};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{ArmAsked, ArmRows, AskArgs, Mark, Reply, Why};
use pack_recall_ranking::{arms, body, declaration, verbs};
use proofs_host::program::{Home, shown};
use proofs_host::{Build, MillisecondALook, Vault, decode, done};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// More records than a read still looks at when its time is over.
const RECORDS: usize = 40;

fn place() -> Place {
    let world = Id::of(Purpose::new("home.act_deadline_test"), &[b"a world"]);
    Place::whole_world(world)
}

/// The output of an act of the Owner's whose frame carries this deadline, and whether its receipt says that it is of a
/// part. An act that is refused or held fails the test. The core's search acts at the place of the call: its frame names
/// none.
fn act<T: Serialize>(
    vault: &mut Vault,
    verb: Name,
    args: &T,
    deadline_ms: Option<u64>,
) -> (Vec<u8>, bool) {
    let frame = ActInput {
        place: (verb != SEARCH).then(place),
        args: postcard::to_allocvec(args).expect("plain data"),
        deadline_ms,
        ..ActInput::default()
    };
    let (output, receipt) = done(vault.call(None, verb.clone(), frame, place()), &verb);
    (output, receipt.partial)
}

/// Asks with a deadline of 1 ms, then of 2, and so on, up to the first that is not met. Every answer is of rows of the
/// whole one, and the one no deadline cut is the whole: what is given with no deadline.
fn cut_at_every_look(mut ask: impl FnMut(Option<u64>) -> (Vec<RowKey>, bool)) {
    let (whole, cut) = ask(None);
    assert_eq!((whole.len(), cut), (RECORDS, false), "with no deadline");
    let mut found = Vec::new();
    for ms in 1.. {
        let (rows, cut) = ask(Some(ms));
        if !cut {
            assert_eq!(rows, whole, "a deadline of {ms} ms is not met");
            break;
        }
        assert!(rows.iter().all(|row| whole.contains(row)), "{ms} ms");
        found.push(rows.len());
    }
    assert_eq!(found.first(), Some(&0), "1 ms ends before the first hit");
    let a_part = |rows: &usize| (1..RECORDS).contains(rows);
    assert!(
        found.iter().any(a_part),
        "a later one on the way: {found:?}"
    );
}

/// `memory.search` and an arm of the pack asked as a verb by the deadline of their own frame, and `recall.ask` by the
/// one it is asked with, which the pack hands on to the core's reads: none is ever refused for it. Of a deadline in the
/// frame and one in the question the sooner holds. A write is never cut: the records are put under a deadline of 1 ms.
#[test]
fn a_tight_deadline_ends_a_read_of_the_core_on_its_way_and_the_act_gives_what_it_found() {
    let build = Build::default().with_pack(declaration(), body());
    let mut vault = Vault::open(build.opening_with(|opening| {
        opening.ports.steady = Some(Arc::new(MillisecondALook::default()));
    }));
    vault.install(&declaration());
    for n in 0..RECORDS {
        let new = PutRecordInput {
            kind: KIND_RECORD,
            text: format!("a heron by the river {n}"),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: n.to_be_bytes().to_vec(),
            occurred: None,
        };
        let (_, partial) = act(&mut vault, PUT_RECORD, &new, Some(1));
        assert!(!partial, "a write is whole");
    }

    let words = "heron river";
    let query = SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: Vec::new(),
        limit: 0,
        inside: Vec::new(),
    };
    cut_at_every_look(|deadline_ms| {
        let (output, partial) = act(&mut vault, SEARCH, &query, deadline_ms);
        let hits: Vec<SearchHit> = decode(&output);
        (hits.into_iter().map(|hit| hit.key).collect(), partial)
    });

    let of_an_arm = ArmAsked {
        question: words.into(),
        ..ArmAsked::default()
    };
    cut_at_every_look(|deadline_ms| {
        let (output, partial) = act(&mut vault, arms::WORDS, &of_an_arm, deadline_ms);
        let found: ArmRows = decode(&output);
        assert!(found.stopped_at_limit || !partial, "there may be more");
        (found.rows.into_iter().map(|row| row.key).collect(), partial)
    });

    let asked = |deadline_ms| AskArgs {
        question: words.into(),
        kinds: vec![KIND_RECORD],
        effort: Some("light".into()),
        rows: Some(100),
        reader_tokens: Some(0),
        deadline_ms,
        ..AskArgs::default()
    };
    cut_at_every_look(|deadline_ms| {
        let (output, _) = act(&mut vault, verbs::ASK, &asked(deadline_ms), None);
        let reply: Reply = decode(&output);
        let named = deadline_ms.map(|deadline_ms| Why::Deadline { deadline_ms });
        let cut = named.is_some_and(|named| reply.why.contains(&named));
        assert_eq!(cut, reply.mark == Mark::Partial, "{:?}", reply.why);
        (reply.rows.into_iter().map(|row| row.key).collect(), cut)
    });

    let (output, partial) = act(&mut vault, verbs::ASK, &asked(Some(60_000)), Some(1));
    let reply: Reply = decode(&output);
    assert_eq!(reply.why, [Why::Deadline { deadline_ms: 1 }]);
    assert_eq!((reply.mark, partial), (Mark::Partial, true));
}

/// How many turns the served vault holds: the ten thousand the bar is set for, or, in a debug build, whose times say
/// nothing, a few.
const TURNS: usize = if cfg!(debug_assertions) { 300 } else { 10_000 };

/// How many of them one line of the door carries.
const A_LINE: usize = 100;

const DEADLINE_MS: u64 = 5;

/// Within so long an ask with that deadline is answered, at the 95th percentile, as its caller at the door sees it.
const WITHIN: Duration = Duration::from_millis(15);

/// Made-up talk by a fixed rule: each run writes the same turns and asks the same questions. As in any talk, a few of
/// its words are said all the time and most of them seldom.
struct Talk(u64);

const SYLLABLES: [&str; 16] = [
    "ka", "lo", "mi", "ren", "su", "ta", "ve", "no", "bri", "da", "fo", "gu", "hal", "ji", "po",
    "wen",
];

impl Talk {
    /// A number from 0 up to 1 (xorshift).
    fn number(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn word(&mut self) -> String {
        const VOCABULARY: f64 = 20_000.0;
        let mut rank = VOCABULARY.powf(self.number()) as usize;
        let mut word = String::new();
        while rank > 0 {
            word.push_str(SYLLABLES[rank % SYLLABLES.len()]);
            rank /= SYLLABLES.len();
        }
        word
    }

    fn words(&mut self, count: usize) -> String {
        let words: Vec<String> = (0..count).map(|_| self.word()).collect();
        words.join(" ")
    }
}

fn list(value: &Value) -> &Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
}

/// Over ten thousand turns of some 2,100 characters each, an ask with a deadline of 5 ms is answered within 15 ms at the
/// 95th percentile: `partial` and naming the deadline, or whole and with its caller by then, and never with an error.
/// With no deadline named the ask is what it was: the rows of one whose deadline is an hour off, and not `partial`.
#[test]
fn a_recall_with_a_deadline_of_5_ms_is_answered_in_time_over_ten_thousand_long_turns() {
    let home = Home::with(&["recall"]);
    let mut talk = Talk(0x2545_f491_4f6c_dd1d);
    for line in 0..TURNS / A_LINE {
        let put = |n: usize| {
            let origin = (line * A_LINE + n).to_be_bytes();
            json!({"verb": "memory.put_record", "place": home.place, "args": {
                "kind": "memory.record", "text": talk.words(350), "fields": {}, "source": "Observed",
                "level": 0, "written_from": [], "origin": origin}})
        };
        let calls: Vec<Value> = (0..A_LINE).map(put).collect();
        let answer = home.ask("calls", json!({ "calls": calls }));
        let answers = &answer["result"]["answers"];
        let done = |turn: &Value| turn["result"]["answer"] == "done";
        assert!(list(answers).iter().all(done), "{}", shown(&answer));
    }
    let questions: Vec<String> = (0..100).map(|_| talk.words(8)).collect();
    let ask = |question: &str, deadline_ms: Option<u64>| {
        let asked =
            json!({"question": question, "kinds": [], "seeds": [], "deadline_ms": deadline_ms});
        home.owner("recall.ask", asked)
    };

    for question in &questions[..10] {
        let (none, far) = (ask(question, None), ask(question, Some(3_600_000)));
        assert!(none["mark"] != "Partial" && !list(&none["rows"]).is_empty());
        let keys = |reply: &Value| -> Vec<Value> {
            let rows = list(&reply["rows"]).iter();
            rows.map(|row| row["key"].clone()).collect()
        };
        assert_eq!(keys(&none), keys(&far));
    }

    let named = json!({"Deadline": {"deadline_ms": DEADLINE_MS}});
    let round = || {
        let (mut partial, mut late) = (0, 0);
        let mut times: Vec<Duration> = Vec::new();
        for question in &questions {
            let started = Instant::now();
            let reply = ask(question, Some(DEADLINE_MS));
            let took = started.elapsed();
            let cut = reply["mark"] == "Partial";
            assert_eq!(
                cut,
                list(&reply["why"]).contains(&named),
                "{}",
                reply["why"]
            );
            partial += usize::from(cut);
            late += usize::from(!cut && took > Duration::from_millis(DEADLINE_MS));
            times.push(took);
        }
        times.sort();
        let p95 = times[times.len() * 95 / 100 - 1];
        println!(
            "{TURNS} turns, a deadline of {DEADLINE_MS} ms: p95 {p95:?}, {partial} partial, {late} whole and late"
        );
        p95 <= WITHIN && late == 0
    };
    // What else the machine does can only make a round longer: the best of three counts.
    let in_time = (0..3).any(|_| round() || cfg!(debug_assertions));
    assert!(in_time, "in no round of three was every ask in time");
}
