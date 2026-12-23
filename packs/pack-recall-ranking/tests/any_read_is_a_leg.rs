//! A leg of a plan is any read, and a step of one is a program, in a real vault through the base host and the Gate: Code
//! Mode with the host's own JavaScript guest, under this machine's default Settings, and `quotes`, a pack made here,
//! whose one arm finds a phrase to the letter. The calls are those of the suite beside this one
//! (`recall_ranking/set_up.rs`).

#[path = "recall_ranking/set_up.rs"]
#[allow(dead_code)]
mod set_up;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::Value as Set;
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Undo, VerbDecl,
    Version, ViewRead,
};
use core_secret::KeyHandle;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{
    ArmAsked, ArmRow, ArmRows, AskArgs, Clock, Cut, CutWhy, Mark, Part, PlanSaveArgs, PlanSaved,
    Reply, Signal, Step, StepArgs, TimeWindow, names,
};
use pack_recall_ranking::plan::{LegMade, NotRun, Plan, PlanRan, of_effort};
use pack_recall_ranking::{arms, body, declaration, keys, verbs, words};
use proofs_host::calling_pack::{self, Called, args_for, calling_any};
use proofs_host::openings::at;
use proofs_host::{Build, LetIn, Reach, Steered, Steps, Vault, decode, done, holds, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use set_up::*;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;

const QUOTES: Name = Name::new("quotes");
/// The arm of `quotes`: the rows whose text holds the phrase its leg says, signs and all.
const FIND: Name = Name::new("quotes.find");
/// A read of its that answers something else than the rows of an arm, and a verb that writes.
const TELL: Name = Name::new("quotes.tell");
const KEEP: Name = Name::new("quotes.keep");
const KEPT: Name = Name::new("quotes.kept");
/// The phrase, in which there is no word.
const SIGNS: &str = "<~>%";

const MISSING_POWER: Name = Name::new("grant.missing_power");
const READ_WROTE: Name = Name::new("gate.read_wrote");

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn quotes() -> Declaration {
    let mut d = Declaration::new(QUOTES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: KEPT,
        guarded: false,
    }];
    let (asked, rows) = (names::ARM_ASKED, names::ARM_ROWS);
    d.verbs = vec![
        VerbDecl::read(FIND, asked.clone(), rows.clone()),
        VerbDecl::read(TELL, asked.clone(), Name::new("quotes.form.told")),
        VerbDecl::write(KEEP, asked, rows, REVERSIBLE_WORK, Undo::Unstated, &[KEPT]),
    ];
    d
}

/// The keys `quotes` hands in beside those it finds, whoever asks.
type Planted = Arc<Mutex<Vec<RowKey>>>;

struct Quotes(Planted);

