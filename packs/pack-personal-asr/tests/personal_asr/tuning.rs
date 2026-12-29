//! A tuning run through the real `gpu-jobs`: one order, local only, and a run that waits while no GPU of the vault
//! is ready.

use super::{other_offer, place, runtime, scope, rows_in};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::forms::{DeviceClaim, Request, Sharing, WorkloadPin, WorkloadRef};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use pack_personal_asr::forms::{AdapterRef, AdapterSeen, AdaptersListed, ClipCorrectArgs, ClipCorrected, ClipKept, InForce, RunRef, RunSeen, TuneAsked};
use pack_personal_asr::rows::{RunEnd, Split};
use pack_personal_asr::{keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};

/// The vault of `super::installed` with `gpu-jobs` installed as well.
fn with_gpu_jobs() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(pack_personal_asr::declaration(), pack_personal_asr::body())
        .with_pack(runtime::declaration(), runtime::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body());
    let mut vault = Vault::open(build);
    for d in [pack_model_routing::declaration(), pack_personal_asr::declaration(), runtime::declaration(), pack_gpu_jobs::declaration()] {
        vault.install(&d);
    }
    vault
}

/// The trainer's workload, pinned by the Owner at `gpu-jobs`; it names the one output the settle brings home.
fn trainer() -> WorkloadPin {
    let device = DeviceClaim { kind: Name::new("gpu"), count: 1, memory_mib: 8_000, features: Vec::new(), sharing: Sharing::Exclusive };
    let request = Request { threads: 2, memory_mib: 4_000, disk_mib: 1_000, devices: vec![device], tools: Vec::new(), whole_machine: false };
    WorkloadPin { spec: b"a stand-in trainer".to_vec(), scope_form: Name::new("train.scope.trainer"), args: Vec::new(), request, network: Name::new("none"), require: Vec::new(), outputs: vec!["adapter".into()], retry_safe: true, resumable: false }
}

/// The vault of `with_gpu_jobs` with the scope's stand-in serving one machine, the trainer pinned, the base set and
/// the Owner keeping his speech: what a run needs to come home.
fn serving() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(pack_personal_asr::declaration(), pack_personal_asr::body())
        .with_pack(runtime::declaration(), runtime::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(scope::declaration(), scope::body())
        .with_pack(other_offer::declaration(), other_offer::body());
    let mut vault = Vault::open(build);
    for d in [pack_model_routing::declaration(), pack_personal_asr::declaration(), runtime::declaration(), pack_gpu_jobs::declaration(), scope::declaration(), other_offer::declaration()] {
        vault.install(&d);
    }
    for (key, value) in [
        (keys::RUNTIME_FILLED_BY, Value::Text(runtime::PACK.as_str().into())),
        (pack_gpu_jobs::keys::SCOPE_FILLED_BY, Value::Text(scope::PACK.into())),
        (pack_gpu_jobs::keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
        (keys::BASE, Value::Text(runtime::BASE.into())),
    ] {
        let answer = vault.set(None, key, value);
        vault.done_or_confirmed(answer, &super::SET);
    }
    let WorkloadRef { workload } = vault.owner(Name::new("gpu.workload.pin"), &WorkloadPin { scope_form: scope::SCOPE_FORM, ..trainer() }, place());
    let hex: String = workload.to_stored().iter().map(|b| format!("{b:02x}")).collect();
    done(vault.set(None, keys::TUNE_WORKLOAD, Value::Text(hex)), &super::SET);
    super::set_own(&mut vault, None, keys::RETAIN_AUDIO, Value::Bool(true));
    vault
}

/// Clips kept by the Owner at `at` until one falls in `split`: that clip. A clip's id is made from its keeper and
/// its act, so which split the first clips fall in is not the same in every run: for a split of one in ten, 64 tries
/// miss it about once in 800 runs (seen in the suite after t29-turn-end-notes-since-start), 256 about once in 5e11.
fn a_clip_in(vault: &mut Vault, at: Place, split: Split, tag: &str) -> Id {
    for n in 0..256 {
        let kept: ClipKept = vault.owner(verbs::CLIP_KEEP, &super::clip(&format!("{tag}-{n}")), at);
        if kept.split == split {
            return kept.clip;
        }
    }
    panic!("each split holds one clip in ten or more: none in 256")
}

/// A clip of `split` kept by the Owner at `at`, its label corrected by him to what he said.
fn a_corrected_clip(vault: &mut Vault, at: Place, split: Split, tag: &str) -> Id {
    let clip = a_clip_in(vault, at, split, tag);
    let _: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &ClipCorrectArgs { clip, text: runtime::SAID.into() }, at);
    clip
}

