//! One key, one box: its create, its use and its end.

use crate::bench::Bench;
use crate::service::On;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::idem;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use forms_compute::{V1, kit::label};
use pack_provider_standin::words;
use proofs_host::models::id;
use serde_json::json;

#[test]
fn one_key_makes_one_box_and_the_scheduler_is_told_which() {
    let mut b = Bench::new();
    let ask = b.up_ask("an effect");
    assert_eq!(b.look_up("an effect").state, RentState::NeverCreated);
    // The service said that nothing will stand under that name, so the effect of this box is another one.
    let ask = Up {
        effect: id("a box"),
        create_key: idem::create_key(&id("a box")),
        ..ask
    };
    assert_eq!(b.up(&ask), RentState::Requested);

    let told = b.told();
    assert_eq!((told.outcome, told.word), (UpOutcome::Sent, None));
    assert_eq!((told.create_key, told.effect), (ask.create_key, ask.effect));
    assert_eq!(told.offer_digest, idem::offer_digest(&ask.offer));
    let resource = told.resource.expect("the box");
    assert_eq!(
        resource.owner_tag,
        label::vault_tag(&ask.ctx.scope, &ask.ctx.account)
    );
    let found = b.look_up("a box");
    assert!(found.whole);
    assert!(matches!(found.state, RentState::Up { resource: up, .. } if up == resource));

    // The same key again, and again: what is known of it, and no second request.
    for _ in 0..2 {
        assert_eq!(b.up(&ask), RentState::Requested);
    }
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().took(On::Create)),
        (1, 1)
    );
    assert_eq!(b.heard().ups.len(), 1);

    // It left with the key and the two labels, and the login is in no row.
    let seen = b.far.service.seen();
    let create = seen.iter().find(|seen| seen.method == "POST").unwrap();
    let asked: serde_json::Value = serde_json::from_slice(&create.body).unwrap();
    assert_eq!(asked["name"], b.label_of("a box"));
    assert_eq!(asked["labels"][label::VAULT], resource.owner_tag);
    // The act's id stands in the host's own header.
    assert!(create.header("Idempotency-Key").is_some());
    b.v.close();
    assert!(!b.v.machine.a_stored_row_holds(crate::service::LOGIN));
}

#[test]
fn an_offer_that_is_over_or_changed_and_a_key_of_another_effect_make_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let mut dearer = good.clone();
    dearer.offer.maximum += 1;
    let mut longer = good.clone();
    longer.spec.ext.run_ms += 1;
    for changed in [dearer, longer] {
        let word = said::OFFER_CHANGED;
        assert_eq!(b.up(&changed), RentState::Refused { word });
    }
    let mut over = good.clone();
    over.offer.latest_accept = Moment(b.v.now());
    let word = said::OFFER_EXPIRED;
    assert_eq!(b.up(&over), RentState::Refused { word });
    let other = Up {
        create_key: id("a key of its own"),
        ..good.clone()
    };
    assert_eq!(b.ask::<RentState>(op::UP, &other), Err(words::WRONG_KEYS));
    assert_eq!(b.far.asked(On::Create), 0);

    // A create that no hold stands for does not leave, and the scheduler is told so.
    let unpaid = b.ask::<RentState>(op::UP, &good);
    b.ticks();
    assert_eq!(b.far.asked(On::Create), 0);
    assert_eq!(unpaid, Ok(RentState::Requested));
    assert_eq!(b.told().outcome, UpOutcome::DefinitelyUnsent);
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);
}

#[test]
fn a_box_is_stopped_and_deleted_once_and_gone_is_what_the_service_says() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let stop = b.down_ask(&resource, DownAction::Stop, "a stop");
    assert!(matches!(b.down(&stop), RentState::Stopping { .. }));
    assert!(matches!(
        b.look_up("a box").state,
        RentState::Stopped { .. }
    ));

    // Another vault's tag, and another box under the same id, are not ours to end.
    let mut theirs = b.down_ask(&resource, DownAction::DeleteBox, "theirs");
    theirs.resource.owner_tag = "vanother".into();
    let mut reborn = b.down_ask(&resource, DownAction::DeleteBox, "reborn");
    reborn.resource.incarnation = "an older one".into();
    for not_ours in [theirs, reborn] {
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.down(&not_ours), RentState::Refused { word });
    }
    let mut late = b.down_ask(&resource, DownAction::DeleteBox, "late");
    late.not_after = Moment(b.v.now() - 1);
    let word = words::TOO_LATE;
    assert_eq!(b.down(&late), RentState::Refused { word });
    assert_eq!(b.far.far().took(On::End), 1);

    let delete = b.down_ask(&resource, DownAction::DeleteBox, "a delete");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    let gone = b.look_up("a box").state;
    assert!(matches!(gone, RentState::Gone { billed_ms: Some(ms), .. } if ms > 0));
    assert_eq!(b.down(&delete), gone);
    assert_eq!(b.far.far().took(On::End), 2);
}

#[test]
fn a_volume_is_deleted_and_a_snapshot_is_not_made_here() {
    let mut b = Bench::new();
    let box_of = b.a_box("a box");
    let volume = ResourceRef {
        kind: ResourceKind::Volume,
        id: "volume-0".into(),
        ..box_of
    };
    b.far
        .far()
        .volumes
        .insert(volume.id.clone(), json!({ "id": volume.id }));
    let delete = b.down_ask(&volume, DownAction::DeleteVolume, "a volume's end");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    assert!(b.far.far().volumes.is_empty());
    let snapshot = b.down_ask(&volume, DownAction::DeleteSnapshot, "a snapshot's end");
    let word = said::UNSUPPORTED;
    assert_eq!(b.down(&snapshot), RentState::Refused { word });
}

#[test]
fn a_command_runs_once_and_its_output_is_read_in_parts() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let ask = b.exec_ask(&resource, "a command");
    for _ in 0..2 {
        let seen: ExecSeen = b.ask(op::EXEC, &ask).unwrap();
        assert_eq!(seen.state, ExecState::Asked);
        b.ticks();
    }
    assert_eq!((b.far.asked(On::Exec), b.far.far().took(On::Exec)), (1, 1));
    {
        let heard = b.heard();
        let told = heard.execs.last().expect("a word on the command");
        assert_eq!(
            (told.exec_id, &told.lease_key),
            (ask.op_id, &ask.lease_rev.row)
        );
        assert_eq!((told.state, told.exit), (ExecState::Exited, Some(0)));
    }
    let ctx = b.ctx.clone();
    let mut read = ExecRead {
        v: V1,
        ctx,
        resource,
        exec_id: ask.op_id,
        from: 0,
        len: 3,
    };
    let seen: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
    assert_eq!((seen.out.as_slice(), seen.out_len), (b"ran".as_slice(), 13));
    (read.from, read.len) = (4, 1_000);
    let rest: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
    assert_eq!(rest.out, b"[\"true\"]\n");
    read.from = 1_000;
    let past: ExecSeen = b.ask(op::EXEC_READ, &read).unwrap();
    assert!(past.out.is_empty());

    let mut nowhere = b.exec_ask(&read.resource, "another command");
    nowhere.cwd = "/work/../etc".into();
    assert_eq!(
        b.ask::<ExecSeen>(op::EXEC, &nowhere),
        Err(words::UNREADABLE)
    );
}
