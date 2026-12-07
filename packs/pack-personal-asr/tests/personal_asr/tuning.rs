//! A tuning run through the real `gpu-jobs`: one order, local only, and a run that waits while no GPU of the vault
//! is ready.

use super::{other_offer, place, rows_in, runtime, scope};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::forms::{DeviceClaim, OrderRow, Request, Sharing, WorkloadPin, WorkloadRef};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use pack_personal_asr::forms::{AdapterRef, AdapterSeen, AdaptersListed, ClipCorrectArgs, ClipCorrected, ClipKept, InForce, RunRef, RunSeen, TuneAsked};
use pack_personal_asr::rows::{AdapterState, RunEnd, Split};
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
    super::set_own(&mut vault, None, keys::RETAIN_AUDIO, Value::Bool(true));
    let _ = a_held_out_clip(&mut vault);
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
/// him, and his own `asr.tune.min_minutes` at 0 (a made-up clip is seconds long; none at all is still not enough).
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

/// How many requests the other filler was handed for `model`, read from its stored rows; the vault is opened again.
fn asked_of(vault: &mut Vault, model: &str) -> u64 {
    let rows = rows_in(vault, &other_offer::ASKED);
    rows.iter().filter(|(key, _)| key.key == model.as_bytes()).filter_map(|(_, row)| row.read::<u64>()).sum()
}

/// A teacher offer of the hub for the role `asr_teacher`, filled by the other filler: outside (a provider with a
/// host), or on this machine (no host; the hub's report reads it).
fn a_teacher(vault: &mut Vault, here: bool) -> String {
    use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Model, Offer, PaidBy, Prices, Provider, RowsChanged};
    use std::collections::BTreeMap;
    let name = if here { "teacher-here" } else { "teacher-outside" };
    let provider = Provider {
        name: name.into(),
        filler: other_offer::PACK,
        locality: if here { Locality::OnDevice } else { Locality::ThirdParty },
        host: (!here).then(|| "teacher.example.com".to_string()),
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Transcribe, "local".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model { id: format!("family/{name}"), kinds: vec![CallKind::Transcribe], takes_images: false, takes_audio: true, context_tokens: 0, max_output_tokens: 0, prices: Prices::default(), descriptions: ["a teacher".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let wire = if here { other_offer::TEACHER_HERE } else { other_offer::MODEL };
    let offer = Offer { name: format!("offer-{name}"), model: model.id.clone(), provider: name.into(), wire_model: wire.into(), kinds: vec![CallKind::Transcribe], paid: PaidBy::Free };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, place());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place());
    offer.name
}

fn bind_teachers(vault: &mut Vault, offers: &[&str]) {
    let roles = Value::Map(std::collections::BTreeMap::from([("asr_teacher".to_string(), Value::List(offers.iter().map(|o| Value::Text((*o).into())).collect()))]));
    let answer = vault.set(None, pack_model_routing::keys::ROLES, roles);
    vault.done_or_confirmed(answer, &super::SET);
}

/// The Owner says yes to each ask that opens, one at a time, through the core's door: how many he answered.
fn yes_to_every_ask(vault: &mut Vault) -> usize {
    let mut answered = 0;
    while !vault.open_asks().is_empty() && answered < 4 {
        vault.confirm_the_one_open_ask();
        answered += 1;
    }
    answered
}

fn labels_by(vault: &mut Vault) -> Vec<pack_personal_asr::rows::LabelBy> {
    let listed: pack_personal_asr::forms::ClipsListed = vault.owner(verbs::CLIPS_LIST, &(), place());
    listed.clips.into_iter().filter_map(|c| c.label.map(|(by, _)| by)).collect()
}

