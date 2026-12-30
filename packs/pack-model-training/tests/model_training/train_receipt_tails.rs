//! A run's receipt through the Gate: after the vault was closed and opened again, `train.read` shows what
//! `train.prepare` cut, and what the launch and the take added to it. The receipt is a tail of both its forms: a run's
//! row written before runs had one reads back as it was written, and a reader of the answer's first form still reads it.

use core_gate::core_body::part_a::setting::SET;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, Draft, RowKey, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, SettingsInForce,
};
use core_secret::KeyHandle;
use core_vault::log::log_place;
use crate::harness::{Build, Vault, done, home, note, notes, prepare, refused};
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_model_training::forms::{
    Attempt, AttemptEnd, BaseFileIn, BaseManifest, CheckpointPin, Controls, Evidence, FileKind,
    FilePin, Measure, PartPin, PrepareArgs, Prepared, ProbePlan, RunDetails, RunOutcome,
    RunReceipt, RunRef, RunRow, RunSeen, RunState, RunsOn, Score, Seat, StartArgs, gpu,
};
use pack_model_training::pure::{self, CutRow, Side};
use pack_model_training::{TrainBody, gpu as jobs, keys, kinds, verbs, words};
use proofs_host::{LetIn, decode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use crate::trainer_scope::{self, FINISH, Finish};

/// A Setting that holds words. The pack declares none, so the pack of this test has this one beside its own
/// ([`declaration`]): what a person typed into a Setting is in force at every act of a run, and must stay out of it.
const WORDS: Name = Name::new("train.words");

/// What the Owner typed into it: no row of a run may hold it.
const TYPED: &str = "my sister's letters";

/// A run's row before runs had a receipt: as it was stored, by name, and as `train.read` answered it, by position.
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

/// The first form of `train.read`'s answer.
#[derive(Debug, Serialize, Deserialize)]
struct FirstSeen {
    run: Id,
    row: FirstRow,
    score: Option<Score>,
}

/// The pack, with what its verbs answer changed on the way to the Gate.
struct Edited {
    pin: Pin,
    train: TrainBody,
    edit: fn(&Name, &mut Answer),
}

impl CompiledBody for Edited {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        self.train.select_power(name, cx, view, input, pick)
    }

    fn reads_input(&self, name: &Name, input: &[u8]) -> bool {
        self.train.reads_input(name, input)
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = self.train.call(name, cx, view, input, core)?;
        (self.edit)(name, &mut answer);
        Ok(answer)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.train.hook(hook, cx, view, point)
    }
}

/// The pack as it was before runs had a receipt: it writes a run's row in its first form, byte for byte.
fn before_receipts(_: &Name, answer: &mut Answer) {
    for want in &mut answer.batch.wants {
        if let Want::Put(draft) = want
            && draft.kind == kinds::RUN
        {
            let row: RunRow = form::decode(&draft.body).expect("a run's row");
            let row = RunRow {
                receipt: None,
                ..row
            };
            draft.body = form::encode(&row).expect("a run's row encodes");
            form::decode::<FirstRow>(&draft.body).expect("the bytes are the first form's own");
        }
    }
}

/// The pack with a scorer (`train.test` is not built): a result that is taken gets its score beside the run.
fn with_a_scorer(name: &Name, answer: &mut Answer) {
    let run = answer.batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if *name == verbs::TAKE && draft.kind == kinds::RUN => Some(draft.clone()),
        _ => None,
    });
    let Some(run) = run else { return };
    let key = RowKey::new(
        kinds::TABLE_RUN,
        [run.key.key.as_slice(), b"/score"].concat(),
    );
    let score = Draft::in_form(key, kinds::SCORE, run.place, &score()).expect("a score encodes");
    answer.batch.wants.push(Want::Put(score));
}

fn score() -> Score {
    Score {
        checkpoint: Id::of(pure::PURPOSE_CHECKPOINT, &[b"scored"]),
        held_out: BlobHash::of(b"held out"),
        cases: 4,
        result: vec![Measure {
            name: "accuracy".into(),
            value: 0.75,
        }],
        replaced: Vec::new(),
        probes: 2,
        probes_matched: 2,
        passed: true,
        harness: "scorer@1".into(),
    }
}

/// The pack's declaration with [`WORDS`] beside its own Settings.
fn declaration() -> Declaration {
    let mut declaration = pack_model_training::declaration();
    let none = Value::List(Vec::new());
    let words = KeyDecl::new(WORDS, none.clone(), none, CompareRule::SubsetIsStricter);
    declaration.keys.push(words);
    declaration
}

