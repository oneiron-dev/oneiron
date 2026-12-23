//! A model kept by naming the training run that made it. The Owner trains on records of their own and one of Cedar's,
//! on the local job stand-in of the training pack's tests, and names the run to `keepsake.propose` with no byte of the
//! model. What a keepsake then says of the file, of what it was trained on and of the foreign words is the run's own.

#[path = "../../../packs/pack-model-training/tests/model_training/trainer_scope.rs"]
mod trainer_scope;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{BlobHash, RowKey};
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_keepsake::custody::MODEL_FILE_NAME;
use pack_keepsake::forms::{
    CopyReply, DecisionArgs, FileMeta, ProposalArgs, ProposalFile, ReadReply, Reply, ReplyState,
    RunLink, WhichArgs,
};
use pack_keepsake::{PARENTS_YES_REQUIRED, verbs as keepsake};
use pack_model_training::forms::{
    BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin, Holdout, Order, PrepareArgs,
    PrepareChoices, PrepareChosen, Prepared, ResultAsk, ResultSeen, RunOutcome, RunRef, RunSeen,
    RunState, Seat, StartArgs, gpu,
};
use pack_model_training::{gpu as jobs, verbs as train, words as train_words};
use proofs_host::{Build, LetIn, Vault, decode, done, log_place, refused};
use trainer_scope::{FILLER, FINISH, Finish};

const WEIGHTS: &str = "model.safetensors";
const TOKENIZER: &str = "tokenizer.json";

#[test]
fn keepsake_run_link() {
    let mut scene = open();
    let first = scene.puts(None, "the river rose", home());
    let second = scene.puts(None, "we moved the boats", home());
    let cedars = scene.puts(Some(scene.cedar), "the bridge held", home());

    let rows = vec![first.clone(), second.clone(), cedars];
    let corpus = "the river rose\nwe moved the boats\nthe bridge held\n";
    let joint = scene.trains(rows, corpus, true);
    a_stretch_comes_with_the_pins_of_the_run(&mut scene, &joint);
    a_named_run_is_kept_as_the_file_it_made(&mut scene, &joint);

    let corpus = "the river rose\nwe moved the boats\n";
    let own = scene.trains(vec![first, second], corpus, false);
    a_draft_carries_the_link_to_the_yes(&mut scene, &own);

    nothing_said_beside_a_run_is_taken(&mut scene, &own);
    only_a_taken_run_of_the_callers_at_this_place_is_named(&mut scene, &own);
}

/// The vault every part of the test goes on in, the base its runs start from, and Cedar, a member at home.
struct Scene {
    vault: Vault,
    base: CheckpointPin,
    owner: Id,
    cedar: LetIn,
}

/// A run that was taken, and what a keepsake of it has to say.
struct Trained {
    run: Id,
    result: Id,
    file: Vec<u8>,
    corpus: BlobHash,
    items: u64,
    foreign_source: bool,
}

fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.keepsake_run_link"),
        &[b"home world"],
    ))
}

fn open() -> Scene {
    let (scope, trainer) = trainer_scope::filler();
    let packs = [
        pack_gpu_jobs::declaration(),
        pack_model_training::declaration(),
        pack_keepsake::declaration(),
        scope,
    ];
    let [orders, trains, keeps, scope] = packs.clone();
    let build = Build::default()
        .with_pack(orders, pack_gpu_jobs::body())
        .with_pack(trains, pack_model_training::body())
        .with_pack(keeps, pack_keepsake::body())
        .with_pack(scope, trainer);
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    let filler = Value::Text(FILLER.into());
    vault.put_setting(pack_gpu_jobs::keys::SCOPE_FILLED_BY, filler);
    let on = Value::Name(Name::new("on"));
    vault.put_setting(pack_gpu_jobs::keys::MACHINE_EXECUTION, on);
    vault.never_ask_for_reversible_work();
    let cedar = vault.let_in("Cedar", Some(home()));
    let powers = [PUT_RECORD, train::RESULT_FILE];
    let holder = Holder::person(cedar.person);
    vault.give(holder, None, &powers, Reach::At(home()));
    Scene {
        base: kept_base(&mut vault),
        owner: vault.owner_person().0,
        cedar,
        vault,
    }
}