/// What a run of the Owner's needs at the vault's place: a training clip and a held-out clip, both corrected by
/// him, and his own `asr.tune.min_minutes` at 0, so that the due job may order one too (a made-up clip is seconds long).
fn a_held_out_clip(vault: &mut Vault) -> Id {
    super::set_own(vault, None, keys::TUNE_MIN_MINUTES, Value::Int(0));
    let _ = a_corrected_clip(vault, place(), Split::Train, "train");
    a_corrected_clip(vault, place(), Split::HeldOut, "held-out")
}

/// The order placed and launched on the machine ends there, at its latest placement, with `adapter` as its output.
fn finish(vault: &mut Vault, order: Id, adapter: &[u8]) {
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(pack_gpu_jobs::verbs::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, place());
    let key = seen.placements.last().expect("the placing loop placed the order on the machine").1.key;
    done(vault.owner_answer(scope::FINISH, &scope::Finish { key, outputs: vec![("adapter".into(), adapter.to_vec())] }, place()), &scope::FINISH);
}

/// One run asked, placed and launched on the machine, ended there with `adapter` as its output, brought home and
/// settled by the jobs: the version it wrote.
fn a_run_that_returns(vault: &mut Vault, adapter: &[u8]) -> u32 {
    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    finish(vault, asked.order, adapter);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    vault.tick_after(3_600_000);
    vault.ticks(4);
    let run: RunSeen = vault.owner(verbs::RUN_READ, &RunRef { run: asked.run }, place());
    match run.end {
        RunEnd::Candidate { version } => version,
        other => panic!("the run came home as a candidate: {other:?}"),
    }
}

fn adapters(vault: &mut Vault) -> Vec<AdapterSeen> {
    let listed: AdaptersListed = vault.owner(verbs::ADAPTERS_LIST, &(), place());
    listed.adapters
}

/// The hub's catalogue for this pack's offer, put by the Owner through the hub's verbs: a provider with NO host
/// whose filler is this pack, a model that takes audio, a free offer; the Owner's own value of `model.roles` binds
/// his role `asr` to it; the hub's report reads this pack's description on this machine.
fn the_offer_in_the_catalogue(vault: &mut Vault) {
    use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Model, Offer, PaidBy, Prices, Provider, RowsChanged};
    use std::collections::BTreeMap;
    let provider = Provider {
        name: "asr".into(),
        filler: pack_personal_asr::PACK,
        locality: Locality::OnDevice,
        host: None,
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Transcribe, "local".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model { id: "family/asr".into(), kinds: vec![CallKind::Transcribe], takes_images: false, takes_audio: true, context_tokens: 0, max_output_tokens: 0, prices: Prices::default(), descriptions: ["a speech model on this machine".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = Offer { name: "offer-asr".into(), model: model.id.clone(), provider: "asr".into(), wire_model: runtime::BASE.into(), kinds: vec![CallKind::Transcribe], paid: PaidBy::Free };
    let other_provider = Provider { name: "other".into(), filler: other_offer::PACK, ..provider.clone() };
    let other_model = Model { id: "family/other".into(), ..model.clone() };
    let other = Offer { name: "offer-other".into(), model: other_model.id.clone(), provider: "other".into(), wire_model: other_offer::MODEL.into(), ..offer.clone() };
    for (provider, model, offer) in [(provider, model, offer), (other_provider, other_model, other)] {
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, place());
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place());
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, place());
    }
    // This pack's offer first, then the other one.
    let roles = Value::Map(BTreeMap::from([("asr".to_string(), Value::List(vec![Value::Text("offer-asr".into()), Value::Text("offer-other".into())]))]));
    super::set_own(vault, None, pack_model_routing::keys::ROLES, roles);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place());
}

