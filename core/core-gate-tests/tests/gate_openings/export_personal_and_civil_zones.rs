#[path = "../laboratory/archives.rs"]
mod archives;
#[path = "../laboratory/mod.rs"]
mod laboratory;

use archives::*;
use core_decls::schedule::DAY_MS;
use core_decls::setting::Value;
use core_gate::Ports;
use core_gate::core_body::part_a::schedule::{ARM, ArmJob, DISARM, JobRef};
use core_gate::core_body::part_b::machine::{MachineArgs, PICK_HOME};
use core_gate::core_body::part_b::replica::EXPORT;
use core_machine::MachineId;
use core_replica::copies::rows::{ExportNotice, TABLE_EXPORT_NOTICE};
use core_replica::copies::{Fullness, MembersRowsCarried, Missing, VaultArchive, keep_compare};
use core_rows::readers::Readers;
use core_rows::scope::Moment;
use core_rows::store::View;
use laboratory::{Lab, OWNER, done};
use std::sync::Arc;

#[test]
fn replica_export_keeps_exporter_personal_rows_and_omits_others() {
    let mut lab = mailboxes();
    let member = lab.let_in("Mina", &[]).person;
    // Both rows are written by the same actor. Their places, not the stamp, distinguish them.
    lab.post(lab.owner, b"owner file");
    lab.post(member, b"member file");
    let archive = VaultArchive::from_files(lab.read(OWNER, EXPORT, &()));
    let first = manifest(&archive);
    first.assert_fullness(Fullness::ProvedFull);
    assert_eq!(places(&archive, MAIL), [mailbox(lab.owner)]);
    assert!(archive.files().values().any(|bytes| bytes == b"owner file"));
    assert!(
        !archive
            .files()
            .values()
            .any(|bytes| bytes == b"member file")
    );
    assert!(first.missing.contains(&Missing::PersonalRowsWithheld {
        person: Some(member.0.to_hex()),
        kind: MAIL,
        setting: INCLUDE,
        rows: 1,
    }));
    assert!(lab.rows().scan(&TABLE_EXPORT_NOTICE, b"").is_empty());

    lab.set(INCLUDE, Value::Bool(true));
    let archive = VaultArchive::from_files(lab.read(OWNER, EXPORT, &()));
    assert!(
        !manifest(&archive)
            .missing
            .iter()
            .any(|m| matches!(m, Missing::PersonalRowsWithheld { .. }))
    );
    assert!(places(&archive, MAIL).contains(&mailbox(member)));
    assert!(
        archive
            .files()
            .values()
            .any(|bytes| bytes == b"member file")
    );
    let notices = lab.rows().scan(&TABLE_EXPORT_NOTICE, b"");
    assert_eq!(notices.len(), 1);
    let row = &notices[0].1;
    assert_eq!(row.readers, Some(Readers::named([member.0])));
    let notice: ExportNotice = row.read_in_form().unwrap();
    assert_eq!(Some(notice.manifest), archive.id());
    assert_eq!(notice.by, lab.owner.0);
    assert_eq!(
        notice.carried_by_setting,
        [MembersRowsCarried {
            person: member.0,
            setting: INCLUDE,
            kind: MAIL,
            rows: 1,
        }]
    );
}

#[test]
fn replica_export_non_home_full_copy_proves_fullness() {
    let mut home = Lab::with_packs(vec![]);
    let mut peer = home.peer_with_home();
    let before = manifest(&home.peer_export(&mut peer.gate));
    assert!(!before.full_copy && before.full_as_of.is_none());
    assert!(
        before
            .missing
            .iter()
            .any(|m| matches!(m, Missing::NotProvedFull { .. }))
    );

    let now = home.next();
    let point = home.gate.home_point(now);
    let signed = peer.gate.compare_with_home(&point).unwrap();
    let record = home.gate.countersign_compare(&point, &signed).unwrap();
    peer.plant(keep_compare(&record));
    let after = manifest(&home.peer_export(&mut peer.gate));
    after.assert_fullness(Fullness::FullAsOf(record.compared));
}

#[test]
fn civil_zone_schedule_arm_switch_fire_export_and_restore() {
    let mut lab = civil_clock();
    let arm = ArmJob {
        job: MANUAL,
        subject: None,
        trigger: Some(morning(1)),
    };
    done(lab.call(OWNER, ARM, &arm));
    // At the epoch Tokyo is nine hours ahead of UTC.
    assert_eq!(due(&lab.gate, MANUAL).unwrap().next_due(), Moment(60_000));
    assert!(due(&lab.gate, AUTO).is_none());
    lab.set(ON, Value::Bool(true));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(due(&lab.gate, AUTO).unwrap().next_due(), Moment(120_000));
    lab.set(CADENCE, morning(3).to_value());
    assert_eq!(due(&lab.gate, AUTO).unwrap().next_due(), Moment(180_000));

    lab.clock = 180_000;
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    for (job, time) in [(MANUAL, 60_000), (AUTO, 180_000)] {
        assert!(lab.rows().get(&ring(&job)).is_some(), "{job} fired");
        let row = due(&lab.gate, job).unwrap();
        assert!(row.started_at().is_none());
        assert_eq!(row.next_due(), Moment(DAY_MS + time));
    }

    let files = VaultArchive::from_files(lab.read(OWNER, EXPORT, &())).into_files();
    lab.later(2 * DAY_MS);
    let refusal = lab
        .bring_into_empty(files.clone(), Ports::default())
        .err()
        .unwrap();
    assert_eq!(refusal.word, core_schedule::words::ZONE_NOT_KNOWN);
    let restored = lab.bring_into_empty(files, tokyo()).unwrap();
    for (job, time) in [(MANUAL, 60_000), (AUTO, 180_000)] {
        assert_eq!(
            due(&restored, job).unwrap().next_due(),
            Moment(3 * DAY_MS + time)
        );
    }
}

