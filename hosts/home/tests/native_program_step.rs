//! One reply of a resident whose line says `program`, run as the one step it is inside a turn that a clock delivered:
//! what the program calls, says, makes and hands back, what the journal and the receipts hold of it, and what the next
//! ask is told of one that stopped. No model is asked: each reply is written here.
#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../src/native/attempt.rs"]
mod attempt;
#[allow(dead_code)]
#[path = "../src/native/lead_files.rs"]
mod lead_files;
#[allow(dead_code)]
#[path = "../src/native/ports.rs"]
mod ports;
#[path = "../src/native/program.rs"]
mod program;
#[allow(dead_code)]
#[path = "../src/native/resident.rs"]
mod resident;
#[allow(dead_code)]
#[path = "../src/native/speech.rs"]
mod speech;

use core_gate::types::CallId;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::runner::IMPORT_NOT_NAMED;
use host_node::clock::native::{Delivery, NativeStep, Outcome, Permission};
use host_node::door::{OwnKey, STEP_PROFILE_VAR};
use host_node::hook::SESSION;
use pack_agent_definitions::forms::DialValue;
use pack_code_mode::call_journal::{CallAnswer, JournalEntry};
use pack_code_mode::forms::{CallsRead, CallsSlice};
use pack_code_mode::kinds::{CALL, RUN};
use pack_code_mode::verbs::CALLS_READ;
use pack_notes::kinds::NOTE;
use ports::{Hands, Journal, Seats};
use program::Ran;
use proofs_host::holds;
use proofs_host::kit::sha256;
use proofs_host::native::{House, delivered, in_a_house, plan_note};
use proofs_host::program::{Home, definition, read, text, wait_for, with};
use resident::{Act, Language, Line, Proved, Reference, Reply};
use serde_json::{Value, json};
use speech::Binding;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::thread;
use std::time::Instant;

/// The bound of one observation, as the native module has it for the modules under it.
const OBSERVED: usize = 4_096;

/// What the resident may do: what its proof reads, the programs it runs, and what those call.
const POWERS: [&str; 10] = [
    "memory.read",
    "agentdef.seat_of",
    "agentdef.get",
    "codemode.execute",
    "codemode.calls.read",
    "tasks.get",
    "notes.create",
    "notes.brief.view",
    "talk.read.room",
    "talk.turn.post",
];

/// What the resident asks at its door for one program: its own proof, the program, and its turn read again.
const ASKED: [&str; 9] = [
    "vault.read",
    "people.read_own",
    "agentdef.seat_of",
    "agentdef.get",
    "agentdef.made_from",
    "grant.show",
    "codemode.execute",
    "talk.read.turn",
    "talk.read.room",
];

/// What stands in a note that a program makes and reads.
const SENTINEL: &str = "marsh-heron-4417";

/// How the step of a program stands in the journal.
const PROGRAM: (&str, &str) = ("program", "codemode.execute");

/// P led by a resident whose wake is due: the house, its host under the step profile, and the profile of the clock that
/// wakes it.
fn woken(test: &str) -> Option<(House, PathBuf)> {
    let mut house = in_a_house(module_path!(), test, &[(STEP_PROFILE_VAR, "1")])?;
    for pack in ["codemode", "tasks"] {
        house.vault.install(pack);
    }
    let profile = house.led_by_a_resident(json!([]), &POWERS);
    house.limits(1, 20, 600);
    house.control("resumed");
    house.timer(1, &[]);
    Some((house, profile))
}

/// The first program a host runs waits until its guest is built, and a permission does not outlive a long wait: a turn
/// that runs programs is woken behind one of the Owner's. His run is given back, for a test that counts the resident's.
/// It has to finish: one that waits for a review builds no guest.
fn warmed(house: &House) -> Id {
    let first = json!({
        "code": "finish('ready')", "input": [], "imports": [], "source": "Vault", "framed": [],
        "language": "typescript",
    });
    let ran = house.vault.owner("codemode.execute", first);
    assert_eq!(ran["state"], "Finished", "{ran}");
    read(&ran["run"])
}

/// Who a clock says the resident is.
fn reference(known: &Value) -> Reference {
    Reference {
        vault: read(&known["vault"]),
        place: read(&known["place"]),
        person: read(&known["person"]),
        definition: read(&known["definition"]),
        version: read(&known["version"]),
        digest: ContentHash(hex::decode(text(&known["digest"])).unwrap()),
        max_powers: POWERS.map(Name::new).into(),
    }
}

