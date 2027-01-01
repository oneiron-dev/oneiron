//! A machine may run only under the person's switch request and the matching machine-signed setting.
#[path = "jobs.rs"]
mod jobs;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::types::{CallId, CallReq, Times};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Declaration, Version};
use core_rows::store::View as _;
use core_vault::log::log_place;
use host_node::outside::local_scope;
use host_node::outside::machine_switch::SwitchDriveOutcome;
use jobs::frame;
use pack_gpu_jobs::fleet::switch::incident::{
    ClearIncidentArgs, DrainedAsk, DrainedSeen, IncidentTarget, TargetDrainState,
};
use pack_gpu_jobs::fleet::switch::{
    CLEAR_INCIDENT, DRAINED, EXECUTION_KEY_POWER, SWITCH, SWITCH_ACK, SwitchAckArgs, SwitchMode,
    SwitchRequest, SwitchStatus,
};
use pack_gpu_jobs::{body, declaration, keys};
use proofs_host::{Build, Vault, decode, done, setting_key_power};

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test-switch-host.id"), &[tag.as_bytes()])
}

fn runs(vault: &mut Vault) -> bool {
    let me = vault.this_machine().id;
    local_scope::execution_on_authorized(vault.host().gate(), me)
}

fn state(word: &'static str) -> Value {
    Value::Name(Name::new(word))
}

const SWITCH_POWERS: [Name; 3] = [SET, EXECUTION_KEY_POWER, SWITCH_ACK];

fn apply(vault: &mut Vault, request: &SwitchStatus) -> Id {
    assert!(!runs(vault), "pending change must fence work");
    let ack = match vault.host().drive_machine_switch() {
        SwitchDriveOutcome::Acked(ack) => ack,
        other => panic!("expected acknowledgement, got {other:?}"),
    };
    assert!(ack.acked);
    assert_eq!(ack.mode, request.mode);
    assert_eq!(ack.request, request.request);
    assert_eq!(ack.reason, request.reason);
    assert_eq!(runs(vault), ack.mode == SwitchMode::On);
    let key = pack_gpu_jobs::fleet::switch::ack_key(request.machine);
    let row = vault.host().gate().store_snapshot().get(&key).unwrap();
    assert_eq!(row.stamp.who, request.machine);
    ack.applied_revision.expect("setting act id")
}

fn machine_on(id: Id) -> SlotValue {
    SlotValue {
        key: keys::MACHINE_EXECUTION,
        place: SettingPlace::Machine(id),
        value: state("on"),
    }
}

fn pause(home: &mut Vault, id: Id) {
    home.put_setting_at(
        keys::MACHINE_EXECUTION,
        SettingPlace::Machine(id),
        state("paused"),
    );
    assert!(!runs(home));
}

