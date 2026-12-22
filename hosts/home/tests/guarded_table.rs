//! Both serial orders through the single-writer Gate in a disposable vault.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, RowKey, Stamp, View};
use core_pack_api::{
    Access, ActContext, ActInput, Answer, CompiledBody, CoreCalls, FormNames, HookOutcome,
    HookPoint, Pin,
};
use host_home as _;
use host_node::forms::Forms;
use pack_program::forms::{
    HandInArgs, HandInCut, HandInCutArgs, HandInCutSeen, HandInProof, HandInSeen, LandState,
    LandingSeen, RestoreLandingArgs,
};
use pack_program::{HAND_IN_ROW, LANDING_ROW, verbs as p};
use pack_tasks::forms::*;
use pack_tasks::verbs as t;
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn id(label: &[u8]) -> Id {
    Id::of(Purpose::new("test.guarded_table"), &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"workspace"))
}

fn wire(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn checked(args: &impl Serialize, expected: &Value) -> Value {
    let mut value = json!(args);
    value["expected"] = expected.clone();
    value
}

fn steer(action: &SteerArgs, expected: &Value) -> Value {
    json!({"Checked": {"expected": expected, "change": action}})
}

fn create() -> CreateArgs {
    CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line("Check the result")
    }
}

fn hand(task: Id) -> HandInArgs {
    HandInArgs {
        work: task.to_hex(),
        repo: "sample".into(),
        branch: "change".into(),
        head: "ab".repeat(20),
        route: None,
    }
}

fn finish(task: Id, attempt: Id) -> FinishArgs {
    FinishArgs {
        task,
        attempt: Some(attempt),
        result: "verified".into(),
        behind: None,
        judged: None,
    }
}

fn give(task: Id, attempt: Id) -> NoteArgs {
    NoteArgs {
        attempt: Some(attempt),
        ..NoteArgs::new(task, "return")
    }
}

struct Table {
    vault: Vault,
    forms: Forms,
}

impl Table {
    fn open(
        tasks_body: impl CompiledBody + Send + Sync + 'static,
        program: impl CompiledBody + Send + Sync + 'static,
    ) -> Self {
        let tasks = pack_tasks::declaration();
        let peer = pack_program::declaration();
        assert_eq!(tasks.pin(), tasks_body.pin());
        assert_eq!(peer.pin(), program.pin());
        let mut names = FormNames::default();
        pack_tasks::forms(&mut names);
        names.against(&tasks).unwrap();
        let mut names = FormNames::default();
        pack_program::forms(&mut names);
        names.against(&peer).unwrap();
        for (caller, callee, name) in [
            (&tasks, &peer, p::HAND_IN_CUT),
            (&peer, &tasks, t::LIST),
            (&peer, &tasks, t::GET),
        ] {
            let verb = callee.verbs.iter().find(|v| v.name == name).unwrap();
            assert_eq!(verb.access, Access::Read);
            assert!(verb.effects.is_empty());
            assert!(caller.grant_asked.powers.contains(&verb.power));
        }
        let core = core_gate::tables::core_decl().unwrap();
        let compiled = [tasks.clone(), peer.clone()];
        let forms = Forms::of(&core, &compiled, &[pack_tasks::forms, pack_program::forms]);
        let mut vault = Vault::open(
            Build::default()
                .with_pack(tasks.clone(), tasks_body)
                .with_pack(peer.clone(), program),
        );
        vault.install(&tasks);
        vault.install(&peer);
        vault.close();
        core_gate::tables::build_tables(&core, &compiled, &vault.machine.closed_store().snapshot())
            .unwrap();
        vault.reopen();
        Self { vault, forms }
    }

    fn frame(&self, verb: &Name, args: &Value) -> ActInput {
        let args = self
            .forms
            .args(verb, &args.to_string(), None)
            .unwrap()
            .unwrap_or_else(|e| panic!("{verb}: {args}: {e:?}"));
        ActInput {
            args,
            ..Default::default()
        }
    }

    fn call(&mut self, verb: Name, args: Value) -> Value {
        let frame = self.frame(&verb, &args);
        let (output, _) = done(self.vault.owner_frame(verb.clone(), frame, place()), &verb);
        self.forms.output(&verb, &output).unwrap()
    }