/// A turn of the resident's as its host opens it, and what its asks run through.
struct Turn {
    seats: Seats,
    known: Reference,
    binding: Binding,
    journal: Journal,
    permission: Permission,
    line: Line,
    imports: Vec<Name>,
    /// What the harness hands the program of each ask, but for the ask's number.
    input: Value,
    asks: u32,
}

impl Turn {
    fn opened(house: &House, wake: &Delivery) -> Turn {
        let named = &wake.binding.resident;
        let known = reference(&json!(named));
        let seats = Seats {
            at: wake.binding.seats.clone(),
            key: OwnKey::open(&wake.binding.key).unwrap(),
            builder: known.person.0,
        };
        let proved = resident::prove(&seats.at, &seats.key, &known).unwrap();
        let words = format!(
            "turn started\n{SESSION}{}\nasked: {}",
            wake.session, wake.task
        );
        let p = &house.p;
        let turn = house.post(Some(&p.lead), p, "talk.turn.post", &words, "Incomplete");
        let about = NativeStep {
            vault: named.vault.clone(),
            resident: named.person.clone(),
            session: wake.session.clone(),
            turn: Some(turn.clone()),
            order: None,
            attempt: None,
            ordinal: 0,
            operation: String::new(),
            tool: None,
            input: [0; 32],
            policy: [0; 32],
            call: String::new(),
            after: None,
        };
        Turn {
            binding: Binding {
                writer: seats.builder,
                place: named.place,
                room: read(&p.room),
                session: wake.session.clone(),
                turn: read(&json!(turn)),
            },
            seats,
            known,
            journal: Journal::new(wake.steps.clone(), about),
            permission: wake.permission.clone(),
            line: proved.line,
            imports: program::imports(&proved.named, &[]),
            input: json!({"room": p.room, "turn": turn}),
            asks: 0,
        }
    }

    /// The next ask, answered with this reply.
    fn step(&mut self, reply: &str) -> Result<Ran, Refusal> {
        self.asks += 1;
        self.input["ask"] = json!(self.asks);
        let (seats, known) = (&self.seats, &self.known);
        let mut proved = || resident::prove(&seats.at, &seats.key, known).is_ok();
        let mut hands = Hands {
            seats,
            journal: &mut self.journal,
            permission: &self.permission,
            proved: &mut proved,
        };
        let imports = self.imports.clone();
        program::step(
            &mut hands,
            &self.binding,
            self.line,
            imports,
            &self.input,
            reply,
        )
    }

    /// The same, where the one thing it is told is of the program.
    fn told(&mut self, reply: &str) -> String {
        let mut ran = self.step(reply).unwrap();
        assert!(ran.open && ran.observed.len() == 1, "{ran:?}");
        let told = ran.observed.remove(0);
        assert!(told.len() <= OBSERVED, "{}: {told}", told.len());
        told
    }

    /// The verbs that the program of the `n`-th step called, by the receipts of the calls.
    fn called(&self, house: &House, n: u32) -> Vec<String> {
        let step = format!("native/{}/{n}", self.binding.session);
        let step = json!(CallId::of(&[step.as_bytes()]));
        let mut receipts = house.receipts();
        receipts.retain(|receipt| receipt["outer"] == step);
        let verbs = receipts.iter().map(|receipt| text(&receipt["verb"]).into());
        let mut verbs: Vec<String> = verbs.collect();
        verbs.sort();
        verbs
    }

    /// What was said in the turn after it was opened, and how the turn ends.
    fn said(&self, house: &House) -> (Vec<String>, Value) {
        let turns: Vec<Value> = read(&house.room(&house.p)["turns"]);
        let mut turns = turns.into_iter();
        let turn = turns.find(|turn| turn["turn"] == json!(self.binding.turn));
        let turn = turn.expect("the turn in the room");
        let messages: Vec<Value> = read(&turn["messages"]);
        let words = messages[1..].iter().map(|said| text(&said["text"]).into());
        (words.collect(), turn["end"].clone())
    }
}