impl CompiledBody for Quotes {
    fn pin(&self) -> Pin {
        quotes().pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let asked: ArmAsked = decode(&decode::<ActInput>(input).args);
        let output = if *name == TELL {
            encode(&"three of them")
        } else {
            let phrase = asked.with.get("phrase").expect("its leg says one");
            let every = Filter::default();
            let every = core.memory().read_rows(view, &TABLE_RECORD, &every, 1_000);
            let found = every.into_iter().filter(|seen| {
                let record = seen.row.read::<RecordBody>();
                record.is_some_and(|record| record.text.contains(phrase))
            });
            let planted = self.0.lock().expect("the planted keys").clone();
            let keys = found.map(|seen| seen.key).chain(planted);
            encode(&ArmRows {
                rows: keys.map(|key| ArmRow { key, score: 1.0 }).collect(),
                stopped_at_limit: false,
            })
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A vault with recall, Code Mode and its JavaScript guest, `quotes`, and a pack that asks `recall.ask` for whoever calls
/// it: each installed by the core's verb.
fn opened_with_programs() -> (Vault, Planted) {
    opened_with_programs_behind(&Steps::default())
}

/// [`opened_with_programs`] where a step of the test's may answer a call in place of recall's body.
fn opened_with_programs_behind(steps: &Steps) -> (Vault, Planted) {
    let planted = Planted::default();
    let (caller, calls) = calling_any([verbs::ASK, powers::READ]);
    let packs = [
        declaration(),
        pack_code_mode::declaration(),
        quotes(),
        caller.clone(),
    ];
    let build = Build::default()
        .with_pack(declaration(), Steered::new(body(), steps.clone()))
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(quotes(), Quotes(planted.clone()))
        .with_pack(caller, calls)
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
    for pack in &packs {
        vault.install(pack);
    }
    vault.machine.at(TODAY);
    (vault, planted)
}

/// `question` asked at medium by the plan of these rounds.
fn by(question: &str, rounds: Value) -> AskArgs {
    asked_by(
        question,
        json!({ "Written": { "name": "mine", "rounds": rounds } }),
    )
}

fn asked_by(question: &str, plan: Value) -> AskArgs {
    AskArgs {
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..medium(question)
    }
}

/// The same question at the same effort by no plan the caller names.
fn medium(question: &str) -> AskArgs {
    AskArgs {
        effort: Some("medium".into()),
        ..light(question)
    }
}

/// The same question by the plan shipped under `name`.
fn by_shipped(name: &str, question: &str) -> AskArgs {
    asked_by(question, json!({ "Shipped": { "name": name } }))
}

/// What the effort's own plan answers: the reply of `medium` asked by its name, but for the word on the plan.
fn by_its_own_plan(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs) -> Reply {
    let plan = by_shipped("medium", "").plan;
    let args = AskArgs {
        plan,
        ..args.clone()
    };
    Reply {
        plan: None,
        ..ask_by(vault, who, &args)
    }
}

fn read_words() -> Value {
    json!({ "read": "recall.arm.words" })
}

/// A leg that reads `quotes` for the phrase, by `verb`.
fn quoting(verb: &Name) -> Value {
    json!({ "read": verb, "with": { "phrase": SIGNS } })
}

/// One round that makes these legs, does these operations and answers.
fn once(gather: Value, operations: Value) -> Value {
    json!([{ "gather": gather, "process": { "Fixed": { "operations": operations, "next": "Return" } } }])
}

/// One round over what the words find, whose process is this program.
fn thinks(code: &str) -> Value {
    json!([{ "gather": [read_words()], "process": { "Program": { "code": code } } }])
}

fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|row| &row.key).collect()
}

fn ran(reply: &Reply) -> &PlanRan {
    let ran = reply.plan.as_ref();
    ran.expect("the reply names the plan it was asked by")
}

fn made(round: u32, leg: &str, hits: u32) -> LegMade {
    let leg = leg.into();
    LegMade { round, leg, hits }
}

fn not_run(step: &str, word: Name) -> NotRun {
    NotRun {
        round: 1,
        step: step.into(),
        word,
    }
}

/// A read of somebody's at `home()` that is done: its output, read as its form.
fn read_by<T: Serialize, O: DeserializeOwned>(
    vault: &mut Vault,
    who: KeyHandle,
    verb: Name,
    args: &T,
) -> O {
    let answer = vault.call(Some(who), verb.clone(), at(home(), args), home());
    decode(&done(answer, &verb).0)
}

/// A member at `home()`, and the power to ask `quotes.find` there where `may_find`.
fn member(vault: &mut Vault, label: &str, may_find: bool) -> LetIn {
    let who = vault.let_in(label, Some(home()));
    if may_find {
        let holder = Holder::person(who.person);
        vault.give(holder, None, &[FIND], Reach::At(home()));
    }
    who
}

/// The row the words did not find is found by the read of another pack; who may not ask that read has the answer of the
/// other legs, and is told which leg was refused and why.
#[test]
fn a_read_of_another_pack_is_a_leg_for_whoever_may_ask_it() {
    let (mut vault, _) = opened_with_programs();
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let sign = record(
        &mut vault,
        "r2",
        &format!("the gate says {SIGNS}, and no more"),
    );
    record(&mut vault, "r3", "the barn says % and <~>");
    let may = member(&mut vault, "ida", true);
    let may_not = member(&mut vault, "olga", false);
    let legs = json!([read_words(), quoting(&FIND)]);
    let args = by("heron", once(legs, json!([{ "Blend": {} }])));

    let reply = ask_by(&mut vault, Some(may.key), &args);
    let both: BTreeSet<&RowKey> = served(&reply).into_iter().collect();
    assert_eq!(both, BTreeSet::from([&heron, &sign]), "{reply:?}");
    let legs = [made(1, "recall.arm.words", 1), made(1, "quotes.find", 1)];
    assert_eq!(ran(&reply).legs, legs);
    assert_eq!((reply.mark, &ran(&reply).not_run), (Mark::Full, &vec![]));
    let matched = Part {
        signal: Signal::Matched,
        value: 1.0,
    };
    assert!(reply.rows.iter().all(|row| row.parts.contains(&matched)));

    let without = ask_by(&mut vault, Some(may_not.key), &args);
    assert_eq!(served(&without), [&heron]);
    assert_eq!(ran(&without).legs, [made(1, "recall.arm.words", 1)]);
    let refused = [not_run("quotes.find", MISSING_POWER)];
    assert_eq!(ran(&without).not_run, refused);
}

/// Each key is read again as the asker: that of a row the asker may not see and that of no row leave no trace in the
/// reply, and a withdrawn claim is named in `cut`, as every read names one.
#[test]
fn a_key_an_arm_hands_in_gives_nobody_its_row() {
    let (mut vault, planted) = opened_with_programs();
    let sign = record(&mut vault, "r1", &format!("the gate says {SIGNS}"));
    let hidden = record_at(&mut vault, "r2", "a page of the neighbour's", elsewhere());
    let somebody = person(&mut vault, "p1");
    let withdrawn = claim(&mut vault, somebody, "facts.seen_by", "the miller", "c1");
    withdraw(&mut vault, &withdrawn);
    let of_nothing = RowKey::new(TABLE_RECORD, vec![7; 16]);
    let handed_in = [&hidden, &withdrawn, &of_nothing].map(RowKey::clone);
    planted.lock().expect("no body runs").extend(handed_in);
    let who = member(&mut vault, "ida", true);
    let args = by("", once(json!([quoting(&FIND)]), json!([])));

    let asked = ask_by(&mut vault, Some(who.key), &args);
    let search = StepArgs {
        handle: None,
        step: Step::Search(args.clone()),
    };
    let step = read_by(&mut vault, who.key, verbs::STEP, &search);
    for reply in [asked, step] {
        assert_eq!(served(&reply), [&sign], "{reply:?}");
        assert_eq!(ran(&reply).legs, [made(1, "quotes.find", 1)]);
        let cut = Cut {
            key: withdrawn.clone(),
            why: CutWhy::Withdrawn,
        };
        assert_eq!(reply.cut, [cut]);
        let bytes = encode(&reply);
        for key in [&hidden, &of_nothing] {
            assert!(!holds(&bytes, &key.key), "{key:?}: {reply:?}");
        }
    }
    let owner = ask(&mut vault, &args);
    assert!(served(&owner).contains(&&hidden), "who may see it is");
}

/// A read that answers something else than an arm does, and a verb that writes, are named with their word, and the other
/// legs answer.
#[test]
fn a_verb_that_is_no_arm_is_not_run() {
    let (mut vault, _) = opened_with_programs();
    let heron = record(&mut vault, "r1", "a heron by the weir");
    for (verb, word) in [(TELL, words::STEP_NOT_RUN), (KEEP, READ_WROTE)] {
        let legs = json!([quoting(&verb), read_words()]);
        let reply = ask(&mut vault, &by("heron", once(legs, json!([]))));
        assert_eq!((served(&reply), reply.mark), (vec![&heron], Mark::Degraded));
        assert_eq!(ran(&reply).not_run, [not_run(verb.as_str(), word)]);
    }
}

/// Each arm of the pack is a verb and a power of its own, which a member holds beside `recall.ask`; it answers the keys
/// and scores a leg of a plan is given.
#[test]
fn each_arm_of_the_pack_is_asked_by_itself() {
    let mut vault = opened();
    vault.machine.at(TODAY - 30 * DAY);
    let heron = record(&mut vault, "r1", "a heron by the weir");
    vault.machine.at(TODAY - 20 * DAY);
    let counted = "the heron was counted twice before noon by the crew of the mill";
    let note = derived(&mut vault, "r2", counted, &heron);
    vault.machine.at(TODAY - 10 * DAY);
    let barn = record(&mut vault, "r3", "the old barn");
    vault.machine.at(TODAY);
    let somebody = person(&mut vault, "p1");
    let seen = claim(&mut vault, somebody, "facts.seen_by", "the miller", "c1");
    let ida = vault.let_in("ida", Some(home()));
    let ranked = ask_by(&mut vault, Some(ida.key), &medium("heron"));

    let of_heron = ArmAsked {
        question: "heron".into(),
        ..ArmAsked::default()
    };
    let window = TimeWindow {
        from_ms: Some(TODAY - 40 * DAY),
        until_ms: Some(TODAY - DAY),
        clock: Clock::Learned,
    };
    let in_window = ArmAsked {
        window: Some(window),
        ..ArmAsked::default()
    };
    let first = ArmAsked {
        rows: Some(2),
        with: [("take".into(), "first".into())].into(),
        ..in_window.clone()
    };
    let from = |seed: &RowKey| ArmAsked {
        seeds: vec![seed.clone()],
        ..ArmAsked::default()
    };
    let miller = RowKey::by_id(TABLE_ENTITY, somebody);
    let served = ranked.rows.iter().map(|row| row.key.clone()).collect();
    for (arm, asked, found, stopped) in [
        (
            arms::WORDS,
            of_heron.clone(),
            vec![heron.clone(), note.clone()],
            false,
        ),
        // No embedder is bound here, and nobody handed in a vector.
        (arms::VECTOR, of_heron.clone(), vec![], false),
        (
            arms::TIME,
            in_window,
            vec![barn, note.clone(), heron.clone()],
            false,
        ),
        (arms::TIME, first, vec![heron.clone(), note.clone()], true),
        (arms::WALK, from(&seen), vec![miller], false),
        (arms::SOURCES, from(&note), vec![heron], false),
        (arms::RANKED, of_heron, served, false),
    ] {
        let rows: ArmRows = read_by(&mut vault, ida.key, arm.clone(), &asked);
        let keys: Vec<RowKey> = rows.rows.into_iter().map(|row| row.key).collect();
        assert_eq!((keys, rows.stopped_at_limit), (found, stopped), "{arm}");
    }

    let olga = vault.let_in("olga", None);
    let holder = Holder::person(olga.person);
    vault.give(holder, None, &[verbs::ASK], Reach::At(home()));
    for arm in arms::ALL {
        let nothing = at(home(), &ArmAsked::default());
        let answer = vault.call(Some(olga.key), arm.clone(), nothing, home());
        assert_eq!(refused(answer).word, MISSING_POWER, "{arm}");
    }
}

/// The turn of a talk with this number, a record that says who spoke, put by the Owner at `place`.
fn turn(vault: &mut Vault, number: usize, speaker: &str, text: &str, place: Place) {
    let new = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: [("speaker".into(), speaker.into())].into(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: encode(&(number, place)),
        occurred: None,
    };
    let answer = vault.call(None, PUT_RECORD, at(place, &new), place);
    done(answer, &PUT_RECORD);
}

/// A controller of a company of the house, kept as data, over a talk of five days a month ago: its first program says
/// which searches to make in which places, its second fuses them. That a question asks for an order it knows by the
/// words of its own values; of this one's they are `progress`.
#[test]
fn a_controller_written_as_a_plan_with_two_programs_answers_over_a_talk_of_five_days() {
    let (mut vault, _) = opened_with_programs();
    let place = |name: String| {
        let purpose = Purpose::new("recall.a_talk");
        Place::whole_world(Id::of(purpose, &[name.as_bytes()]))
    };
    let (user, whole) = (place("user".into()), place("whole".into()));
    let session = |day: usize| place(format!("day {day}"));
    let talk = [
        (
            "Start the heron count at the weir.",
            "The heron count stands at four.",
        ),
        (
            "The mill needs a repair: its wheel is loose.",
            "The repair of the mill wheel is noted.",
        ),
        (
            "Two more for the heron count.",
            "The heron count stands at six.",
        ),
        (
            "The repair of the mill begins on Monday.",
            "The mill is closed until its repair is done.",
        ),
        (
            "What progress did the heron count make?",
            "The heron count went from four to six.",
        ),
    ];
    let first_day = TODAY - 30 * DAY;
    for (day, (said, answered)) in talk.into_iter().enumerate() {
        vault.machine.at(first_day + day as u64 * DAY);
        for there in [user, whole, session(day)] {
            turn(&mut vault, 2 * day, "user", said, there);
        }
        for there in [whole, session(day)] {
            turn(&mut vault, 2 * day + 1, "assistant", answered, there);
        }
    }
    vault.machine.at(TODAY);

    let mut plan: Value =
        serde_json::from_str(include_str!("kept/core_v2.plan.json")).expect("the plan reads");
    let sessions: Vec<Place> = (0..talk.len()).map(session).collect();
    for round in plan["rounds"].as_array_mut().expect("two rounds") {
        let values = &mut round["process"]["Program"]["values"];
        values["user_place"] = json!(json!(user).to_string());
        values["whole_place"] = json!(json!(whole).to_string());
        values["session_places"] = json!(json!(sessions).to_string());
    }
    let question =
        "In which order did I bring up the progress of the heron count and the repair of the mill?";
    let reply = ask(&mut vault, &asked_by(question, json!({ "Written": plan })));

    assert!(ran(&reply).not_run.is_empty(), "{reply:?}");
    assert_eq!(reply.mark, Mark::Full, "{:?}", reply.why);
    let times: Vec<u64> = reply.rows.iter().map(|row| row.learned.0).collect();
    assert!(times.is_sorted(), "{times:?}");
    let days: BTreeSet<u64> = times.iter().map(|at| (at - first_day) / DAY).collect();
    assert_eq!(days, (0..5).collect(), "{reply:?}");
    let texts: BTreeSet<&str> = reply.rows.iter().map(|row| row.text.as_str()).collect();
    assert_eq!(texts.len(), reply.rows.len(), "a turn is served once");
}

/// A program runs as everybody on the way of its ask. Until the Owner gives Code Mode's read to the pack that asks, the
/// effort's own plan answers and the reply says which word stood in the way; from then on the program decides.
#[test]
fn a_pack_that_asks_runs_a_program_once_it_holds_code_modes_read() {
    let (mut vault, _) = opened_with_programs();
    for (origin, text) in [("r1", "a heron"), ("r2", "a heron on the mill")] {
        record(&mut vault, origin, text);
    }
    let one = r#"finish(JSON.stringify({
        operations: [{ Order: { rows: [{ row: 0, score: 1 }] } }], next: "Return",
    }));"#;
    let frame = at(home(), &by("heron", thinks(one)));
    let frame = ActInput {
        args: args_for(&verbs::ASK, &frame),
        ..ActInput::default()
    };
    let asks = |vault: &mut Vault| -> Reply {
        let answer = vault.call(None, calling_pack::CALL, frame.clone(), home());
        let called: Called = decode(&done(answer, &calling_pack::CALL).0);
        decode(&called.done.expect("the ask is answered"))
    };

    let before = asks(&mut vault);
    assert_eq!((before.rows.len(), before.mark), (2, Mark::Degraded));
    let refused = [not_run("process", MISSING_POWER)];
    assert_eq!(ran(&before).not_run, refused);

    let holder = pack_holder(&calling_pack::PACK);
    let view = pack_code_mode::verbs::VIEW;
    vault.give(holder, None, &[view], Reach::Vault);
    let after = asks(&mut vault);
    assert_eq!((after.rows.len(), after.mark), (1, Mark::Full));
    assert_eq!(
        (&*ran(&after).name, &ran(&after).not_run),
        ("mine", &vec![])
    );
}

