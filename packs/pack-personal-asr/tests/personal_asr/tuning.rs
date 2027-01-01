use super::{
    base, clip, installed, member_setting, place, rows_in, runtime, scope, set_own, test_model as model,
};
use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::{
    forms::{DeviceClaim, OrderRef, OrderSeen, Request, Sharing, WorkloadPin, WorkloadRef, WorkloadSeen},
    verbs as gpu,
};
use pack_model_routing::{
    forms::{CallKind::Transcribe, RowsChanged},
    verbs as hub,
};
use pack_personal_asr::forms::{
    AdapterRef, AdaptersListed, AsrTuneSpec, ClipCorrectArgs, ClipCorrected, ClipKept, ClipsListed, InForce,
    RunRef, RunSeen, TuneAsked,
};
use pack_personal_asr::rows::{ClipRow, RunEnd, SPLITS_VERSION, Split};
use pack_personal_asr::{keys, kinds, verbs::*, words};
use proofs_host::{Vault, decode, refused};
use std::collections::BTreeMap;

const OTHER: &str = "other-asr";
const MODEL: &str = "other-asr-model";
const TRAINER: Name = Name::new("train.scope.trainer");

fn trainer() -> WorkloadPin {
    let device = DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 8_000,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    };
    let request = Request {
        threads: 2,
        memory_mib: 4_000,
        disk_mib: 1_000,
        devices: vec![device],
        tools: Vec::new(),
        whole_machine: false,
    };
    WorkloadPin {
        spec: b"a stand-in trainer".to_vec(),
        scope_form: TRAINER,
        args: Vec::new(),
        request,
        network: Name::new("none"),
        require: Vec::new(),
        outputs: vec!["adapter".into()],
        retry_safe: true,
        resumable: false,
    }
}

fn serving() -> (Vault, WorkloadRef) {
    let (declaration, machine) = scope::filler(TRAINER);
    let other = model::counted(OTHER, Transcribe, MODEL, false, |_| {
        model::served("other-offer-words-27aa", None)
    });
    let build = base()
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(declaration, machine)
        .with_pack(other.declaration.clone(), other);
    let mut v = installed(build);
    v.put_setting(
        pack_gpu_jobs::keys::SCOPE_FILLED_BY,
        Value::Text(scope::FILLER.into()),
    );
    v.put_setting(
        pack_gpu_jobs::keys::MACHINE_EXECUTION,
        Value::Name(Name::new("on")),
    );
    v.put_setting(keys::BASE, Value::Text(runtime::BASE.into()));
    let template: WorkloadRef = v.owner(gpu::WORKLOAD_PIN, &trainer(), place());
    v.put_setting(keys::TUNE_WORKLOAD, Value::Text(template.workload.to_hex()));
    set_own(&mut v, keys::RETAIN_AUDIO, Value::Bool(true));
    (v, template)
}

// The real Gate chooses clip ids. 256 draws make missing a one-in-ten split less likely than 1 in 10^11.
fn sample(v: &mut Vault, split: Split, tag: &str, label: Option<&str>) -> Id {
    for n in 0..256 {
        let kept: ClipKept = v.owner(CLIP_KEEP, &clip(&format!("{tag}-{n}")), place());
        if kept.split == split {
            let clip = kept.clip;
            if let Some(text) = label {
                let correction = ClipCorrectArgs {
                    clip,
                    text: text.into(),
                };
                let _: ClipCorrected = v.owner(CLIP_CORRECT, &correction, place());
            }
            return clip;
        }
    }
    panic!("no {split:?} clip in 256 draws");
}

fn corrected(v: &mut Vault, split: Split, tag: &str) {
    sample(v, split, tag, Some(runtime::SAID));
}

fn hour(v: &mut Vault) {
    v.tick_after(3_600_000);
    v.ticks(4);
}

fn run(v: &mut Vault, adapter: &[u8]) -> AdapterRef {
    let asked: TuneAsked = v.owner(TUNE, &(), place());
    let order = OrderRef { order: asked.order };
    let place_order = |v: &mut Vault| {
        for _ in 0..3 {
            v.tick_after(31_000);
        }
    };
    place_order(v);
    let seen: OrderSeen = v.owner(gpu::ORDER_READ, &order, place());
    let key = seen.placements.last().expect("placement").1.key;
    let outputs = vec![("adapter".into(), adapter.to_vec())];
    let _: pack_gpu_jobs::forms::ScopeState =
        v.owner(scope::FINISH, &scope::Finish { key, outputs }, place());
    place_order(v);
    hour(v);
    let run: RunSeen = v.owner(RUN_READ, &RunRef { run: asked.run }, place());
    let RunEnd::Candidate { version } = run.end else {
        panic!("not a candidate: {:?}", run.end)
    };
    AdapterRef { version }
}