/// What the resident asked at its door after the words that opened its turn, but for the looks that the clock takes at
/// its wake with the same key, each one line of several calls. The host is stopped first: its log is whole then.
fn asked(house: &mut House) -> Vec<String> {
    house.vault.stop();
    let mut calls = house.vault.calls();
    calls.retain(|call| call.alone && call.is_by(&house.p.lead.id));
    let mut verbs: Vec<String> = calls.into_iter().map(|call| call.verb).collect();
    let opened = verbs.iter().rposition(|verb| verb == "talk.turn.post");
    verbs.split_off(opened.expect("the opening words") + 1)
}

/// The one run of the resident's in this house, by the row that keeps it. `ready` is the Owner's before it.
fn run(house: &House, ready: Id) -> Id {
    let rows = wait_for("the rows", || house.vault.machine.rows_so_far());
    let runs = rows
        .iter()
        .filter(|(key, row)| row.kind == RUN && key.key != ready.to_stored());
    let runs: Vec<_> = runs.map(|(key, _)| Id::from_stored(&key.key)).collect();
    let [Some(run)] = runs[..] else {
        panic!("one run: {runs:?}")
    };
    run
}

/// A line of a program that keeps a note of this title.
fn keeps(title: &str) -> String {
    let note = plan_note(title, "a program of the resident's kept it", &["tides"]);
    format!("await notes.create({note});\n")
}

/// The titles of the notes that programs kept.
fn kept(house: &House) -> Vec<String> {
    let notes: Vec<Value> = read(&house.vault.owner("notes.list", json!({"tag": "tides"})));
    let titles = notes.iter().map(|note| text(&note["title"]).into());
    let mut titles: Vec<String> = titles.collect();
    titles.sort();
    titles
}

/// The steps in the clock's journal: the word and the tool of each, and whether it is ended.
fn steps(house: &House) -> Vec<(String, String, bool)> {
    let rows = house.events("native");
    let ended = |step: &Value| rows.iter().any(|row| row["observed"] == step["call"]);
    let steps = rows.iter().filter_map(|row| row.get("step"));
    steps
        .map(|step| {
            let [word, tool] = ["operation", "tool"].map(|name| text(&step[name]).to_string());
            (word, tool, ended(step))
        })
        .collect()
}

/// This many programs, one step each.
fn programs(n: usize) -> Vec<(String, String, bool)> {
    vec![(PROGRAM.0.into(), PROGRAM.1.into(), true); n]
}

/// The reply is run once: each of its calls has one receipt, its words are two messages of the open turn, and the
/// journal holds one step for all of it.
#[test]
fn a_reply_reads_speaks_and_writes_as_one_program() {
    let Some((mut house, profile)) = woken("a_reply_reads_speaks_and_writes_as_one_program") else {
        return;
    };
    let task = house
        .vault
        .task(&house.p.place, "Count the pools", None, json!({}));
    let note = plan_note("", "a program of the resident's kept it", &["tides"]);
    let reply = [
        "const { task } = JSON.parse(input);\n",
        "const { line } = await tasks.get({ task });\n",
        "await say('reading');\n",
        &format!("const {{ note }} = await notes.create({{ ...{note}, title: line }});\n"),
        "const seen = await notes.brief.view({ note });\n",
        "await say(`noted: ${seen.note.title}`);\n",
        "finish('two words and a note');",
    ]
    .concat();
    warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        turn.input["task"] = task;
        assert_eq!(
            turn.told(&reply),
            r#"the program finished (calls: 7) and answers: "two words and a note""#
        );
        let said = ["reading", "noted: Count the pools"].map(String::from);
        assert_eq!(turn.said(&house), (said.into(), json!("Incomplete")));
        // The host lists the verbs for each program it starts, which is a call as well.
        let called = "notes.brief.view notes.create pack.list_verbs talk.read.room talk.read.room \
            talk.turn.post talk.turn.post tasks.get";
        assert_eq!(turn.called(&house, 1).join(" "), called);
        (Outcome::Stopped, ())
    });
    assert_eq!(steps(&house), programs(1));
    assert_eq!(kept(&house), ["Count the pools"]);
    // Its calls are not read: what a finished program costs is what it cost before there was such a read.
    assert_eq!(asked(&mut house), ASKED);
}