/// Over sixty rows of 16,000 bytes a program that reads every text letter by letter runs out of the fuel this machine
/// gives a step by default. Shown 800 characters of each it decides, and whoever asked is served the rows whole.
#[test]
fn a_program_is_shown_as_much_of_a_row_as_its_plan_says_and_the_asker_all_of_it() {
    const ROWS: u32 = 60;
    let (mut vault, _) = opened_with_programs();
    let page = "The heron stood by the weir, and the crew of the mill counted it before noon. ";
    let page = &page.repeat(210)[..16_000];
    for n in 0..ROWS {
        record(&mut vault, &format!("r{n}"), page);
    }
    done(vault.set(None, keys::PASSAGE_TOKENS, Set::Int(0)), &SET);
    let code = r#"
        const { rows } = JSON.parse(input);
        const sum = (text) => {
            let sum = 1;
            for (const _ of [0, 1]) {
                for (const letter of text) sum = (sum * 31 + letter.charCodeAt(0)) % 65521;
            }
            return sum;
        };
        const order = rows.map((row) => ({ row: row.n, score: 1 + sum(row.text) }));
        const more = rows.some((row) => row.text.length > 800);
        if (more) throw new Error("shown more than the plan says");
        finish(JSON.stringify({ operations: [{ Order: { rows: order } }], next: "Return" }));"#;
    let mut asks = |characters: Option<u32>| {
        let legs = json!([{ "read": "recall.arm.words", "rows": ROWS }]);
        let program = json!({ "code": code });
        let program = match characters {
            Some(most) => json!({ "ProgramShown": { "characters": most, "program": program } }),
            None => json!({ "Program": program }),
        };
        let args = AskArgs {
            rows: Some(ROWS),
            reader_tokens: Some(0),
            ..by("heron", json!([{ "gather": legs, "process": program }]))
        };
        let reply = ask(&mut vault, &args);
        let whole = reply.rows.iter().filter(|row| row.text == page).count();
        assert_eq!(whole, ROWS as usize, "each whole, whatever a program saw");
        (reply.mark, ran(&reply).not_run.clone())
    };
    assert_eq!(asks(Some(800)), (Mark::Full, vec![]));
    let out_of_fuel = not_run("process", Name::new("machine.code_guest.budget"));
    assert_eq!(asks(None), (Mark::Degraded, vec![out_of_fuel]));
}