#[test]
fn s9_a_teacher_label_is_made_at_a_route_on_this_machine_or_not_at_all_unless_the_owner_set_asr_teacher_outside() {
    use pack_personal_asr::rows::LabelBy;
    let mut vault = serving();
    let outside = a_teacher(&mut vault, false);
    bind_teachers(&mut vault, &[&outside]);
    let _ = super::kept(super::keep(&mut vault, None, "teach-1"));
    // Only an outside teacher is bound: no request is made to it, and the clip waits unlabelled.
    vault.tick_after(3_600_000);
    vault.ticks(4);
    assert_eq!(asked_of(&mut vault, other_offer::MODEL), 0, "no request to the outside teacher");
    assert!(labels_by(&mut vault).is_empty());
    let listed: pack_personal_asr::forms::ClipsListed = vault.owner(verbs::CLIPS_LIST, &(), place());
    assert_eq!(listed.unlabelled, 1, "the clip waits unlabelled, and the list says so");
    assert!(vault.open_asks().is_empty(), "nobody is asked to send it anywhere");
    // A teacher on this machine, bound AFTER the outside one: it is the one asked. The pack's own job reaches the
    // hub's one-way attempt, so the Owner is asked, and his yes lets it go. The ask names the clip whose bytes go out,
    // as the job's own view gave it (ASR-N4, met by landing 70).
    let here = a_teacher(&mut vault, true);
    bind_teachers(&mut vault, &[&outside, &here]);
    vault.tick_after(3_600_000);
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "{asks:?}");
    let named = &asks[0].named;
    assert!(named.len() == 1 && named[0].key.table == pack_personal_asr::kinds::CLIP && named[0].shown.is_some() && named[0].through.is_none(), "the clip, as the job saw it: {named:?}");
    assert_eq!(yes_to_every_ask(&mut vault), 2, "the attempt, then its fill: asked twice in one firing (LEAD line ASR-ASKS)");
    assert_eq!((asked_of(&mut vault, other_offer::TEACHER_HERE), asked_of(&mut vault, other_offer::MODEL)), (1, 0));
    assert_eq!(labels_by(&mut vault), vec![LabelBy::TeacherOnDevice]);
    // The Owner's risky key lets the outside teacher label when it is the only one.
    bind_teachers(&mut vault, &[&outside]);
    let answer = vault.set(None, keys::TEACHER_OUTSIDE, Value::Bool(true));
    vault.done_or_confirmed(answer, &super::SET);
    let _ = super::kept(super::keep(&mut vault, None, "teach-2"));
    vault.tick_after(3_600_000);
    yes_to_every_ask(&mut vault);
    assert_eq!(asked_of(&mut vault, other_offer::MODEL), 1, "asked once, under the Owner's key");
    let mut by = labels_by(&mut vault);
    by.sort_by_key(|b| *b as u8);
    assert_eq!(by, vec![LabelBy::TeacherOnDevice, LabelBy::TeacherOutside]);
    // The teacher's transcripts stand in this pack's label rows alone: no kept answer of the hub's attempt holds them.
    let holding = vault.tables_holding(other_offer::WORDS.as_bytes());
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("asr.label ")), "{holding:?}");
    vault.reopen();
}

/// The teacher's attempt names the clip it carries (ASR-N4): a clip dropped while the attempt waits for the Owner's
/// yes is sent nowhere after it, and no label is made of it.
#[test]
fn s9_a_clip_dropped_while_the_teachers_attempt_is_held_is_sent_to_no_teacher() {
    let mut vault = serving();
    let clip = super::kept(super::keep(&mut vault, None, "teach-dropped")).clip;
    let here = a_teacher(&mut vault, true);
    bind_teachers(&mut vault, &[&here]);
    vault.tick_after(3_600_000);
    assert_eq!(vault.open_asks().len(), 1, "the attempt waits for the Owner's yes");
    let _: pack_personal_asr::forms::ClipDropped = vault.owner(verbs::CLIP_DROP, &pack_personal_asr::forms::ClipRef { clip }, place());
    yes_to_every_ask(&mut vault);
    vault.ticks(2);
    assert_eq!(asked_of(&mut vault, other_offer::TEACHER_HERE), 0, "the dropped clip went to no teacher");
    assert!(labels_by(&mut vault).is_empty());
    assert!(vault.tables_holding(b"teach-dropped").is_empty(), "nothing of the clip is kept anywhere");
}

