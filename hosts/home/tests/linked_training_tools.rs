//! The four packs an agent's skills are kept, trained, tried and judged by (`skills`, `train`, `experiment`, `judge`),
//! in one scratch vault at the JSON door of the real program. Each answer is read as the pack's own public form, and
//! that value gives back both the JSON and the postcard bytes the door answered with: no id and no byte inside it
//! was lost on the way.
//!
//! A verdict is said of what a filler of the port `experiment.target` ran, and the one filler Home links asks a model.
//! So the campaign is taken to its verdict before the program starts, by the same pack through the real Gate, with
//! [`Bench`] as its filler. The program then opens that vault. It links no `bench`: it carries that pack's rows and
//! runs nothing of it.

#[path = "../src/linked/training.rs"]
mod training;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::{self, NewRecord, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FormNames, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, named_by,
};
use host_node::door;
use pack_experiment_loop::forms::{self as experiment, *};
use pack_experiment_loop::{keys, target, verbs};
use pack_model_training::forms::{Prepared, RunSeen, RunState};
use pack_skills::forms::{FilePart, Got, Resolved, Saved, SkillState};
use pack_typed_judgments::forms::{RungSeated, RungsSeated};
use pack_typed_judgments::values::Rung;
use proofs_host::{Build, Machine, Vault, decode, done, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fmt::Debug;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const TEST: Purpose = Purpose::new("test.linked_training_tools");
const WAIT: Duration = Duration::from_secs(30);

/// The one place of this test: every row stands there and every call is made there.
fn here() -> Place {
    Place::whole_world(Id::of(TEST, &[b"here"]))
}

// ---- the campaign behind the verdict --------------------------------------------------------------------------------

const BENCH: Name = Name::new("bench");
const MAKE: Name = Name::new("bench.make");
const RUN: Name = Name::new("bench.run");
const COMPARE: Name = Name::new("bench.compare");
const OUTPUT: Name = Name::new("bench.output");
const ROWS: Name = Name::new("bench.rows");

/// The goal's one axis, which each run reports of itself.
const QUALITY: &str = "quality";
/// The version in use. No byte of it is text, and none fits in seven bits.
const INCUMBENT: VersionHash = [0xE7; 32];

/// A filler of `experiment.target` by fixed code: the candidate does well at every case, the version in use at none.
struct Bench(Declaration);

impl Bench {
    fn new() -> Bench {
        let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(OUTPUT, memory::TABLE_RECORD, Shape::Record)];
        d.effects = vec![EffectDecl {
            name: ROWS,
            guarded: false,
        }];
        let write = |verb, input, output| {
            let class = classes::REVERSIBLE_WORK;
            VerbDecl::write(verb, input, output, class, Undo::Unstated, &[ROWS])
        };
        d.verbs = vec![
            write(MAKE, names::MAKE_REQUEST, names::MADE).filling(target::PORT, target::MAKE),
            write(RUN, names::RUN_REQUEST, names::RAN).filling(target::PORT, target::RUN),
            VerbDecl::read(COMPARE, names::COMPARE_REQUEST, names::COMPARE_BYTES)
                .filling(target::PORT, target::COMPARE),
        ];
        d.ports_filled = vec![target::PORT];
        d.grant_asked.powers = [MAKE, RUN, COMPARE, powers::READ].into();
        Bench(d)
    }

    /// One run: its output is a record of Memory's, as the port asks, and its measure is by the version alone.
    fn ran(
        &self,
        run: &RunRequest,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let value = if run.version == INCUMBENT { 0 } else { MILLION };
        let text = format!("an output worth {value}");
        let digest = output_digest(&text);
        let kept = NewRecord {
            place: cx.place,
            text,
            fields: Default::default(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: encode(run),
            occurred: None,
        };
        let writer = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Agent,
            },
            at: cx.at,
        };
        let (output, batch) = core
            .memory()
            .put_record(view, &self.0.kinds[0], &writer, kept)?;
        let ran = Ran {
            output: memory::record_key(output),
            digest,
            measures: vec![RunMeasure {
                axis: QUALITY.into(),
                value,
            }],
        };
        Ok(answer(&ran, batch))
    }
}

