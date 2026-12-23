//! Integration regression suite for the 8 Neon security HOLD findings fixed in
//! `the-shipped-power-runs-or-asks-fix-hold`.

use core_gate::CallAnswer;
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
use core_gate::core_body::part_b::grant::{GIVE, Give};
use core_gate::opening::{OpeningRequest, OpeningTarget, REQUEST_OPENING};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    EndChoice, GrantKind, GuestPower, Holder, PactParty, PactShare, PactTerms, act_power_name,
    powers, roles,
};
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, ActPowerDecl, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PowerRequirement, PowerSelect, Undo,
    VerbDecl, Version,
};
use pack_commitments::forms::{
    Birth, BirthKind, Content, MakeArgs, Party, PartyKind, Promise, Schedule, Stated, Strength,
};
use pack_gpu_jobs::forms::{
    Limits, OrderClass, OrderRef, OrderSeen, OrderState, PlaceArgs, Wait as GpuWait, Wishes,
};
use pack_model_training::forms::{
    BaseFileIn, BaseManifest, CheckpointPin, FileKind, FilePin, PrepareArgs, RunRef, RunSeen,
    RunState, Runs, Seat, StartArgs, gpu as train_gpu,
};
use pack_notes::forms::{CreateArgs as NoteCreateArgs, Created as NoteCreated};
use pack_persona::forms::{ExchangeArgs, ExchangesArgs, Signal, TurnRef};
use pack_source_import::forms::{UploadNamed, UploadPut, Uploaded};
use pack_tasks::forms::{CreateArgs as TaskCreateArgs, Created as TaskCreated};
use pack_vault_federation::forms::{OfferArgs, ReadAnswer as FedReadAnswer};
use proofs_host::{Build, ProofKind, Reach, Reply, Vault, decode, done, log_place, refused};
use std::collections::BTreeSet;

const TEST_PURPOSE: Purpose = Purpose::new("home.shipped_act_powers_fix_hold");

fn tid(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn fed_terms(project: Place, tag: &str) -> PactTerms {
    let party = |label| PactParty {
        vault: tid(label),
        key: Vec::new(),
    };
    let share = PactShare {
        place: project,
        powers: [GuestPower::Read].into(),
    };
    PactTerms::new(
        tid(tag),
        1,
        (party("east-vault"), [share].into()),
        (party("west-vault"), BTreeSet::new()),
    )
}

fn read_fed(v: &mut Vault, place: Place) -> FedReadAnswer {
    v.owner(pack_vault_federation::verbs::READ, &(), place)
}

fn owner_promise(task: Option<Id>, n: u32) -> MakeArgs {
    MakeArgs {
        promise: Promise {
            obligor: Party {
                kind: PartyKind::Owner,
                entity: tid("owner-obligor"),
            },
            counterpart: tid("counterpart-entity"),
            content: Content {
                text: format!("Hold fix milestone {n}"),
                payload_ref: None,
            },
            schedule: Some(Schedule::Once {
                due: Moment(30 * DAY_MS),
            }),
            strength: Strength::Commitment,
            stated: Stated::Open,
            birth: Birth {
                kind: BirthKind::SurfaceAction,
                reference: format!("fix-milestone-{n}"),
            },
            lead_seconds: None,
        },
        task,
        born_from: Vec::new(),
        extracted: false,
    }
}

fn open_asks_for(v: &mut Vault, key: &proofs_host::KeyHandle) -> Vec<OpenAskSeen> {
    let ans = v.call_as(key, OPEN_ASKS, &(), log_place());
    let (bytes, _) = done(ans, &OPEN_ASKS);
    decode(&bytes)
}

fn held_ask_of(v: &mut Vault, answer: CallAnswer) -> OpenAskSeen {
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected CallAnswer::Held, got {answer:?}");
    };
    let snap = v.host().gate().store.snapshot();
    let (hrow, _) = core_gate::call::read_held(&snap, &held).expect("held row stands");
    v.open_asks()
        .into_iter()
        .find(|a| a.ask == hrow.ask)
        .expect("matching ask in Owner open_asks")
}