/// A program is told the reader's budget its caller said, and none where the caller said none: here it gives the row what it
/// was told for a score.
#[test]
fn a_program_is_told_the_readers_budget_its_caller_said() {
    let (mut vault, _) = opened_with_programs();
    record(&mut vault, "r1", "a heron by the weir");
    let code = r#"
        const asked = JSON.parse(input);
        const rows = [{ row: 0, score: "reader_tokens" in asked ? asked.reader_tokens : -1 }];
        finish(JSON.stringify({ operations: [{ Order: { rows } }], next: "Return" }));"#;
    for (said, told) in [(None, -1.0), (Some(0), 0.0), (Some(8_192), 8_192.0)] {
        let args = AskArgs {
            reader_tokens: said,
            ..by("heron", thinks(code))
        };
        let reply = ask(&mut vault, &args);
        assert_eq!(reply.rows[0].score, told, "{said:?}: {reply:?}");
    }
}

/// The plan shipped for a string to the letter.
fn exactly(question: &str) -> AskArgs {
    by_shipped("exact", question)
}

/// Fifty rows hold the words of a path in other orders between the same signs, and one, the oldest, the path itself: that
/// one is first. Where no row holds what is quoted, the effort's own plan answers as ever, and the reply says that there
/// was no exact hit.
#[test]
fn a_quoted_path_brings_the_row_that_holds_it_before_fifty_of_the_same_words() {
    let (mut vault, _) = opened_with_programs();
    let path = "packs/pack-recall-ranking/src/body/arms.rs";
    vault.machine.at(TODAY - 60 * DAY);
    let exact = record(&mut vault, "exact", &format!("changed: {path}"));
    let words: Vec<&str> = path.split(['/', '-', '.']).collect();
    let signs = path
        .split(char::is_alphanumeric)
        .filter(|sign| !sign.is_empty());
    let signs: Vec<&str> = signs.chain([""]).collect();
    for n in 1..=50 {
        vault.machine.at(TODAY - (60 - n as u64) * DAY);
        // The order of its words with this number: 0 is their own.
        let (mut left, mut order) = (words.clone(), n);
        let mut text = "changed: ".to_owned();
        for sign in &signs {
            let of = left.len();
            text += left.remove(order % of);
            text += sign;
            order /= of;
        }
        assert!(!text.contains(path), "{text}");
        record(&mut vault, &format!("other {n}"), &text);
    }
    vault.machine.at(TODAY);

    let quoted = format!("where is \"{path}\"?");
    let reply = ask(&mut vault, &exactly(&quoted));
    assert_eq!(served(&reply)[0], &exact, "{reply:?}");
    assert_eq!((reply.mark, &ran(&reply).not_run), (Mark::Full, &vec![]));
    let own = by_its_own_plan(&mut vault, None, &medium(&quoted));
    let place = served(&own).iter().position(|key| **key == exact);
    let of = own.rows.len();
    println!("the effort's own plan serves {of} rows, that one at {place:?} from 0");

    let nowhere = "where is \"packs/pack-recall-ranking/src/body/legs.rs\"?";
    let own = by_its_own_plan(&mut vault, None, &medium(nowhere));
    assert!(!own.rows.is_empty(), "{own:?}");
    let reply = ask(&mut vault, &exactly(nowhere));
    let no_hit = [not_run("process", words::NO_EXACT_HIT)];
    assert_eq!(ran(&reply).not_run, no_hit);
    let own_plan_said = Reply {
        plan: None,
        ..reply
    };
    assert_eq!(own_plan_said, own);
}