/// A line of a program that posts into this room by the verb's name, which is there whether a Grant gives it or not.
fn posts(room: &Value) -> String {
    let post = json!({
        "placing": {"room": room, "addressed": []}, "parts": [{"text": "hello"}],
        "end": "Complete",
    });
    format!("await globalThis.__callVerb('talk.turn.post', {post});\n")
}

/// No call is made after the refused one, and the next ask is told the refusal and each call before it, which stands.
/// What a call answered is neither in that nor in the read behind it, and no digest of it is.
#[test]
fn an_uncaught_refusal_ends_the_program_and_names_the_calls_that_stand() {
    let test = "an_uncaught_refusal_ends_the_program_and_names_the_calls_that_stand";
    let Some((mut house, profile)) = woken(test) else {
        return;
    };
    let ready = warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        let (vault, p) = (&house.vault, &house.p);
        // From here on no Grant lets the resident post. The lesser one is given before the old one is taken back: the
        // clock looks once a second, and a lead that it finds with no Grant has its turn ended.
        let before = vault.owner("grant.show", Value::Null);
        let mut rest = POWERS.to_vec();
        rest.retain(|power| *power != "talk.turn.post");
        vault.give(p.lead.holder(), &rest);
        for given in before["grants"].as_array().unwrap() {
            if given[0]["holder"]["id"] == p.lead.id && given[1] == "Standing" {
                vault.take_back(text(&given[0]["id"]));
            }
        }

        let note = plan_note("Low tide", SENTINEL, &["tides"]);
        let reply = [
            format!("const {{ note }} = await notes.create({note});\n"),
            "const { text } = await notes.brief.view({ note });\n".into(),
            format!("if (!text.includes('{SENTINEL}')) throw new Error('not handed');\n"),
            posts(&p.room),
            keeps("High tide"),
            "await talk.read.room({ room: JSON.parse(input).room, rows: 1 });".into(),
        ];
        let told = turn.told(&reply.concat());
        let word = "grant.missing_power";
        let (stopped, calls) = told.split_once('\n').unwrap();
        assert!(stopped.contains(word), "{told}");
        let calls: Vec<&str> = calls.lines().skip(1).collect();
        let stands = [
            "call 0 notes.create: answered",
            "call 1 notes.brief.view: answered",
            "call 2 talk.turn.post: refused: grant.missing_power",
        ];
        assert_eq!(calls, stands, "{told}");
        let mut called = turn.called(&house, 1);
        called.retain(|verb| verb != "talk.turn.post");
        let made = ["notes.brief.view", "notes.create", "pack.list_verbs"];
        assert_eq!(called, made);
        assert_eq!(kept(&house), ["Low tide"]);

        // The whole of the read behind it, as the Owner is given it.
        let all = json!({"run": run(&house, ready), "from": 0, "count": 9});
        let read = vault.owner_act(&p.place, CALLS_READ.as_str(), all);
        let read = hex::decode_vec(text(&read["output_raw"])).unwrap();
        assert_eq!(proofs_host::decode::<CallsSlice>(&read).entries.len(), 3);
        let secret = SENTINEL.as_bytes();
        for never in [
            SENTINEL.into(),
            sha256(secret),
            hex::encode(&file_hash(secret)),
        ] {
            assert!(!told.contains(&never), "{told}");
            assert!(!holds(&read, never.as_bytes()), "{never}");
        }
        (Outcome::Stopped, ())
    });
    let one_read_more = [&ASKED[..], &["codemode.calls.read"]].concat();
    assert_eq!(asked(&mut house), one_read_more);
}