    fn product(&mut self) -> BTreeMap<RowKey, Id> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(key, row)| {
                row.kind == pack_tasks::kinds::TASK
                    || key.table.as_str() == "memory.document"
                    || key.table.is_under(&pack_tasks::PACK)
                    || key.table.is_under(&pack_program::PACK)
            })
            .map(|(key, row)| (key, row.version()))
            .collect()
    }

    fn deny(&mut self, verb: Name, frame: ActInput, at: Place) -> Name {
        let before = self.product();
        let answer = self.vault.owner_frame(verb, frame, at);
        assert_eq!(before, self.product());
        refused(answer).word
    }

    fn moved(&mut self, verb: Name, args: Value) {
        let expected = if verb == p::HAND_IN {
            "program.moved_since_read"
        } else {
            "tasks.moved_since_read"
        };
        let frame = self.frame(&verb, &args);
        let before = self.cut(None);
        let word = self.deny(verb, frame, place());
        assert_eq!(word.as_str(), expected);
        assert_eq!(before, self.cut(None));
    }

    fn program(&mut self, target: Option<Id>) -> HandInCutSeen {
        self.vault.owner(
            p::HAND_IN_CUT,
            &HandInCutArgs {
                work: target.map(|id| id.to_hex()),
            },
            place(),
        )
    }

    fn tasks(&mut self) -> TableCut {
        let list: ListSeen = self.vault.owner(
            t::LIST,
            &ListQuery {
                stamp_only: true,
                ..Default::default()
            },
            place(),
        );
        assert!(list.tasks.is_empty());
        list.cut.unwrap()
    }

    fn get(&mut self, task: Id) -> TaskSeen {
        self.vault.owner(t::GET, &TaskRef { task }, place())
    }
    fn tries(&mut self, task: Id) -> TriesSeen {
        self.vault.owner(t::TRIES, &TaskRef { task }, place())
    }
    fn questions(&mut self) -> QuestionsSeen {
        self.vault.owner(
            t::QUESTIONS,
            &QuestionsArgs {
                asker: None,
                open_only: false,
            },
            place(),
        )
    }

    fn cut(&mut self, target: Option<Id>) -> Value {
        let task = target.map(|id| self.get(id));
        let holder = task.as_ref().and_then(|t| t.holder);
        let attempt = task.and_then(|t| t.attempt);
        let p = self.program(target);
        let current = p
            .current
            .filter(|proof| Some(proof.attempt) == attempt && Some(proof.holder) == holder);
        json!({"tasks":self.tasks(), "program":p.cut, "holder":holder, "attempt":attempt, "hand_in":current.map(|proof|proof.id)})
    }

    fn create(&mut self) -> Id {
        let before = self.cut(None);
        let answer = self.call(t::CREATE, checked(&create(), &before));
        serde_json::from_value::<Created>(answer).unwrap().task
    }

    fn take(&mut self, task: Id) -> Id {
        let cut = self.cut(Some(task));
        let answer = self.call(t::TAKE, checked(&TaskRef { task }, &cut));
        let moved: Moved = serde_json::from_value(answer).unwrap();
        assert_eq!(moved.state, TaskState::Taken);
        moved.attempt.unwrap()
    }

    fn ask(&mut self, task: Id) -> Id {
        let spec = AskSpecFirst {
            what: "Continue?".into(),
            options: vec![AskOption {
                id: "yes".into(),
                then: "continue".into(),
            }],
            rec: None,
            who: vec![self.vault.owner_person().into()],
            need: 1,
            decide: Some(Decide::First),
            until: None,
            default: DefaultBranch::Hold,
            consult: false,
        };
        let answer: Asked = self.vault.owner(
            t::ASK,
            &AskArgs {
                task: Some(task),
                spec: spec.into(),
            },
            place(),
        );
        answer.ask
    }

    /// Rebuild the canonical P stamp from the predecessor's versions, the
    /// accepted proof and the actual receipt. No successor rows are read
    /// until after computing the predicted history, revision and frontier.
    fn accept(&mut self, task: Id, before: &Value) -> (Id, u64) {
        assert_eq!(before, &self.cut(Some(task)));
        let mut previous = self.program(Some(task));
        let t = self.tasks();
        let rows = (self.get(task), self.tries(task), self.questions());
        let mut versions: BTreeMap<_, _> = self
            .product()
            .into_iter()
            .filter(|(k, _)| {
                k.table == HAND_IN_ROW
                    || (k.table == LANDING_ROW && std::str::from_utf8(&k.key).is_ok())
            })
            .collect();
        let args = hand(task);
        let input = self.frame(&p::HAND_IN, &checked(&args, before));
        let (out, receipt) = done(
            self.vault.owner_frame(p::HAND_IN, input, place()),
            &p::HAND_IN,
        );
        let seen: HandInSeen = decode(&out);
        let proof = HandInProof {
            id: receipt.call.0,
            at: receipt.at,
            task,
            place: place(),
            work: args.work,
            repo: args.repo,
            branch: args.branch,
            head: args.head,
            holder: receipt.actor.id,
            attempt: serde_json::from_value(before["attempt"].clone()).unwrap(),
        };
        assert_eq!(seen.proof, proof);
        let named = self.forms.output(&p::HAND_IN, &out).unwrap();
        assert_eq!(named["proof"], json!(proof));
        let delta = &named["delta"];
        assert_eq!(delta["previous"], json!({"tasks":t,"program":previous.cut}));
        let seq = delta["seq"].as_u64().unwrap();
        let revision = delta["revision"].as_u64().unwrap();
        // The event extends this task's own acceptance history. The cut's
        // through is the native maximum moment across all standing rows.
        assert_eq!(seq, previous.history.as_ref().unwrap().len() as u64 + 1);
        assert!(proof.at.0 > previous.cut.through);
        assert_eq!(revision, previous.cut.revision + 1);
        let stamp = Stamp {
            who: receipt.actor.id,
            when: receipt.at,
            basis: receipt.id.0,
            machine: receipt.machine,
        };
        let key = RowKey::new(
            HAND_IN_ROW,
            wire(&(place(), task, seq.to_be_bytes(), proof.id)),
        );
        let landing = RowKey::new(LANDING_ROW, proof.work.as_bytes().to_vec());
        for draft in [
            Draft::of(key, HAND_IN_ROW, place(), &proof),
            Draft::of(landing, LANDING_ROW, place(), &seen.landing),
        ] {
            let (key, row) = draft.stamped(&stamp);
            versions.insert(key, row.version());
        }
        previous.cut = HandInCut {
            stamp: Id::of(
                Purpose::new("program.hand_in_basis"),
                &[&wire(&place()), &wire(&versions)],
            ),
            revision,
            through: previous.cut.through.max(proof.at.0),
        };
        previous.history.as_mut().unwrap().push(proof.clone());
        previous.current = Some(proof.clone());
        self.vault.reopen();
        assert_eq!(self.program(Some(task)), previous);
        assert_eq!(self.tasks(), t);
        assert_eq!((self.get(task), self.tries(task), self.questions()), rows);
        (proof.id, seq)
    }
}