/// Text written without spaces is matched the same way. Of the rows that hold the string the newest is first, for so says
/// the plan's program: the same plan with another value beside it puts the oldest first.
#[test]
fn text_without_spaces_is_found_to_the_letter_and_the_plan_says_which_comes_first() {
    let (mut vault, _) = opened_with_programs();
    let mut n = 0;
    let rows = [
        "水車小屋の裏で青鷺を見た",
        "小屋の裏の水車は古い",
        "青鷺の巣は水車小屋の裏にある",
    ]
    .map(|text| {
        n += 1;
        vault.machine.at(TODAY - (30 - n) * DAY);
        record(&mut vault, &format!("r{n}"), text)
    });
    vault.machine.at(TODAY);
    let [oldest, other, newest] = &rows;
    let question = "「水車小屋の裏」には何がある?";
    let reply = ask(&mut vault, &exactly(question));
    assert_eq!(served(&reply), [newest, oldest, other], "{reply:?}");

    let mut plan: Value =
        serde_json::from_str(include_str!("../src/plans/exact.json")).expect("the plan reads");
    plan["rounds"][0]["process"]["Program"]["values"]["first"] = json!("oldest");
    let reply = ask(&mut vault, &asked_by(question, json!({ "Written": plan })));
    assert_eq!(served(&reply), [oldest, newest, other], "{reply:?}");
}