/// Of more calls and more words of a program's own than one observation holds, the newest calls are told, and how many
/// older ones there are. What the read behind that takes is told to whoever runs this test, and held to no bar.
#[test]
fn a_long_journal_is_told_by_its_newest_calls() {
    let Some((mut house, profile)) = woken("a_long_journal_is_told_by_its_newest_calls") else {
        return;
    };
    let made = program::NAMED + 27;
    let ready = warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        let reply = format!(
            "const {{ room }} = JSON.parse(input);\n\
             for (const rows of Array({made}).fill(1)) await talk.read.room({{ room, rows }});\n\
             throw new Error('tide '.repeat(2000));"
        );
        let told = turn.told(&reply);
        let (_, calls) = told.split_once('\n').unwrap();
        let lines: Vec<&str> = calls.lines().skip(1).collect();
        let older = lines[0].strip_prefix("... (").expect(&told);
        let older = older.strip_suffix(" older calls omitted)").expect(&told);
        let older: u64 = older.parse().unwrap();
        let newest = (older..made).map(|n| format!("call {n} talk.read.room: answered"));
        assert_eq!(lines[1..], newest.collect::<Vec<_>>(), "{told}");
        // The program's words leave them half, and one more line would not fit in it.
        let theirs = told.len() - told.find('\n').unwrap();
        assert!(
            theirs + "\n".len() + lines[1].len() > OBSERVED / 2,
            "{told}"
        );

        // The read that the step made, once more: by the resident, and by the Owner, whose calls alone are profiled.
        let newest = CallsRead {
            run: run(&house, ready),
            from: made - program::NAMED,
            count: program::NAMED,
        };
        let began = Instant::now();
        let read = turn.seats.read(turn.binding.place, &CALLS_READ, &newest);
        let took = began.elapsed();
        let read: CallsSlice = read.expect("the resident reads its calls");
        let (total, read) = (read.total, read.entries.len());
        println!("\ntold: {read} of a stopped run's {total} calls, read by the resident: {took:?}");
        let (vault, place) = (&house.vault, &house.p.place);
        vault.owner_at(place, CALLS_READ.as_str(), json!(newest));
        (Outcome::Stopped, ())
    });
    house.vault.stop();
    let log = std::fs::read_to_string(house.file("host.log")).unwrap();
    let profiled = format!("host.steps: {CALLS_READ} ");
    let profiled = log.lines().find(|line| line.starts_with(&profiled));
    let profiled = profiled.expect("the step profile's line");
    println!("\ntold: the same read by the Owner, in microseconds: {profiled}");
}

/// Each way a run keeps an answer is told in plain words, and never with the answer.
#[test]
fn a_settled_call_is_told_in_plain_words() {
    let word = || "a.word".to_string();
    let kept = CallAnswer::Kept {
        handle: "5e5e".into(),
        len: 9_000,
    };
    let told = [
        (CallAnswer::AnswerWithheld, "answered"),
        (CallAnswer::Inline(SENTINEL.into()), "answered"),
        (kept, "answered (kept: 5e5e, 9000 bytes)"),
        (CallAnswer::VerbRefused { word: word() }, "refused: a.word"),
        (CallAnswer::GateRefused { word: word() }, "refused: a.word"),
        (CallAnswer::Failed { word: word() }, "failed: a.word"),
        (CallAnswer::Held, "held"),
        (CallAnswer::Erased, "erased"),
        (
            CallAnswer::NotAtHand { word: word() },
            "done and not at hand: a.word",
        ),
    ];
    let (mut calls, mut lines) = (vec![], vec![]);
    for (number, (answer, words)) in (0..).zip(told) {
        calls.push(JournalEntry::record(number, "notes.create", 1, 2, answer).unwrap());
        lines.push(format!("call {number} notes.create: {words}"));
    }
    let listed = program::listed(&calls, OBSERVED);
    assert_eq!(listed.lines().skip(2).collect::<Vec<_>>(), lines);
}

/// A program that catches a refusal goes on, and says the Gate's word in its turn.
#[test]
fn a_caught_refusal_is_the_programs_to_tell() {
    let Some((house, profile)) = woken("a_caught_refusal_is_the_programs_to_tell") else {
        return;
    };
    let tells = "} catch (refused) {\nawait say(refused.word);\n}\n";
    let reply = [
        "try {\n",
        &posts(&house.q.room),
        tells,
        "try {\nawait globalThis.__callVerb('notes.list', {});\n",
        tells,
        "finish('told');",
    ]
    .concat();
    warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        // Handed to it, but no Grant of the resident's gives it.
        turn.imports.push(Name::new("notes.list"));
        let told = turn.told(&reply);
        assert!(told.ends_with(r#" and answers: "told""#), "{told}");
        let said = ["talk.not_in_room", "grant.missing_power"].map(String::from);
        assert_eq!(turn.said(&house), (said.into(), json!("Incomplete")));
        (Outcome::Stopped, ())
    });
}

