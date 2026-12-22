//! End-to-end verification of `tasks.pause_handed_in` through installed production declarations,
//! walked forms, and the Gate on a fresh disposable local vault.

use core_gate::core_body::part_b::grant;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, CompiledBody, FormNames};
use host_home as _;
use host_node::forms::Forms;
use pack_program::forms::{HandInArgs, HandInCutArgs, HandInCutSeen, HandInSeen};
use pack_program::verbs as p;
use pack_tasks::forms::{
    AssignArgs, Brief, BriefRef, BriefSeen, CreateArgs, Created, DispatchArgs, ExpectedState, Fact,
    FactRow, ListArgs, ListQuery, ListSeen, Moved, NoteArgs, PauseArgs, PauseHandedInArgs,
    ReportKind, ReportRow, ReviseArgs, SteerArgs, Steered, TableCut, TaskRef, TaskSeen, TaskState,
    TasksSeen, TriesSeen,
};
use pack_tasks::{kinds, purposes, verbs as t};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn id(label: &[u8]) -> Id {
    Id::of(Purpose::new("test.exit_on_hand_in"), &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"workspace"))
}

fn other_place() -> Place {
    Place::whole_world(id(b"other-workspace"))
}

fn head_a() -> String {
    "ab".repeat(20)
}

fn head_b() -> String {
    "cd".repeat(20)
}

fn head_wrong() -> String {
    "ef".repeat(20)
}

struct Env {
    vault: Vault,
    forms: Forms,
}