/// A program that fails, and one that ends by something else than a decision that holds together, did not run: the
/// effort's own plan answers the whole ask, and the reply says the word.
#[test]
fn a_program_that_decides_nothing_leaves_the_question_to_the_efforts_own_plan() {
    let (mut vault, _) = opened_with_programs();
    record(&mut vault, "r1", "a heron by the weir");
    let own = by_its_own_plan(&mut vault, None, &medium("heron"));
    assert_eq!((own.rows.len(), own.mark), (1, Mark::Full));
    let unfit =
        r#"finish('{"operations": [{"Blend": {"weights": {"luck": 1}}}], "next": "Return"}')"#;
    for (code, word) in [
        (
            "throw new Error('no')",
            Name::new("host.code_guest_trapped"),
        ),
        ("finish('a heron')", words::STEP_NOT_RUN),
        (unfit, words::PLAN_UNFIT),
    ] {
        let reply = ask(&mut vault, &by("heron", thinks(code)));
        assert_eq!(ran(&reply).not_run, [not_run("process", word)]);
        assert_eq!(reply.mark, Mark::Degraded);
        let answered = Reply {
            mark: Mark::Full,
            plan: None,
            ..reply
        };
        assert_eq!(answered, own, "{code}");
    }
}

/// A program that goes on and names no legs leaves the next round to those the caller wrote, and the reply calls each by
/// the name the caller gave it: two legs of one read stay apart, and one of a read that no pack here has is itself what
/// was not run, not the program. The plan answers to its end: the effort's own would serve the barn too, as a row nearest
/// now.
#[test]
fn a_callers_legs_keep_their_names_in_the_round_after_a_program() {
    let (mut vault, _) = opened_with_programs();
    let weir = record(&mut vault, "r1", "a heron by the weir");
    let road = record(&mut vault, "r2", "a heron on the road");
    let mill = record(&mut vault, "r3", "the old mill");
    record(&mut vault, "r4", "the old barn");
    let goes_on = r#"finish('{"operations": [], "next": {"Again": {}}}')"#;
    let by_words = |named: &str, question: &str| {
        let read = "recall.arm.words";
        json!({ "read": read, "named": named, "question": question })
    };
    let legs = json!([
        by_words("first_words", "heron"),
        by_words("second_words", "mill"),
        { "read": "missing.find", "named": "missing_leg" }
    ]);
    let rounds = json!([
        { "process": { "Program": { "code": goes_on } } },
        { "gather": legs, "process": { "Fixed": { "operations": [], "next": "Return" } } }
    ]);
    let args = AskArgs {
        rows: Some(10),
        ..by("heron", rounds)
    };
    let reply = ask(&mut vault, &args);
    let legs = [made(2, "first_words", 2), made(2, "second_words", 1)];
    assert_eq!(ran(&reply).legs, legs);
    let missing = NotRun {
        round: 2,
        ..not_run("missing_leg", words::STEP_NOT_RUN)
    };
    assert_eq!(ran(&reply).not_run, [missing]);
    let found: BTreeSet<&RowKey> = served(&reply).into_iter().collect();
    assert_eq!(found, BTreeSet::from([&weir, &road, &mill]), "{reply:?}");
}