fn offer(v: &mut Vault, name: &str, pack: &str, wire: &str, host: Option<&str>) {
    let mut provider = model::provider(pack, host);
    provider.name = name.into();
    provider.base_path.clear();
    provider.codecs = BTreeMap::from([(Transcribe, "local".into())]);
    let mut speech = model::model(&format!("family/{name}"), Transcribe);
    speech.context_tokens = 0;
    speech.max_output_tokens = 0;
    speech.takes_audio = true;
    let offer = model::offer(&format!("offer-{name}"), name, &speech, wire);
    model::put(v, place(), hub::PROVIDER_PUT, &provider);
    model::put(v, place(), hub::MODEL_PUT, &speech);
    model::put(v, place(), hub::OFFER_PUT, &offer);
}

fn roles(role: &str, offers: &[&str]) -> Value {
    let names = offers.iter().map(|name| Value::Text(name.to_string())).collect();
    Value::Map(BTreeMap::from([(role.into(), Value::List(names))]))
}

fn transcribed_by(vault: &mut Vault, who: Option<core_secret::KeyHandle>) -> (String, Option<String>) {
    use pack_model_routing::forms::{CallAnswered, Part};
    let mut asked = super::test_slot::chat("asr", "");
    asked.messages[0].parts = vec![Part::Audio {
        media_type: "audio/wav".into(),
        data: "UklGRi1tYWRlLXVw".into(),
    }];
    let answered: CallAnswered = vault.done_by(who, hub::TRANSCRIBE, &asked, place());
    (answered.served.offer, answered.served.model_answered)
}

#[test]
fn a_teacher_label_is_not_made_at_an_outside_route_while_asr_teacher_outside_is_off() {
    let (mut v, _) = serving();
    offer(
        &mut v,
        "teacher-outside",
        OTHER,
        MODEL,
        Some("teacher.example.com"),
    );
    let _: RowsChanged = v.owner(hub::HERE_REPORT, &(), place());
    v.put_setting(
        pack_model_routing::keys::ROLES,
        roles("asr_teacher", &["offer-teacher-outside"]),
    );
    use pack_model_routing::forms::{Bind, Locality, OffersAsked, OffersShown};
    let asked = OffersAsked {
        bind: Bind::Role("asr_teacher".into()),
        kind: Transcribe,
    };
    let shown: OffersShown = v.owner(hub::OFFERS, &asked, place());
    let [teacher] = shown.able.as_slice() else {
        panic!("{shown:?}")
    };
    assert_eq!(
        (teacher.offer.as_str(), teacher.locality),
        ("offer-teacher-outside", Locality::ThirdParty)
    );
    let _: ClipKept = v.owner(CLIP_KEEP, &clip("teach-1"), place());
    hour(&mut v);
    assert_eq!(model::requests(&mut v, OTHER), 0);
    assert!(v.open_asks().is_empty());
    let listed: ClipsListed = v.owner(CLIPS_LIST, &(), place());
    assert_eq!(listed.unlabelled, 1);
    assert!(listed.clips.iter().all(|c| c.label.is_none()));
}

#[test]
fn s2_another_member_who_binds_their_role_to_this_packs_offer_is_never_served_by_the_first_persons_adapter() {
    let (mut v, _) = serving();
    set_own(&mut v, keys::TUNE_MIN_MINUTES, Value::Int(0));
    corrected(&mut v, Split::Train, "train");
    corrected(&mut v, Split::HeldOut, "held-out");
    let one = run(&mut v, runtime::ADAPTER_ONE);
    let _: InForce = v.owner(ADAPTER_PROMOTE, &one, place());
    offer(&mut v, "asr", "asr", runtime::BASE, None);
    offer(&mut v, "other", OTHER, MODEL, None);
    let roles = roles("asr", &["offer-asr", "offer-other"]);
    set_own(&mut v, pack_model_routing::keys::ROLES, roles.clone());
    let _: RowsChanged = v.owner(hub::HERE_REPORT, &(), place());
    assert_eq!(transcribed_by(&mut v, None).0, "offer-asr");
    let member = v.let_in("member-a", Some(place()));
    member_setting(
        &mut v,
        member.key,
        member.person.id(),
        pack_model_routing::keys::ROLES,
        roles,
    );
    let (offer, named) = transcribed_by(&mut v, Some(member.key));
    assert_eq!((offer.as_str(), named), ("offer-other", None));
    let theirs: AdaptersListed = v.done_by(Some(member.key), ADAPTERS_LIST, &(), place());
    assert!(theirs.adapters.is_empty());
}