fn wire_and_reads(db: &mut Table) {
    let first = create();
    assert_eq!(db.frame(&t::CREATE, &json!(first)).args, wire(&first));
    let made: Created = db.vault.owner(t::CREATE, &first, place());
    let task = made.task;
    let plain = TaskRef { task };
    let expected = db.cut(Some(task));
    let checked_take = checked(&plain, &expected);
    let mut incomplete = checked_take.clone();
    incomplete["expected"]
        .as_object_mut()
        .unwrap()
        .remove("holder");
    assert!(
        db.forms
            .args(&t::TAKE, &incomplete.to_string(), None)
            .unwrap()
            .is_err()
    );
    let action = steer(
        &SteerArgs::Close {
            task,
            reason: "end".into(),
        },
        &expected,
    );
    let recursive = json!({"Checked":{"expected":expected,"change":action}});
    assert!(
        db.forms
            .args(&t::STEER, &recursive.to_string(), None)
            .unwrap()
            .is_err()
    );
    let blank = db.cut(None);
    let keyed = CreateArgs {
        caller_key: Some(vec![1, 2]),
        ..create()
    };
    for (verb, legacy, value) in [
        (t::TAKE, wire(&plain), checked_take.clone()),
        (t::CREATE, wire(&first), checked(&first, &blank)),
        (t::CREATE, wire(&keyed), checked(&keyed, &blank)),
    ] {
        malformed(db, verb, legacy, value);
    }
    let wrong = Place::whole_world(id(b"different"));
    let frame = db.frame(&t::TAKE, &checked_take);
    db.deny(t::TAKE, frame, wrong);
    let mut forged = expected.clone();
    forged["tasks"]["stamp"] = json!(id(b"not-the-stamp"));
    db.moved(t::TAKE, checked(&plain, &forged));
    let other = db.create();
    db.moved(t::TAKE, checked_take);
    let current = db.cut(Some(task));
    let edit = ReviseArgs {
        objective: Some("a new objective".into()),
        ..ReviseArgs::of(other)
    };
    let _: Revised = db.vault.owner(t::REVISE, &edit, place());
    db.moved(t::TAKE, checked(&plain, &current));
    let checkpoint = db.cut(Some(task));
    let attempt = db.take(task);
    db.moved(t::TAKE, checked(&plain, &checkpoint));
    db.moved(t::CREATE, checked(&first, &checkpoint));
    let open = db.cut(Some(task));
    let mut wrong_stamp = open.clone();
    wrong_stamp["program"]["stamp"] = json!(id(b"not-the-peer"));
    db.moved(p::HAND_IN, checked(&hand(task), &wrong_stamp));
    let note = NoteArgs::new(task, "return");
    malformed(db, t::GIVE_BACK, wire(&note), checked(&note, &open));
    malformed(
        db,
        p::HAND_IN,
        wire(&hand(task)),
        checked(&hand(task), &open),
    );
    let frame = db.frame(&p::HAND_IN, &checked(&hand(task), &open));
    db.deny(p::HAND_IN, frame, wrong);
    db.moved(t::FINISH, checked(&finish(task, attempt), &open));
    // Old callers still use the same bytes and ordinary moves.
    let _: Moved = db.vault.owner(t::GIVE_BACK, &note, place());
    let _: Moved = db.vault.owner(t::TAKE, &plain, place());
    let hi = hand(task);
    assert_eq!(db.frame(&p::HAND_IN, &json!(hi)).args, wire(&hi));
    let accepted: HandInSeen = db.vault.owner(p::HAND_IN, &hi, place());
    assert_eq!(db.program(Some(task)).current, Some(accepted.proof));
}

