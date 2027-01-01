use crate::base::{pin_of, weights as kept_base};
use crate::harness::{self, Vault, bytes, cut_of, done, home, note, notes, prepare, refused};
use crate::trainer_scope::{self, FINISH, Finish};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, Draft, RowKey, Want};
use core_pack_api::{Answer, CompiledBody, Declaration, SettingsInForce};
use core_secret::KeyHandle;
use core_vault::log::log_place;
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_model_training::forms::{
    CheckpointPin, FileKind, FilePin, Measure, PartPin, PrepareArgs, Prepared, ProbePlan, RunDetails,
    RunOutcome, RunReceipt, RunRef, RunRow, RunSeen, RunState, RunsOn, Score, Seat, gpu,
};
use pack_model_training::pure::{self, CutRow, Side};
use pack_model_training::{gpu as jobs, keys, kinds, verbs, words};
use proofs_host::{
    Build, LetIn, decode,
    openings::{overlaid, plain},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const WORDS: Name = Name::new("train.words");

const TYPED: &str = "my sister's letters";

#[derive(Debug, Serialize, Deserialize)]
struct FirstRow {
    seat: Seat,
    started_by: Id,
    made_at: Moment,
    training: PartPin,
    held_out: PartPin,
    others_joined: Vec<String>,
    runs_on: RunsOn,
    base: Option<CheckpointPin>,
    recipe: String,
    spec: Option<Id>,
    state: RunState,
    checkpoint: Option<Id>,
    replaced: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sets: Vec<Id>,
    #[serde(default)]
    probes: Option<ProbePlan>,
    #[serde(default)]
    writes: Vec<(FileKind, String)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FirstSeen {
    run: Id,
    row: FirstRow,
    score: Option<Score>,
}

fn build(edit: fn(&Name, &mut Answer)) -> Build {
    let (scope, trainer) = trainer_scope::filler();
    let decl = declaration();
    let body = overlaid(&decl, pack_model_training::body(), move |body, verb, cx, view, input, core| {
        Some(body.call(verb, cx, view, input, core).map(|mut answer| {
            edit(verb, &mut answer);
            answer
        }))
    });
    harness::with_jobs().with_pack(decl, body).with_pack(scope, trainer)
}

fn before_receipts(_: &Name, answer: &mut Answer) {
    for want in &mut answer.batch.wants {
        if let Want::Put(draft) = want
            && draft.kind == kinds::RUN
        {
            let mut row: RunRow = form::decode(&draft.body).unwrap();
            row.receipt = None;
            draft.body = form::encode(&row).unwrap();
            form::decode::<FirstRow>(&draft.body).unwrap();
        }
    }
}

fn with_a_scorer(verb: &Name, answer: &mut Answer) {
    if *verb != verbs::TAKE {
        return;
    }
    let run = answer.batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.kind == kinds::RUN => Some(draft),
        _ => None,
    });
    let Some(run) = run else { return };
    let key = RowKey::new(kinds::TABLE_RUN, [run.key.key.as_slice(), b"/score"].concat());
    let draft = Draft::in_form(key, kinds::SCORE, run.place, &score()).unwrap();
    answer.batch.wants.push(Want::Put(draft));
}

fn score() -> Score {
    Score {
        checkpoint: Id::of(pure::PURPOSE_CHECKPOINT, &[b"scored"]),
        held_out: BlobHash::of(b"held out"),
        cases: 4,
        result: vec![Measure { name: "accuracy".into(), value: 0.75 }],
        replaced: Vec::new(),
        probes: 2,
        probes_matched: 2,
        passed: true,
        harness: "scorer@1".into(),
    }
}

fn declaration() -> Declaration {
    let mut declaration = pack_model_training::declaration();
    let none = Value::List(Vec::new());
    let words = KeyDecl::new(WORDS, none.clone(), none, CompareRule::SubsetIsStricter);
    declaration.keys.push(words);
    declaration
}

struct Scene {
    vault: Vault,
    base: CheckpointPin,
    cedar: LetIn,
}