#[test]
fn promotion_compares_the_same_held_out_recordings_against_the_current_version() {
    use pack_personal_asr::scoring::NotBetter;
    let (mut v, _) = serving();
    let reject = |v: &mut Vault, candidate: &AdapterRef, reason: NotBetter| {
        let error = refused(v.owner_answer(ADAPTER_PROMOTE, candidate, place()));
        assert_eq!(error.word, words::NOT_BETTER);
        assert!(error.why.contains(reason.says()), "{error}");
    };
    corrected(&mut v, Split::Train, "train");
    let empty = run(&mut v, runtime::ADAPTER_ONE);
    reject(&mut v, &empty, NotBetter::NoNumbers);
    corrected(&mut v, Split::HeldOut, "held-out");
    let first = run(&mut v, runtime::ADAPTER_ONE);
    let promoted: InForce = v.owner(ADAPTER_PROMOTE, &first, place());
    assert_eq!(promoted.before, None);
    let stale = run(&mut v, runtime::ADAPTER_ONE);
    reject(&mut v, &stale, NotBetter::NeitherBetter);
    let second = run(&mut v, runtime::ADAPTER_TWO);
    let promoted: InForce = v.owner(ADAPTER_PROMOTE, &second, place());
    assert_eq!(promoted.before, Some(first.version));
    reject(&mut v, &stale, NotBetter::OtherClips);
    let back: InForce = v.owner(ADAPTER_BACK, &(), place());
    assert_eq!((back.version, back.before), (first.version, Some(second.version)));
}

#[test]
fn asr_tune_pins_per_run_workload_spec_with_base_rank_and_clips() {
    let (mut vault, template) = serving();
    set_own(&mut vault, keys::BASE, Value::Text("personal-base".into()));
    set_own(&mut vault, keys::TUNE_RANK, Value::Int(8));
    let label = "my training words";
    let train = sample(&mut vault, Split::Train, "train", Some(label));
    let held_out = sample(&mut vault, Split::HeldOut, "held-out", Some(runtime::SAID));
    sample(&mut vault, Split::Train, "unlabelled", None);

    let asked: TuneAsked = vault.owner(TUNE, &(), place());
    let order: OrderSeen = vault.owner(gpu::ORDER_READ, &OrderRef { order: asked.order }, place());
    let run = WorkloadRef {
        workload: order.row.workload,
    };
    assert_ne!(run, template);
    let seen: WorkloadSeen = vault.owner(gpu::WORKLOAD_READ, &run, place());
    let pin = seen.row.pin;
    assert_eq!(pin.scope_form, TRAINER);
    assert_eq!(pin.request, trainer().request);
    assert_eq!(order.row.request, pin.request);
    let spec: AsrTuneSpec = decode(&pin.spec);
    assert_eq!(spec.trainer_workload, template.workload);
    assert_eq!(spec.base, "personal-base");
    assert_eq!(spec.rank, Some(8));
    assert_eq!(spec.splits_version, SPLITS_VERSION);
    assert!(spec.clips.iter().all(|c| c.clip != held_out));
    assert_eq!(spec.clips.len(), 1);
    let clip = &spec.clips[0];
    assert_eq!(clip.clip, train);
    assert_eq!(clip.label, label);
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
    let (mut vault, template) = serving();
    let _: WorkloadRef = vault.owner(gpu::WORKLOAD_WITHDRAW, &template, place());
    corrected(&mut vault, Split::Train, "train");
    let refusal = refused(vault.owner_answer(TUNE, &(), place()));
    assert_eq!(refusal.word, pack_gpu_jobs::words::WORKLOAD_WITHDRAWN);
    assert_eq!(rows_in(&mut vault, &pack_gpu_jobs::kinds::WORKLOAD).len(), 1);
    assert!(rows_in(&mut vault, &pack_gpu_jobs::kinds::ORDER).is_empty());
}

#[test]
fn a_persons_own_call_is_not_judged_by_the_minutes_that_make_a_run_due() {
    let (mut v, _) = serving();
    let error = refused(v.owner_answer(TUNE, &(), place()));
    assert_eq!(error.word, words::TOO_FEW_MINUTES);
    corrected(&mut v, Split::Train, "train");
    corrected(&mut v, Split::HeldOut, "held-out");
    run(&mut v, runtime::ADAPTER_ONE);
    corrected(&mut v, Split::Train, "later");
    v.never_ask_for_reversible_work();
    hour(&mut v);
    assert_eq!(rows_in(&mut v, &kinds::RUN).len(), 1);
    set_own(&mut v, keys::TUNE_MIN_MINUTES, Value::Int(0));
    hour(&mut v);
    assert_eq!(rows_in(&mut v, &kinds::RUN).len(), 2);
}