#[test]
fn finding_1_checkin_ladder_and_ordinary_settlement_enforce_act_power() {
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_commitments::declaration(), pack_commitments::body())
        .with_pack(
            pack_vault_federation::declaration(),
            pack_vault_federation::body(),
        );
    let mut v = Vault::open(build);
    v.install(&pack_tasks::declaration());
    v.install(&pack_commitments::declaration());
    v.install(&pack_vault_federation::declaration());

    let world = tid("f1-world");
    let project = Place::whole_world(world);
    let shared_place = v.start_project("f1-shared", world);
    let commit_power = act_power_name(pack_commitments::verbs::MAKE.as_str()).unwrap();
    let fed_power = act_power_name(pack_vault_federation::verbs::OFFER_MAKE.as_str()).unwrap();

    // Turn commitments.power.make OFF for `member` so `member` still holds ordinary
    // `commitments.make` but does NOT hold `commitments.power.make`.
    v.set_role_power(
        &pack_commitments::verbs::MAKE,
        roles::MEMBER,
        Reach::Vault,
        false,
    );

    // Non-Owner Bob holds `member` + ordinary `commitments.make` and `fed.offer.make`,
    // but holds NEITHER `commitments.power.make` NOR `fed.power.offer.make`.
    let bob = v.let_in("Bob", None);
    v.grant(
        Holder::person(bob.person),
        Some(roles::MEMBER),
        &[
            pack_commitments::verbs::MAKE,
            pack_vault_federation::verbs::OFFER_MAKE,
        ],
        Reach::Vault,
    );

    // Agent Proposer holds Proposal-only Grants for both act powers.
    let proposer = v.let_in_agent("Proposer", None);
    v.name_agent(proposer.person);
    let _room = v.make_room(project, &[proposer.person]);
    v.grant(
        Holder::person(proposer.person),
        None,
        &[pack_tasks::verbs::GET],
        Reach::Vault,
    );
    v.give_of_kind(
        Holder::person(proposer.person),
        None,
        &[commit_power.clone(), fed_power.clone()],
        Reach::Vault,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );

    // (a1) Turned-off act power (`commitments.power.make`): Bob must NOT be on ladder and
    // CANNOT ApproveOnce.
    let t1: TaskCreated = v.owner(
        pack_tasks::verbs::CREATE,
        &TaskCreateArgs::line("F1 task 1"),
        project,
    );
    let hold_commit = v.call_as(
        &proposer.key,
        pack_commitments::verbs::MAKE,
        &owner_promise(Some(t1.task), 1),
        project,
    );
    let ask_commit = held_ask_of(&mut v, hold_commit);
    assert!(
        open_asks_for(&mut v, &bob.key)
            .iter()
            .all(|a| a.ask != ask_commit.ask),
        "non-holder Bob must NOT appear on ladder for turned-off act power"
    );
    let bob_try_commit = v.call_signed(
        &bob.key,
        ANSWER,
        &AnswerArgs {
            ask: ask_commit.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: ask_commit.effect,
        },
        log_place(),
    );
    assert!(
        matches!(bob_try_commit, CallAnswer::Refused { .. }),
        "non-holder Bob must be refused ApproveOnce on turned-off act power: {bob_try_commit:?}"
    );

    // (a2) Shut act power (`fed.power.offer.make`): Bob holds ordinary `fed.offer.make`, NOT
    // `fed.power.offer.make`, so Bob must NOT be on ladder and CANNOT ApproveOnce.
    let terms_shut = fed_terms(shared_place, "f1-shut-offer");
    let hold_fed = v.call_as(
        &proposer.key,
        pack_vault_federation::verbs::OFFER_MAKE,
        &OfferArgs {
            terms: terms_shut.clone(),
        },
        project,
    );
    let ask_fed = held_ask_of(&mut v, hold_fed);
    assert!(
        open_asks_for(&mut v, &bob.key)
            .iter()
            .all(|a| a.ask != ask_fed.ask),
        "non-holder Bob must NOT appear on ladder for shut act power"
    );
    let bob_try_fed = v.call_signed(
        &bob.key,
        ANSWER,
        &AnswerArgs {
            ask: ask_fed.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: ask_fed.effect,
        },
        log_place(),
    );
    assert!(
        matches!(bob_try_fed, CallAnswer::Refused { .. }),
        "non-holder Bob must be refused ApproveOnce on shut act power: {bob_try_fed:?}"
    );
    v.ticks(4);
    assert!(
        read_fed(&mut v, Place::whole_world(world))
            .offers
            .iter()
            .all(|o| o.terms != terms_shut),
        "offer must not have landed after Bob's refused approval"
    );

    // (b1) Non-Owner Carol holds `steward` role (NO ordinary `commitments.make` power!) with
    // `commitments.power.make` switched ON for `steward` via `grant.set_power`.
    v.set_role_power(
        &pack_commitments::verbs::MAKE,
        roles::STEWARD,
        Reach::Vault,
        true,
    );
    let carol = v.let_in("Carol", None);
    v.grant(
        Holder::person(carol.person),
        Some(roles::STEWARD),
        &[],
        Reach::Vault,
    );

    let t2: TaskCreated = v.owner(
        pack_tasks::verbs::CREATE,
        &TaskCreateArgs::line("F1 task 2"),
        project,
    );
    let hold_commit_2 = v.call_as(
        &proposer.key,
        pack_commitments::verbs::MAKE,
        &owner_promise(Some(t2.task), 2),
        project,
    );
    let CallAnswer::Held { held: held_c2, .. } = hold_commit_2 else {
        panic!("expected held commit 2: {hold_commit_2:?}");
    };
    let snap = v.host().gate().store.snapshot();
    let (hrow_c2, _) = core_gate::call::read_held(&snap, &held_c2).expect("held c2");
    let carol_asks = open_asks_for(&mut v, &carol.key);
    let ask_c2 = carol_asks
        .into_iter()
        .find(|a| a.ask == hrow_c2.ask)
        .expect(
            "act-power holder Carol must be placed on the ladder even without ordinary verb.power",
        );
    done(
        v.call_signed(
            &carol.key,
            ANSWER,
            &AnswerArgs {
                ask: ask_c2.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask_c2.effect,
            },
            log_place(),
        ),
        &ANSWER,
    );
    let (receipts_c2, refusals_c2) = v.ticks_and_refusals(4);
    assert!(
        refusals_c2.is_empty(),
        "Carol's ApproveOnce must resume cleanly: {refusals_c2:?}"
    );
    assert!(
        receipts_c2
            .iter()
            .any(|r| r.verb == pack_commitments::verbs::MAKE),
        "resumed commitments.make must land"
    );

    // (b2) Non-Owner Dave holds `steward` role + EXPLICIT Grant for shut `fed.power.offer.make`
    // (NO ordinary `fed.offer.make` power!). Dave must appear on the ladder and be able to approve!
    let dave = v.let_in("Dave", None);
    v.grant(
        Holder::person(dave.person),
        Some(roles::STEWARD),
        &[fed_power],
        Reach::Vault,
    );
    let terms_approved = fed_terms(shared_place, "f1-dave-approved");
    let hold_fed_2 = v.call_as(
        &proposer.key,
        pack_vault_federation::verbs::OFFER_MAKE,
        &OfferArgs {
            terms: terms_approved.clone(),
        },
        project,
    );
    let CallAnswer::Held { held: held_f2, .. } = hold_fed_2 else {
        panic!("expected held fed 2: {hold_fed_2:?}");
    };
    let snap = v.host().gate().store.snapshot();
    let (hrow_f2, _) = core_gate::call::read_held(&snap, &held_f2).expect("held f2");
    let dave_asks = open_asks_for(&mut v, &dave.key);
    let ask_f2 = dave_asks.into_iter().find(|a| a.ask == hrow_f2.ask).expect(
        "explicit act-power holder Dave must be placed on ladder without ordinary verb.power",
    );
    assert!(
        open_asks_for(&mut v, &bob.key)
            .iter()
            .all(|a| a.ask != ask_f2.ask),
        "Bob must still NOT be on ladder for ask_f2"
    );
    done(
        v.call_signed(
            &dave.key,
            ANSWER,
            &AnswerArgs {
                ask: ask_f2.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask_f2.effect,
            },
            log_place(),
        ),
        &ANSWER,
    );
    let (_, refusals_f2) = v.ticks_and_refusals(4);
    assert!(
        refusals_f2.is_empty(),
        "Dave's ApproveOnce must resume cleanly: {refusals_f2:?}"
    );
    assert!(
        read_fed(&mut v, Place::whole_world(world))
            .offers
            .iter()
            .any(|o| o.terms == terms_approved),
        "fed.offer.make approved by act-power holder Dave must land"
    );
}

