//! One key, one instance: its create, the times at which Agent37 ends it by itself, and its end.

use crate::agent37::KEYS;
use crate::bench::{Bench, RUN_MS};
use core_gate::meter::Stage;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::scope::Moment;
use forms_compute::FundingTier;
use forms_compute::kit::{idem, label};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_agent37::{keys, words};
use proofs_host::models::id;
use serde_json::{Value, json};

#[test]
fn a_create_names_its_lease_and_its_idle_end_and_is_sent_once() {
    let mut b = Bench::new();
    let template = Setting::Text("example-template-0001".into());
    b.v.put_setting(keys::TEMPLATE, template);
    let ask = b.up_ask("a box");
    assert_eq!(b.up(&ask), RentState::Requested);
    let creates = b.far.creates();
    assert_eq!(creates.len(), 1);
    let sent: Value = serde_json::from_slice(&creates[0].body).unwrap();
    let name = b.label_of("a box");
    let tag = label::vault_tag(&b.ctx.scope, &b.ctx.account);
    assert_eq!(
        sent,
        json!({
            "name": name, "labels": { label::VAULT: tag, label::LEASE: name },
            "type": "default", "region": "us", "template": "example-template-0001",
            "resources": { "cpu": 4, "memory": 8, "disk": 20 },
            "auto_sleep": true, "idle_timeout_seconds": 900, "auto_delete_seconds": 3600,
        })
    );

    let told = b.told();
    assert_eq!((told.outcome, told.word), (UpOutcome::Sent, None));
    assert_eq!(told.offer_digest, idem::offer_digest(&ask.offer));
    let resource = told.resource.expect("the instance");
    let state = b.look_up("a box").state;
    assert!(
        matches!(&state, RentState::Up { resource: up, .. } if *up == resource),
        "{state:?}"
    );
    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!((b.far.creates().len(), b.heard().ups.len()), (1, 1));
    assert_eq!(b.stage("a box"), Stage::Accepted);
    assert!(!b.rows_hold(&[KEYS[0]]));
}

/// A create that waits to leave, and one read again after the vault was closed, hold no key and no pairing link.
#[test]
fn no_row_of_a_waiting_create_holds_a_secret() {
    let mut b = Bench::new();
    b.turn_to(1);
    let good = b.up_ask("a box");
    let mut linked = b.up_ask("a linked box");
    linked.link = b"oneiron:pair:made-up".to_vec();
    let word = said::UNSUPPORTED;
    assert_eq!(b.up(&linked), RentState::Refused { word });
    assert_eq!(b.not_after(linked.create_key), None);

    assert_eq!(b.up_held(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 0);
    let cutoff = good.offer.expires.min(good.offer.latest_accept);
    assert_eq!(b.not_after(good.create_key), Some(cutoff));
    let secrets = [KEYS[0], KEYS[1], "oneiron:pair:made-up"];
    assert!(!b.rows_hold(&secrets));
    // The vault was opened again, and the one create leaves.
    b.ticks();
    assert_eq!(b.stage("a box"), Stage::Accepted);
    assert!(!b.rows_hold(&secrets));
    assert_eq!(b.up(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 1);
}

/// What stands for a key is answered to the very offer and enrolment it was made under.
#[test]
fn a_key_is_answered_for_its_own_offer_alone() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    b.up(&good);
    let mut another = good.clone();
    another.offer.quoted_at = Moment(another.offer.quoted_at.0 + 1);
    assert_eq!(b.ask::<RentState>(op::UP, &another), Err(words::WRONG_KEYS));
    assert_eq!(b.up(&good), RentState::Requested);
    assert_eq!(b.far.creates().len(), 1);
}

#[test]
fn a_changed_offer_an_old_one_and_a_strange_key_make_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let changed = |change: &dyn Fn(&mut Up)| {
        let mut ask = good.clone();
        change(&mut ask);
        ask
    };
    for ask in [
        changed(&|ask| ask.offer.maximum += 1),
        changed(&|ask| ask.offer.class = "vm".into()),
        changed(&|ask| ask.offer.class = "performance".into()),
        changed(&|ask| ask.spec.ext.run_ms += 1_000),
        changed(&|ask| ask.spec.resources.memory_mib *= 2),
        changed(&|ask| ask.offer.provider_pin = id("another build of this pack")),
        changed(&|ask| ask.offer.image = "another-template".into()),
    ] {
        let word = said::OFFER_CHANGED;
        assert_eq!(b.up(&ask), RentState::Refused { word });
    }
    let linked = changed(&|ask| ask.link = b"oneiron:pair:made-up".to_vec());
    let word = said::UNSUPPORTED;
    assert_eq!(b.up(&linked), RentState::Refused { word });
    let cash = FundingTier::OnDemandCash {
        billing_stop_proved: true,
    };
    let in_cash = changed(&|ask| ask.offer.funding = cash.clone());
    let word = said::UNSUPPORTED;
    assert_eq!(b.up(&in_cash), RentState::Refused { word });
    let strange = changed(&|ask| ask.create_key = id("a key of its own"));
    assert_eq!(b.ask::<RentState>(op::UP, &strange), Err(words::WRONG_KEYS));
    b.later(600_000);
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&good), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
}

#[test]
fn an_instance_is_deleted_by_its_own_id_and_under_its_own_name() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let good = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    let changed = |change: &dyn Fn(&mut Down)| {
        let mut ask = good.clone();
        change(&mut ask);
        ask
    };
    let late = Moment(b.v.now());
    for (ask, word) in [
        (
            changed(&|ask| ask.resource.owner_tag = "vanother".into()),
            words::NOT_ITS_OWN,
        ),
        (
            changed(&|ask| ask.resource.create_key = id("another key")),
            words::NOT_ITS_OWN,
        ),
        (
            changed(&|ask| ask.resource.original_effect = id("other")),
            words::NOT_ITS_OWN,
        ),
        (
            changed(&|ask| ask.action = DownAction::Stop),
            said::UNSUPPORTED,
        ),
        (
            changed(&|ask| ask.action = DownAction::DeleteVolume),
            said::UNSUPPORTED,
        ),
        (changed(&|ask| ask.not_after = late), words::TOO_LATE),
    ] {
        assert_eq!(b.down(&ask), RentState::Refused { word });
    }
    let path = changed(&|ask| ask.resource.id = "../billing".into());
    assert_eq!(b.ask::<RentState>(op::DOWN, &path), Err(words::UNREADABLE));
    assert_eq!(b.far.asked("DELETE ").len(), 0);

    assert!(matches!(b.down(&good), RentState::Stopping { .. }));
    assert_eq!(b.not_after(good.op_id), Some(good.not_after));
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    assert!(matches!(b.down(&good), RentState::Gone { .. }));
    assert_eq!(b.far.asked("DELETE ").len(), 1);
}

/// Nobody ends it: it sleeps when nothing is done on it, and an hour later it is gone. One that is kept busy stands on.
#[test]
fn an_idle_instance_ends_by_itself_and_a_busy_one_does_not() {
    let mut b = Bench::new();
    b.a_box("a box");
    let busy = b.a_box("a busy box");
    b.far.far().first().instances.get_mut(&busy.id).unwrap()["busy"] = json!(true);
    b.later(900_000);
    assert!(matches!(
        b.look_up("a box").state,
        RentState::Stopped { .. }
    ));
    b.later(3_600_000);
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
    b.later(100 * RUN_MS);
    assert!(matches!(
        b.look_up("a busy box").state,
        RentState::Up { .. }
    ));
}