fn malformed(db: &mut Table, verb: Name, legacy: Vec<u8>, checked: Value) {
    let frame = db.frame(&verb, &checked);
    assert!(frame.args.starts_with(&legacy));
    for n in [legacy.len() + 1, frame.args.len() - 1, frame.args.len() + 1] {
        let mut args = frame.args.clone();
        args.resize(n, 0);
        let word = db.deny(
            verb.clone(),
            ActInput {
                args,
                ..Default::default()
            },
            place(),
        );
        assert!(word.as_str().ends_with(".input_unreadable"));
    }
}

fn competing_takes(db: &mut Table) {
    for take_first in [false, true] {
        let task = db.create();
        let before = db.cut(Some(task));
        let change = SteerArgs::Change(SteerChange {
            task,
            line: Some("Revised".into()),
            objective: None,
            done_means: None,
            waits_on: None,
            open_to_take: None,
        });
        let take = checked(&TaskRef { task }, &before);
        let edit = steer(&change, &before);
        let mut short = db.frame(&t::STEER, &edit);
        short.args.pop();
        assert_eq!(
            db.deny(t::STEER, short, place()),
            pack_tasks::words::INPUT_UNREADABLE
        );
        if take_first {
            db.call(t::TAKE, take);
            db.moved(t::STEER, edit);
            assert_eq!(db.get(task).state, TaskState::Taken);
        } else {
            db.call(t::STEER, edit);
            db.moved(t::TAKE, take);
            assert_eq!(db.get(task).line, "Revised");
        }
    }
}

fn races(db: &mut Table) {
    for finishing in [false, true] {
        for program_first in [false, true] {
            let task = db.create();
            let attempt = db.take(task);
            let initial = db.cut(Some(task));
            let (old, _) = db.accept(task, &initial);
            let before = db.cut(Some(task));
            let submit = checked(&hand(task), &before);
            let (verb, op) = if finishing {
                (t::FINISH, checked(&finish(task, attempt), &before))
            } else {
                (t::GIVE_BACK, checked(&give(task, attempt), &before))
            };
            if program_first {
                let (replacement, _) = db.accept(task, &before);
                assert_ne!(old, replacement);
                db.moved(verb.clone(), op);
                let mut fresh = db.cut(Some(task));
                let mut stale = fresh.clone();
                stale["hand_in"] = json!(old);
                db.moved(
                    verb.clone(),
                    if finishing {
                        checked(&finish(task, attempt), &stale)
                    } else {
                        checked(&give(task, attempt), &stale)
                    },
                );
                db.moved(p::HAND_IN, checked(&hand(task), &stale));
                fresh["hand_in"] = Value::Null;
                db.moved(t::FINISH, checked(&finish(task, attempt), &fresh));
            } else {
                db.call(verb, op);
                db.moved(p::HAND_IN, submit);
                db.vault.reopen();
                let after = db.get(task);
                if finishing {
                    assert_eq!(after.state, TaskState::Done);
                    assert_eq!(after.result.unwrap().attempt, Some(attempt));
                } else {
                    // The maker's own take is also an owner assignment.
                    assert_eq!(after.state, TaskState::Assigned);
                    assert_eq!(json!(after.assignee), before["holder"]);
                    assert_eq!((after.holder, after.attempt), (None, None));
                    let next = db.take(task);
                    assert_ne!(next, attempt);
                    let fresh = db.cut(Some(task));
                    assert_eq!(fresh["holder"], before["holder"]);
                    assert_eq!(fresh["hand_in"], Value::Null);
                    let mut old_try = fresh.clone();
                    old_try["attempt"] = json!(attempt);
                    db.moved(p::HAND_IN, checked(&hand(task), &old_try));
                    let mut old_hand = fresh.clone();
                    old_hand["hand_in"] = json!(old);
                    db.moved(p::HAND_IN, checked(&hand(task), &old_hand));
                    db.moved(t::FINISH, checked(&finish(task, next), &old_hand));
                    db.accept(task, &fresh);
                }
            }
        }
    }
}