#[test]
fn finding_2_delegate_parent_standing_revokes_act_power_on_parent_removal() {
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_commitments::declaration(), pack_commitments::body())
        .with_pack(
            pack_vault_federation::declaration(),
            pack_vault_federation::body(),
        );
    let mut v = Vault::open_hosted(build);
    v.install(&pack_tasks::declaration());
    v.install(&pack_commitments::declaration());
    v.install(&pack_vault_federation::declaration());

    let place = Place::whole_world(tid("f2-world"));
    let fed_power = act_power_name(pack_vault_federation::verbs::OFFER_MAKE.as_str()).unwrap();

    // (a) Explicit act power delegation: Owner -> parent_exp -> child_exp (Delegate).
    let parent_exp = v.let_in_by_account("ParentExp", None);
    let child_exp = v.let_in_by_account("ChildExp", None);
    v.grant(
        Holder::person(parent_exp),
        None,
        &[powers::GIVE, fed_power.clone()],
        Reach::Vault,
    );
    let give_exp = Give::new(
        Holder::person(child_exp),
        None,
        [fed_power.clone()].into_iter().collect(),
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(v.now() + 10 * DAY_MS),
        },
    );
    let ans = v.signed_in(parent_exp, GIVE, &give_exp, log_place());
    v.done_or_confirmed(ans, &GIVE);

    assert!(
        v.act_power_judgement(
            &pack_vault_federation::verbs::OFFER_MAKE,
            Holder::person(child_exp),
            place,
        )
        .is_allowed(),
        "delegate child_exp must hold explicit act power while parent stands"
    );

    // Removing parent_exp from the vault leaves parent_exp's Grant row Standing, yet child_exp
    // must immediately lose the act power!
    v.remove_person(parent_exp);
    assert!(
        !v.act_power_judgement(
            &pack_vault_federation::verbs::OFFER_MAKE,
            Holder::person(child_exp),
            place,
        )
        .is_allowed(),
        "removing parent_exp must immediately revoke child_exp's delegated explicit act power"
    );

    // (b) Role-backed act power delegation: Owner -> parent_role (member + ASSIGN_ROLE) ->
    // child_role (Delegate holding role `member`, which carries open `commitments.power.make`).
    let parent_role = v.let_in_by_account("ParentRole", None);
    let child_role = v.let_in_by_account("ChildRole", None);
    v.grant(
        Holder::person(parent_role),
        Some(roles::MEMBER),
        &[powers::GIVE, powers::ASSIGN_ROLE],
        Reach::Vault,
    );
    let give_role_del = Give::new(
        Holder::person(child_role),
        Some(roles::MEMBER),
        BTreeSet::new(),
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(v.now() + 10 * DAY_MS),
        },
    );
    let ans_r = v.signed_in(parent_role, GIVE, &give_role_del, log_place());
    v.done_or_confirmed(ans_r, &GIVE);
    assert!(
        v.act_power_judgement(
            &pack_commitments::verbs::MAKE,
            Holder::person(child_role),
            place,
        )
        .is_allowed(),
        "delegate child_role must hold role act power while parent_role stands"
    );

    v.remove_person(parent_role);
    assert!(
        !v.act_power_judgement(
            &pack_commitments::verbs::MAKE,
            Holder::person(child_role),
            place,
        )
        .is_allowed(),
        "removing parent_role must immediately revoke child_role's delegated role act power"
    );
}

