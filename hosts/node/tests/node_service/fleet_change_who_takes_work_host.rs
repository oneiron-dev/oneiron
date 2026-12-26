//! Host-side integration tests for `fleet-change-who-takes-work`:
//! Exercises the door `Forms` codec, `host_node::outside::machine_switch` adapter
//! (on both paired and home machines, signing via `Gate::present_machine_key`), and
//! `host_node::outside::local_scope::execution_on_authorized` under Rule A.

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::types::Times;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, Declaration, Version};
use core_rows::store::View as _;
use host_node::forms::Forms;
use host_node::outside::local_scope;
use host_node::outside::machine_switch::SwitchDriveOutcome;
use pack_gpu_jobs::fleet::switch::incident::{
    ClearIncidentArgs, DrainedAsk, DrainedSeen, IncidentTarget, TargetDrainState,
};
use pack_gpu_jobs::fleet::switch::{
    CLEAR_INCIDENT, DRAINED, EXECUTION_KEY_POWER, SWITCH, SWITCH_ACK, SwitchAckArgs, SwitchMode,
    SwitchRequest, SwitchStatus,
};
use pack_gpu_jobs::{body, declaration, keys};
use proofs_host::{Build, Vault, decode, done, setting_key_power};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test-switch-host.id"), &[tag.as_bytes()])
}

fn door_frame(forms: &Forms, verb: Name, value: &impl serde::Serialize) -> ActInput {
    let text = serde_json::to_string(value).unwrap();
    let args = forms.args(&verb, &text, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(value).unwrap());
    ActInput {
        args,
        ..ActInput::default()
    }
}

