#[path = "../laboratory/archives.rs"]
mod archives;
use crate::laboratory::{self, Lab, OWNER, done};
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
    lab.tick_ok();
    assert_eq!(due(&lab.gate, AUTO).unwrap().next_due(), Moment(120_000));
    lab.set(CADENCE, morning(3).to_value());
    assert_eq!(due(&lab.gate, AUTO).unwrap().next_due(), Moment(180_000));

    lab.clock = 180_000;
    lab.tick_ok();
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
    let disarm = |lab: &mut Lab| {
        let job = JobRef {
            job: SIBLING,
            subject: None,
        };
        done(lab.call(OWNER, DISARM, &job));
        assert!(due(&lab.gate, SIBLING).is_none());
    };

    for previously_armed in [true, false] {
        let ports: Arc<dyn Fn() -> Ports> = if previously_armed {
            Arc::new(tokyo)
        } else {
            Arc::new(Ports::default)
        };
        let mut lab = civil_clock_with_siblings(ports);
        lab.set(ON, Value::Bool(true));
        if previously_armed {
            lab.tick_ok();
            assert!(due(&lab.gate, SIBLING).is_some());
        }
        assert_eq!(due(&lab.gate, AUTO).is_some(), previously_armed);

        disarm(&mut lab);
        let mut lab = lab.reopen_with_ports(Arc::new(Ports::default));
        assert!(due(&lab.gate, SIBLING).is_some());
        assert_eq!(due(&lab.gate, AUTO).is_some(), previously_armed);

        // A queued verb-table rebuild must drain even though the zone is now unavailable.
        let rebuild_pending = |lab: &Lab| {
            !lab.rows()
                .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
                .is_empty()
        };
        if previously_armed {
            disarm(&mut lab);
            lab.install_without_tick(&laboratory::probe().0);
            assert!(rebuild_pending(&lab));
        }
        let report = lab.tick();
        assert!(!rebuild_pending(&lab));
        let unknown_zone = core_schedule::words::NEVER_FIRES;
        assert!(
            report.refused.iter().any(|r| r.word == unknown_zone),
            "{:?}",
            report.refused
        );
        assert!(due(&lab.gate, SIBLING).is_some());

        lab.set(ON, Value::Bool(false));
        lab.tick_ok();
        assert!(due(&lab.gate, AUTO).is_none());
        assert!(due(&lab.gate, SIBLING).is_some());
    }
}

#[test]
fn peer_promoted_to_home_without_civil_zone_arms_sibling_jobs() {
    let mut home = civil_clock_with_siblings(Arc::new(tokyo));
    home.set(ON, Value::Bool(true));
    home.tick_ok();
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
    assert!(!units.is_empty());
    let report = peer.receive(home.machine(), units, t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let armed = core_gate::open::VERB_HOME_JOBS_ARMED;
    assert!(
        report.receipts.iter().any(|r| r.verb == armed),
        "{:?}",
        report.receipts
    );
    assert!(due(&peer, HOME_SIBLING).is_some());
    assert!(due(&peer, AUTO).is_none());
}