fn encode(form: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(form).expect("plain data")
}

fn answer(form: &impl Serialize, batch: Batch) -> Answer {
    Answer {
        output: encode(form),
        batch,
        ..Answer::default()
    }
}

impl CompiledBody for Bench {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if name == &MAKE {
            // The candidate is the row the fork names as its change, under the fingerprint of that row's key.
            let version = decode::<MakeRequest>(&args)
                .change
                .expect("a fork of this test names its change");
            let hash = *Id::of(TEST, &[&version.key]).as_bytes();
            return Ok(answer(&Made { hash, version }, Batch::new()));
        }
        if name == &COMPARE {
            let bytes = decode::<CompareRequest>(&args).version.to_vec();
            return Ok(answer(&CompareBytes { bytes }, Batch::new()));
        }
        self.ran(&decode(&args), cx, view, core)
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A record in the words `text`. Its key is made from `origin`, or with none from the act that keeps it.
fn record(text: &str, origin: &[u8]) -> PutRecordInput {
    PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.into(),
        occurred: None,
    }
}

/// The Owner keeps a record before the program starts. The verb reads its place from its input.
fn kept(vault: &mut Vault, text: &str) -> RowKey {
    let frame = ActInput {
        place: Some(here()),
        args: encode(&record(text, &[])),
        ..ActInput::default()
    };
    let put = vault.owner_frame(PUT_RECORD, frame, here());
    decode(&done(put, &PUT_RECORD).0)
}

/// The Owner cuts a cohort of one case for `thing`; a held-out one is sealed.
fn cohort(vault: &mut Vault, thing: &RowKey, purpose: CasePurpose, task: &str) -> Id {
    let case = CaseDraft {
        source: kept(vault, task),
        family: Id::of(TEST, &[task.as_bytes()]),
        label: None,
    };
    let cut = AuthorArgs {
        thing: thing.clone(),
        purpose,
        cases: vec![case],
    };
    let CohortState { cohort, .. } = vault.owner(verbs::CASES_AUTHOR, &cut, here());
    if purpose == CasePurpose::HeldOut {
        let sealing = vault.owner_answer(verbs::CASES_SEAL, &CohortRef { cohort }, here());
        vault.done_or_confirmed(sealing, &verbs::CASES_SEAL);
    }
    cohort
}

/// The Owner opens a campaign for `thing`, and Wren forks its candidate: who wrote a candidate confirms none.
fn candidate(vault: &mut Vault, thing: &RowKey) -> CandidateRef {
    let open = OpenArgs {
        target: Target {
            filler: BENCH,
            thing: thing.clone(),
        },
        goal: kept(vault, "The goal is an answer that is right."),
        goal_revision: 3,
        axes: vec![GoalAxis {
            name: QUALITY.into(),
            kind: experiment::AxisKind::Primary,
            from: AxisFrom::Run,
        }],
        incumbent: INCUMBENT,
        scorer: Scorer::Digest,
        axis_filler: None,
        replaces: None,
    };
    let CampaignState { campaign, .. } = vault.owner(verbs::OPEN, &open, here());
    let wren = vault.let_in("Wren", Some(here()));
    let holder = Holder::person(wren.person);
    vault.give(holder, None, &[verbs::FORK], Reach::Vault);
    let fork = ForkArgs {
        campaign,
        parent: INCUMBENT,
        change: Some(kept(vault, "Say the sum before the working.")),
    };
    let made: CandidateState = vault.done_by(Some(wren.key), verbs::FORK, &fork, here());
    made.candidate
}