/// A program asks by itself the reads its step names, here how many rows speak of a mill before it asks for them. Of the
/// leg it asks for the reply says the read, and not the name it gave, which held what it had read.
#[test]
fn a_program_reads_by_its_calls_and_the_reply_repeats_no_word_of_its_own() {
    let (mut vault, _) = opened_with_programs();
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let mill = record(&mut vault, "r2", "the old mill");
    let code = r#"
        const { round, rows } = JSON.parse(input);
        const mills = await recall.arm.words({ question: "mill" });
        const leg = { read: "recall.arm.words", named: rows[0].text, question: "mill" };
        const again = round === 1 && mills.rows.length === 1;
        const next = again ? { Again: { gather: [leg] } } : "Return";
        finish(JSON.stringify({ operations: [], next }));"#;
    let program = json!({ "Program": { "code": code, "calls": ["recall.arm.words"] } });
    let rounds = json!([{ "gather": [read_words()], "process": program }]);
    let reply = ask(&mut vault, &by("heron", rounds));
    assert_eq!(served(&reply), [&heron, &mill], "{reply:?}");
    let legs = [1, 2].map(|round| made(round, "recall.arm.words", 1));
    assert_eq!((&ran(&reply).legs[..], reply.mark), (&legs[..], Mark::Full));
}