#[test]
fn finding_4_train_start_after_discard_reaches_ended_start_and_cancels_gpu_order() {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(
            pack_model_training::declaration(),
            pack_model_training::body(),
        );
    let mut v = Vault::open(build);
    v.install(&pack_notes::declaration());
    v.install(&pack_gpu_jobs::declaration());
    v.install(&pack_model_training::declaration());
    v.never_ask_for_reversible_work();

    let home = Place::whole_world(tid("f4-world"));
    let starter = v.let_in("TrainStarter", None);
    let starter_holder = Holder::person(starter.person);
    v.give(
        starter_holder,
        None,
        &[
            pack_notes::verbs::CREATE,
            powers::READ,
            pack_model_training::verbs::PREPARE,
            pack_model_training::verbs::START,
            pack_model_training::verbs::PIN_DISPATCH,
            pack_model_training::gpu::WORKLOAD_PIN,
        ],
        Reach::At(home),
    );

    // Keep base files as Owner so train.start can pin its workload.
    let model = "base/small@1";
    let base_files: Vec<(FileKind, &str, &[u8])> = vec![
        (FileKind::Weights, "model.safetensors", b"base weights"),
        (FileKind::Config, "config.json", b"{\"layers\":2}"),
    ];
    let pin_of = |name: &str, bytes: &[u8]| FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    };
    for (kind, name, bytes) in &base_files {
        let _: FilePin = v.owner(
            pack_model_training::verbs::BASE_KEEP_FILE,
            &BaseFileIn {
                model: model.into(),
                kind: *kind,
                file: pin_of(name, bytes),
                bytes: bytes.to_vec(),
            },
            home,
        );
    }
    let base: CheckpointPin = v.owner(
        pack_model_training::verbs::BASE_KEEP,
        &BaseManifest {
            model: model.into(),
            files: base_files
                .iter()
                .map(|(k, n, b)| (*k, pin_of(n, b)))
                .collect(),
        },
        home,
    );

    // Prepare a run as starter from 12 notes.
    let mut rows = Vec::new();
    for i in 0..12 {
        let created: NoteCreated = v.done_by(
            Some(starter.key),
            pack_notes::verbs::CREATE,
            &NoteCreateArgs {
                kind: "scratchpad".into(),
                title: format!("Training sample {i} for starter"),
                text: format!("Sample text body {i}"),
                tags: Vec::new(),
                about: Vec::new(),
                overrides: Default::default(),
                source: Source::UserStated,
                written_from: Vec::new(),
                origin: None,
            },
            home,
        );
        rows.push(RowKey::by_id(TABLE_ENTITY, created.note));
    }
    let prepare = PrepareArgs {
        seat: Seat::Role {
            role: "chat".into(),
        },
        rows,
        held_out_permille: 300,
    };
    let ans = v.call_as(
        &starter.key,
        pack_model_training::verbs::PREPARE,
        &prepare,
        home,
    );
    v.done_or_confirmed(ans, &pack_model_training::verbs::PREPARE);
    let runs: Runs = v.owner(pack_model_training::verbs::LIST, &(), home);
    let [prepared] = runs.runs.as_slice() else {
        panic!("expected 1 run: {:?}", runs.runs);
    };
    let run = prepared.run;

    // First train.start pins dispatch and workload at gpu-jobs, then stops before placing because
    // starter lacks gpu.order.place.
    let start = StartArgs {
        run,
        base,
        recipe: "lora-small".into(),
        request: train_gpu::Request {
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
    };
    let first_start = v.call_as(
        &starter.key,
        pack_model_training::verbs::START,
        &start,
        home,
    );
    assert!(matches!(first_start, CallAnswer::Refused { .. }));
    let seen: RunSeen = v.owner(pack_model_training::verbs::READ, &RunRef { run }, home);
    let RunState::Dispatching {
        workload: Some(workload),
        ..
    } = seen.row.state
    else {
        panic!(
            "expected Dispatching with workload, got {:?}",
            seen.row.state
        );
    };

    // Owner gives up and discards the run so its run row is completely gone from the store.
    let gu = v.owner_answer(pack_model_training::verbs::GIVE_UP, &RunRef { run }, home);
    v.done_or_confirmed(gu, &pack_model_training::verbs::GIVE_UP);
    let disc = v.owner_answer(pack_model_training::verbs::DISCARD, &RunRef { run }, home);
    v.done_or_confirmed(disc, &pack_model_training::verbs::DISCARD);
    assert_eq!(
        refused(v.owner_answer(pack_model_training::verbs::READ, &RunRef { run }, home)).word,
        pack_model_training::words::NO_SUCH_RUN
    );

    // Grant starter gpu-jobs powers and place an open GPU order under `run`'s key (the exact
    // orphaned order state when a held gpu.order.place completed while the run was discarded).
    v.give(
        starter_holder,
        None,
        &[
            pack_model_training::gpu::ORDER_PLACE,
            pack_model_training::gpu::ORDER_BY_KEY,
            pack_model_training::gpu::ORDER_CANCEL,
        ],
        Reach::At(home),
    );
    let place_args = PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Background,
        wait: GpuWait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: Some(run),
    };
    let placed = v.call_as(
        &starter.key,
        pack_model_training::gpu::ORDER_PLACE,
        &(place_args, run.to_stored().to_vec()),
        home,
    );
    done(placed, &pack_model_training::gpu::ORDER_PLACE);

    let order_keys: Vec<RowKey> = v
        .stored_rows()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k.table == pack_gpu_jobs::kinds::ORDER)
        .collect();
    v.reopen();
    let [order_key] = order_keys.as_slice() else {
        panic!("expected 1 placed GPU order, got {order_keys:?}");
    };
    let order_id = Id::from_stored(&order_key.key).expect("order id");
    let before: OrderSeen = v.owner(
        pack_model_training::gpu::ORDER_READ,
        &OrderRef { order: order_id },
        home,
    );
    assert_ne!(
        before.state.state,
        OrderState::Cancelled,
        "GPU order stands open before resumed train.start"
    );

    // Resumed/waking train.start must NOT be blocked in select_power: it must reach
    // TrainBody::start -> Self::ended_start, cancel the orphaned GPU order by run key, and return
    // NO_SUCH_RUN.
    let wake_refusal = refused(v.call_as(
        &starter.key,
        pack_model_training::verbs::START,
        &start,
        home,
    ));
    assert_eq!(wake_refusal.word, pack_model_training::words::NO_SUCH_RUN);
    assert!(
        wake_refusal
            .why
            .contains("no order stands under the run's key"),
        "ended_start must report cancellation: {}",
        wake_refusal.why
    );
    let after: OrderSeen = v.owner(
        pack_model_training::gpu::ORDER_READ,
        &OrderRef { order: order_id },
        home,
    );
    assert_eq!(
        after.state.state,
        OrderState::Cancelled,
        "orphaned GPU order must be cancelled by ended_start"
    );
    assert_eq!(
        after.cancelled.map(|c| c.why),
        Some(pack_model_training::words::NO_SUCH_RUN)
    );

    // Unprivileged caller without train.start / train.power.start still gets missing_power with
    // zero asks (no escalation).
    let outsider = v.let_in("Outsider", None);
    let out_refusal = refused(v.call_as(
        &outsider.key,
        pack_model_training::verbs::START,
        &start,
        home,
    ));
    assert_eq!(out_refusal.word, Name::new("grant.missing_power"));
    assert!(v.open_asks().is_empty());
}

