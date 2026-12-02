//! A tuning run through the real `gpu-jobs`: one order, local only, and a run that waits while no GPU of the vault
//! is ready.

use super::{other_offer, place, rows_in, runtime, scope};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::forms::{DeviceClaim, OrderRow, Request, Sharing, WorkloadPin, WorkloadRef};
use pack_personal_asr::forms::{AdapterRef, AdapterSeen, AdaptersListed, ClipCorrectArgs, ClipCorrected, InForce, RunRef, RunSeen, TuneAsked};
use pack_personal_asr::rows::{AdapterState, RunEnd};
use pack_personal_asr::{keys, verbs, words};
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

#[test]
fn s4_a_tuning_run_places_one_order_local_only_and_with_no_gpu_of_the_vault_ready_it_waits_and_says_so() {
    let mut vault = with_gpu_jobs();
    let WorkloadRef { workload } = vault.owner(Name::new("gpu.workload.pin"), &trainer(), place());
    let hex: String = workload.to_stored().iter().map(|b| format!("{b:02x}")).collect();
    done(vault.set(None, keys::TUNE_WORKLOAD, Value::Text(hex)), &super::SET);
    done(vault.set(None, keys::BASE, Value::Text(runtime::BASE.into())), &super::SET);
    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    assert!(matches!(asked.end, RunEnd::Waits { .. }), "{:?}", asked.end);
    // One order at gpu-jobs, which never rents a box: it runs on a machine of the vault or waits.
    let orders = rows_in(&mut vault, &Name::new("gpu.order"));
    assert_eq!(orders.len(), 1, "one order");
    let order: OrderRow = orders[0].1.read_in_form().expect("an order row reads");
    assert_eq!((order.rent_from, order.workload, order.output_to), (None, workload, Some(asked.run)));
    // The run's row names the order; with no machine of the vault offering a GPU it still waits after the jobs ran.
    vault.tick_after(3_600_000);
    vault.ticks(4);
    let seen: RunSeen = vault.owner(verbs::RUN_READ, &RunRef { run: asked.run }, place());
    assert_eq!(seen.order, asked.order);
    assert!(matches!(&seen.end, RunEnd::Waits { blocked } if !blocked.is_empty()), "it says what it waits for: {:?}", seen.end);
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 1, "the jobs placed no second order");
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

/// Clips kept until one falls in the held-out split; the person corrects its label to what they said.
fn a_held_out_clip(vault: &mut Vault) -> core_pack_api::base::fingerprint::Id {
    for n in 0..64 {
        let kept = super::kept(super::keep(vault, None, &format!("clip-{n}")));
        if kept.split == pack_personal_asr::rows::Split::HeldOut {
            let _: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &ClipCorrectArgs { clip: kept.clip, text: runtime::SAID.into() }, place());
            return kept.clip;
        }
    }
    panic!("one clip in ten is held out: none in 64")
}

/// One run asked, placed and launched on the machine, ended there with `adapter` as its output, brought home and
/// settled by the jobs: the version it wrote.
fn a_run_that_returns(vault: &mut Vault, adapter: &[u8]) -> u32 {
    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(pack_gpu_jobs::verbs::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order: asked.order }, place());
    let key = seen.placements.first().expect("the placing loop placed the order on the machine").1.key;
    done(vault.owner_answer(scope::FINISH, &scope::Finish { key, outputs: vec![("adapter".into(), adapter.to_vec())] }, place()), &scope::FINISH);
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

#[test]
fn s5_a_candidate_is_promoted_only_when_no_held_out_number_is_worse_and_one_is_better_and_s6_back_puts_the_earlier_version_in_force() {
    let mut vault = serving();
    let _ = a_held_out_clip(&mut vault);
    // The first adapter: better than the stock base on both numbers.
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let first = adapters(&mut vault);
    assert_eq!(first.iter().map(|a| (a.version, a.state)).collect::<Vec<_>>(), vec![(one, AdapterState::Candidate)]);
    assert_eq!((first[0].numbers.word_error, first[0].numbers.vocabulary_recall, first[0].numbers.clips), (5_000, 10_000, 1));
    let in_force: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: one }, place());
    assert_eq!(in_force, InForce { version: one, before: None });
    // The second: better than the first on the same clips; the first is retired.
    let two = a_run_that_returns(&mut vault, runtime::ADAPTER_TWO);
    let _: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: two }, place());
    // The third: worse than the one in force. It stays a candidate, and the answer names the number.
    let three = a_run_that_returns(&mut vault, runtime::ADAPTER_THREE);
    let not = refused(vault.owner_answer(verbs::ADAPTER_PROMOTE, &AdapterRef { version: three }, place()));
    assert_eq!(not.word, words::NOT_BETTER);
    assert!(not.why.contains("word error rate"), "{}", not.why);
    let states: Vec<_> = adapters(&mut vault).iter().map(|a| (a.version, a.state)).collect();
    assert_eq!(states, vec![(one, AdapterState::Retired), (two, AdapterState::InForce), (three, AdapterState::Candidate)]);
    // Back, in one act: the earlier version is in force again.
    let back: InForce = vault.owner(verbs::ADAPTER_BACK, &(), place());
    assert_eq!(back, InForce { version: one, before: Some(two) });
    let states: Vec<_> = adapters(&mut vault).iter().map(|a| (a.version, a.state)).collect();
    assert_eq!(states, vec![(one, AdapterState::InForce), (two, AdapterState::Retired), (three, AdapterState::Candidate)]);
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

/// The Owner's own transcription, served by this pack's offer: the name it was served by.
fn transcribed(vault: &mut Vault) -> Option<String> {
    let (offer, named) = transcribed_by(vault, None);
    assert_eq!(offer, "offer-asr", "served by this pack's offer");
    named
}

#[test]
fn s1_with_an_adapter_in_force_the_persons_transcription_is_served_by_this_packs_offer_and_names_the_adapters_version_and_s6_the_next_names_the_earlier_one_after_back() {
    let mut vault = serving();
    let _ = a_held_out_clip(&mut vault);
    // With no adapter in force this pack's offer hands the call on, and the hub serves it from its other offer.
    the_offer_in_the_catalogue(&mut vault);
    assert_eq!(transcribed_by(&mut vault, None).0, "offer-other");
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let _: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: one }, place());
    let named = |version: u32| Some(format!("{}+asr.v{version}", runtime::BASE));
    assert_eq!(transcribed(&mut vault), named(one));
    let two = a_run_that_returns(&mut vault, runtime::ADAPTER_TWO);
    let _: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: two }, place());
    assert_eq!(transcribed(&mut vault), named(two));
    let _: InForce = vault.owner(verbs::ADAPTER_BACK, &(), place());
    assert_eq!(transcribed(&mut vault), named(one), "the next transcription names the earlier version");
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