/// The vault's own core, but that an embedder is bound at home. It gives no vector.
struct Bound<'a>(&'a dyn CoreCalls);

impl CoreCalls for Bound<'_> {
    fn has_embedder(&self) -> bool {
        true
    }
    fn read_as_viewer(&self, verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
        self.0.read_as_viewer(verb, input)
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.0.memory()
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.0.call_verb(verb, input)
    }
    fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        self.0.call_port(call, ask, bound)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.0.fill_outcome(call)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.0.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.0.read_blob(view, row, hash, range)
    }
}

/// An ask at medium that names no plan and can read by no vector runs by the shipped `unicode_v3`, and the reply says so,
/// whether the caller says medium or nobody says an effort. One that hands in a vector, one in a vault where an embedder is
/// bound, one of somebody who may run no program and one at another effort are answered to the letter as they were.
#[test]
fn an_ask_at_medium_by_no_plan_and_no_vector_runs_by_unicode_v3_and_any_other_as_before() {
    let steps = Steps::default();
    let (mut vault, _) = opened_with_programs_behind(&steps);
    for n in 0..5 {
        record(
            &mut vault,
            &format!("r{n}"),
            &format!("heron {n} by the weir"),
        );
    }
    let plain = medium("heron 3");
    let named = ask(&mut vault, &by_shipped("unicode_v3", "heron 3"));
    assert_eq!((&*ran(&named).name, named.mark), ("unicode_v3", Mark::Full));
    let unsaid = AskArgs {
        effort: None,
        ..plain.clone()
    };
    for args in [&plain, &unsaid] {
        assert_eq!(ask(&mut vault, args), named);
    }

    let with_a_vector = AskArgs {
        vector: Some(vec![1.0, 0.0]),
        ..plain.clone()
    };
    let own = by_its_own_plan(&mut vault, None, &with_a_vector);
    assert_eq!(ask(&mut vault, &with_a_vector), own);
    let own = by_its_own_plan(&mut vault, None, &plain);
    steps.next(verbs::ASK, |call| {
        let core = Bound(call.core);
        let mut call = call;
        call.core = &core;
        call.answer()
    });
    assert_eq!(ask(&mut vault, &plain), own, "an embedder is bound");
    let ida = vault.let_in("ida", None);
    let may = [verbs::ASK, powers::READ];
    vault.give(Holder::person(ida.person), None, &may, Reach::At(home()));
    let own = by_its_own_plan(&mut vault, Some(ida.key), &plain);
    assert_eq!(ask_by(&mut vault, Some(ida.key), &plain), own);
    for effort in ["light", "high", "xhigh", "max", "call"] {
        let other = AskArgs {
            effort: Some(effort.into()),
            ..plain.clone()
        };
        assert_eq!(ask(&mut vault, &other).plan, None, "{effort}");
    }
}

/// The steps after a search that ran by the default stay on it: they go on where it ended, and serve no row twice. The
/// Setting that names a plan for the effort stands before the default, for a search that starts from then on.
#[test]
fn the_steps_after_a_search_by_the_default_stay_on_it_and_the_setting_stands_before_it() {
    let (mut vault, _) = opened_with_programs();
    for n in 0..6 {
        record(
            &mut vault,
            &format!("r{n}"),
            &format!("heron {n} by the weir"),
        );
    }
    let args = AskArgs {
        rows: Some(2),
        ..medium("heron")
    };
    let first = step(&mut vault, None, Step::Search(args.clone()));

    let plan = Plan {
        name: "mine".into(),
        ..of_effort(Effort::Medium).clone()
    };
    let save = PlanSaveArgs { id: None, plan };
    let saved = vault.call_at(None, verbs::PLAN_SAVE, &save, home());
    let saved: PlanSaved = decode(&done(saved, &verbs::PLAN_SAVE).0);
    let entry = Set::Text(saved.saved.plan.to_hex());
    vault.put_setting(
        keys::EFFORT_PLANS,
        Set::Map([("medium".into(), entry)].into()),
    );
    assert_eq!(ran(&ask(&mut vault, &args)).name, "mine");

    let next = step(&mut vault, first.handle.clone(), Step::Continue);
    let wider = step(&mut vault, first.handle.clone(), Step::Widen);
    for (reply, rows) in [(&first, 2), (&next, 2), (&wider, 4)] {
        assert_eq!((&*ran(reply).name, reply.rows.len()), ("unicode_v3", rows));
    }
    let both: BTreeSet<&RowKey> = [served(&first), served(&next)]
        .concat()
        .into_iter()
        .collect();
    assert_eq!(both.len(), 4, "a Continue serves other rows");
}