#[test]
fn s7_an_erase_of_the_person_takes_their_runs_and_adapters_with_the_adapters_bytes_in_this_packs_rows() {
    let mut vault = serving();
    let member = vault.let_in("member-a", Some(place()));
    super::set_own(&mut vault, Some((&member.key, member.person.id())), keys::RETAIN_AUDIO, Value::Bool(true));
    super::set_own(&mut vault, Some((&member.key, member.person.id())), keys::TUNE_MIN_MINUTES, Value::Int(0));
    // The member keeps clips until one falls in the training split, and corrects its label.
    let train = (0..64).map(|n| super::kept(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip(&format!("members-run-{n}")), place()))).find(|k| k.split == Split::Train).expect("a training clip in 64");
    let _: ClipCorrected = proofs_host::decode(&done(vault.call_as(&member.key, verbs::CLIP_CORRECT, &ClipCorrectArgs { clip: train.clip, text: runtime::SAID.into() }, place()), &verbs::CLIP_CORRECT).0);
    // The member asks a run; the machine returns an adapter; the settle job brings it home as theirs.
    let asked: TuneAsked = proofs_host::decode(&done(vault.call_as(&member.key, verbs::TUNE, &(), place()), &verbs::TUNE).0);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(pack_gpu_jobs::verbs::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order: asked.order }, place());
    let key = seen.placements.first().expect("placed on the machine").1.key;
    done(vault.owner_answer(scope::FINISH, &scope::Finish { key, outputs: vec![("adapter".into(), runtime::ADAPTER_ONE.to_vec())] }, place()), &scope::FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    vault.tick_after(3_600_000);
    vault.ticks(4);
    let theirs: AdaptersListed = proofs_host::decode(&done(vault.call_as(&member.key, verbs::ADAPTERS_LIST, &(), place()), &verbs::ADAPTERS_LIST).0);
    assert_eq!(theirs.adapters.len(), 1, "the member's adapter came home");
    // Before: the adapter's bytes are used by this pack's adapter row.
    let before = vault.large_bytes_holding(runtime::ADAPTER_ONE);
    assert!(before.iter().any(|found| found.contains(pack_personal_asr::kinds::ADAPTER.as_str())), "{before:?}");
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    let switched = vault.owner_answer(off.clone(), &pack_personal_asr::PACK, place());
    vault.done_or_confirmed(switched, &off);
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, member.person.id()), place());
    for kind in [pack_personal_asr::kinds::CLIP, pack_personal_asr::kinds::LABEL, pack_personal_asr::kinds::RUN, pack_personal_asr::kinds::ADAPTER] {
        assert!(rows_in(&mut vault, &kind).is_empty(), "no row of {kind} stays");
    }
    // After: no row of this pack uses the adapter's bytes. TODAY gpu-jobs' output row of the order still does (its
    // need, NOTES.md: sentence 7 is NOT PASSED for those bytes); when gpu-jobs takes them, this line turns round.
    let after = vault.large_bytes_holding(runtime::ADAPTER_ONE);
    assert!(after.len() == 1 && after[0].starts_with("gpu.output "), "today only gpu-jobs' output row holds them: {after:?}");
    vault.reopen();
}