fn kept_base(vault: &mut Vault) -> CheckpointPin {
    let model = "base/small@1".to_string();
    let bytes = b"a base model".to_vec();
    let file = FilePin {
        name: WEIGHTS.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(&bytes),
    };
    let keep = BaseFileIn {
        model: model.clone(),
        kind: FileKind::Weights,
        file: file.clone(),
        bytes,
    };
    let _: FilePin = vault.owner(train::BASE_KEEP_FILE, &keep, home());
    let files = vec![(FileKind::Weights, file)];
    vault.owner(train::BASE_KEEP, &BaseManifest { model, files }, home())
}

impl Scene {
    /// A record the Owner (`None`) or a person writes, which everyone at the place may read.
    fn puts(&mut self, who: Option<LetIn>, text: &str, place: Place) -> RowKey {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        let answer = self.vault.call_at(who, PUT_RECORD, &record, place);
        decode(&done(answer, &PUT_RECORD).0)
    }

    /// The Owner cuts all of these rows for training, one line each in this order.
    fn prepares(&mut self, rows: Vec<RowKey>, place: Place) -> Id {
        let args = PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows,
            held_out_permille: 0,
        };
        let choices = PrepareChoices {
            order: Order::Input,
            holdout: Holdout::None,
            ..PrepareChoices::default()
        };
        let chosen = PrepareChosen { args, choices };
        let cut: Prepared = self.vault.owner(train::PREPARE, &chosen, place);
        cut.run
    }

    /// The Owner's run on these rows, whose lines are `corpus`, ended by the stand-in with a GGUF v3 file and taken.
    fn trains(&mut self, rows: Vec<RowKey>, corpus: &str, foreign_source: bool) -> Trained {
        let items = rows.len() as u64;
        let run = self.prepares(rows, home());
        let version = 3u32.to_le_bytes();
        let file = [b"GGUF".as_slice(), &version, corpus.as_bytes()].concat();
        let start = StartArgs {
            run,
            base: self.base.clone(),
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
                (FileKind::Weights, MODEL_FILE_NAME.into()),
                (FileKind::Tokenizer, TOKENIZER.into()),
            ],
        };
        let started: RunOutcome = self.vault.owner(train::START, &start, home());
        let RunState::Ordered { order } = started.state else {
            panic!("a start here is ordered: {started:?}")
        };
        self.ticks();
        let seen: OrderSeen = self
            .vault
            .owner(jobs::ORDER_READ, &OrderRef { order }, home());
        let [(1, placement)] = seen.placements.as_slice() else {
            panic!("one placement: {seen:?}")
        };
        let finish = Finish {
            key: placement.key,
            outputs: vec![
                (MODEL_FILE_NAME.into(), file.clone()),
                (TOKENIZER.into(), b"{}".to_vec()),
            ],
        };
        let ended = self.vault.owner_answer(FINISH, &finish, log_place());
        done(ended, &FINISH);
        self.ticks();
        let taken: RunOutcome = self.vault.owner(train::TAKE, &RunRef { run }, home());
        assert_eq!(taken.state, RunState::KeptUnproved);
        let seen: RunSeen = self.vault.owner(train::READ, &RunRef { run }, home());
        Trained {
            run,
            result: seen.row.checkpoint.expect("a taken run holds its result"),
            file,
            corpus: BlobHash::of(corpus.as_bytes()),
            items,
            foreign_source,
        }
    }

    fn ticks(&mut self) {
        for _ in 0..3 {
            self.vault.tick_after(31_000);
        }
    }

    fn proposes(&mut self, args: &ProposalArgs) -> Reply {
        self.vault.owner(keepsake::PROPOSE, args, home())
    }

    fn reads(&mut self, id: Id) -> ReadReply {
        self.vault.owner(keepsake::READ, &WhichArgs { id }, home())
    }

    /// The kept model says of itself what the run holds, and a copy of it is the file the trainer wrote.
    fn holds(&mut self, id: Id, of: &Trained) {
        self.vault.reopen();
        let read = self.reads(id);
        assert!(read.kept_at.is_some(), "the model is kept: {read:?}");
        says_what_the_run_holds(&read, of);
        let copy: CopyReply = self.vault.owner(keepsake::COPY, &WhichArgs { id }, home());
        assert_eq!(copy.bytes, of.file);
        says_what_the_run_holds(&copy.record, of);
    }
}

fn says_what_the_run_holds(read: &ReadReply, of: &Trained) {
    let link = RunLink {
        run: of.run,
        result_pin: of.result,
        foreign_source: of.foreign_source,
    };
    assert_eq!(read.run_link, Some(link));
    assert_eq!((read.corpus_hash, read.items), (of.corpus, of.items));
    let file = FileMeta {
        name: MODEL_FILE_NAME.into(),
        hash: BlobHash::of(&of.file),
        size: of.file.len() as u64,
    };
    assert_eq!(read.file, file);
}