fn build(edit: fn(&Name, &mut Answer)) -> Build {
    let (scope, trainer) = trainer_scope::filler();
    let declaration = declaration();
    let train = Edited {
        pin: declaration.pin(),
        train: pack_model_training::body(),
        edit,
    };
    Build::default()
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(declaration, train)
        .with_pack(scope, trainer)
}

/// The vault every part of the test goes on in, the base its runs start from, and Cedar, who is not the Owner.
struct Scene {
    vault: Vault,
    base: CheckpointPin,
    cedar: LetIn,
}

/// The scene, with a run of the Owner's prepared by the pack as it was before runs had a receipt. From then on the
/// vault is opened with the pack of now.
fn scene() -> (Scene, Prepared) {
    let mut vault = Vault::open(build(before_receipts));
    for pack in [
        proofs_test_client::declaration(),
        pack_gpu_jobs::declaration(),
        declaration(),
        trainer_scope::filler().0,
    ] {
        vault.install(&pack);
    }
    let base = kept_base(&mut vault);
    let rows = notes(&mut vault, 12, "rows of an earlier run");
    let earlier = prepare(&mut vault, rows);
    vault.build = build(with_a_scorer);
    vault.reopen();

    let filler = Value::Text(trainer_scope::FILLER.into());
    set(&mut vault, pack_gpu_jobs::keys::SCOPE_FILLED_BY, filler);
    let on = Value::Name(Name::new("on"));
    set(&mut vault, pack_gpu_jobs::keys::MACHINE_EXECUTION, on);
    let typed = Value::List(vec![Value::Text(TYPED.into())]);
    set(&mut vault, WORDS, typed);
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
    /// The Owner gives Cedar these powers at home.
    fn give(&mut self, powers: &[Name]) {
        let holder = Holder::person(self.cedar.person);
        self.vault.give(holder, None, powers, Reach::At(home()));
    }

    /// One act of Cedar's at home, with the Owner's yes when it is held.
    fn cedar_does(&mut self, verb: Name, args: &impl Serialize) {
        let key = self.cedar.key;
        match self.vault.call_as(&key, verb.clone(), args, home()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                let (_, refused) = self.vault.confirm_every_open_ask();
                assert!(refused.is_empty(), "{verb}: {refused:?}");
            }
            other => panic!("{verb}: {other:?}"),
        }
    }

    /// One call of the Owner's that says it is for Cedar: the Gate proves the one and asks the powers of both.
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
            input: frame(args).encode(),
            presented: key.expect("this machine keeps the Owner's key"),
            for_whom,
            place: home(),
        })
    }

    /// `train.read` once the vault was closed and opened again: the answer as it came, and read as its form.
    fn reads(&mut self, who: Option<KeyHandle>, run: Id) -> (Vec<u8>, RunSeen) {
        self.vault.close();
        self.vault.reopen();
        let args = frame(&RunRef { run });
        let answer = self.vault.call(who, verbs::READ, args, home());
        let (output, _) = done(answer, &verbs::READ);
        let seen = decode(&output);
        (output, seen)
    }

    /// The Owner's start of a run: the state it ends in.
    fn starts(&mut self, run: Id) -> RunState {
        let args = start_of(run, &self.base);
        let started: RunOutcome = self.vault.owner(verbs::START, &args, home());
        started.state
    }

    /// Serves an order to its end on the trainer's scope, whose trainer hands over the weights first and then their
    /// config, and has the Owner take the run: the pins of its files, in path order.
    fn serves_and_takes(&mut self, order: Id, run: Id) -> Vec<FilePin> {
        let weights = ("adapter_model.safetensors".to_string(), b"weights".to_vec());
        let config = ("adapter_config.json".to_string(), b"{\"r\":8}".to_vec());
        let pins = [&config, &weights].map(|(name, bytes)| pin_of(name, bytes));
        self.ticks();
        let seen: OrderSeen = self.order(order);
        let [(1, placement)] = seen.placements.as_slice() else {
            panic!("one placement: {seen:?}")
        };
        let finish = Finish {
            key: placement.key,
            outputs: vec![weights, config],
        };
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
        self.vault
            .owner(jobs::ORDER_READ, &OrderRef { order }, home())
    }

    fn ticks(&mut self) {
        for _ in 0..3 {
            self.vault.tick_after(31_000);
        }
    }

    /// What the launch of [`start_of`] tells: the pack's Settings in force (each at its default but the one number the
    /// Owner set, and without the list he typed), the base, the recipe and the workload.
    fn launched(&self, deadline: i64, workload: Id) -> RunDetails {
        let mut settings: SettingsInForce = declaration()
            .keys
            .into_iter()
            .map(|key| (key.name, key.default))
            .collect();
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

    /// What the take in [`Scene::serves_and_takes`] tells: its result, and the order as `gpu-jobs` answers it, which
    /// ended well at its one attempt.
    fn taken(&mut self, order: Id, files: &[FilePin]) -> RunDetails {
        let told = self.order(order);
        let ([(1, placement)], [(1, attempt)]) =
            (told.placements.as_slice(), told.attempts.as_slice())
        else {
            panic!("one attempt: {told:?}")
        };
        let asked = &told.row.request;
        let controls = Controls {
            threads: asked.threads,
            memory_mib: asked.memory_mib,
            disk_mib: asked.disk_mib,
            whole_machine: asked.whole_machine,
            devices: Vec::new(),
            cutoff_ms: told.row.cutoff_ms,
            network: told.row.network.clone(),
            retry_on: Vec::new(),
            stop: None,
        };
        let end = AttemptEnd {
            cause: pack_gpu_jobs::words::EXITED,
            exit: Some(0),
            occupied_ms: 1_000,
            checkpoint: None,
        };
        let attempt = Attempt {
            n: 1,
            machine: placement.machine,
            devices: placement.devices.clone(),
            box_id: None,
            hold: None,
            started_at: attempt.started_at,
            end: Some(end),
        };
        let evidence = Evidence {
            controls: Some(controls),
            attempts: vec![attempt],
            succeeded: Some(1),
            ..Evidence::default()
        };
        RunDetails {
            result: self.result(files),
            evidence: Some(evidence),
            ..RunDetails::default()
        }
    }
}

fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &SET);
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn frame(args: &impl Serialize) -> ActInput {
    ActInput {
        args: bytes(args),
        ..ActInput::default()
    }
}

fn pin_of(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

/// A cut of these rows for the role `chat`.
fn cut_of(rows: Vec<RowKey>, held_out_permille: u16) -> PrepareArgs {
    let seat = Seat::Role {
        role: "chat".into(),
    };
    PrepareArgs {
        seat,
        rows,
        held_out_permille,
    }
}

/// The run a cut made, and the receipt it must have: who, which act and where as the Gate's own receipt of that act
/// says, the share that was asked for, and the rest as the act answered it.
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

/// The Owner keeps a base of one file.
fn kept_base(vault: &mut Vault) -> CheckpointPin {
    let model = "base/small@1".to_string();
    let bytes = b"a base model".to_vec();
    let file = pin_of("model.safetensors", &bytes);
    let keep = BaseFileIn {
        model: model.clone(),
        kind: FileKind::Weights,
        file: file.clone(),
        bytes,
    };
    let _: FilePin = vault.owner(verbs::BASE_KEEP_FILE, &keep, home());
    let files = vec![(FileKind::Weights, file)];
    vault.owner(verbs::BASE_KEEP, &BaseManifest { model, files }, home())
}

fn start_of(run: Id, base: &CheckpointPin) -> StartArgs {
    StartArgs {
        run,
        base: base.clone(),
        recipe: "lora-small".into(),
        request: gpu::Request {
            threads: 4,
            memory_mib: 8_000,
            disk_mib: 1_000,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        writes: vec![
            (FileKind::Weights, "adapter_model.safetensors".into()),
            (FileKind::AdapterConfig, "adapter_config.json".into()),
        ],
    }
}

/// Cedar cuts a set of his own words. One line stands in both parts, and again beside itself on one of them; one key
/// names a row he is not shown. The run and its receipt.
fn the_cut_reads_back_after_a_restart(scene: &mut Scene) -> (Id, RunReceipt) {
    let cedar = scene.cedar;
    let on_held_out = |key: &RowKey| pure::held_out(&bytes(key), 400);
    let mut offered: Vec<(RowKey, String)> = Vec::new();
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
    let answer = scene
        .vault
        .call_as(&cedar.key, verbs::PREPARE, &asked, home());
    let (run, receipt) = made(answer, &asked);

    // The receipt a reading has to show is the cut's own: made again here from the rows, by the rule of the cut.
    let holder = Holder::person(cedar.person);
    let who = (receipt.prepared_by, receipt.prepared_for, receipt.place);
    assert_eq!(who, (holder, holder, home()));
    let offered: Vec<CutRow> = offered
        .into_iter()
        .map(|(key, line)| CutRow {
            group: bytes(&key),
            line: line.into_bytes(),
            others: None,
        })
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
    let left = [
        (pure::LEFT_DUPLICATE, copies - 2),
        (pure::LEFT_NOT_SHOWN, 1),
    ];
    assert_eq!(receipt.left_out, left);

    for reader in [None, Some(cedar.key)] {
        let (_, seen) = scene.reads(reader, run);
        assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    }
    (run, receipt)
}

/// The Owner's run, made for Cedar with a row of his among the Owner's: the row enters as theirs do, with nothing
/// switched on, and the run names its family. A Setting changed between its launch and its take changes nothing the
/// launch told. The last answer, as it came and as it reads.
fn a_launch_and_a_take_add_what_they_did(scene: &mut Scene) -> (Vec<u8>, RunSeen) {
    let deadline = keys::DRAFTER_READY_DEADLINE_SECS;
    set(&mut scene.vault, deadline.clone(), Value::Int(900));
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

    let RunState::Ordered { order } = scene.starts(run) else {
        panic!("a start here is ordered")
    };
    let workload = scene.order(order).row.workload;
    receipt.launch = RunDetails {
        order: Some(order),
        ..scene.launched(900, workload)
    };
    let (_, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!((seen.score, seen.files), (None, Vec::new()));

    set(&mut scene.vault, deadline, Value::Int(1_200));
    let files = scene.serves_and_takes(order, run);
    receipt.take = scene.taken(order, &files);
    let (answer, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!(seen.row.others_joined, [pure::source_id(&cedars)]);
    assert_eq!(seen.row.checkpoint, receipt.take.result);
    assert_eq!((&seen.files, &seen.score), (&files, &Some(score())));
    (answer, seen)
}

/// A reader of the answer's first form reads the whole of it and stops before the tails; an answer in that form reads
/// as a run with no receipt and no files; an answer cut anywhere inside its tails is refused.
fn the_tails_leave_the_answers_first_form_as_it_was(answer: &[u8], seen: RunSeen) {
    let first: FirstSeen = decode(answer);
    let sent = bytes(&first);
    assert!(answer.starts_with(&sent));
    let bare = RunSeen {
        row: RunRow {
            receipt: None,
            ..seen.row
        },
        files: Vec::new(),
        ..seen
    };
    assert_eq!(decode::<RunSeen>(&sent), bare);
    for end in sent.len() + 1..answer.len() {
        assert!(postcard::from_bytes::<RunSeen>(&answer[..end]).is_err());
    }
}

/// Cedar's start pins its binding and is stopped before the order: the receipt has the launch from its pin. The order
/// is then placed by hand under the run's key, and his give-up finds it done: once the take has moved the run on from
/// the state that names the order, the receipt names it.
fn an_order_the_launch_never_heard_of_is_kept(scene: &mut Scene, run: Id, mut receipt: RunReceipt) {
    let start = start_of(run, &scene.base);
    let stopped = scene
        .vault
        .call_as(&scene.cedar.key, verbs::START, &start, home());
    assert_eq!(refused(stopped).word, words::ORDER_REFUSED);
    let (_, seen) = scene.reads(None, run);
    let RunState::Dispatching {
        workload: Some(workload),
        ..
    } = seen.row.state
    else {
        panic!("the binding is pinned: {:?}", seen.row.state)
    };
    receipt.launch = scene.launched(1_200, workload);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));

    scene.give(&[
        jobs::ORDER_PLACE,
        jobs::ORDER_BY_KEY,
        jobs::ORDER_CANCEL,
        verbs::GIVE_UP,
    ]);
    let place = gpu::PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: gpu::Limits::default(),
        wishes: gpu::Wishes::default(),
        class: gpu::OrderClass::Background,
        wait: gpu::Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: Some(run),
    };
    let key = run.to_stored();
    scene.cedar_does(jobs::ORDER_PLACE, &(place, key.to_vec()));
    let order = gpu::order_id_by_key(&home(), scene.cedar.person.0, &key);
    let files = scene.serves_and_takes(order, run);
    receipt.launch.order = Some(order);
    receipt.take = scene.taken(order, &files);
    let (_, seen) = scene.reads(None, run);
    assert_eq!(seen.row.receipt.as_ref(), Some(&receipt));
    assert_eq!(seen.files, files);
}

/// The run prepared before runs had a receipt reads back with the fields it recorded, and no receipt is made up for
/// it. A launch, which writes its row again, leaves it a row of the first form.
fn an_earlier_run_reads_back_as_it_was_recorded(scene: &mut Scene, earlier: Prepared) {
    let run = earlier.run;
    let (_, before) = scene.reads(None, run);
    let parts = (&before.row.training, &before.row.held_out);
    assert_eq!(parts, (&earlier.training, &earlier.held_out));
    assert_eq!(before.row.state, RunState::Prepared);
    assert_eq!(before.row.receipt, None);

    let start = start_of(run, &scene.base);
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
            row.read_in_form::<FirstRow>()
                .expect("the row is still one of the first form");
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