#[test]
fn a_label_the_job_makes_stands_where_its_clip_stands_and_its_person_reads_it_there() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Axis, Place};
    let mut vault = serving();
    let facet = Place { facet: Axis::One(Id::of(Purpose::new("asr.test_facet"), &[b"member's"])), ..place() };
    let member = vault.let_in("member-a", Some(facet));
    super::set_own(&mut vault, Some((&member.key, member.person.id())), keys::RETAIN_AUDIO, Value::Bool(true));
    let _ = super::kept(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip("at-a-facet"), facet));
    let here = a_teacher(&mut vault, true);
    bind_teachers(&mut vault, &[&here]);
    vault.tick_after(3_600_000);
    yes_to_every_ask(&mut vault);
    let listed: pack_personal_asr::forms::ClipsListed = proofs_host::decode(&done(vault.call_as(&member.key, verbs::CLIPS_LIST, &(), facet), &verbs::CLIPS_LIST).0);
    assert_eq!(listed.clips.len(), 1);
    assert_eq!(listed.clips[0].label.as_ref().map(|(by, _)| *by), Some(pack_personal_asr::rows::LabelBy::TeacherOnDevice), "the member reads the label at the clip's place");
}

#[test]
fn s4_a_tuning_run_asked_twice_under_one_act_id_is_one_order() {
    let mut vault = serving();
    let _ = a_held_out_clip(&mut vault);
    // The same call (one call id, so one act) asked twice: one order, and the same answer.
    let first: TuneAsked = proofs_host::decode(&done(proofs_host::owner_answer_on_host(vault.host(), "tune-once", "asr.tune", &()), &verbs::TUNE).0);
    let again: TuneAsked = proofs_host::decode(&done(proofs_host::owner_answer_on_host(vault.host(), "tune-once", "asr.tune", &()), &verbs::TUNE).0);
    assert_eq!(again, first);
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 1, "one order");
    assert_eq!(rows_in(&mut vault, &pack_personal_asr::kinds::RUN).len(), 1, "one run");
}

#[test]
fn asr_tune_takes_the_guard_of_the_due_job_a_run_of_the_person_open_or_too_few_minutes_is_refused_and_no_order_is_placed() {
    let mut vault = serving();
    // No corrected minutes at all: refused with its word, and no order.
    assert_eq!(refused(vault.owner_answer(verbs::TUNE, &(), place())).word, words::TOO_FEW_MINUTES);
    let _ = a_held_out_clip(&mut vault);
    // Fewer than the person's own asr.tune.min_minutes: refused, and no order.
    super::set_own(&mut vault, None, keys::TUNE_MIN_MINUTES, Value::Int(30));
    assert_eq!(refused(vault.owner_answer(verbs::TUNE, &(), place())).word, words::TOO_FEW_MINUTES);
    assert!(rows_in(&mut vault, &Name::new("gpu.order")).is_empty(), "no order");
    super::set_own(&mut vault, None, keys::TUNE_MIN_MINUTES, Value::Int(0));
    let _: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    // A fresh act while that run is open: refused with the run's word, and no second order.
    assert_eq!(refused(vault.owner_answer(verbs::TUNE, &(), place())).word, words::RUN_WAITS);
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 1, "one order");
}