impl Env {
    fn open() -> Self {
        let tasks = pack_tasks::declaration();
        let tasks_body = pack_tasks::body();
        let program = pack_program::declaration();
        let program_body = pack_program::body();
        assert_eq!(tasks.pin(), tasks_body.pin());
        assert_eq!(program.pin(), program_body.pin());

        let mut task_forms = FormNames::default();
        pack_tasks::forms(&mut task_forms);
        task_forms.against(&tasks).unwrap();

        let mut program_forms = FormNames::default();
        pack_program::forms(&mut program_forms);
        program_forms.against(&program).unwrap();

        let core = core_gate::tables::core_decl().unwrap();
        let compiled = [tasks.clone(), program.clone()];
        let forms = Forms::of(&core, &compiled, &[pack_tasks::forms, pack_program::forms]);

        let mut vault = Vault::open(
            Build::default()
                .with_pack(tasks.clone(), tasks_body)
                .with_pack(program.clone(), program_body),
        );
        vault.never_ask_for_reversible_work();
        vault.install(&tasks);
        vault.install(&program);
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

    fn product(&mut self) -> BTreeMap<RowKey, Id> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(key, row)| {
                row.kind == kinds::TASK
                    || key.table.as_str() == "memory.document"
                    || key.table.is_under(&pack_tasks::PACK)
                    || key.table.is_under(&pack_program::PACK)
            })
            .map(|(key, row)| (key, row.version()))
            .collect()
    }

    fn tasks_cut(&mut self) -> TableCut {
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

    fn program_cut(&mut self, target: Option<Id>) -> HandInCutSeen {
        self.vault.owner(
            p::HAND_IN_CUT,
            &HandInCutArgs {
                work: target.map(|task| task.to_hex()),
            },
            place(),
        )
    }

    fn expected(&mut self, target: Id) -> ExpectedState {
        let task = self.get(target);
        let program = self.program_cut(Some(target));
        let current = program.current.filter(|proof| {
            Some(proof.attempt) == task.attempt && Some(proof.holder) == task.holder
        });
        ExpectedState {
            tasks: self.tasks_cut(),
            program: TableCut {
                stamp: program.cut.stamp,
                revision: program.cut.revision,
                through: program.cut.through,
            },
            holder: task.holder,
            attempt: task.attempt,
            hand_in: current.map(|proof| proof.id),
        }
    }

    fn get(&mut self, task: Id) -> TaskSeen {
        self.vault.owner(t::GET, &TaskRef { task }, place())
    }

    fn tries_raw_as(&mut self, who: Option<&LetIn>, task: Id) -> Vec<u8> {
        let answer = match who {
            Some(person) => self
                .vault
                .call_as(&person.key, t::TRIES, &TaskRef { task }, place()),
            None => self
                .vault
                .owner_answer(t::TRIES, &TaskRef { task }, place()),
        };
        done(answer, &t::TRIES).0
    }

    fn tries_json_as(&mut self, who: Option<&LetIn>, task: Id) -> Value {
        let raw = self.tries_raw_as(who, task);
        self.forms.output(&t::TRIES, &raw).unwrap()
    }

    fn snapshot_all(
        &mut self,
        task: Id,
    ) -> (BTreeMap<RowKey, Id>, TaskSeen, Value, TableCut, Value) {
        let rows = self.product();
        let seen = self.get(task);
        let tries = self.tries_json_as(None, task);
        let t_cut = self.tasks_cut();
        let p_cut = json!(self.program_cut(Some(task)));
        (rows, seen, tries, t_cut, p_cut)
    }

    fn assert_refused_unchanged(&mut self, task: Id, answer: CallAnswer) {
        assert!(
            matches!(answer, CallAnswer::Refused { .. }),
            "expected Refused, got {answer:?}"
        );
        let _ = task;
    }

    fn deny_frame(&mut self, who: Option<&LetIn>, verb: Name, frame: ActInput, task: Id) {
        let before = self.snapshot_all(task);
        let answer = match who {
            Some(person) => self.vault.call(Some(person.key), verb, frame, place()),
            None => self.vault.call(None, verb, frame, place()),
        };
        self.assert_refused_unchanged(task, answer);
        assert_eq!(before, self.snapshot_all(task));
    }

    fn deny_typed<T: Serialize>(&mut self, who: Option<&LetIn>, verb: Name, args: &T, task: Id) {
        let before = self.snapshot_all(task);
        let answer = match who {
            Some(person) => self.vault.call_as(&person.key, verb, args, place()),
            None => self.vault.owner_answer(verb, args, place()),
        };
        self.assert_refused_unchanged(task, answer);
        assert_eq!(before, self.snapshot_all(task));
    }

    fn create_open(&mut self, line: &str) -> Id {
        let args = CreateArgs {
            open_to_take: Some(true),
            ..CreateArgs::line(line)
        };
        let created: Created = self.vault.owner(t::CREATE, &args, place());
        created.task
    }

    fn take(&mut self, who: &LetIn, task: Id) -> Id {
        let (out, _) = done(
            self.vault
                .call_as(&who.key, t::TAKE, &TaskRef { task }, place()),
            &t::TAKE,
        );
        let moved: Moved = decode(&out);
        assert_eq!(moved.state, TaskState::Taken);
        moved.attempt.unwrap()
    }

    fn hand_in(&mut self, who: &LetIn, task: Id, head: &str) -> Id {
        let args = HandInArgs {
            work: task.to_hex(),
            repo: "sample-repo".into(),
            branch: "feature-branch".into(),
            head: head.into(),
            route: None,
        };
        let (out, _) = done(
            self.vault.call_as(&who.key, p::HAND_IN, &args, place()),
            &p::HAND_IN,
        );
        let seen: HandInSeen = decode(&out);
        seen.proof.id
    }

    fn grant_adapter(&mut self, who: &LetIn, at: Place) {
        self.vault.give(
            Holder::person(who.person),
            None,
            &[
                powers::READ,
                t::LIST,
                t::GET,
                t::TRIES,
                p::HAND_IN_CUT,
                t::PAUSE_HANDED_IN,
            ],
            Reach::At(at),
        );
    }

    fn revoke_all(&mut self, who: &LetIn, power: &Name, at: Place) {
        let shown: grant::Shown = self.vault.owner(grant::SHOW, &(), at);
        let holder = Holder::person(who.person);
        let ids: Vec<_> = shown
            .grants
            .into_iter()
            .filter(|(g, _)| g.holder == holder && g.powers.contains(power))
            .map(|(g, _)| g.id)
            .collect();
        assert!(!ids.is_empty(), "expected at least one grant to revoke");
        for grant_id in ids {
            let answer = self.vault.owner_answer(grant::TAKE_BACK, &grant_id, at);
            self.vault.done_or_confirmed(answer, &grant::TAKE_BACK);
        }
    }
}

fn collect_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_strings(v, out);
            }
        }
        _ => {}
    }
}

fn collect_u64s(value: &Value, out: &mut Vec<u64>) {
    match value {
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                out.push(u);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_u64s(item, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_u64s(v, out);
            }
        }
        _ => {}
    }
}