/// The host is lost between the first note and the second: the first stands once, the others are never made, and the
/// step that has no end lets no other begin, in its own session or under a new clock.
#[test]
fn a_program_whose_host_was_lost_is_not_run_again() {
    let test = "a_program_whose_host_was_lost_is_not_run_again";
    let Some((mut house, profile)) = woken(test) else {
        return;
    };
    // Fuel for the loops between the notes, which take far longer than the test needs to see the first note.
    let fuel = json!({"Int": 1_000_000_000_000_u64});
    house.vault.set_machine("machine.code_guest.budget", fuel);
    let notes = ["Low tide", "High tide", "Slack water"].map(keeps);
    let reply = notes.join("for (let n = 0; n < 200000000; n++) {}\n");
    let begun = [(PROGRAM.0.to_string(), PROGRAM.1.to_string(), false)];

    let ready = warmed(&house);
    let turn = delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        let vault = &mut house.vault;
        let lost = thread::scope(|scope| {
            scope.spawn(|| {
                wait_for("the first note", || {
                    let rows = vault.machine.rows_so_far()?;
                    let mut notes = rows.iter().filter(|(_, row)| row.kind == NOTE);
                    notes
                        .any(|(_, row)| holds(&row.body, b"Low tide"))
                        .then_some(())
                });
                vault.lose();
            });
            turn.step(&reply)
        });
        assert_eq!(lost.unwrap_err().word.as_str(), "native.stopped");
        house.vault.open();
        assert_eq!(steps(&house), begun);
        assert!(turn.step(&reply).is_err());
        (Outcome::Unknown, turn)
    });

    house.timer(1, &[]);
    delivered(&profile, |wake| {
        let about = NativeStep {
            session: wake.session.clone(),
            ..turn.journal.about.clone()
        };
        // The number after the open step's, which only that step's end would let begin.
        let next = NativeStep {
            ordinal: 2,
            operation: "tool".into(),
            call: format!("native/{}/2", wake.session),
            ..about.clone()
        };
        assert!(!wake.steps.begin(&next));
        let mut again = Turn {
            journal: Journal::new(wake.steps.clone(), about),
            permission: wake.permission.clone(),
            asks: 0,
            ..turn
        };
        assert!(again.step(&reply).is_err());
        (Outcome::Stopped, ())
    });
    assert_eq!(steps(&house), begun);
    assert_eq!(kept(&house), ["Low tide"]);
    house.vault.stop();
    let rows = house.vault.machine.stored_rows();
    assert!(
        !rows
            .iter()
            .any(|(key, row)| [RUN, CALL].contains(&row.kind) && key.key != ready.to_stored())
    );
}

/// Nothing is run of a reply that holds no program, of one that is not the block its line asks for, and of any while
/// the Owner keeps outside code for a review.
#[test]
fn a_reply_that_is_no_program_starts_nothing() {
    let Some((mut house, profile)) = woken("a_reply_that_is_no_program_starts_nothing") else {
        return;
    };
    let ready = warmed(&house);
    let review = |on: bool| {
        let key = "codemode.outside_code.review";
        house.vault.set(key, json!({ "Bool": on }));
    };
    review(true);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        for blank in ["", " \n\t\n"] {
            let told = turn.told(blank);
            assert!(told.ends_with("nothing was run"), "{told}");
        }
        turn.line.reply = Reply::OneFencedBlock;
        let note = keeps("Low tide");
        let block = format!("```ts\n{note}```");
        for reply in [
            note.clone(),
            format!("Here it is:\n{block}"),
            format!("{block}\nThat is all."),
            format!("{block}\n{block}"),
            format!("```ts\n{note}"),
            format!("```ts now\n{note}```"),
            format!("```{note}```"),
            "```ts\n```".into(),
            "```ts\n \n```".into(),
        ] {
            let told = turn.told(&reply);
            let nothing = "the reply is not one fenced block: nothing was run";
            assert_eq!(told, nothing, "{reply}");
        }
        assert!(steps(&house).is_empty());

        turn.line.reply = Reply::Bare;
        let call = r#"{"op": "say", "text": "reading"}"#;
        for reply in ["I will read the task and keep a note.", call] {
            let told = turn.told(reply);
            assert!(told.contains("codemode.script_refused"), "{told}");
        }
        let told = turn.told(&note);
        assert!(told.contains("waits for a review"), "{told}");
        // A program that starts has its verbs listed.
        for step in 1..=3 {
            assert_eq!(turn.called(&house, step), [""; 0]);
        }

        // One block, in the other language, once nobody reviews it.
        review(false);
        turn.line = Line {
            reply: Reply::OneFencedBlock,
            language: Language::JavaScript,
            ..turn.line
        };
        let told = turn.told("```js\nfinish('one block');\n```\n");
        assert!(told.ends_with(r#" and answers: "one block""#), "{told}");
        (Outcome::Stopped, ())
    });
    assert_eq!(kept(&house), [""; 0]);
    house.vault.stop();
    let rows = house.vault.machine.stored_rows();
    let runs = rows
        .iter()
        .filter(|(key, row)| row.kind == RUN && key.key != ready.to_stored())
        .count();
    assert_eq!(runs, 2, "the one that waits and the one block");
}