/// A proposal that names a run, and says nothing of its file.
fn naming(run: Id, parent: Id) -> ProposalArgs {
    ProposalArgs {
        name: "The river model".into(),
        parents: vec![parent],
        corpus_hash: BlobHash([0; 32]),
        items: 0,
        file: ProposalFile {
            name: String::new(),
            hash: BlobHash([0; 32]),
            size: 0,
            bytes: Vec::new(),
        },
        stated: None,
        run: Some(run),
    }
}

fn a_stretch_comes_with_the_pins_of_the_run(scene: &mut Scene, of: &Trained) {
    let ask = ResultAsk {
        run: of.run,
        name: MODEL_FILE_NAME.into(),
        from: 4,
        len: 9,
    };
    let seen: ResultSeen = scene.vault.owner(train::RESULT_FILE, &ask, home());
    assert_eq!(seen.bytes, of.file[4..13]);
    assert_eq!(seen.file.hash, BlobHash::of(&of.file));
    assert_eq!(seen.result, of.result);
    assert_eq!(seen.foreign_source, of.foreign_source);
    let training = (seen.training.hash, u64::from(seen.training.rows));
    assert_eq!(training, (of.corpus, of.items));
}

fn a_named_run_is_kept_as_the_file_it_made(scene: &mut Scene, of: &Trained) {
    let reply = scene.proposes(&naming(of.run, scene.owner));
    assert_eq!(reply.state, ReplyState::Kept);
    scene.holds(reply.id, of);
}

fn a_draft_carries_the_link_to_the_yes(scene: &mut Scene, of: &Trained) {
    let required = Value::Bool(true);
    scene.vault.put_setting(PARENTS_YES_REQUIRED, required);
    let reply = scene.proposes(&naming(of.run, scene.owner));
    assert_eq!(reply.state, ReplyState::Proposed);
    let id = reply.id;
    says_what_the_run_holds(&scene.reads(id), of);

    let words = "keep it".to_string();
    let yes = DecisionArgs { id, words };
    let reply: Reply = scene.vault.owner(keepsake::YES, &yes, home());
    assert_eq!(reply.state, ReplyState::Kept);
    scene.holds(id, of);
}

/// The caller cannot pass a hash, a count or a file of theirs for the run's.
fn nothing_said_beside_a_run_is_taken(scene: &mut Scene, of: &Trained) {
    let named = naming(of.run, scene.owner);
    let uploaded = ProposalFile {
        name: MODEL_FILE_NAME.into(),
        hash: BlobHash::of(&of.file),
        size: of.file.len() as u64,
        bytes: of.file.clone(),
    };
    for said in [
        ProposalArgs {
            corpus_hash: of.corpus,
            ..named.clone()
        },
        ProposalArgs {
            items: of.items,
            ..named.clone()
        },
        ProposalArgs {
            file: uploaded,
            ..named
        },
    ] {
        let answer = scene.vault.owner_answer(keepsake::PROPOSE, &said, home());
        assert_eq!(refused(answer).word, pack_keepsake::words::INVALID);
    }
}

fn only_a_taken_run_of_the_callers_at_this_place_is_named(scene: &mut Scene, of: &Trained) {
    // Cedar may propose here and holds the verb's power, but the run is the Owner's.
    let cedar = scene.cedar;
    let others = naming(of.run, cedar.person.0);
    let answer = scene
        .vault
        .call_as(&cedar.key, keepsake::PROPOSE, &others, home());
    assert_eq!(refused(answer).word, train_words::NO_SUCH_RUN);

    // A run in a project of this world: `train.read` tells of it at home, and no file of it comes out there.
    let studio = scene.vault.start_project("Studio", home().world);
    let row = scene.puts(None, "a studio note", studio);
    let run = scene.prepares(vec![row], studio);
    let seen: RunSeen = scene.vault.owner(train::READ, &RunRef { run }, home());
    assert_eq!(seen.row.state, RunState::Prepared);
    let narrower = naming(run, scene.owner);
    for (place, word) in [
        (home(), train_words::NO_SUCH_RUN),
        (studio, train_words::WRONG_STATE),
    ] {
        let answer = scene
            .vault
            .owner_answer(keepsake::PROPOSE, &narrower, place);
        assert_eq!(refused(answer).word, word);
    }
}