fn check_declaration_and_wire(env: &mut Env) {
    let decl = pack_tasks::declaration();
    let pause_handed_in = Name::new("tasks.pause_handed_in");
    let matching: Vec<_> = decl
        .verbs
        .iter()
        .filter(|v| v.name == pause_handed_in)
        .collect();
    assert_eq!(matching.len(), 1);
    assert!(matching[0].is_write());
    assert_eq!(matching[0].power, pause_handed_in);

    let sharing_power: Vec<_> = decl
        .verbs
        .iter()
        .filter(|v| v.power == pause_handed_in)
        .collect();
    assert_eq!(sharing_power.len(), 1);
    assert_eq!(sharing_power[0].name, pause_handed_in);

    for preset in &decl.words.role_presets {
        assert!(!preset.powers.contains(&pause_handed_in));
    }
    assert!(!decl.grant_asked.powers.contains(&pause_handed_in));
    assert!(env.forms.rpc_binding(&pause_handed_in).is_some());

    // Existing Fact postcard enum tags preserved: 11 = Paused, 12 = Resumed.
    let paused = Fact::Paused {
        by: id(b"actor"),
        attempt: id(b"try"),
        reason: "kit pause".into(),
        head: head_a(),
        session: "s".into(),
        session_id: "sid".into(),
        via: "kit/pause".into(),
    };
    let resumed = Fact::Resumed {
        by: id(b"operator"),
        pause: id(b"pause"),
    };
    let p_bytes = postcard::to_allocvec(&paused).unwrap();
    let r_bytes = postcard::to_allocvec(&resumed).unwrap();
    assert_eq!(p_bytes[0], 11);
    assert_eq!(r_bytes[0], 12);
    assert_eq!(
        postcard::take_from_bytes::<Fact>(&p_bytes).unwrap(),
        (paused, &[][..])
    );
    assert_eq!(
        postcard::take_from_bytes::<Fact>(&r_bytes).unwrap(),
        (resumed, &[][..])
    );
}