#[test]
fn adapter_round_trip() {
    use SwitchMode::{On, Paused};
    let forms = jobs::forms();
    let mut home = jobs::home();
    let mut paired = home.pair_a_second_machine();
    home.give_a_full_copy(&mut paired);
    let local = home.this_machine();
    let peer = paired.this_machine();
    let bob = home.let_in("bob-host", None);
    let operator = Holder::person(bob.person);
    assert_eq!(
        setting_key_power(&keys::MACHINE_EXECUTION),
        Some(EXECUTION_KEY_POWER)
    );
    home.give(operator, None, &[EXECUTION_KEY_POWER], Reach::Vault);

    let request =
        |home: &mut Vault, who, machine, mode, expected_revision, reason: Option<&str>| {
            let args = SwitchRequest {
                machine,
                mode,
                expected_revision,
                reason: reason.map(Into::into),
            };
            let answer = home.call(who, SWITCH, frame(&forms, SWITCH, &args), log_place());
            let (out, receipt) = done(answer, &SWITCH);
            let status: SwitchStatus = decode(&out);
            assert_eq!(forms.output(&SWITCH, &out), Some(serde_json::json!(status)));
            assert!(!status.acked);
            assert_eq!(status.machine, machine);
            assert_eq!(status.mode, mode);
            assert_eq!(status.reason, args.reason);
            (status, receipt.actor)
        };

    let (on, actor) = request(
        &mut home,
        Some(bob.key),
        peer.id,
        On,
        None,
        Some("bring paired online"),
    );
    assert_eq!(actor, operator);
    assert_eq!(home.host().drive_machine_switch(), SwitchDriveOutcome::Idle);
    home.exchange_with(&mut paired);
    assert!(matches!(
        paired.host().drive_machine_switch(),
        SwitchDriveOutcome::SettingRefused(_)
    ));
    assert!(!runs(&mut paired));

    home.give(peer, None, &SWITCH_POWERS, Reach::Vault);
    home.exchange_with(&mut paired);
    let revision = apply(&mut paired, &on);
    assert_eq!(
        paired.host().drive_machine_switch(),
        SwitchDriveOutcome::AlreadyAcked {
            request: on.request,
            setting_act: revision,
        }
    );
    assert!(runs(&mut paired));
    let ack = SwitchAckArgs {
        machine: peer.id,
        request: on.request,
        mode: On,
    };
    frame(&forms, SWITCH_ACK, &ack);

    home.exchange_with(&mut paired);
    let (paused, _) = request(&mut home, None, peer.id, Paused, Some(revision), None);
    home.exchange_with(&mut paired);
    apply(&mut paired, &paused);

    home.give(local, None, &SWITCH_POWERS, Reach::Vault);
    let (on, _) = request(&mut home, None, local.id, On, None, Some("home on"));
    let revision = apply(&mut home, &on);

    let (_, receipt) = done(
        paired.as_this_machine(SET, &machine_on(peer.id), log_place()),
        &SET,
    );
    assert_eq!(receipt.actor, peer);
    assert!(!runs(&mut paired));

    // On the first machine, the normal call path uses the Owner's key.
    pause(&mut home, local.id);
    let call = CallId::of(&[b"rogue-home-on"]);
    let now = Moment(home.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    let presented = home.host().gate().present_machine_key(call, times).unwrap();
    let input = proofs_host::frame(postcard::to_allocvec(&machine_on(local.id)).unwrap());
    let answer = home.host().call(CallReq {
        call,
        verb: SET,
        input,
        presented,
        for_whom: None,
        place: log_place(),
    });
    assert_eq!(done(answer, &SET).1.actor, local);
    assert!(!runs(&mut home));

    let targets = vec![
        IncidentTarget::machine(local.id),
        IncidentTarget::machine(peer.id),
        IncidentTarget::leased(id("missing-box")),
    ];
    let page = frame(&forms, DRAINED, &DrainedAsk { targets });
    let (out, _) = done(home.owner_frame(DRAINED, page, log_place()), &DRAINED);
    let seen: DrainedSeen = decode(&out);
    assert_eq!(forms.output(&DRAINED, &out), Some(serde_json::json!(seen)));
    assert_eq!(seen.entries.len(), 3);
    let status = seen.entries[0].switch.as_ref().unwrap();
    assert_eq!(status.reason.as_deref(), Some("home on"));
    assert_eq!(seen.entries[2].state, TargetDrainState::Missing);

    let _ = request(&mut home, None, local.id, On, Some(revision), None);
    pause(&mut home, local.id);
    assert!(matches!(
        home.host().drive_machine_switch(),
        SwitchDriveOutcome::Superseded { .. }
    ));
    assert!(!runs(&mut home));
    let clear = ClearIncidentArgs {
        target: IncidentTarget::machine(local.id),
        incident: id("inc"),
        tripped_at: Moment(100),
        clear_at: Some(Moment(200)),
    };
    frame(&forms, CLEAR_INCIDENT, &clear);
}

#[test]
fn a_machine_nobody_set_runs_work_until_a_person_stops_it() {
    let mut home = jobs::home();
    let me = home.this_machine();
    home.give(me, None, &SWITCH_POWERS, Reach::Vault);
    assert!(runs(&mut home));
    home.put_setting(keys::MACHINE_EXECUTION, state("off"));
    assert!(!runs(&mut home));
    home.clear_setting(keys::MACHINE_EXECUTION);
    assert!(runs(&mut home));
    let pause = SwitchRequest {
        machine: me.id,
        expected_revision: None,
        mode: SwitchMode::Paused,
        reason: None,
    };
    let asked: SwitchStatus = home.owner(SWITCH, &pause, log_place());
    assert!(!asked.acked);
    apply(&mut home, &asked);
}

/// A vault goes on with the default it accepted: one made while that was `off` runs nothing under a build whose
/// default is `on`, until somebody sets the key.
#[test]
fn a_vault_that_accepted_off_runs_nothing_until_the_key_is_set() {
    let mut key = declaration().keys;
    key.retain(|key| key.name == keys::MACHINE_EXECUTION);
    key[0].default = state("off");
    let mut before = Declaration::new(pack_gpu_jobs::PACK, Version::new(0, 1, 0));
    before.keys = key;
    let mut home = Vault::open(Build::default().with_declaration(before));
    home.build = Build::default().with_pack(declaration(), body());
    home.reopen();
    home.install(&declaration());
    assert!(!runs(&mut home));
    home.put_setting(keys::MACHINE_EXECUTION, state("on"));
    assert!(runs(&mut home));
}