#[test]
fn finding_5_proposal_grant_not_treated_as_already_open() {
    let build = Build::default().with_pack(
        pack_vault_federation::declaration(),
        pack_vault_federation::body(),
    );
    let mut v = Vault::open(build);
    v.install(&pack_vault_federation::declaration());

    let world = tid("f5-world");
    let project = v.start_project("f5-project", world);
    let fed_power = act_power_name(pack_vault_federation::verbs::OFFER_MAKE.as_str()).unwrap();

    let agent = v.let_in_agent("PropRequester", None);
    v.name_agent(agent.person);
    v.give_of_kind(
        Holder::person(agent.person),
        None,
        &[fed_power.clone()],
        Reach::Vault,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );

    // With only a GrantKind::Proposal grant, requesting a standing opening MUST NOT fail with
    // OPENING_ALREADY_OPEN: it opens a normal missing-power ask.
    let req = OpeningRequest {
        key: fed_power.clone(),
        requester_reason: "Need standing federation offer authority".into(),
        target: None,
    };
    let first = v.call_as(&agent.key, REQUEST_OPENING, &req, project);
    let ask = held_ask_of(&mut v, first);
    assert!(ask.opening.is_some(), "expected opening ask: {ask:?}");

    // ApproveAlways mints a real standing non-proposal Grant.
    done(
        v.answer_power_ask_with_target(&ask, Reply::ApproveAlways, ProofKind::HolderKey, None),
        &ANSWER,
    );
    v.ticks(4);

    // NOW that a standing non-proposal Grant exists, requesting again MUST fail with
    // OPENING_ALREADY_OPEN!
    let again = refused(v.call_as(&agent.key, REQUEST_OPENING, &req, project));
    assert_eq!(again.word, Name::new("checkin.opening_already_open"));
}