/// Each ask is one step under the same words, also where its text is the last one's and whether it is handed one verb
/// or none. A verb that it was not handed ends the program at that call.
#[test]
fn each_ask_is_a_step_of_its_own_whatever_it_is_handed() {
    let test = "each_ask_is_a_step_of_its_own_whatever_it_is_handed";
    let Some((house, profile)) = woken(test) else {
        return;
    };
    warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        turn.imports = vec![Name::new("notes.create")];
        for _ in 0..2 {
            let told = turn.told(&keeps("Low tide"));
            assert_eq!(told, "the program finished (calls: 1) and answers nothing");
        }
        let any = json!({"task": house.p.room});
        let not_handed = format!("await globalThis.__callVerb('tasks.get', {any});\n");
        let reply = [keeps("High tide"), not_handed, keeps("Slack water")];
        let told = turn.told(&reply.concat());
        let stopped = format!("the program stopped (calls: 1): {IMPORT_NOT_NAMED}");
        assert!(told.starts_with(&stopped), "{told}");
        turn.imports.clear();
        let told = turn.told("finish('alone')");
        assert_eq!(
            told,
            r#"the program finished (calls: 0) and answers: "alone""#
        );
        (Outcome::Stopped, ())
    });
    assert_eq!(steps(&house), programs(4));
    assert_eq!(kept(&house), ["High tide", "Low tide", "Low tide"]);
}

/// A finish text that is one JSON object, or an array of objects alone, is what the caller is to do, each as it was
/// written; any other is shown and no more.
#[test]
fn a_program_hands_back_its_acts_or_an_answer() {
    let Some((house, profile)) = woken("a_program_hands_back_its_acts_or_an_answer") else {
        return;
    };
    warmed(&house);
    let (claim, plan) = (r#"{"op":"claim"}"#, r#"{ "op": "plan", "text": "[1]" }"#);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        for (said, acts) in [
            (claim.to_string(), vec![claim]),
            (format!(" [{plan}, {claim}]\n"), vec![plan, claim]),
            (format!("[{claim}, 7]"), vec![]),
            ("[]".into(), vec![]),
            ("claimed".into(), vec![]),
        ] {
            let ran = turn.step(&format!("finish({});", json!(said))).unwrap();
            assert_eq!(ran.acts, acts, "{ran:?}");
            assert!(
                ran.observed[0].contains(&json!(said).to_string()),
                "{ran:?}"
            );
        }
        (Outcome::Stopped, ())
    });
}