/// `who`'s own `model.transcribe` of one made-up clip (`None`: the Owner's): the offer and the name it was served by.
fn transcribed_by(vault: &mut Vault, who: Option<&core_secret::KeyHandle>) -> (String, Option<String>) {
    use pack_model_routing::forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
    let asked = CallAsked {
        bind: Bind::Role("asr".into()),
        messages: vec![Message { role: Role::User, parts: vec![Part::Audio { media_type: "audio/wav".into(), data: "UklGRi1tYWRlLXVw".into() }] }],
        tools: Vec::new(),
        params: Default::default(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    let answered: CallAnswered = match who {
        None => vault.owner(pack_model_routing::verbs::TRANSCRIBE, &asked, place()),
        Some(key) => proofs_host::decode(&done(vault.call_as(key, pack_model_routing::verbs::TRANSCRIBE, &asked, place()), &pack_model_routing::verbs::TRANSCRIBE).0),
    };
    (answered.served.offer, answered.served.model_answered)
}

/// A teacher offer of the hub for the role `asr_teacher`, filled by the other stand-in, outside this machine.
fn outside_teacher(vault: &mut Vault) -> String {
    use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Model, Offer, PaidBy, Prices, Provider, RowsChanged};
    use std::collections::BTreeMap;
    let provider = Provider {
        name: "teacher-outside".into(),
        filler: other_offer::PACK,
        locality: Locality::ThirdParty,
        host: Some("teacher.example.com".into()),
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Transcribe, "local".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model { id: "family/teacher-outside".into(), kinds: vec![CallKind::Transcribe], takes_images: false, takes_audio: true, context_tokens: 0, max_output_tokens: 0, prices: Prices::default(), descriptions: ["a teacher".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = Offer { name: "offer-teacher-outside".into(), model: model.id.clone(), provider: "teacher-outside".into(), wire_model: other_offer::MODEL.into(), kinds: vec![CallKind::Transcribe], paid: PaidBy::Free };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place());
    offer.name
}

fn asked_of(vault: &mut Vault, model: &str) -> u64 {
    let rows = rows_in(vault, &other_offer::ASKED);
    rows.iter().filter(|(key, _)| key.key == model.as_bytes()).filter_map(|(_, row)| row.read::<u64>()).sum()
}

// Guards against a private recording being sent to an outside teacher without the owner's key.
#[test]
fn a_teacher_label_is_not_made_at_an_outside_route_while_asr_teacher_outside_is_off() {
    let mut vault = serving();
    let outside = outside_teacher(&mut vault);
    let roles = Value::Map(std::collections::BTreeMap::from([("asr_teacher".to_string(), Value::List(vec![Value::Text(outside)]))]));
    let answer = vault.set(None, pack_model_routing::keys::ROLES, roles);
    vault.done_or_confirmed(answer, &super::SET);
    let _ = super::kept(super::keep(&mut vault, None, "teach-1"));
    vault.tick_after(3_600_000);
    vault.ticks(4);
    assert_eq!(asked_of(&mut vault, other_offer::MODEL), 0, "no request to the outside teacher");
    assert!(vault.open_asks().is_empty(), "nobody is asked to send the clip anywhere");
    let listed: pack_personal_asr::forms::ClipsListed = vault.owner(verbs::CLIPS_LIST, &(), place());
    assert_eq!(listed.unlabelled, 1, "the clip waits unlabelled");
    assert!(listed.clips.iter().all(|c| c.label.is_none()), "no label was made at the outside route");
}

#[test]
fn s2_another_member_who_binds_their_role_to_this_packs_offer_is_never_served_by_the_first_persons_adapter() {
    let mut vault = serving();
    let _ = a_held_out_clip(&mut vault);
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let _: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: one }, place());
    the_offer_in_the_catalogue(&mut vault);
    assert_eq!(transcribed_by(&mut vault, None).0, "offer-asr", "the Owner's own transcription is served by his adapter");
    // A member binds their own role to the same two offers, this pack's first.
    let member = vault.let_in("member-a", Some(place()));
    let roles = Value::Map(std::collections::BTreeMap::from([("asr".to_string(), Value::List(vec![Value::Text("offer-asr".into()), Value::Text("offer-other".into())]))]));
    super::set_own(&mut vault, Some((&member.key, member.person.id())), pack_model_routing::keys::ROLES, roles);
    let (offer, named) = transcribed_by(&mut vault, Some(&member.key));
    assert_eq!((offer.as_str(), named), ("offer-other", None), "no adapter of the member's: handed on, never the Owner's");
    let theirs: AdaptersListed = proofs_host::decode(&done(vault.call_as(&member.key, verbs::ADAPTERS_LIST, &(), place()), &verbs::ADAPTERS_LIST).0);
    assert!(theirs.adapters.is_empty(), "the member reads none of the Owner's adapters or numbers");
}

/// The only workload in `serving` before the first run is the configured template.
fn trainer_ref(vault: &mut Vault) -> WorkloadRef {
    let (key, _) = rows_in(vault, &pack_gpu_jobs::kinds::WORKLOAD)
        .pop()
        .expect("the pinned trainer");
    WorkloadRef {
        workload: Id::from_stored(&key.key).expect("workload id"),
    }
}

#[test]
fn asr_tune_pins_per_run_workload_spec_with_base_rank_and_clips() {
    use pack_gpu_jobs::forms::{OrderRef, OrderSeen, WorkloadSeen};
    use pack_gpu_jobs::verbs::{ORDER_READ, WORKLOAD_READ};
    use pack_personal_asr::forms::AsrTuneSpec;
    use pack_personal_asr::rows::{ClipRow, SPLITS_VERSION};

    let mut vault = serving();
    let template = trainer_ref(&mut vault);
    super::set_own(&mut vault, None, keys::BASE, Value::Text("personal-base".into()));
    super::set_own(&mut vault, None, keys::TUNE_RANK, Value::Int(8));
    let train = a_clip_in(&mut vault, place(), Split::Train, "train");
    let label = ClipCorrectArgs { clip: train, text: "my training words".into() };
    let _: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &label, place());
    let held_out = a_corrected_clip(&mut vault, place(), Split::HeldOut, "held-out");
    let _ = a_clip_in(&mut vault, place(), Split::Train, "unlabelled");

    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    let order: OrderSeen = vault.owner(ORDER_READ, &OrderRef { order: asked.order }, place());
    let run = WorkloadRef { workload: order.row.workload };
    assert_ne!(run, template);
    let seen: WorkloadSeen = vault.owner(WORKLOAD_READ, &run, place());
    let pin = seen.row.pin;
    assert_eq!(pin.scope_form, scope::SCOPE_FORM);
    assert_eq!(pin.request, trainer().request);
    assert_eq!(order.row.request, pin.request);
    let spec: AsrTuneSpec = postcard::from_bytes(&pin.spec).expect("the run's trainer spec");
    assert_eq!(spec.trainer_workload, template.workload);
    assert_eq!(spec.base, "personal-base");
    assert_eq!(spec.rank, Some(8));
    assert_eq!(spec.splits_version, SPLITS_VERSION);
    assert!(spec.clips.iter().all(|c| c.clip != held_out));
    assert_eq!(spec.clips.len(), 1);
    let clip = &spec.clips[0];
    assert_eq!(clip.clip, train);
    assert_eq!(clip.label, label.text);
    let kept = rows_in(&mut vault, &kinds::CLIP)
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<ClipRow>().ok())
        .find(|c| c.clip == train)
        .expect("the training clip");
    assert_eq!(spec.train_ms, kept.length_ms);
    assert_eq!(clip.audio, kept.audio);
    assert_eq!(clip.media_type, kept.media_type);
}