#[test]
fn adapter_round_trip() {
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration()],
        &[pack_gpu_jobs::forms],
    );

    let mut home = Vault::open(Build::default().with_pack(declaration(), body()));
    home.install(&declaration());
    home.never_ask_for_reversible_work();

    let mut paired = home.pair_a_second_machine();
    home.give_a_full_copy(&mut paired);
    let home_holder = home.this_machine();
    let home_id = home_holder.id;
    let paired_holder = paired.this_machine();
    let paired_id = paired_holder.id;

    // Delegated operator Bob holds ONLY `setting.key.gpu.machine.execution` (no second power).
    let bob = home.let_in("bob-host", None);
    let exec_power = setting_key_power(&keys::MACHINE_EXECUTION).unwrap();
    assert_eq!(exec_power, EXECUTION_KEY_POWER);
    home.give(
        Holder::person(bob.person),
        None,
        &[exec_power],
        Reach::Vault,
    );

    // 1. Before the paired machine has `setting.set` / `setting.key.gpu.machine.execution`,
    //    the host adapter refuses cleanly at normal Setting checks and does NOT ack.
    let req_on_val = SwitchRequest {
        machine: paired_id,
        expected_revision: None,
        mode: SwitchMode::On,
        reason: Some("bring paired online".into()),
    };
    let req_frame = door_frame(&forms, SWITCH, &req_on_val);
    let (out, req_receipt) = done(
        home.call(Some(bob.key), SWITCH, req_frame, vault_place()),
        &SWITCH,
    );
    assert_eq!(req_receipt.actor, Holder::person(bob.person));
    let req_on: SwitchStatus = decode(&out);
    assert_eq!(forms.output(&SWITCH, &out), Some(serde_json::json!(req_on)));
    assert!(!req_on.acked);
    assert_eq!(req_on.reason.as_deref(), Some("bring paired online"));

    // Home machine's adapter MUST ignore requests targeting another machine (never forge foreign slot!).
    assert_eq!(home.host().drive_machine_switch(), SwitchDriveOutcome::Idle);

    // Sync to paired before granting it Setting powers -> SettingRefused, no ack, local_scope refuses!
    home.exchange_with(&mut paired);
    assert!(matches!(
        paired.host().drive_machine_switch(),
        SwitchDriveOutcome::SettingRefused(_)
    ));
    assert!(!local_scope::execution_on_authorized(
        paired.host().gate(),
        paired_id
    ));

    // 2. Grant paired machine `setting.set`, `setting.key.gpu.machine.execution`, `gpu.machine.switch_ack`.
    home.give(
        paired_holder,
        None,
        &[SET, EXECUTION_KEY_POWER, SWITCH_ACK],
        Reach::Vault,
    );
    home.exchange_with(&mut paired);

    // Paired adapter applies `setting.set` at its own slot and calls `gpu.machine.switch_ack`!
    let acked_on = match paired.host().drive_machine_switch() {
        SwitchDriveOutcome::Acked(status) => status,
        other => panic!("expected Acked on paired machine, got {other:?}"),
    };
    assert!(acked_on.acked);
    assert_eq!(acked_on.mode, SwitchMode::On);
    assert_eq!(acked_on.reason.as_deref(), Some("bring paired online"));
    let rev_on = acked_on.applied_revision.expect("setting act id");

    // Re-running the adapter is idempotent (no duplicate setting.set or blind retry).
    assert_eq!(
        paired.host().drive_machine_switch(),
        SwitchDriveOutcome::AlreadyAcked {
            request: req_on.request,
            setting_act: rev_on,
        }
    );

    // Rule A in `local_scope`: paired machine's execution is now authorized!
    assert!(local_scope::execution_on_authorized(
        paired.host().gate(),
        paired_id
    ));

    // Verify `gpu.machine.switch_ack` door form round-trips cleanly.
    let sample_ack = SwitchAckArgs {
        machine: paired_id,
        request: req_on.request,
        mode: SwitchMode::On,
    };
    let _ = door_frame(&forms, SWITCH_ACK, &sample_ack);

    // 3. Pause via door frame -> paired adapter applies `paused` + acks -> local_scope returns false!
    home.exchange_with(&mut paired);
    let pause_frame = door_frame(
        &forms,
        SWITCH,
        &SwitchRequest {
            machine: paired_id,
            expected_revision: Some(rev_on),
            mode: SwitchMode::Paused,
            reason: None,
        },
    );
    let (pause_out, _) = done(
        home.owner_frame(SWITCH, pause_frame, vault_place()),
        &SWITCH,
    );
    let req_pause: SwitchStatus = decode(&pause_out);
    assert_eq!(req_pause.reason, None);
    home.exchange_with(&mut paired);
    // Pending disable fences `local_scope` IMMEDIATELY even before paired applies `setting.set`!
    assert!(
        !local_scope::execution_on_authorized(paired.host().gate(), paired_id),
        "pending Paused request must immediately fence local_scope before ack"
    );
    let acked_pause = match paired.host().drive_machine_switch() {
        SwitchDriveOutcome::Acked(status) => status,
        other => panic!("expected Acked pause on paired machine, got {other:?}"),
    };
    assert_eq!(acked_pause.mode, SwitchMode::Paused);
    assert!(!local_scope::execution_on_authorized(
        paired.host().gate(),
        paired_id
    ));

    // 4. Home machine round-trip using `Gate::present_machine_key` (signing as machine, NOT Owner!).
    home.give(
        home_holder,
        None,
        &[SET, EXECUTION_KEY_POWER, SWITCH_ACK],
        Reach::Vault,
    );
    let home_req_frame = door_frame(
        &forms,
        SWITCH,
        &SwitchRequest {
            machine: home_id,
            expected_revision: None,
            mode: SwitchMode::On,
            reason: Some("home on".into()),
        },
    );
    let (home_out, _) = done(
        home.owner_frame(SWITCH, home_req_frame, vault_place()),
        &SWITCH,
    );
    let home_req: SwitchStatus = decode(&home_out);
    assert!(!home_req.acked);
    assert!(!local_scope::execution_on_authorized(
        home.host().gate(),
        home_id
    ));

    let home_acked = match home.host().drive_machine_switch() {
        SwitchDriveOutcome::Acked(status) => status,
        other => panic!("expected Acked on home machine via present_machine_key, got {other:?}"),
    };
    assert!(home_acked.acked);
    assert_eq!(home_acked.mode, SwitchMode::On);
    // Verify the ack row on the home machine was signed by `Holder::machine(home_id)`, NOT Owner!
    let ack_row = home
        .host()
        .gate()
        .store_snapshot()
        .get(&pack_gpu_jobs::fleet::switch::ack_key(home_id))
        .expect("home ack row");
    assert_eq!(ack_row.stamp.who, home_id);
    assert!(local_scope::execution_on_authorized(
        home.host().gate(),
        home_id
    ));

    // 5. Machine acting alone (setting `on` directly without a matching person-signed switch request)
    //    is REFUSED by `local_scope::execution_on_authorized` on BOTH paired and home machines!
    //    (a) Paired machine is currently paused (`req_pause`); rogue `paired` sets `on` alone -> REFUSED!
    done(
        paired.as_this_machine(
            SET,
            &SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(paired_id),
                value: Value::Name(Name::new("on")),
            },
            vault_place(),
        ),
        &SET,
    );
    assert!(
        !local_scope::execution_on_authorized(paired.host().gate(), paired_id),
        "paired machine acting alone must NEVER satisfy local_scope execution check"
    );

    //    (b) On home machine (which had acked `home_req` = On): Owner directly sets `paused`,
    //        then rogue home machine sets `on` via `present_machine_key` (new setting act != ack.setting_act)
    //        -> REFUSED by `local_scope::execution_on_authorized`!
    let owner_pause_home = home.set_signed_at(
        None,
        keys::MACHINE_EXECUTION,
        SettingPlace::Machine(home_id),
        Value::Name(Name::new("paused")),
    );
    home.done_or_confirmed(owner_pause_home, &SET);
    assert!(!local_scope::execution_on_authorized(
        home.host().gate(),
        home_id
    ));
    let rogue_now = Moment(home.now());
    let rogue_times = Times {
        recording: rogue_now,
        authority: rogue_now,
    };
    let rogue_call = core_gate::types::CallId::of(&[b"rogue-home-on"]);
    let rogue_presented = home
        .host()
        .gate()
        .present_machine_key(rogue_call, rogue_times)
        .unwrap();
    let rogue_input = ActInput {
        args: postcard::to_allocvec(&SlotValue {
            key: keys::MACHINE_EXECUTION,
            place: SettingPlace::Machine(home_id),
            value: Value::Name(Name::new("on")),
        })
        .unwrap(),
        ..ActInput::default()
    }
    .encode();
    let rogue_ans = home.host().call(core_gate::types::CallReq {
        call: rogue_call,
        verb: SET,
        input: rogue_input,
        presented: rogue_presented,
        for_whom: None,
        place: vault_place(),
    });
    done(rogue_ans, &SET);
    assert!(
        !local_scope::execution_on_authorized(home.host().gate(), home_id),
        "rogue machine replay after Owner direct pause must NEVER satisfy local_scope"
    );

    // 6. Verify `gpu.machine.drained` and `gpu.machine.clear_incident` door `Forms` codecs.
    let drained_ask = DrainedAsk {
        targets: vec![
            IncidentTarget::machine(home_id),
            IncidentTarget::machine(paired_id),
            IncidentTarget::leased(id("missing-box")),
        ],
    };
    let drained_frame = door_frame(&forms, DRAINED, &drained_ask);
    let (drained_out, _) = done(
        home.owner_frame(DRAINED, drained_frame, vault_place()),
        &DRAINED,
    );
    let drained_seen: DrainedSeen = decode(&drained_out);
    assert_eq!(
        forms.output(&DRAINED, &drained_out),
        Some(serde_json::json!(drained_seen))
    );
    assert_eq!(drained_seen.entries.len(), 3);
    assert_eq!(
        drained_seen.entries[0]
            .switch
            .as_ref()
            .and_then(|s| s.reason.as_deref()),
        Some("home on")
    );
    assert_eq!(drained_seen.entries[2].state, TargetDrainState::Missing);

    // 7. Pending switch request superseded by a direct Owner pause: adapter MUST NOT overwrite Owner's pause!
    let owner_rev_on = home_acked.applied_revision.unwrap();
    let req_home_on2: SwitchStatus = home.owner(
        SWITCH,
        &SwitchRequest {
            machine: home_id,
            expected_revision: Some(owner_rev_on),
            mode: SwitchMode::On,
            reason: None,
        },
        vault_place(),
    );
    assert!(!req_home_on2.acked);
    let direct_pause_2 = home.set_signed_at(
        None,
        keys::MACHINE_EXECUTION,
        SettingPlace::Machine(home_id),
        Value::Name(Name::new("paused")),
    );
    home.done_or_confirmed(direct_pause_2, &SET);
    assert!(matches!(
        home.host().drive_machine_switch(),
        SwitchDriveOutcome::Superseded { .. }
    ));
    assert!(!local_scope::execution_on_authorized(
        home.host().gate(),
        home_id
    ));

    let clear_sample = ClearIncidentArgs {
        target: IncidentTarget::machine(home_id),
        incident: id("inc"),
        tripped_at: Moment(100),
        clear_at: Some(Moment(200)),
    };
    let _ = door_frame(&forms, CLEAR_INCIDENT, &clear_sample);
}

fn runs(vault: &mut Vault) -> bool {
    let me = vault.this_machine().id;
    local_scope::execution_on_authorized(vault.host().gate(), me)
}

fn state(word: &'static str) -> Value {
    Value::Name(Name::new(word))
}

/// A machine nobody set the key for runs work, and so does one whose key was cleared. An Owner's `off` stops it, and
/// a pause stops it from the moment it is asked for, after a clear too.
#[test]
fn a_machine_nobody_set_runs_work_until_a_person_stops_it() {
    let mut home = Vault::open(Build::default().with_pack(declaration(), body()));
    home.install(&declaration());
    home.never_ask_for_reversible_work();
    let me = home.this_machine();
    let powers = [SET, EXECUTION_KEY_POWER, SWITCH_ACK];
    home.give(me, None, &powers, Reach::Vault);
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
    let asked: SwitchStatus = home.owner(SWITCH, &pause, vault_place());
    assert!(!asked.acked && !runs(&mut home));
    let SwitchDriveOutcome::Acked(paused) = home.host().drive_machine_switch() else {
        panic!("the machine takes the pause")
    };
    assert_eq!((paused.request, paused.mode), (asked.request, pause.mode));
    assert!(!runs(&mut home));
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