fn scene() -> (Scene, Prepared) {
    let mut vault = harness::installed(build(before_receipts));
    let base = kept_base(&mut vault);
    let rows = notes(&mut vault, 12, "rows of an earlier run");
    let earlier = prepare(&mut vault, rows);
    vault.build = build(with_a_scorer);
    vault.reopen();

    vault.put_setting(pack_gpu_jobs::keys::SCOPE_FILLED_BY, Value::Text(trainer_scope::FILLER.into()));
    vault.put_setting(pack_gpu_jobs::keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    vault.put_setting(WORDS, Value::List(vec![Value::Text(TYPED.into())]));
    vault.never_ask_for_reversible_work();
    let cedar = vault.let_in("Cedar", None);
    let mut scene = Scene { vault, base, cedar };
    scene.give(&[
        proofs_test_client::verbs::PUT,
        powers::READ,
        verbs::PREPARE,
        verbs::READ,
        verbs::START,
        verbs::PIN_DISPATCH,
        jobs::WORKLOAD_PIN,
    ]);
    (scene, earlier)
}

impl Scene {
    fn give(&mut self, powers: &[Name]) {
        let holder = Holder::person(self.cedar.person);
        self.vault.give(holder, None, powers, Reach::At(home()));
    }

    fn cedar_does(&mut self, verb: Name, args: &impl Serialize) {
        let key = self.cedar.key;
        let called = self.vault.call_as(&key, verb.clone(), args, home());
        self.vault.done_or_confirmed(called, &verb);
    }

    fn owner_calls_for_cedar(&mut self, verb: Name, args: &impl Serialize) -> CallAnswer {
        let for_whom = Some(Holder::person(self.cedar.person));
        self.vault.machine.later(10);
        let call = CallId::of(&[b"the Owner's call for Cedar"]);
        let times = self.vault.machine.opening().clock.now();
        let host = self.vault.host();
        let key = host.gate().present_signing_key(call, times);
        host.call(CallReq {
            call,
            verb,
            input: plain(args).encode(),
            presented: key.expect("this machine keeps the Owner's key"),
            for_whom,
            place: home(),
        })
    }

    fn reads(&mut self, who: Option<KeyHandle>, run: Id) -> (Vec<u8>, RunSeen) {
        self.vault.reopen();
        let args = plain(&RunRef { run });
        let answer = self.vault.call(who, verbs::READ, args, home());
        let (output, _) = done(answer, &verbs::READ);
        let seen = decode(&output);
        (output, seen)
    }

    fn starts(&mut self, run: Id) -> RunState {
        let args = crate::gpu::adapter(run, self.base.clone());
        let started: RunOutcome = self.vault.owner(verbs::START, &args, home());
        started.state
    }

    fn serves_and_takes(&mut self, order: Id, run: Id) -> Vec<FilePin> {
        let weights = ("adapter_model.safetensors".to_string(), b"weights".to_vec());
        let config = ("adapter_config.json".to_string(), b"{\"r\":8}".to_vec());
        let pins = [&config, &weights].map(|(name, bytes)| pin_of(name, bytes));
        self.ticks();
        let seen: OrderSeen = self.order(order);
        let [(1, placement)] = seen.placements.as_slice() else { panic!("one placement: {seen:?}") };
        let finish = Finish { key: placement.key, outputs: vec![weights, config] };
        let ended = self.vault.owner_answer(FINISH, &finish, log_place());
        done(ended, &FINISH);
        self.ticks();
        let (_, seen) = self.reads(None, run);
        if let RunState::Dispatching { .. } = seen.row.state {
            // Only Cedar's give-up links this run to its already finished order.
            self.cedar_does(verbs::GIVE_UP, &RunRef { run });
            let (_, seen) = self.reads(None, run);
            assert_eq!(seen.row.state, RunState::Ordered { order });
            let taken: RunOutcome = self.vault.owner(verbs::TAKE, &RunRef { run }, home());
            assert_eq!(taken.state, RunState::KeptUnproved);
        } else {
            assert_eq!(seen.row.state, RunState::KeptUnproved);
        }
        pins.to_vec()
    }

    fn order(&mut self, order: Id) -> OrderSeen {
        self.vault.owner(jobs::ORDER_READ, &OrderRef { order }, home())
    }

    fn ticks(&mut self) {
        for _ in 0..3 {
            self.vault.tick_after(31_000);
        }
    }

    fn launched(&self, deadline: i64, workload: Id) -> RunDetails {
        let mut settings: SettingsInForce =
            declaration().keys.into_iter().map(|key| (key.name, key.default)).collect();
        settings.remove(&WORDS);
        settings.insert(keys::DRAFTER_READY_DEADLINE_SECS, Value::Int(deadline));
        RunDetails {
            settings: Some(settings),
            base: Some(self.base.clone()),
            recipe: Some("lora-small".into()),
            program: Some(workload),
            ..RunDetails::default()
        }
    }

    fn result(&self, files: &[FilePin]) -> Option<Id> {
        Some(pure::checkpoint_digest(&CheckpointPin {
            model: self.base.model.clone(),
            files: files.to_vec(),
        }))
    }

    fn taken(&mut self, order: Id, files: &[FilePin]) -> RunDetails {
        let told = self.order(order);
        assert!(told.row.request.devices.is_empty());
        let evidence = crate::gpu::evidence(&told, &[(pack_gpu_jobs::words::EXITED, Some(0))]);
        RunDetails { result: self.result(files), evidence: Some(evidence), ..RunDetails::default() }
    }
}

fn made(answer: CallAnswer, asked: &PrepareArgs) -> (Id, RunReceipt) {
    let (output, act) = done(answer, &verbs::PREPARE);
    let cut: Prepared = decode(&output);
    let receipt = RunReceipt {
        prepared_by: act.actor,
        prepared_for: act.for_whom,
        act: act.call.0,
        place: act.place,
        held_out_permille: asked.held_out_permille,
        training: cut.training,
        held_out: cut.held_out,
        exact_overlaps: cut.exact_overlaps,
        left_out: cut.left_out,
        launch: RunDetails::default(),
        take: RunDetails::default(),
    };
    (cut.run, receipt)
}

fn the_cut_reads_back_after_a_restart(scene: &mut Scene) -> (Id, RunReceipt) {
    let cedar = scene.cedar;
    let on_held_out = |key: &RowKey| pure::held_out(&bytes(key), 400);
    let mut offered = Vec::new();
    for i in 0..12 {
        let line = format!("Cedar's own words {i}");
        offered.push((note(&mut scene.vault, Some(cedar.key), &line), line));
    }
    let mut same: Vec<RowKey> = Vec::new();
    let both = |same: &[RowKey]| same.iter().map(on_held_out).collect::<BTreeSet<_>>().len() == 2;
    while !both(&same) {
        assert!(same.len() < 64, "a row's id decides its side");
        same.push(note(&mut scene.vault, Some(cedar.key), "the same words"));
    }
    same.push(note(&mut scene.vault, Some(cedar.key), "the same words"));
    let copies = same.len() as u64;
    offered.extend(same.into_iter().map(|key| (key, "the same words".into())));
    let nobodys = record_key(RecordId(Id::of(pure::PURPOSE_RUN, &[b"no record"])));
    let rows = offered.iter().map(|(key, _)| key.clone());
    let asked = cut_of(rows.chain([nobodys]).collect(), 400);
    let answer = scene.vault.call_as(&cedar.key, verbs::PREPARE, &asked, home());
    let (run, receipt) = made(answer, &asked);

    let holder = Holder::person(cedar.person);
    let who = (receipt.prepared_by, receipt.prepared_for, receipt.place);
    assert_eq!(who, (holder, holder, home()));
    let offered: Vec<CutRow> = offered
        .into_iter()
        .map(|(key, line)| CutRow { group: bytes(&key), line: line.into_bytes(), others: None })
        .collect();
    let again = pure::cut(&offered, 400, &BTreeSet::new()).expect("both parts hold a row");
    let pin = |side: &Side| PartPin {
        hash: BlobHash::of(&side.bytes),
        rows: side.rows,
        sources: side.groups.len() as u32,
    };
    assert_eq!(receipt.training, pin(&again.training));
    assert_eq!(receipt.held_out, pin(&again.held_out));
    assert_eq!(receipt.exact_overlaps, 1);
    let left = [(pure::LEFT_DUPLICATE, copies - 2), (pure::LEFT_NOT_SHOWN, 1)];
    assert_eq!(receipt.left_out, left);

    for reader in [None, Some(cedar.key)] {
        let (_, seen) = scene.reads(reader, run);
        assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    }
    (run, receipt)
}

fn a_launch_and_a_take_add_what_they_did(scene: &mut Scene) -> (Vec<u8>, RunSeen) {
    let deadline = keys::DRAFTER_READY_DEADLINE_SECS;
    scene.vault.put_setting(deadline.clone(), Value::Int(900));
    let mut rows = notes(&mut scene.vault, 12, "rows to train on");
    let cedars = note(&mut scene.vault, Some(scene.cedar.key), "Cedar's words");
    rows.push(cedars.clone());
    let asked = cut_of(rows, 300);
    let answer = scene.owner_calls_for_cedar(verbs::PREPARE, &asked);
    let (run, mut receipt) = made(answer, &asked);
    let owner = Holder::person(scene.vault.owner_person());
    let cedar = Holder::person(scene.cedar.person);
    assert_eq!((receipt.prepared_by, receipt.prepared_for), (owner, cedar));
    assert!(receipt.left_out.is_empty(), "{:?}", receipt.left_out);
    assert_eq!(receipt.training.rows + receipt.held_out.rows, 13);

    let RunState::Ordered { order } = scene.starts(run) else { panic!("a start here is ordered") };
    let workload = scene.order(order).row.workload;
    receipt.launch = RunDetails { order: Some(order), ..scene.launched(900, workload) };
    let (_, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!((seen.score, seen.files), (None, Vec::new()));

    scene.vault.put_setting(deadline, Value::Int(1_200));
    let files = scene.serves_and_takes(order, run);
    receipt.take = scene.taken(order, &files);
    let (answer, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!(seen.row.others_joined, [pure::source_id(&cedars)]);
    assert_eq!(seen.row.checkpoint, receipt.take.result);
    assert_eq!((&seen.files, &seen.score), (&files, &Some(score())));
    (answer, seen)
}

fn the_tails_leave_the_answers_first_form_as_it_was(answer: &[u8], seen: RunSeen) {
    let first: FirstSeen = decode(answer);
    let sent = bytes(&first);
    assert!(answer.starts_with(&sent));
    let bare = RunSeen { row: RunRow { receipt: None, ..seen.row }, files: Vec::new(), ..seen };
    assert_eq!(decode::<RunSeen>(&sent), bare);
    for end in sent.len() + 1..answer.len() {
        assert!(postcard::from_bytes::<RunSeen>(&answer[..end]).is_err());
    }
}

fn an_order_the_launch_never_heard_of_is_kept(scene: &mut Scene, run: Id, mut receipt: RunReceipt) {
    let start = crate::gpu::adapter(run, scene.base.clone());
    let stopped = scene.vault.call_as(&scene.cedar.key, verbs::START, &start, home());
    assert_eq!(refused(stopped).word, words::ORDER_REFUSED);
    let (_, seen) = scene.reads(None, run);
    let RunState::Dispatching { workload: Some(workload), .. } = seen.row.state else {
        panic!("the binding is pinned: {:?}", seen.row.state)
    };
    receipt.launch = scene.launched(1_200, workload);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));

    scene.give(&[jobs::ORDER_PLACE, jobs::ORDER_BY_KEY, jobs::ORDER_CANCEL, verbs::GIVE_UP]);
    let place = crate::gpu::placement(workload, run);
    scene.cedar_does(jobs::ORDER_PLACE, &place);
    let order = gpu::order_id_by_key(&home(), scene.cedar.person.0, &place.1);
    let files = scene.serves_and_takes(order, run);
    receipt.launch.order = Some(order);
    receipt.take = scene.taken(order, &files);
    let (_, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!(seen.files, files);
}

fn an_earlier_run_reads_back_as_it_was_recorded(scene: &mut Scene, earlier: Prepared) {
    let run = earlier.run;
    let (_, before) = scene.reads(None, run);
    let parts = (&before.row.training, &before.row.held_out);
    assert_eq!(parts, (&earlier.training, &earlier.held_out));
    assert_eq!(before.row.state, RunState::Prepared);
    assert_eq!(before.row.receipt, None);

    let start = crate::gpu::adapter(run, scene.base.clone());
    let state = scene.starts(run);
    let (_, seen) = scene.reads(None, run);
    let expected = RunRow {
        runs_on: RunsOn::Here,
        base: Some(start.base),
        recipe: start.recipe,
        spec: seen.row.spec,
        state,
        writes: start.writes,
        ..before.row
    };
    assert_eq!(seen.row, expected);

    let runs = scene.vault.stored_rows().into_iter();
    for (key, row) in runs.filter(|(key, _)| key.table == kinds::TABLE_RUN) {
        let typed = row.body.windows(TYPED.len()).any(|w| w == TYPED.as_bytes());
        assert!(!typed, "no row of a run holds what the Owner typed");
        if key == RowKey::by_id(kinds::TABLE_RUN, run) {
            row.read_in_form::<FirstRow>().expect("the row is still one of the first form");
        }
    }
}

#[test]
fn train_receipt_tails() {
    let (mut scene, earlier) = scene();
    let (run, receipt) = the_cut_reads_back_after_a_restart(&mut scene);
    let (answer, seen) = a_launch_and_a_take_add_what_they_did(&mut scene);
    the_tails_leave_the_answers_first_form_as_it_was(&answer, seen);
    an_order_the_launch_never_heard_of_is_kept(&mut scene, run, receipt);
    an_earlier_run_reads_back_as_it_was_recorded(&mut scene, earlier);
}