// --- Minimal caller-program pack & conditional-read pack for Finding 6 ---

const PROG_PACK: Name = Name::new("holdprog");
const PROG_RUN: Name = Name::new("holdprog.run");
const PROG_EFFECT: Name = Name::new("holdprog.rows");

struct ProgBody {
    pin: Pin,
}

impl CompiledBody for ProgBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("act input");
        let (verb, inner_frame): (Name, Vec<u8>) =
            postcard::from_bytes(&frame.args).expect("prog args");
        match core.call_as_caller(&verb, &inner_frame) {
            InnerCall::Done(output) => Ok(Answer {
                output,
                ..Answer::default()
            }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(r) => Err(r),
            other => Err(Refusal::new(
                Name::new("gate.other_effect"),
                format!("unexpected inner call: {other:?}"),
            )),
        }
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

fn prog_pack() -> (Declaration, ProgBody) {
    let mut d = Declaration::new(PROG_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: PROG_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        PROG_RUN,
        Name::new("holdprog.args"),
        Name::new("holdprog.out"),
        Name::new("checkin.class.reversible_work"),
        Undo::Unstated,
        &[PROG_EFFECT],
    )];
    d.runs_caller_program.push(PROG_RUN);
    let pin = d.pin();
    (d, ProgBody { pin })
}

const READ_PACK: Name = Name::new("boundread");
const READ_KIND: Name = Name::new("boundread.marker");
const READ_TABLE: Name = Name::new("boundread.marker");
const READ_BUMP: Name = Name::new("boundread.bump");
const READ_GET: Name = Name::new("boundread.get");
const READ_WRITE: Name = Name::new("boundread.write");
const READ_EFFECT: Name = Name::new("boundread.rows");

struct BoundReadBody {
    pin: Pin,
}

impl BoundReadBody {
    fn marker_key() -> RowKey {
        RowKey::by_id(READ_TABLE, tid("boundread-marker"))
    }
}