#[test]
fn one_person_who_asks_for_a_run_from_two_places_places_one_order_and_runs_that_end_in_turn_are_two_versions() {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::Axis;
    let mut vault = serving();
    super::set_own(&mut vault, None, keys::TUNE_MIN_MINUTES, Value::Int(0));
    // A run asked at the vault's place, then the same person asks at a facet inside it, whose own rows do not hold
    // the first: the guard counts every run of the person, at any place. The trainer is pinned at the facet, so
    // both places see it.
    let facet = Place { facet: Axis::One(Id::of(Purpose::new("asr.test_facet"), &[b"facet-a"])), ..place() };
    let pin = WorkloadPin { spec: b"a stand-in trainer at a facet".to_vec(), scope_form: scope::SCOPE_FORM, ..trainer() };
    let WorkloadRef { workload } = vault.owner(Name::new("gpu.workload.pin"), &pin, facet);
    let hex: String = workload.to_stored().iter().map(|b| format!("{b:02x}")).collect();
    done(vault.set(None, keys::TUNE_WORKLOAD, Value::Text(hex)), &super::SET);
    let _ = a_corrected_clip(&mut vault, place(), Split::Train, "vault");
    let first: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    let _ = a_corrected_clip(&mut vault, facet, Split::Train, "facet");
    assert_eq!(refused(vault.owner_answer(verbs::TUNE, &(), facet)).word, words::RUN_WAITS, "a run of this person is open at another place");
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 1, "one order");
    // When the first has ended and come home, the next ask places the next order, and its adapter is the next version.
    let settle = |vault: &mut Vault| {
        for _ in 0..3 {
            vault.tick_after(31_000);
        }
        vault.tick_after(3_600_000);
        vault.ticks(4);
    };
    finish(&mut vault, first.order, runtime::ADAPTER_ONE);
    settle(&mut vault);
    let second: TuneAsked = vault.owner(verbs::TUNE, &(), facet);
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 2, "the next order");
    finish(&mut vault, second.order, runtime::ADAPTER_TWO);
    settle(&mut vault);
    let mut seen: Vec<(u32, u64)> = adapters(&mut vault).iter().map(|a| (a.version, a.bytes)).collect();
    seen.sort_by_key(|(v, _)| *v);
    assert_eq!(seen, vec![(1, runtime::ADAPTER_ONE.len() as u64), (2, runtime::ADAPTER_TWO.len() as u64)], "two adapters, two versions");
}

#[test]
fn asr_retain_audio_and_asr_promote_auto_stand_at_a_person_alone_the_owners_on_keeps_his_own_speech_and_a_member_who_never_set_theirs_keeps_nothing() {
    let mut vault = serving();
    // At the vault the core takes no value of either key: no value there turns keeping or promotion on for anyone.
    for key in [keys::RETAIN_AUDIO, keys::PROMOTE_AUTO] {
        let _ = refused(vault.set(None, key.clone(), Value::Bool(true)));
        // Where the declaration lets a value stand, at his own person, the Owner turns it on for his own speech.
        super::set_own(&mut vault, None, key, Value::Bool(true));
    }
    let _ = super::kept(super::keep(&mut vault, None, "owners-own-on"));
    // A member who never set their own asr.retain_audio: nothing of their speech is kept.
    let member = vault.let_in("member-a", Some(place()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip("member-never-set"), place())).word, words::AUDIO_NOT_RETAINED);
    // A member who turned their own off: nothing is kept either.
    super::set_own(&mut vault, Some((&member.key, member.person.id())), keys::RETAIN_AUDIO, Value::Bool(false));
    assert_eq!(refused(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip("members-off"), place())).word, words::AUDIO_NOT_RETAINED);
    // The Owner's own asr.promote.auto off: a better candidate stays a candidate after the settle job.
    super::set_own(&mut vault, None, keys::PROMOTE_AUTO, Value::Bool(false));
    let _ = a_held_out_clip(&mut vault);
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    assert_eq!(adapters(&mut vault).iter().map(|a| (a.version, a.state)).collect::<Vec<_>>(), vec![(one, AdapterState::Candidate)]);
}