#[test]
fn reopen_without_civil_zone_still_opens_arms_siblings_and_lets_owner_switch_off() {
    // 1) Already-armed civil-zone vault (opened with `tokyo()`) reopened with `Ports::default()`.
    let mut lab = civil_clock_with_siblings(Arc::new(tokyo));
    lab.set(ON, Value::Bool(true));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(due(&lab.gate, AUTO).is_some(), "AUTO armed under tokyo()");
    assert!(due(&lab.gate, SIBLING).is_some());

    // Disarm the sibling before reopen so `Gate::open` must actively re-arm it despite `AUTO`.
    done(lab.call(
        OWNER,
        DISARM,
        &JobRef {
            job: SIBLING,
            subject: None,
        },
    ));
    assert!(due(&lab.gate, SIBLING).is_none());

    let mut lab = lab.reopen_with_ports(Arc::new(Ports::default));
    assert!(
        due(&lab.gate, SIBLING).is_some(),
        "reopen without Asia/Tokyo must still arm sibling interval job",
    );
    assert!(
        due(&lab.gate, AUTO).is_some(),
        "already-armed civil-zone row remains until switched off",
    );

    // Queue a `pack.rebuild_verb_table` marker while `AUTO` is still ON without its zone:
    // `tick()` must arm the sibling and drain the marker instead of wedging forever.
    done(lab.call(
        OWNER,
        DISARM,
        &JobRef {
            job: SIBLING,
            subject: None,
        },
    ));
    assert!(due(&lab.gate, SIBLING).is_none());
    lab.install_without_tick(&laboratory::probe().0);
    assert!(
        !lab.rows()
            .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
            .is_empty(),
        "installing a pack owes a pack.rebuild_verb_table marker",
    );
    let report = lab.tick();
    assert!(
        lab.rows()
            .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
            .is_empty(),
        "tick() must clear pack.rebuild_verb_table markers without wedging",
    );
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == core_schedule::words::NEVER_FIRES),
        "rebuild_verb_table must record the unknown-zone refusal: {:?}",
        report.refused,
    );
    assert!(
        due(&lab.gate, SIBLING).is_some(),
        "rebuild_verb_table must still arm sibling interval job",
    );

    // Owner can switch `ON` back to false and tick to disarm cleanly.
    lab.set(ON, Value::Bool(false));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(due(&lab.gate, AUTO).is_none());
    assert!(due(&lab.gate, SIBLING).is_some());

    // 2) Newly switched-on (not yet armed) vault reopened with `Ports::default()`.
    let mut fresh = civil_clock_with_siblings(Arc::new(Ports::default));
    fresh.set(ON, Value::Bool(true));
    assert!(due(&fresh.gate, AUTO).is_none());
    done(fresh.call(
        OWNER,
        DISARM,
        &JobRef {
            job: SIBLING,
            subject: None,
        },
    ));
    assert!(due(&fresh.gate, SIBLING).is_none());

    let mut fresh = fresh.reopen_with_ports(Arc::new(Ports::default));
    assert!(
        due(&fresh.gate, SIBLING).is_some(),
        "reopen with newly-on civil-zone job must still arm sibling interval job",
    );
    assert!(due(&fresh.gate, AUTO).is_none());
    let report = fresh.tick();
    assert!(
        fresh
            .rows()
            .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
            .is_empty(),
    );
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == core_schedule::words::NEVER_FIRES),
        "{:?}",
        report.refused,
    );

    fresh.set(ON, Value::Bool(false));
    let report = fresh.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(due(&fresh.gate, AUTO).is_none());
    assert!(due(&fresh.gate, SIBLING).is_some());
}

#[test]
fn peer_promoted_to_home_without_civil_zone_arms_sibling_jobs() {
    let mut home = civil_clock_with_siblings(Arc::new(tokyo));
    home.set(ON, Value::Bool(true));
    let report = home.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(due(&home.gate, AUTO).is_some());
    assert!(due(&home.gate, HOME_SIBLING).is_some());

    let mut peer = home.pair_in_full_with_ports(Ports::default());
    home.exchange(&mut peer);
    assert_eq!(
        core_setting::value_in_force(
            &peer.store.snapshot(),
            &peer.tables.keys,
            &ON,
            &core_setting::ReadAt::vault(),
        )
        .unwrap()
        .value,
        Value::Bool(true),
        "civil-zone job switch must be ON on the peer before promotion",
    );
    assert!(due(&peer, HOME_SIBLING).is_none());
    assert!(due(&peer, AUTO).is_none());

    let peer_id = MachineId(peer.machine());
    home.owner(PICK_HOME, &MachineArgs { machine: peer_id });
    let t = home.next();
    let units = home.gate.units_for(peer_id, t);
    assert!(!units.is_empty(), "PICK_HOME must produce outgoing units");
    let report = peer.receive(home.machine(), units, t);
    assert!(
        report.refused.is_empty(),
        "receive must succeed when promoted to Home without Asia/Tokyo: {:?}",
        report.refused,
    );
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.verb == core_gate::open::VERB_HOME_JOBS_ARMED),
        "arm_jobs_here must commit gate.home_jobs_armed: {:?}",
        report.receipts,
    );
    assert!(
        due(&peer, HOME_SIBLING).is_some(),
        "sibling home-only interval job must be armed on promoted peer",
    );
    assert!(
        due(&peer, AUTO).is_none(),
        "civil-zone job without zone rules stays unarmed on promoted peer",
    );
}