// A restore has a stamp of its own. Replacing just that slot would not
// advance the number of distinct commits in the program cut.
fn restored(db: &mut Table) {
    let task = db.create();
    let attempt = db.take(task);
    let first = db.cut(Some(task));
    let (accepted, _) = db.accept(task, &first);
    let args = hand(task);
    let restored: LandingSeen = db.vault.owner(
        p::RESTORE_LANDING,
        &RestoreLandingArgs {
            work: args.work.clone(),
            branch: args.branch.clone(),
            commit: "published".into(),
        },
        place(),
    );
    assert_eq!(restored.state, LandState::Landed);
    db.vault.reopen();
    let mut fresh = db.cut(Some(task));
    assert_eq!(fresh["hand_in"], Value::Null);
    db.moved(p::HAND_IN, checked(&args, &fresh));
    fresh["hand_in"] = json!(accepted);
    db.moved(t::FINISH, checked(&finish(task, attempt), &fresh));
}

fn steering(db: &mut Table) {
    let task = db.create();
    let attempt = db.take(task);
    let cut = db.cut(Some(task));
    let ask = db.ask(task);
    db.moved(p::HAND_IN, checked(&hand(task), &cut));
    let close = SteerArgs::Close {
        task,
        reason: "complete".into(),
    };
    let answer = SteerArgs::Answer {
        ask,
        text: "continue".into(),
    };
    let receipt = SteerArgs::DisposeTry {
        task,
        attempt,
        kind: TryDisposition::RowReceipt,
        reason: "reviewed".into(),
    };
    let q: Created = db.vault.owner(
        t::CREATE,
        &CreateArgs {
            brief: Brief {
                done_means: vec!["hold".into(), String::new()],
                ..Default::default()
            },
            open_to_take: Some(false),
            ..CreateArgs::line("q4")
        },
        place(),
    );
    let settle = SteerArgs::CloseWithDone {
        task: q.task,
        reason: "answered: proceed".into(),
        done_means: vec!["hold".into(), "proceed".into()],
    };
    let absence = db.cut(None);
    let held = db.cut(Some(task));
    let (_, seq) = db.accept(task, &held);
    let pause = PauseArgs {
        task,
        attempt,
        reason: "needs input".into(),
        head: hand(task).head,
        session: "review".into(),
        session_id: "session-one".into(),
        via: "kit/pause".into(),
        hand_in_seq: Some(seq),
    };
    db.moved(t::PAUSE, checked(&pause, &held));
    db.moved(t::CREATE, checked(&create(), &absence));
    for change in [&close, &receipt] {
        db.moved(t::STEER, steer(change, &held));
    }
    for change in [&answer, &settle] {
        db.moved(t::STEER, steer(change, &absence));
    }
    let fresh = db.cut(Some(task));
    db.call(t::STEER, steer(&receipt, &fresh));
    let after = db.cut(Some(task));
    assert_ne!(fresh, after);
    let product = db.product();
    db.call(t::STEER, steer(&receipt, &after));
    assert_eq!(product, db.product());
    assert_eq!(after, db.cut(Some(task)));
    let other = db.create();
    let second = db.take(other);
    let other_cut = db.cut(Some(other));
    let (_, first_other) = db.accept(other, &other_cut);
    assert_eq!((seq, first_other), (1, 1));
    let other_cut = db.cut(Some(other));
    let (_, other_seq) = db.accept(other, &other_cut);
    assert_eq!(other_seq, 2);
    let current = db.cut(Some(task));
    let wrong = PauseArgs {
        hand_in_seq: Some(other_seq),
        ..pause.clone()
    };
    db.moved(t::PAUSE, checked(&wrong, &current));
    malformed(db, t::PAUSE, wire(&pause), checked(&pause, &current));
    db.call(t::PAUSE, checked(&pause, &current));
    let paused = db.tries(task).pauses[0].id;
    let resume = SteerArgs::Resume {
        task,
        pause: paused,
    };
    let before_answer = db.cut(Some(task));
    let open = db.cut(Some(ask));
    db.call(t::STEER, steer(&answer, &open));
    db.moved(t::STEER, steer(&resume, &before_answer));
    let ready = db.cut(Some(task));
    db.call(t::STEER, steer(&resume, &ready));
    let pending = db.cut(Some(q.task));
    db.call(t::STEER, steer(&settle, &pending));
    let after = db.cut(Some(other));
    let (accepted, ordinal) = db.accept(other, &after);
    let ready = db.cut(Some(other));
    let mut unnamed = finish(other, second);
    unnamed.attempt = None;
    db.moved(t::FINISH, checked(&unnamed, &ready));
    let result = finish(other, second);
    malformed(db, t::FINISH, wire(&result), checked(&result, &ready));
    let mut published = checked(&result, &ready);
    let submitted = hand(other);
    published["verdict"] = json!({"repo":submitted.repo,"branch":submitted.branch,"head":submitted.head,"hand_in_seq":ordinal,"commit":"published revision","detail":"original event"});
    let mut wrong = published.clone();
    wrong["verdict"]["head"] = json!("another head");
    db.moved(t::FINISH, wrong);
    let mut wrong = published.clone();
    wrong["verdict"]["hand_in_seq"] = json!(ordinal - 1);
    db.moved(t::FINISH, wrong);
    let verdict: Verdict = serde_json::from_value(published["verdict"].clone()).unwrap();
    let evidence = wire(&(accepted, ordinal, verdict));
    let before = db.program(Some(other));
    db.call(t::FINISH, published);
    db.vault.reopen();
    assert_eq!(db.program(Some(other)), before);
    let result = db.get(other).result.unwrap();
    assert!(result.behind.is_some());
    assert_eq!(
        result.behind,
        Some(Id::of(
            pack_tasks::purposes::ROW,
            &[b"tasks.verdict", &evidence]
        ))
    );
    assert_eq!(db.get(q.task).result.unwrap().text, "answered: proceed");
    assert_eq!(
        db.questions().questions[0].answer.as_ref().unwrap().text,
        "continue"
    );
}