#[test]
fn a_promotion_asked_at_a_facet_never_leaves_two_versions_of_one_person_in_force() {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::Axis;
    let mut vault = serving();
    let _ = a_held_out_clip(&mut vault);
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let _: InForce = vault.owner(verbs::ADAPTER_PROMOTE, &AdapterRef { version: one }, place());
    // A run asked at a facet inside the vault's place comes home there, a candidate better than the one in force.
    let facet = Place { facet: Axis::One(Id::of(Purpose::new("asr.test_facet"), &[b"facet-a"])), ..place() };
    let pin = WorkloadPin { spec: b"a stand-in trainer at a facet".to_vec(), scope_form: scope::SCOPE_FORM, ..trainer() };
    let WorkloadRef { workload } = vault.owner(Name::new("gpu.workload.pin"), &pin, facet);
    let hex: String = workload.to_stored().iter().map(|b| format!("{b:02x}")).collect();
    done(vault.set(None, keys::TUNE_WORKLOAD, Value::Text(hex)), &super::SET);
    let _ = a_corrected_clip(&mut vault, facet, Split::Train, "facet");
    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), facet);
    finish(&mut vault, asked.order, runtime::ADAPTER_TWO);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    vault.tick_after(3_600_000);
    vault.ticks(4);
    let seen: RunSeen = vault.owner(verbs::RUN_READ, &RunRef { run: asked.run }, facet);
    let RunEnd::Candidate { version: two } = seen.end else { panic!("the run came home as a candidate: {:?}", seen.end) };
    // Promoted at the facet, where the version in force does not stand: refused, and one version stays in force.
    let _ = refused(vault.owner_answer(verbs::ADAPTER_PROMOTE, &AdapterRef { version: two }, facet));
    let states: Vec<_> = adapters(&mut vault).iter().map(|a| (a.version, a.state)).collect();
    assert_eq!(states, vec![(one, AdapterState::InForce), (two, AdapterState::Candidate)]);
}

#[test]
fn a_teachers_labels_make_no_run_due_and_judge_no_adapter_one_measured_on_none_of_the_persons_labels_has_no_numbers_and_is_never_promoted() {
    let mut vault = serving();
    super::set_own(&mut vault, None, keys::TUNE_MIN_MINUTES, Value::Int(0));
    let train = a_clip_in(&mut vault, place(), Split::Train, "train");
    let held_out = a_clip_in(&mut vault, place(), Split::HeldOut, "held-out");
    // Two clips stand; a teacher on this machine labels them, one a firing.
    let listed: pack_personal_asr::forms::ClipsListed = vault.owner(verbs::CLIPS_LIST, &(), place());
    for clip in listed.clips.iter().map(|c| c.clip).filter(|c| ![train, held_out].contains(c)) {
        let _: pack_personal_asr::forms::ClipDropped = vault.owner(verbs::CLIP_DROP, &pack_personal_asr::forms::ClipRef { clip }, place());
    }
    let here = a_teacher(&mut vault, true);
    bind_teachers(&mut vault, &[&here]);
    for _ in 0..4 {
        vault.tick_after(3_600_000);
        yes_to_every_ask(&mut vault);
        vault.ticks(2);
    }
    let listed: pack_personal_asr::forms::ClipsListed = vault.owner(verbs::CLIPS_LIST, &(), place());
    assert_eq!(listed.unlabelled, 0, "the teacher labelled every clip");
    // Its minutes make no run due: the verb is refused, and the due job places none.
    assert_eq!(refused(vault.owner_answer(verbs::TUNE, &(), place())).word, words::TOO_FEW_MINUTES);
    vault.tick_after(3_600_000);
    vault.ticks(4);
    assert!(rows_in(&mut vault, &pack_personal_asr::kinds::RUN).is_empty(), "no run");
    // The person corrects the training clip: a run. Its held-out clip carries only the teacher's label: no numbers.
    let _: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &ClipCorrectArgs { clip: train, text: runtime::SAID.into() }, place());
    super::set_own(&mut vault, None, keys::PROMOTE_AUTO, Value::Bool(true));
    let one = a_run_that_returns(&mut vault, runtime::ADAPTER_ONE);
    let seen = adapters(&mut vault);
    assert_eq!((seen[0].version, seen[0].state, seen[0].numbers.clips), (one, AdapterState::Candidate, 0), "no numbers, and not promoted by asr.promote.auto");
    let not = refused(vault.owner_answer(verbs::ADAPTER_PROMOTE, &AdapterRef { version: one }, place()));
    assert_eq!(not.word, words::NOT_BETTER);
    assert!(not.why.contains("no held-out numbers"), "{}", not.why);
}