#[test]
fn a_withdrawn_trainer_allows_no_new_pin_or_order() {
    let mut vault = serving();
    let template = trainer_ref(&mut vault);
    let _: WorkloadRef = vault.owner(pack_gpu_jobs::verbs::WORKLOAD_WITHDRAW, &template, place());
    let _ = a_corrected_clip(&mut vault, place(), Split::Train, "train");
    let refusal = refused(vault.owner_answer(verbs::TUNE, &(), place()));
    assert_eq!(refusal.word, pack_gpu_jobs::words::WORKLOAD_WITHDRAWN);
    assert_eq!(rows_in(&mut vault, &pack_gpu_jobs::kinds::WORKLOAD).len(), 1);
    assert!(rows_in(&mut vault, &pack_gpu_jobs::kinds::ORDER).is_empty());
}

/// `asr.tune.min_minutes` says when a run is DUE, to the hourly job alone. With nothing set a person's own call gets
/// the run it asks for, of seconds of corrected speech; with none at all it is refused, since there is nothing to
/// train on. The job orders none under the bar, and one at it (the Owner's row says that such an order never asks).
#[test]
fn a_persons_own_call_is_not_judged_by_the_minutes_that_make_a_run_due() {
    let mut vault = serving();
    let nothing = refused(vault.owner_answer(verbs::TUNE, &(), place()));
    assert_eq!(nothing.word, words::TOO_FEW_MINUTES, "{nothing:?}");
    for (split, tag) in [(Split::Train, "train"), (Split::HeldOut, "held-out")] {
        let _ = a_corrected_clip(&mut vault, place(), split, tag);
    }
    let _ = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let _ = a_corrected_clip(&mut vault, place(), Split::Train, "later");
    vault.never_ask_for_reversible_work();
    let runs_an_hour_later = |vault: &mut Vault| {
        vault.tick_after(3_600_000);
        vault.ticks(4);
        let rows = vault.stored_rows().into_iter();
        let runs = rows.filter(|(_, row)| row.kind == kinds::RUN).count();
        vault.reopen();
        runs
    };
    assert_eq!(
        runs_an_hour_later(&mut vault),
        1,
        "his own run alone: the job's bar is not reached"
    );
    super::set_own(&mut vault, None, keys::TUNE_MIN_MINUTES, Value::Int(0));
    assert_eq!(
        runs_an_hour_later(&mut vault),
        2,
        "at the bar the job orders one"
    );
}