// Inject one unreadable peer response without changing either declaration,
// the Gate, or the program that computed the response.
struct BrokenRead<B>(B, Name);
impl<B: CompiledBody> CompiledBody for BrokenRead<B> {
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
        let mut answer = self.0.call(name, cx, view, input, core)?;
        if *name == self.1 && core.called_by_a_body() {
            answer.output.pop();
        }
        Ok(answer)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

fn unreadable() {
    let mut db = Table::open(
        pack_tasks::body(),
        BrokenRead(pack_program::body(), p::HAND_IN_CUT),
    );
    let expected = db.cut(None);
    let frame = db.frame(&t::CREATE, &checked(&create(), &expected));
    assert_eq!(
        db.deny(t::CREATE, frame, place()).as_str(),
        "tasks.moved_since_read"
    );
    for read in [t::LIST, t::GET] {
        let mut db = Table::open(BrokenRead(pack_tasks::body(), read), pack_program::body());
        let task = db.create();
        db.take(task);
        let before = db.cut(Some(task));
        db.moved(p::HAND_IN, checked(&hand(task), &before));
    }
}

#[test]
fn guarded_table() {
    let mut db = Table::open(pack_tasks::body(), pack_program::body());
    wire_and_reads(&mut db);
    competing_takes(&mut db);
    races(&mut db);
    steering(&mut db);
    restored(&mut db);
    unreadable();
}

#[test]
fn member_hand_in_cut_and_prior_dispose_try() {
    let mut db = Table::open(pack_tasks::body(), pack_program::body());
    db.vault.never_ask_for_reversible_work();
    let owner: Id = db.vault.owner_person().into();

    let program_decl = pack_program::declaration();
    let member_preset = program_decl
        .words
        .role_presets
        .iter()
        .find(|preset| preset.role == core_pack_api::decls::grant::roles::MEMBER)
        .expect("pack-program declares a MEMBER role preset");
    assert!(member_preset.powers.contains(&p::HAND_IN_CUT));

    // 1. Non-owner MEMBER direct `program.hand_in_cut` & Owner-only table-cut boundary.
    let member = db.vault.let_in("Member", Some(place()));

    let member_hand_in_cut = |db: &mut Table, target: Option<Id>| -> HandInCutSeen {
        let args = HandInCutArgs {
            work: target.map(|task| task.to_hex()),
        };
        let (output, _) = done(
            db.vault
                .call_as(&member.key, p::HAND_IN_CUT, &args, place()),
            &p::HAND_IN_CUT,
        );
        decode(&output)
    };

    assert_eq!(member_hand_in_cut(&mut db, None), db.program(None));

    let task = db.create();
    let attempt = db.take(task);
    let before_accept = db.cut(Some(task));
    let (proof_id, seq) = db.accept(task, &before_accept);

    let place_seen = member_hand_in_cut(&mut db, None);
    let owner_place_seen = db.program(None);
    assert_eq!(place_seen, owner_place_seen);
    assert!(place_seen.cut.revision > 0);
    assert!(place_seen.history.is_none());
    assert!(place_seen.current.is_none());

    let task_seen = member_hand_in_cut(&mut db, Some(task));
    let owner_task_seen = db.program(Some(task));
    assert_eq!(task_seen, owner_task_seen);
    let history = task_seen.history.as_ref().expect("task-scoped history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, proof_id);
    assert_eq!(history[0].attempt, attempt);
    assert_eq!(task_seen.current.as_ref().map(|p| p.id), Some(proof_id));

    for query in [
        ListQuery {
            cut: true,
            ..Default::default()
        },
        ListQuery {
            stamp_only: true,
            ..Default::default()
        },
    ] {
        let before_product = db.product();
        let refusal = refused(db.vault.call_as(&member.key, t::LIST, &query, place()));
        assert_eq!(refusal.word.as_str(), "tasks.not_owner");
        assert_eq!(before_product, db.product());
    }

    let untaken = db.create();
    let cut_none = db.cut(None);
    let cut_untaken = db.cut(Some(untaken));
    let cut_taken = db.cut(Some(task));
    let pause_args = PauseArgs {
        task,
        attempt,
        reason: "hold for review".into(),
        head: hand(task).head,
        session: "review".into(),
        session_id: "member-check".into(),
        via: "kit/pause".into(),
        hand_in_seq: Some(seq),
    };
    for (verb, args) in [
        (t::CREATE, checked(&create(), &cut_none)),
        (t::TAKE, checked(&TaskRef { task: untaken }, &cut_untaken)),
        (t::GIVE_BACK, checked(&give(task, attempt), &cut_taken)),
        (t::PAUSE, checked(&pause_args, &cut_taken)),
        (t::FINISH, checked(&finish(task, attempt), &cut_taken)),
    ] {
        let before_product = db.product();
        let before_cut = db.cut(Some(task));
        let frame = db.frame(&verb, &args);
        let refusal = refused(db.vault.call(Some(member.key), verb, frame, place()));
        assert_eq!(refusal.word.as_str(), "tasks.moved_since_read");
        assert_eq!(before_product, db.product());
        assert_eq!(before_cut, db.cut(Some(task)));
    }

    let fresh_taken = db.cut(Some(task));
    db.call(t::FINISH, checked(&finish(task, attempt), &fresh_taken));
    assert_eq!(db.get(task).state, TaskState::Done);
    let fresh_untaken = db.cut(Some(untaken));
    let untaken_attempt: Moved = serde_json::from_value(
        db.call(t::TAKE, checked(&TaskRef { task: untaken }, &fresh_untaken)),
    )
    .unwrap();
    assert_eq!(untaken_attempt.state, TaskState::Taken);
    assert!(untaken_attempt.attempt.is_some());

    // 2. Checked `DisposeTry` on a prior counted try while a later try stands open.
    let multi = db.create();
    let attempt_1 = db.take(multi);
    let while_try_1_open = db.cut(Some(multi));
    assert_eq!(while_try_1_open["attempt"], json!(attempt_1));
    db.call(
        t::GIVE_BACK,
        checked(&give(multi, attempt_1), &while_try_1_open),
    );
    let attempt_2 = db.take(multi);
    assert_ne!(attempt_1, attempt_2);

    let seen_open = db.get(multi);
    assert_eq!(seen_open.state, TaskState::Taken);
    assert_eq!(seen_open.holder, Some(owner));
    assert_eq!(seen_open.attempt, Some(attempt_2));

    let fresh_open = db.cut(Some(multi));
    assert_eq!(fresh_open["attempt"], json!(attempt_2));

    let mut stale_attempt = fresh_open.clone();
    stale_attempt["attempt"] = json!(attempt_1);
    for (kind, reason) in [
        (TryDisposition::Continued, "stale continued"),
        (TryDisposition::RowReceipt, "stale receipt"),
        (TryDisposition::RefusedStart, "stale refused"),
    ] {
        let dispose = SteerArgs::DisposeTry {
            task: multi,
            attempt: attempt_1,
            kind,
            reason: reason.into(),
        };
        db.moved(t::STEER, steer(&dispose, &stale_attempt));
        db.moved(t::STEER, steer(&dispose, &while_try_1_open));
    }
    assert!(db.tries(multi).dispositions.is_empty());

    let unknown_dispose = SteerArgs::DisposeTry {
        task: multi,
        attempt: id(b"uncounted-try"),
        kind: TryDisposition::RowReceipt,
        reason: "unknown try".into(),
    };
    let unknown_frame = db.frame(&t::STEER, &steer(&unknown_dispose, &fresh_open));
    assert_eq!(
        db.deny(t::STEER, unknown_frame, place()).as_str(),
        "tasks.closed_try"
    );

    let cases = [
        (TryDisposition::Continued, "continued on second try"),
        (TryDisposition::RowReceipt, "receipt recorded for first try"),
        (TryDisposition::RefusedStart, "prior try start refused"),
    ];
    let mut previous_cut: Option<Value> = None;
    for (index, (kind, reason)) in cases.iter().enumerate() {
        let dispose = SteerArgs::DisposeTry {
            task: multi,
            attempt: attempt_1,
            kind: *kind,
            reason: (*reason).into(),
        };
        if let Some(stale_cut) = &previous_cut {
            db.moved(t::STEER, steer(&dispose, stale_cut));
        }
        let fresh = db.cut(Some(multi));
        assert_eq!(fresh["attempt"], json!(attempt_2));
        let steered: Steered =
            serde_json::from_value(db.call(t::STEER, steer(&dispose, &fresh))).unwrap();
        assert_eq!(steered.task, multi);
        assert_eq!(steered.state, TaskState::Taken);

        let after = db.get(multi);
        assert_eq!(after.state, TaskState::Taken);
        assert_eq!(after.holder, Some(owner));
        assert_eq!(after.attempt, Some(attempt_2));

        let dispositions = db.tries(multi).dispositions;
        assert_eq!(dispositions.len(), index + 1);
        assert!(dispositions.iter().any(|entry| {
            entry.attempt == attempt_1
                && entry.kind == *kind
                && entry.by == owner
                && entry.reason == *reason
        }));
        previous_cut = Some(fresh);
    }

    let before_hi = db.cut(Some(multi));
    let (proof_2, _) = db.accept(multi, &before_hi);
    let after_hi = db.cut(Some(multi));
    assert_eq!(after_hi["attempt"], json!(attempt_2));
    assert_eq!(after_hi["hand_in"], json!(proof_2));

    let extra_receipt = SteerArgs::DisposeTry {
        task: multi,
        attempt: attempt_1,
        kind: TryDisposition::RowReceipt,
        reason: "post-hand-in receipt".into(),
    };
    let mut stale_hand_in = after_hi.clone();
    stale_hand_in["hand_in"] = Value::Null;
    db.moved(t::STEER, steer(&extra_receipt, &stale_hand_in));

    let steered: Steered =
        serde_json::from_value(db.call(t::STEER, steer(&extra_receipt, &after_hi))).unwrap();
    assert_eq!(steered.task, multi);
    assert_eq!(steered.state, TaskState::Taken);

    db.vault.reopen();
    let after_reopen = db.get(multi);
    assert_eq!(after_reopen.state, TaskState::Taken);
    assert_eq!(after_reopen.holder, Some(owner));
    assert_eq!(after_reopen.attempt, Some(attempt_2));
    let final_dispositions = db.tries(multi).dispositions;
    assert_eq!(final_dispositions.len(), 4);
    assert!(
        final_dispositions
            .iter()
            .all(|entry| entry.attempt == attempt_1)
    );
    assert_eq!(db.program(Some(multi)).current.map(|p| p.id), Some(proof_2));
}