/// A program whose time is over, one that waits for the Owner's yes and one that ends its own turn each say so.
#[test]
fn a_program_that_ends_early_or_ends_its_turn_says_so() {
    let test = "a_program_that_ends_early_or_ends_its_turn_says_so";
    let Some((house, profile)) = woken(test) else {
        return;
    };
    warmed(&house);
    delivered(&profile, |wake| {
        let mut turn = Turn::opened(&house, &wake);
        let deadline = "codemode.run_deadline_ms";
        house.vault.set(deadline, json!({"Int": 1}));
        let told = turn.told("finish('late');");
        assert!(told.contains("ran out of its time"), "{told}");
        // Its first call is done, and then it runs with no bound on its fuel until its time is over.
        house.vault.set(deadline, json!({"Int": 4_000}));
        let budget = "machine.code_guest.budget";
        house.vault.set_machine(budget, json!({"Int": 0}));
        let late = turn.told(&(keeps("High tide") + "while (true) {}"));
        assert!(late.contains("ran out of its time (calls: 1)"), "{late}");
        assert!(late.ends_with("\ncall 0 notes.create: answered"), "{late}");
        house.vault.set(deadline, json!({"Int": 600_000}));

        house.vault.always_ask_about("notes.rows");
        let held = turn.told(&keeps("Low tide"));
        assert!(held.contains("waits for the Owner's yes"), "{held}");

        let ran = turn.step(
            "const { room, turn } = JSON.parse(input);\n\
             const { head } = await talk.read.room({ room, rows: 1 });\n\
             const placing = { room, head, continues: turn, addressed: [] };\n\
             const parts = [{ text: 'that is all' }];\n\
             await talk.turn.post({ placing, parts, end: 'Complete' });",
        );
        let ran = ran.unwrap();
        assert!(!ran.open, "{ran:?}");
        assert_eq!(ran.observed[1..], ["the program ended the turn itself"]);
        assert_eq!(
            turn.said(&house),
            (vec!["that is all".into()], json!("Complete"))
        );
        assert!(held.ends_with("\ncall 0 notes.create: held"), "{held}");
        (Outcome::Stopped, ())
    });
}

/// The line is three dials of two words each. A definition that turns one to anything else, or twice, is not proved and
/// the error names the dial; one that is proved shows its line and every verb it names, granted or not.
#[test]
fn a_line_is_three_dials_of_two_words_each() {
    let usual = Line {
        act: Act::Program,
        reply: Reply::Bare,
        language: Language::TypeScript,
    };
    let dial = |key: &'static str, value: Value| DialValue {
        key: Name::new(key),
        value: read(&value),
    };
    let word = |key, word: &str| dial(key, json!({ "Text": word }));
    assert_eq!(Line::of(&[]), Ok(usual));
    let steps = Line {
        act: Act::OneActionAStep,
        ..usual
    };
    let block = Line {
        reply: Reply::OneFencedBlock,
        ..usual
    };
    let javascript = Line {
        language: Language::JavaScript,
        ..usual
    };
    for (key, first, second, other) in [
        ("loop.act", "program", "one_action_a_step", steps),
        ("loop.act.reply", "bare", "one_fenced_block", block),
        ("loop.act.language", "typescript", "javascript", javascript),
    ] {
        assert_eq!(Line::of(&[word(key, first)]), Ok(usual));
        assert_eq!(Line::of(&[word(key, second)]), Ok(other));
        for wrong in [
            vec![word(key, "python")],
            vec![dial(key, json!({"Bool": true}))],
            vec![word(key, first), word(key, first)],
        ] {
            let why = Line::of(&wrong).unwrap_err();
            assert!(why.contains(&format!("the dial {key} ")), "{why}");
        }
    }

    let home = Home::with(&["notes", "agentdef"]);
    let names = [
        "memory.read",
        "agentdef.seat_of",
        "agentdef.get",
        "notes.find",
    ];
    let prove = |name: &str, dials: Value| -> Result<Proved, String> {
        let fields = with(&definition(&names, dials), json!({ "name": name }));
        let (seat, known) = home.resident(name, fields);
        home.give(seat.holder(), &names[..3]);
        resident::prove(&home.seats, &seat.key(), &reference(&known))
    };
    let turned = |key: &str, word: &str| json!([{"key": key, "value": {"Text": word}}]);
    let proved = prove("cedar", turned("loop.act.reply", "one_fenced_block")).unwrap();
    assert_eq!(proved.line, block);
    let granted = [names[0], names[1], names[2]];
    assert_eq!(proved.powers, BTreeSet::from(granted.map(Name::new)));
    assert_eq!(proved.named, BTreeSet::from(names.map(Name::new)));
    let why = prove("birch", turned("loop.act", "chat")).unwrap_err();
    assert!(why.contains("the dial loop.act "), "{why}");
}

/// The verbs of a definition go to its programs, but for what the harness does itself, the models and code mode.
#[test]
fn a_program_is_handed_what_its_definition_names() {
    let named = [
        "codemode.execute",
        "codemode.resume",
        "model.offers",
        "notes.create",
        "tasks.get",
        "tasks.take",
    ];
    let handed = program::imports(&named.map(Name::new).into(), &[Name::new("tasks.take")]);
    assert_eq!(handed, ["notes.create", "tasks.get"].map(Name::new));
}