/// A vault that holds one verdict, and the verdict as the Gate itself answers it.
fn judged() -> (Machine, VerdictShown) {
    let build = Build::default()
        .with_pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
        )
        .with_pack(Bench::new().0, Bench::new());
    let mut vault = Vault::open(build);
    vault.install(&pack_experiment_loop::declaration());
    vault.install(&Bench::new().0);
    vault.never_ask_for_reversible_work();
    let one_family = vault.set(None, keys::CONFIRM_MIN_FAMILIES, Setting::Int(1));
    vault.done_or_confirmed(one_family, &SET);

    let thing = kept(&mut vault, "How to add two numbers.");
    let candidate = candidate(&mut vault, &thing);
    let shown = cohort(&mut vault, &thing, CasePurpose::Development, "Add 2 and 3.");
    let sealed = cohort(
        &mut vault,
        &thing,
        CasePurpose::HeldOut,
        "What do ten and four make?",
    );
    let score = |cohort| ScoreArgs { candidate, cohort };
    let _: Measured = vault.owner(verbs::MEASURE, &score(shown), here());
    let _: CandidateState = vault.owner(verbs::READY, &candidate, here());
    let _: Exposed = vault.owner(verbs::EXPOSE, &score(sealed), here());
    let said: Confirmed = vault.owner(verbs::CONFIRM, &score(sealed), here());
    assert_eq!(said.word, VerdictWord::Better);

    let asked = VerdictAsk::OfCandidate(candidate);
    let mut stands: Verdicts = vault.owner(verbs::VERDICT_GET, &asked, here());
    let verdict = stands.verdicts.pop().expect("the verdict just said");
    assert_eq!(verdict.verdict, said.verdict);
    vault.close();
    (vault.machine, verdict)
}

// ---- the program and its door ---------------------------------------------------------------------------------------

/// The program serving the vault.
struct Home {
    vault: Machine,
    host: Child,
}

impl Home {
    fn run(vault: Machine) -> Home {
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(vault.data())
            .arg(vault.keys())
            .stdout(Stdio::null())
            .spawn()
            .expect("start oneiron");
        let mut home = Home { vault, host };
        let start = Instant::now();
        while UnixStream::connect(home.door()).is_err() {
            assert_eq!(home.host.try_wait().unwrap(), None, "host exited early");
            assert!(start.elapsed() < WAIT, "waiting for the door");
            std::thread::sleep(Duration::from_millis(20));
        }
        home
    }

    fn door(&self) -> PathBuf {
        door::door_in(&self.vault.keys())
    }

