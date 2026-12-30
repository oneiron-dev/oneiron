#[path = "../laboratory/archives.rs"]
mod archives;
#[path = "../laboratory/mod.rs"]
mod laboratory;

use archives::*;
use core_decls::schedule::DAY_MS;
use core_decls::setting::Value;
use core_gate::Ports;
use core_gate::core_body::part_a::schedule::{ARM, ArmJob};
use core_gate::core_body::part_b::replica::EXPORT;
use core_replica::copies::rows::{ExportNotice, TABLE_EXPORT_NOTICE};
use core_replica::copies::{Fullness, MembersRowsCarried, Missing, VaultArchive, keep_compare};
use core_rows::readers::Readers;
use core_rows::scope::Moment;
use core_rows::store::View;
use laboratory::{Lab, OWNER, done};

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