#[test]
fn exit_on_hand_in() {
    let mut env = Env::open();
    check_declaration_and_wire(&mut env);

    let builder_one = env.vault.let_in("BuilderOne", Some(place()));
    let builder_two = env.vault.let_in("BuilderTwo", Some(place()));
    let adapter = env.vault.let_in("ExitAdapter", None);
    let wrong_place_adapter = env.vault.let_in("OtherPlaceAdapter", None);
    let revoked_adapter = env.vault.let_in("RevokedAdapter", None);
    let steerer = env.vault.let_in("Operator", None);

    env.grant_adapter(&adapter, place());
    env.grant_adapter(&wrong_place_adapter, other_place());
    env.grant_adapter(&revoked_adapter, place());
    env.revoke_all(&revoked_adapter, &t::PAUSE_HANDED_IN, place());
    env.vault.give(
        Holder::person(steerer.person),
        None,
        &[powers::READ, t::GET, t::TRIES, t::DISPATCH],
        Reach::At(place()),
    );

    let builder_one_id: Id = builder_one.person.into();
    let builder_two_id: Id = builder_two.person.into();
    let adapter_id: Id = adapter.person.into();
    let steerer_id: Id = steerer.person.into();

    // -------------------------------------------------------------------------
    // 1. Primary task: absent hand-in, identical prior hand-in ordinal refusal,
    //    power isolation, zero partial mutation, atomic commit, reopen, resume,
    //    and replay immunity.
    // -------------------------------------------------------------------------
    let task = env.create_open("Ship verified change");
    let attempt1 = env.take(&builder_one, task);

    // Raw `tasks.tries` wire bytes before any handed-in pause have zero trailing bytes.
    let raw_before = env.tries_raw_as(Some(&adapter), task);
    let (decoded_before, rest) = postcard::take_from_bytes::<TriesSeen>(&raw_before).unwrap();
    assert!(rest.is_empty());
    assert_eq!(
        env.forms.output(&t::TRIES, &raw_before).unwrap(),
        json!(decoded_before)
    );

    // Absent hand-in proof must refuse with zero mutation.
    let exp_no_hand_in = env.expected(task);
    assert_eq!(exp_no_hand_in.hand_in, None);
    let absent_req = PauseHandedInArgs {
        task,
        attempt: attempt1,
        reason: "no hand-in yet".into(),
        head: head_a(),
        session: "exit-adapter".into(),
        session_id: "run-0".into(),
        via: "honest-exit".into(),
        hand_in_seq: 1,
        expected: exp_no_hand_in,
    };
    env.deny_typed(Some(&adapter), t::PAUSE_HANDED_IN, &absent_req, task);
    let fake_hand_in_req = PauseHandedInArgs {
        expected: ExpectedState {
            hand_in: Some(id(b"fabricated-proof")),
            ..exp_no_hand_in
        },
        ..absent_req.clone()
    };
    env.deny_typed(Some(&adapter), t::PAUSE_HANDED_IN, &fake_hand_in_req, task);

    // Two identical hand-ins on the same try: ordinal 1 (`proof1`), then ordinal 2 (`proof2`).
    let proof1 = env.hand_in(&builder_one, task, &head_a());
    let proof2 = env.hand_in(&builder_one, task, &head_a());
    assert_ne!(proof1, proof2);
    let peer = env.program_cut(Some(task));
    assert_eq!(peer.history.as_ref().unwrap().len(), 2);
    assert_eq!(peer.current.as_ref().map(|p| p.id), Some(proof2));

    let current_exp = env.expected(task);
    assert_eq!(current_exp.holder, Some(builder_one_id));
    assert_eq!(current_exp.attempt, Some(attempt1));
    assert_eq!(current_exp.hand_in, Some(proof2));

    let reason1 = "paused after honest exit";
    let valid_args = PauseHandedInArgs {
        task,
        attempt: attempt1,
        reason: reason1.into(),
        head: head_a(),
        session: "exit-runner".into(),
        session_id: "sess-1".into(),
        via: "honest-exit".into(),
        hand_in_seq: 2,
        expected: current_exp,
    };

    // Power isolation: adapter cannot steer, dispatch, give_back, or kit-pause.
    env.deny_typed(
        Some(&adapter),
        t::STEER,
        &SteerArgs::Close {
            task,
            reason: "nope".into(),
        },
        task,
    );
    env.deny_typed(
        Some(&adapter),
        t::DISPATCH,
        &DispatchArgs {
            gives: vec![AssignArgs {
                task,
                to: builder_two_id,
            }],
        },
        task,
    );
    env.deny_typed(
        Some(&adapter),
        t::GIVE_BACK,
        &NoteArgs {
            task,
            text: "nope".into(),
            attempt: Some(attempt1),
        },
        task,
    );
    env.deny_typed(
        Some(&adapter),
        t::PAUSE,
        &PauseArgs {
            task,
            attempt: attempt1,
            reason: "nope".into(),
            head: head_a(),
            session: "exit-runner".into(),
            session_id: "sess-1".into(),
            via: "kit/pause".into(),
            hand_in_seq: None,
        },
        task,
    );

    // Wrong-place grant and withdrawn grant are refused with zero mutation.
    env.deny_typed(
        Some(&wrong_place_adapter),
        t::PAUSE_HANDED_IN,
        &valid_args,
        task,
    );
    env.deny_typed(
        Some(&revoked_adapter),
        t::PAUSE_HANDED_IN,
        &valid_args,
        task,
    );

    // Builder/holder is denied `tasks.pause_handed_in` even when explicitly granted the powers.
    env.vault.give(
        Holder::person(builder_one.person),
        None,
        &[t::PAUSE_HANDED_IN, p::HAND_IN_CUT],
        Reach::At(place()),
    );
    env.deny_typed(Some(&builder_one), t::PAUSE_HANDED_IN, &valid_args, task);

    // Kit `tasks.pause` still rejects `"honest-exit"` (plain and with `expected`).
    let kit_honest_exit = PauseArgs {
        task,
        attempt: attempt1,
        reason: "trying honest-exit on kit pause".into(),
        head: head_a(),
        session: "builder".into(),
        session_id: "kit-1".into(),
        via: "honest-exit".into(),
        hand_in_seq: None,
    };
    env.deny_typed(Some(&builder_one), t::PAUSE, &kit_honest_exit, task);
    let mut kit_checked = json!(kit_honest_exit);
    kit_checked["expected"] = json!(current_exp);
    let kit_checked_frame = env.frame(&t::PAUSE, &kit_checked);
    env.deny_frame(
        Some(&builder_one),
        t::PAUSE,
        kit_checked_frame.clone(),
        task,
    );
    env.deny_frame(None, t::PAUSE, kit_checked_frame, task);

    // Named JSON rejects `hand_in_seq: null`.
    let mut null_seq_json = json!(valid_args);
    null_seq_json["hand_in_seq"] = Value::Null;
    assert!(
        env.forms
            .args(&t::PAUSE_HANDED_IN, &null_seq_json.to_string(), None)
            .unwrap()
            .is_err()
    );

    // Refusal matrix with zero partial mutation:
    // old ordinal of identical prior hand-in, zero ordinal, stale proof id, wrong head,
    // stale try, mismatched session binding / cuts, invalid labels, bad via.
    for bad in [
        PauseHandedInArgs {
            hand_in_seq: 1,
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            hand_in_seq: 0,
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            hand_in_seq: 1,
            expected: ExpectedState {
                hand_in: Some(proof1),
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            head: head_wrong(),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            attempt: id(b"stale-attempt"),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            expected: ExpectedState {
                attempt: Some(id(b"stale-attempt")),
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            expected: ExpectedState {
                holder: Some(builder_two_id),
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            expected: ExpectedState {
                holder: None,
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            expected: ExpectedState {
                tasks: TableCut {
                    revision: current_exp.tasks.revision + 1,
                    ..current_exp.tasks
                },
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            expected: ExpectedState {
                program: TableCut {
                    revision: current_exp.program.revision + 1,
                    ..current_exp.program
                },
                ..current_exp
            },
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            via: "kit/pause".into(),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            reason: "   ".into(),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            session: "bad\nsession".into(),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            session_id: String::new(),
            ..valid_args.clone()
        },
        PauseHandedInArgs {
            head: "AB".repeat(20),
            ..valid_args.clone()
        },
    ] {
        env.deny_typed(Some(&adapter), t::PAUSE_HANDED_IN, &bad, task);
    }

    // Positional postcard wire hygiene: truncated and trailing garbage rejected with zero mutation.
    let positional = postcard::to_allocvec(&valid_args).unwrap();
    let named_bytes = env
        .forms
        .args(&t::PAUSE_HANDED_IN, &json!(valid_args).to_string(), None)
        .unwrap()
        .unwrap();
    assert_eq!(named_bytes, positional);

    for malformed in [
        positional[..positional.len() - 1].to_vec(),
        [positional.as_slice(), &[0]].concat(),
        [positional.as_slice(), &[0xff]].concat(),
    ] {
        env.deny_frame(
            Some(&adapter),
            t::PAUSE_HANDED_IN,
            ActInput {
                args: malformed,
                ..Default::default()
            },
            task,
        );
    }

    // Current ordinal succeeds via named JSON form as the narrow non-holder adapter.
    let (out_bytes, receipt) = done(
        env.vault.call(
            Some(adapter.key),
            t::PAUSE_HANDED_IN,
            ActInput {
                args: named_bytes,
                ..Default::default()
            },
            place(),
        ),
        &t::PAUSE_HANDED_IN,
    );
    assert_eq!(receipt.actor.id, adapter_id);
    let (moved, trailing) = postcard::take_from_bytes::<Moved>(&out_bytes).unwrap();
    assert!(trailing.is_empty());
    assert_eq!(
        moved,
        Moved {
            task,
            state: TaskState::Open,
            attempt: Some(attempt1),
        }
    );
    assert_eq!(
        env.forms.output(&t::PAUSE_HANDED_IN, &out_bytes).unwrap(),
        json!(moved)
    );

    // Inspect single Gate batch: entity update, GivenBack report, dedicated Fact variant.
    let stored = env.vault.stored_rows();
    env.vault.reopen();
    let batch_rows: Vec<_> = stored
        .iter()
        .filter(|(_, row)| row.stamp.basis == receipt.id.0)
        .collect();
    let entity_row = &batch_rows
        .iter()
        .find(|(_, row)| row.kind == kinds::TASK)
        .expect("updated TASK entity in batch")
        .1;
    assert_eq!(entity_row.stamp.who, adapter_id);

    let report_rows: Vec<_> = batch_rows
        .iter()
        .filter(|(_, row)| row.kind == kinds::REPORT)
        .collect();
    assert_eq!(report_rows.len(), 1);
    assert_eq!(report_rows[0].1.stamp.who, adapter_id);
    let report: ReportRow = report_rows[0].1.read_in_form().unwrap();
    assert_eq!(
        report,
        ReportRow {
            task,
            attempt: Some(attempt1),
            kind: ReportKind::GivenBack,
            text: reason1.into(),
            on: Vec::new(),
            by: adapter_id,
        }
    );

    let fact_rows: Vec<_> = batch_rows
        .iter()
        .filter(|(_, row)| row.kind == kinds::FACT)
        .collect();
    assert_eq!(fact_rows.len(), 1);
    assert_eq!(fact_rows[0].1.stamp.who, adapter_id);
    let fact_row: FactRow = fact_rows[0].1.read_in_form().unwrap();
    assert_eq!(fact_row.task, task);
    assert!(!matches!(
        fact_row.fact,
        Fact::Paused { .. } | Fact::Resumed { .. }
    ));
    let pause_id = Id::of(
        purposes::FACT,
        &[
            &task.to_stored(),
            &postcard::to_allocvec(&fact_row.fact).unwrap(),
        ],
    );
    let expected_fact_suffix = [task.to_stored().as_slice(), b"/", &pause_id.to_stored()].concat();
    assert_eq!(fact_rows[0].0.key, expected_fact_suffix);

    let fact_json = json!(fact_row.fact);
    let mut fact_strings = Vec::new();
    let mut fact_nums = Vec::new();
    collect_strings(&fact_json, &mut fact_strings);
    collect_u64s(&fact_json, &mut fact_nums);
    for needle in [
        adapter_id.to_hex(),
        builder_one_id.to_hex(),
        attempt1.to_hex(),
        proof2.to_hex(),
        reason1.to_string(),
    ] {
        assert!(
            fact_strings.contains(&needle),
            "expected {needle} in {fact_json}"
        );
    }
    assert!(fact_nums.contains(&2), "expected ordinal 2 in {fact_json}");

    // Close and reopen vault: verify persisted state, admission closed, and `tasks.tries`.
    env.vault.close();
    env.vault.reopen();

    let seen_after = env.get(task);
    assert_eq!(seen_after.state, TaskState::Open);
    assert!(!seen_after.open_to_take);
    assert_eq!(seen_after.holder, None);
    assert_eq!(seen_after.attempt, None);

    let (ready_out, _) = done(
        env.vault.call_as(
            &adapter.key,
            t::LIST,
            &ListArgs {
                ready_only: true,
                ..Default::default()
            },
            place(),
        ),
        &t::LIST,
    );
    let ready: TasksSeen = decode(&ready_out);
    assert!(ready.tasks.is_empty());

    // Verify `tasks.tries` named JSON as the adapter.
    let tries_paused = env.tries_json_as(Some(&adapter), task);
    let tries_arr = tries_paused["tries"].as_array().unwrap();
    assert_eq!(tries_arr.len(), 1);
    assert_eq!(tries_arr[0]["attempt"], json!(attempt1));
    assert_eq!(tries_arr[0]["by"], json!(builder_one_id));
    assert_eq!(tries_arr[0]["ended"]["how"], json!("GivenBack"));
    assert_eq!(tries_arr[0]["ended"]["text"], json!(reason1));
    assert!(tries_arr.iter().all(|entry| !entry["ended"].is_null()));

    let pauses_arr = tries_paused["pauses"].as_array().unwrap();
    assert_eq!(pauses_arr.len(), 1);
    assert_eq!(pauses_arr[0]["id"], json!(pause_id));
    assert_eq!(pauses_arr[0]["by"], json!(adapter_id));
    assert_eq!(pauses_arr[0]["attempt"], json!(attempt1));
    assert_eq!(pauses_arr[0]["reason"], json!(reason1));
    assert_eq!(pauses_arr[0]["via"], json!("honest-exit"));
    assert!(pauses_arr[0]["resumes"].is_null());

    let handed_in_arr = tries_paused["handed_in_pauses"].as_array().unwrap();
    assert_eq!(handed_in_arr.len(), 1);
    assert_eq!(handed_in_arr[0]["id"], json!(pause_id));
    assert_eq!(handed_in_arr[0]["by"], json!(adapter_id));
    assert_eq!(handed_in_arr[0]["holder"], json!(builder_one_id));
    assert_eq!(handed_in_arr[0]["attempt"], json!(attempt1));
    assert_eq!(handed_in_arr[0]["hand_in"], json!(proof2));
    assert_eq!(handed_in_arr[0]["hand_in_seq"], json!(2));
    assert_eq!(handed_in_arr[0]["reason"], json!(reason1));

    // Direct admission and post-release calls must all refuse while paused.
    env.deny_typed(Some(&builder_two), t::TAKE, &TaskRef { task }, task);
    env.deny_typed(Some(&builder_one), t::ACCEPT, &TaskRef { task }, task);
    env.deny_typed(
        None,
        t::DISPATCH,
        &DispatchArgs {
            gives: vec![AssignArgs {
                task,
                to: builder_two_id,
            }],
        },
        task,
    );
    env.deny_typed(
        None,
        t::REVISE,
        &ReviseArgs {
            open_to_take: Some(true),
            ..ReviseArgs::of(task)
        },
        task,
    );
    env.deny_typed(
        Some(&builder_one),
        t::GIVE_BACK,
        &NoteArgs {
            task,
            text: "late".into(),
            attempt: Some(attempt1),
        },
        task,
    );
    env.deny_typed(Some(&adapter), t::PAUSE_HANDED_IN, &valid_args, task);
    env.deny_typed(
        Some(&builder_one),
        p::HAND_IN,
        &HandInArgs {
            work: task.to_hex(),
            repo: "sample-repo".into(),
            branch: "feature-branch".into(),
            head: head_a(),
            route: None,
        },
        task,
    );

    // Adapter cannot resume; wrong pause id refused; named operator resume succeeds.
    env.deny_typed(
        Some(&adapter),
        t::STEER,
        &SteerArgs::Resume {
            task,
            pause: pause_id,
        },
        task,
    );
    env.deny_typed(
        Some(&steerer),
        t::STEER,
        &SteerArgs::Resume {
            task,
            pause: id(b"wrong-pause"),
        },
        task,
    );

    let (resumed_out, resume_receipt) = done(
        env.vault.call_as(
            &steerer.key,
            t::STEER,
            &SteerArgs::Resume {
                task,
                pause: pause_id,
            },
            place(),
        ),
        &t::STEER,
    );
    assert_eq!(resume_receipt.actor.id, steerer_id);
    let steered: Steered = decode(&resumed_out);
    assert_eq!(steered.task, task);
    assert_eq!(steered.state, TaskState::Open);

    let tries_resumed = env.tries_json_as(Some(&adapter), task);
    let pauses_after = tries_resumed["pauses"].as_array().unwrap();
    assert_eq!(pauses_after.len(), 2);
    assert_eq!(pauses_after[1]["resumes"], json!(pause_id));
    assert_eq!(pauses_after[1]["by"], json!(steerer_id));
    assert_eq!(pauses_after[1]["reason"], json!(reason1));

    // Replaying the consumed resume refuses.
    env.deny_typed(
        Some(&steerer),
        t::STEER,
        &SteerArgs::Resume {
            task,
            pause: pause_id,
        },
        task,
    );

    // BuilderTwo takes a fresh try after resume.
    let attempt2 = env.take(&builder_two, task);
    assert_ne!(attempt2, attempt1);

    // New try without its own hand-in cannot inherit attempt1's hand-in proof.
    let exp_try2_no_hand_in = env.expected(task);
    assert_eq!(exp_try2_no_hand_in.hand_in, None);
    env.deny_typed(
        Some(&adapter),
        t::PAUSE_HANDED_IN,
        &PauseHandedInArgs {
            task,
            attempt: attempt2,
            reason: "no hand-in for try 2".into(),
            head: head_a(),
            session: "exit-runner".into(),
            session_id: "sess-2".into(),
            via: "honest-exit".into(),
            hand_in_seq: 2,
            expected: exp_try2_no_hand_in,
        },
        task,
    );

    // Hand in try 2 (`seq = 3`) and pause again using positional postcard bytes directly.
    let proof3 = env.hand_in(&builder_two, task, &head_b());
    let exp_try2 = env.expected(task);
    assert_eq!(exp_try2.holder, Some(builder_two_id));
    assert_eq!(exp_try2.attempt, Some(attempt2));
    assert_eq!(exp_try2.hand_in, Some(proof3));

    let reason2 = "second honest exit";
    let args2 = PauseHandedInArgs {
        task,
        attempt: attempt2,
        reason: reason2.into(),
        head: head_b(),
        session: "exit-runner".into(),
        session_id: "sess-2".into(),
        via: "honest-exit".into(),
        hand_in_seq: 3,
        expected: exp_try2,
    };
    let (out2, receipt2) = done(
        env.vault
            .call_as(&adapter.key, t::PAUSE_HANDED_IN, &args2, place()),
        &t::PAUSE_HANDED_IN,
    );
    assert_eq!(receipt2.actor.id, adapter_id);
    let moved2: Moved = decode(&out2);
    assert_eq!(moved2.attempt, Some(attempt2));
    assert_eq!(moved2.state, TaskState::Open);

    let tries_second_pause = env.tries_json_as(Some(&adapter), task);
    let pause2_id: Id =
        serde_json::from_value(tries_second_pause["handed_in_pauses"][1]["id"].clone()).unwrap();
    assert_ne!(pause2_id, pause_id);

    // Replaying an earlier release or earlier resume MUST NOT consume the later pause.
    env.deny_typed(
        Some(&steerer),
        t::STEER,
        &SteerArgs::Resume {
            task,
            pause: pause_id,
        },
        task,
    );
    env.deny_typed(Some(&adapter), t::PAUSE_HANDED_IN, &valid_args, task);
    env.deny_typed(Some(&builder_one), t::TAKE, &TaskRef { task }, task);

    // Resuming the current pause id (`pause2_id`) succeeds.
    done(
        env.vault.call_as(
            &steerer.key,
            t::STEER,
            &SteerArgs::Resume {
                task,
                pause: pause2_id,
            },
            place(),
        ),
        &t::STEER,
    );
    assert!(env.get(task).open_to_take);

    // -------------------------------------------------------------------------
    // 2. Closed task refusal leaves all state untouched.
    // -------------------------------------------------------------------------
    let closed_task = env.create_open("Closed task check");
    let closed_try = env.take(&builder_one, closed_task);
    let closed_proof = env.hand_in(&builder_one, closed_task, &head_a());
    let exp_before_close = env.expected(closed_task);
    assert_eq!(exp_before_close.hand_in, Some(closed_proof));
    done(
        env.vault.owner_answer(
            t::STEER,
            &SteerArgs::Close {
                task: closed_task,
                reason: "already done".into(),
            },
            place(),
        ),
        &t::STEER,
    );
    let exp_after_close = env.expected(closed_task);
    for exp in [exp_before_close, exp_after_close] {
        env.deny_typed(
            Some(&adapter),
            t::PAUSE_HANDED_IN,
            &PauseHandedInArgs {
                task: closed_task,
                attempt: closed_try,
                reason: "too late".into(),
                head: head_a(),
                session: "exit-runner".into(),
                session_id: "sess-closed".into(),
                via: "honest-exit".into(),
                hand_in_seq: 1,
                expected: exp,
            },
            closed_task,
        );
    }

    // -------------------------------------------------------------------------
    // 3. Regressions preserved: existing kit pause & legacy question paths.
    // -------------------------------------------------------------------------
    let kit_task = env.create_open("Existing kit pause regression");
    let kit_attempt = env.take(&builder_one, kit_task);
    let (kit_out, _) = done(
        env.vault.call_as(
            &builder_one.key,
            t::PAUSE,
            &PauseArgs {
                task: kit_task,
                attempt: kit_attempt,
                reason: "waiting on hardware".into(),
                head: head_a(),
                session: "kit".into(),
                session_id: "kit-sess".into(),
                via: "kit/pause".into(),
                hand_in_seq: None,
            },
            place(),
        ),
        &t::PAUSE,
    );
    let kit_moved: Moved = decode(&kit_out);
    assert_eq!(kit_moved.state, TaskState::Open);
    assert!(!env.get(kit_task).open_to_take);

    let kit_tries_raw = env.tries_raw_as(None, kit_task);
    let (kit_tries, kit_rest) = postcard::take_from_bytes::<TriesSeen>(&kit_tries_raw).unwrap();
    assert!(kit_rest.is_empty());
    assert_eq!(kit_tries.pauses.len(), 1);
    let kit_pause_id = kit_tries.pauses[0].id;
    done(
        env.vault.owner_answer(
            t::STEER,
            &SteerArgs::Resume {
                task: kit_task,
                pause: kit_pause_id,
            },
            place(),
        ),
        &t::STEER,
    );
    assert!(env.get(kit_task).open_to_take);

    // Existing legacy question path (`AnswerLegacyQuestion`).
    let legacy_q: Created = env.vault.owner(
        t::CREATE,
        &CreateArgs {
            brief: Brief {
                objective: "Keep the legacy route?".into(),
                done_means: vec!["hold".into()],
                ..Default::default()
            },
            open_to_take: Some(false),
            ..CreateArgs::line("q7")
        },
        place(),
    );
    let before_brief: BriefSeen = env.vault.owner(
        t::BRIEF,
        &BriefRef {
            task: legacy_q.task,
            revision: 0,
        },
        place(),
    );
    done(
        env.vault.owner_answer(
            t::STEER,
            &SteerArgs::AnswerLegacyQuestion {
                task: legacy_q.task,
                expected_revision: before_brief.newest,
                answer: "use the new route".into(),
            },
            place(),
        ),
        &t::STEER,
    );
    let answered_q = env.get(legacy_q.task);
    assert_eq!(answered_q.state, TaskState::Done);
    assert_eq!(
        answered_q.result.as_ref().map(|r| r.text.as_str()),
        Some("answered: use the new route")
    );
    let after_brief: BriefSeen = env.vault.owner(
        t::BRIEF,
        &BriefRef {
            task: legacy_q.task,
            revision: 0,
        },
        place(),
    );
    assert_eq!(
        after_brief.brief.done_means,
        vec!["hold".to_string(), "use the new route".to_string()]
    );

    // -------------------------------------------------------------------------
    // 4. Fold integrity: missing `kinds::REPORT` release row refuses `tasks.get`.
    // -------------------------------------------------------------------------
    let broken_task = env.create_open("Missing release report fold guard");
    let broken_try = env.take(&builder_one, broken_task);
    let _broken_proof = env.hand_in(&builder_one, broken_task, &head_a());
    let broken_exp = env.expected(broken_task);
    let (_, broken_receipt) = done(
        env.vault.call_as(
            &adapter.key,
            t::PAUSE_HANDED_IN,
            &PauseHandedInArgs {
                task: broken_task,
                attempt: broken_try,
                reason: "verify report required".into(),
                head: head_a(),
                session: "exit-runner".into(),
                session_id: "sess-broken".into(),
                via: "honest-exit".into(),
                hand_in_seq: 1,
                expected: broken_exp,
            },
            place(),
        ),
        &t::PAUSE_HANDED_IN,
    );
    let report_key = env
        .vault
        .stored_rows()
        .into_iter()
        .find(|(_, row)| row.kind == kinds::REPORT && row.stamp.basis == broken_receipt.id.0)
        .expect("committed GivenBack report row")
        .0;
    env.vault.reopen();
    env.vault.erase(&report_key, place());
    let get_broken = env
        .vault
        .owner_answer(t::GET, &TaskRef { task: broken_task }, place());
    assert!(
        matches!(get_broken, CallAnswer::Refused { .. }),
        "expected fold refusal when release report is absent, got {get_broken:?}"
    );
}