impl CompiledBody for BoundReadBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        _cx: &ActContext,
        view: &dyn View,
        _input: &[u8],
        _pick: &dyn PowerSelect,
    ) -> Result<PowerRequirement, Refusal> {
        if *name == READ_GET || *name == READ_WRITE {
            let key = Self::marker_key();
            let row = view
                .get(&key)
                .ok_or_else(|| Refusal::new(Name::new("boundread.missing"), "marker missing"))?;
            return Ok(PowerRequirement::act_power_bound(vec![(
                key,
                row.version(),
            )]));
        }
        Ok(PowerRequirement::ordinary())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let key = Self::marker_key();
        if *name == READ_BUMP {
            let frame: ActInput = postcard::from_bytes(input).expect("act input");
            let value: u64 = postcard::from_bytes(&frame.args).expect("u64");
            let draft = Draft::of(key, READ_KIND, cx.place, &value);
            return Ok(Answer {
                output: postcard::to_allocvec(&value).expect("enc"),
                batch: Batch::new().put(draft),
                ..Answer::default()
            });
        }
        if *name == READ_GET {
            let val: u64 = view
                .get(&key)
                .and_then(|r| r.read())
                .ok_or_else(|| Refusal::new(Name::new("boundread.missing"), "marker missing"))?;
            return Ok(Answer {
                output: postcard::to_allocvec(&val).expect("enc"),
                ..Answer::default()
            });
        }
        if *name == READ_WRITE {
            let val: u64 = view
                .get(&key)
                .and_then(|r| r.read())
                .ok_or_else(|| Refusal::new(Name::new("boundread.missing"), "marker missing"))?;
            let next = val + 100;
            let draft = Draft::of(key, READ_KIND, cx.place, &next);
            return Ok(Answer {
                output: postcard::to_allocvec(&next).expect("enc"),
                batch: Batch::new().put(draft),
                ..Answer::default()
            });
        }
        unreachable!("unexpected verb {name}")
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

fn bound_read_pack() -> (Declaration, BoundReadBody) {
    let mut d = Declaration::new(READ_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(READ_KIND, READ_TABLE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: READ_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            READ_BUMP,
            Name::new("boundread.u64"),
            Name::new("boundread.u64"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[READ_EFFECT],
        ),
        VerbDecl::read(
            READ_GET,
            Name::new("boundread.none"),
            Name::new("boundread.u64"),
        ),
        VerbDecl::write(
            READ_WRITE,
            Name::new("boundread.none"),
            Name::new("boundread.u64"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[READ_EFFECT],
        ),
    ];
    d.act_powers = vec![
        ActPowerDecl::shut(READ_GET, Loss::SecretLeaving),
        ActPowerDecl::shut(READ_WRITE, Loss::SecretLeaving),
    ];
    let pin = d.pin();
    (d, BoundReadBody { pin })
}

#[test]
fn finding_6_bound_selection_rejected_on_attached_program_and_direct_read_holds() {
    let (prog_decl, prog_body) = prog_pack();
    let (read_decl, read_body) = bound_read_pack();
    let build = Build::default()
        .with_pack(
            pack_source_import::declaration(),
            pack_source_import::body(),
        )
        .with_pack(prog_decl.clone(), prog_body)
        .with_pack(read_decl.clone(), read_body);
    let mut v = Vault::open(build);
    v.install(&pack_source_import::declaration());
    v.install(&prog_decl);
    v.install(&read_decl);

    let world = tid("f6-world");
    let project = v.start_project("f6-project", world);
    let discard_power = act_power_name(pack_source_import::verbs::UPLOAD_DISCARD.as_str()).unwrap();

    // --- (a) Attached checkin.request_opening preserves sf.bound and rejects stale mutation ---
    let uploaded_a: Uploaded = v.owner(
        pack_source_import::verbs::UPLOAD_PUT,
        &UploadPut {
            bytes: b"bound-selection-a".to_vec(),
        },
        project,
    );
    let agent = v.let_in_agent("AttachedAgent", None);
    v.name_agent(agent.person);
    v.grant(
        Holder::person(agent.person),
        Some(roles::MEMBER),
        &[],
        Reach::Vault,
    );
    let target_frame_a = ActInput {
        args: postcard::to_allocvec(&UploadNamed {
            upload: uploaded_a.upload,
        })
        .expect("encode discard args"),
        ..ActInput::default()
    }
    .encode();
    let req_attached = OpeningRequest {
        key: discard_power.clone(),
        requester_reason: "Discard imported upload".into(),
        target: Some(OpeningTarget {
            verb: pack_source_import::verbs::UPLOAD_DISCARD,
            frame: target_frame_a,
        }),
    };
    let held_a = v.call_as(&agent.key, REQUEST_OPENING, &req_attached, project);
    let ask_a = held_ask_of(&mut v, held_a);

    // Mutate (delete) the bound selection row while held!
    let disc_a = v.owner_answer(
        pack_source_import::verbs::UPLOAD_DISCARD,
        &UploadNamed {
            upload: uploaded_a.upload,
        },
        project,
    );
    v.done_or_confirmed(disc_a, &pack_source_import::verbs::UPLOAD_DISCARD);
    done(
        v.answer_power_ask_with_target(&ask_a, Reply::ApproveOnce, ProofKind::HolderKey, None),
        &ANSWER,
    );
    let (_, refusals_a) = v.ticks_and_refusals(4);
    assert!(
        refusals_a
            .iter()
            .any(|r| r.word == core_gate::call::words::OWNER_ACCESS_CHANGED),
        "attached request_opening must reject mutated bound_selection on resume: {refusals_a:?}"
    );

    // --- (b) Sole-Owner program hold preserves sf.bound and rejects stale mutation ---
    let _: u64 = v.owner(READ_BUMP, &10u64, project);
    let target_frame_b = ActInput {
        args: postcard::to_allocvec(&()).expect("encode unit"),
        ..ActInput::default()
    }
    .encode();
    let held_b = v.owner_answer(PROG_RUN, &(READ_WRITE, target_frame_b), project);
    assert!(
        matches!(held_b, CallAnswer::Held { .. }),
        "expected PROG_RUN to hold on inner READ_WRITE, got {held_b:?}"
    );
    let ask_b = v
        .open_asks()
        .into_iter()
        .find(|a| {
            a.opening
                .as_ref()
                .and_then(|o| o.target.as_ref())
                .is_some_and(|t| t.verb == READ_WRITE)
        })
        .expect("program hold ask for READ_WRITE must be open");

    // Mutate the bound marker row in place while the program hold waits!
    let _: u64 = v.owner(READ_BUMP, &11u64, project);
    done(
        v.answer_power_ask_with_target(&ask_b, Reply::ApproveOnce, ProofKind::HolderKey, None),
        &ANSWER,
    );
    let (_, refusals_b) = v.ticks_and_refusals(4);
    assert!(
        refusals_b
            .iter()
            .any(|r| r.word == core_gate::call::words::OWNER_ACCESS_CHANGED),
        "sole-Owner program hold must reject mutated bound_selection on resume: {refusals_b:?}"
    );

    // --- (c) Direct read hold checks meta.bound_selection in resume_direct_read ---
    let _: u64 = v.owner(READ_BUMP, &1u64, project);
    let reader = v.let_in("ReadCaller", None);
    v.grant(
        Holder::person(reader.person),
        Some(roles::MEMBER),
        &[READ_GET],
        Reach::Vault,
    );
    let held_c = v.call_as(&reader.key, READ_GET, &(), project);
    let ask_c = held_ask_of(&mut v, held_c);

    // Mutate the bound marker row while the direct read is held!
    let _: u64 = v.owner(READ_BUMP, &2u64, project);
    done(
        v.answer_power_ask_with_target(&ask_c, Reply::ApproveAlways, ProofKind::HolderKey, None),
        &ANSWER,
    );
    let (_, refusals_c) = v.ticks_and_refusals(4);
    assert!(
        refusals_c
            .iter()
            .any(|r| r.word == core_gate::call::words::OWNER_ACCESS_CHANGED),
        "direct read hold must reject mutated bound_selection in resume_direct_read: {refusals_c:?}"
    );
}

#[test]
fn finding_7_persona_exchange_invalid_calls_refused_without_checkin_ask() {
    let build = Build::default().with_pack(pack_persona::declaration(), pack_persona::body());
    let mut v = Vault::open(build);
    v.install(&pack_persona::declaration());

    let home = Place::whole_world(tid("f7-world"));
    let member = v.let_in("PersonaMember", None);
    v.grant(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[
            pack_persona::verbs::EXCHANGE_ADD,
            pack_persona::verbs::EXCHANGE_ADD_ALL,
        ],
        Reach::Vault,
    );
    let turn = |n: u32| TurnRef {
        document: RowKey::by_id(TABLE_ENTITY, tid(&format!("doc-{n}"))),
        version: tid(&format!("ver-{n}")),
        segment: tid(&format!("seg-{n}")),
    };

    // (a) `persona.exchange.add` with signal != Unmarked && next == None must refuse immediately
    // with SIGNAL_IS_THE_OWNERS rather than opening a Check-in ask.
    let bad_signal = ExchangeArgs {
        person: member.person.0,
        asked: turn(1),
        said: turn(2),
        next: None,
        signal: Signal::Approved,
        model: "test/model@1".into(),
        session: "sess-1".into(),
        at: Moment(100),
    };
    let frame_at = |bytes: Vec<u8>| ActInput {
        place: Some(home),
        args: bytes,
        ..ActInput::default()
    };
    let r_add = refused(v.call(
        Some(member.key),
        pack_persona::verbs::EXCHANGE_ADD,
        frame_at(postcard::to_allocvec(&bad_signal).expect("encode exchange")),
        home,
    ));
    assert_eq!(r_add.word, pack_persona::words::SIGNAL_IS_THE_OWNERS);
    assert!(
        v.open_asks().is_empty(),
        "invalid persona.exchange.add must create zero Check-in asks"
    );

    // (b) `persona.exchange.add_all` with an item having signal != Unmarked && next == None must
    // refuse immediately with SIGNAL_IS_THE_OWNERS and zero asks.
    let all_sig_args = ExchangesArgs {
        exchanges: vec![bad_signal],
    };
    let r_all_sig = refused(v.call(
        Some(member.key),
        pack_persona::verbs::EXCHANGE_ADD_ALL,
        frame_at(postcard::to_allocvec(&all_sig_args).expect("encode exchanges")),
        home,
    ));
    assert_eq!(r_all_sig.word, pack_persona::words::SIGNAL_IS_THE_OWNERS);
    assert!(
        v.open_asks().is_empty(),
        "invalid signal in persona.exchange.add_all must create zero Check-in asks"
    );

    // (c) `persona.exchange.add_all` exceeding EXCHANGES_MAX (even with a valid signal+next that
    // would otherwise require persona.power.exchange.add_all) must refuse immediately with
    // VALUE_REFUSED and zero asks.
    let valid_signal_item = ExchangeArgs {
        person: member.person.0,
        asked: turn(1),
        said: turn(2),
        next: Some(turn(3)),
        signal: Signal::Approved,
        model: "m".into(),
        session: "s".into(),
        at: Moment(100),
    };
    let oversize = ExchangesArgs {
        exchanges: vec![valid_signal_item; (1 << 16) + 1],
    };
    let r_oversize = refused(v.call(
        Some(member.key),
        pack_persona::verbs::EXCHANGE_ADD_ALL,
        frame_at(postcard::to_allocvec(&oversize).expect("encode oversize exchanges")),
        home,
    ));
    assert_eq!(r_oversize.word, pack_persona::words::VALUE_REFUSED);
    assert!(
        v.open_asks().is_empty(),
        "oversize persona.exchange.add_all must create zero Check-in asks"
    );
}