    /// The program as the Owner's client of this door: what it printed for an act that is done.
    fn oneiron(&self, args: &[&str]) -> Value {
        let mut client = Command::new(PROGRAM);
        let out = output_of(client.args(args).env(door::DOOR_VAR, self.door()));
        assert!(out.status.success(), "{args:?}: {out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).expect("a reply in JSON");
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    /// One call with its arguments as JSON, and its answer as the public form `T`.
    fn call<T: Serialize + DeserializeOwned + Debug>(&self, verb: &str, args: Value) -> T {
        let (args, place) = (args.to_string(), json!(here()).to_string());
        let reply = self.oneiron(&["call", verb, &args, "--place", &place]);
        let read: T = serde_json::from_value(reply["output"].clone())
            .unwrap_or_else(|e| panic!("{verb} answers its public form ({e}): {reply}"));
        assert_eq!(json!(read), reply["output"], "{verb}: the same JSON");
        let raw = hex::encode(&encode(&read));
        assert_eq!(reply["output_raw"], raw, "{verb}: the same bytes");
        read
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

/// Each form a declaration names is walked once and nothing else is, and the program gives the schema of each. `coach`
/// has no form to walk: its recipe is data of its declaration.
fn every_form_is_walked(home: &Home) {
    let walks: [(Declaration, fn(&mut FormNames)); 4] = [
        (pack_skills::declaration(), training::skills),
        (pack_model_training::declaration(), training::train),
        (pack_experiment_loop::declaration(), training::experiment),
        (pack_typed_judgments::declaration(), training::judge),
    ];
    for (declaration, walk) in walks {
        let mut walked = FormNames::default();
        walk(&mut walked);
        walked.against(&declaration).unwrap();
        for form in named_by(&declaration) {
            let reply = door::ask(&home.door(), "form_schema", &json!({"form": form})).unwrap();
            assert!(reply["result"]["schema"].is_object(), "{form}: {reply}");
        }
    }
    assert!(named_by(&pack_coach::declaration()).is_empty());
}

const SKILL: &str = r#"---
name: add
description: Adds two numbers.
role: callable
call:
  reference: run.js
  arguments: {"a":"number","b":"number"}
  returns: "number"
---
Call it with a and b.
"#;
const RUN_JS: &str = "return skillArgs.a + skillArgs.b; // ×1\n";

/// A skill saved with two files beside it, one of them every byte there is, and read back.
fn a_skill_is_saved_and_read(home: &Home) {
    let files = [
        ("run.js", RUN_JS.as_bytes().to_vec()),
        ("table.bin", (0..=u8::MAX).collect()),
    ];
    let files = files.map(|(path, bytes)| FilePart {
        path: path.into(),
        bytes,
    });
    let beside = json!(files);
    assert_eq!(beside[1]["bytes"][255], 255, "a byte is a number in JSON");
    let save = json!({"file": SKILL, "files": beside, "protected": false, "shipped_by": null});
    let saved: Saved = home.call("skills.save", save);
    assert!(saved.wrote);
    assert_eq!(saved.state, SkillState::InUse);
    assert_eq!(saved.hash, pack_skills::content_hash(SKILL, &files));

    let got: Got = home.call("skills.get", json!({"skill": saved.skill, "text": true}));
    assert_eq!((got.seen.skill, &got.seen.hash), (saved.skill, &saved.hash));
    assert_eq!(got.text.as_deref(), Some(SKILL));

    // The read of a file beside it: the program a call resolves to is the bytes of `run.js`, as they were saved.
    let two = json!({"skill": saved.skill, "hash": saved.hash, "arguments": r#"{"a":2,"b":3}"#});
    let resolved: Resolved = home.call("skills.call", two);
    assert_eq!(resolved.skill, saved.skill);
    assert!(resolved.script.ends_with(RUN_JS), "{resolved:?}");
}

/// A run cut from twelve records of the Owner's, and read back. A record's side of the cut follows from its key, and
/// its key from its number here: the two parts are the same at every run of this test.
fn a_run_is_prepared_and_read(home: &Home) {
    let kept = |n: u8| {
        let text = format!("{n} and {n} make {}.", 2 * n);
        home.call(PUT_RECORD.as_str(), json!(record(&text, &[n])))
    };
    let rows: Vec<RowKey> = (1..=12).map(kept).collect();
    let seat = json!({"Role": {"role": "chat"}});
    let cut = json!({"seat": seat, "rows": rows, "held_out_permille": 300});
    let prepared: Prepared = home.call("train.prepare", cut);
    assert_eq!(prepared.training.rows + prepared.held_out.rows, 12);
    assert_ne!(prepared.training.hash, prepared.held_out.hash);

    let seen: RunSeen = home.call("train.read", json!({"run": prepared.run}));
    assert_eq!(seen.run, prepared.run);
    assert_eq!(seen.row.state, RunState::Prepared);
    assert_eq!(seen.row.training, prepared.training);
    assert_eq!(seen.row.held_out, prepared.held_out);
    assert_eq!(seen.row.sets.len(), 2, "a record for each part");
}

/// The verdict as the Gate answered it before the program started: every id, row key and hash inside it.
fn the_verdict_is_read(home: &Home, verdict: VerdictShown) {
    let of = json!({"campaign": verdict.campaign, "hash": verdict.candidate});
    let shown: Verdicts = home.call("experiment.verdict.get", json!({"OfCandidate": of}));
    assert_eq!(shown.verdicts, [verdict]);
}

/// The rungs of a vault with no head trained and no model bound: the rule rung alone is seated.
fn the_rungs_are_read(home: &Home) {
    let RungsSeated { rungs } = home.call("judge.rungs", Value::Null);
    let rule = RungSeated {
        rung: Rung::Rule,
        role: None,
        seated: true,
    };
    assert_eq!(rungs.first(), Some(&rule));
    assert!(rungs.len() > 1 && rungs[1..].iter().all(|rung| !rung.seated));
}

#[test]
fn linked_training_tools() {
    let (vault, verdict) = judged();
    let home = Home::run(vault);
    for tool in ["skills", "train", "judge"] {
        home.oneiron(&["install", tool]);
    }
    every_form_is_walked(&home);
    a_skill_is_saved_and_read(&home);
    a_run_is_prepared_and_read(&home);
    the_verdict_is_read(&home, verdict);
    the_rungs_are_read(&home);
}
