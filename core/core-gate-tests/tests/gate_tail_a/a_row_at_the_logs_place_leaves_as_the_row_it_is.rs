//! Lineage, erasure and concurrent writes at the log place must survive replication.

use crate::laboratory::Desk::{Here, There};
use crate::laboratory::*;
use core_base::register::Name;
use core_decls::grant::Reach;
use core_decls::setting::Value;
use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput,
};
use core_gate::receive::Pass;
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_machine::{
    MachineId, MachinePart, MachineRecord, MachineStanding, Residence, ResidenceLevel,
};
use core_memory::shapes::{KIND_CLAIM, KIND_DOCUMENT_EDIT, TABLE_LINEAGE, TABLE_MARK};
use core_memory::words::WORK_ERASE_SWEEP_ARRIVED as SWEEP;
use core_memory::{
    KIND_CONTACT, Mark, PresenceState, erase_case, erase_statement, index, lineage_key, lineage_of,
    mark_key_of, mark_of,
};
use core_replica::copies::KindOfCopy;
use core_replica::copies::rows::{
    ArchiveTaken, BroughtBack, KIND_ARCHIVE_TAKEN, KIND_BROUGHT_BACK, KIND_LEGAL_COPY,
    LegalCopyRecord, RetainedState, TABLE_ARCHIVE_TAKEN, TABLE_BROUGHT_BACK, TABLE_LEGAL_COPY,
};
use core_replica::holding::{
    Carriage, HolderAnswer, Holding, confirm_here, confirmations, record_holding,
};
use core_replica::versions_beside::{read_beside, read_seen};
use core_replica::{
    CarriedRow, KIND_ERASE_CONFIRMATION, Level, MergeRule, PeerWants, TABLE_DELETE_MARK,
    TABLE_ERASE_CONFIRMATION, TABLE_THIN_INDEX, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, Unit,
    decode as decode_unit, encode as encode_unit, rule_for, units_for_peer, who_else_holds,
};
use core_rows::memory::{EntityBody, TABLE_HOLDERS};
use core_rows::scope::{Moment, level};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
use core_secret::Keystore;
use core_store::Snapshot;
use core_store::Store;
use core_vault::log::{TABLE_ACT, log_place};
use std::collections::BTreeSet;

struct Copies {
    home: Lab,
    peer: Lab,
}

impl Copies {
    fn new() -> Self {
        let mut home = Lab::rooted();
        let peer = home.pair_in_folder();
        Self { home, peer }
    }

    fn put(&mut self, desk: Desk, verb: Name, args: &impl serde::Serialize) -> RowKey {
        let answer = match desk {
            Here => self.home.call_at(OWNER, verb, args, log_place()),
            There => self
                .home
                .call_on_peer_at(&mut self.peer.gate, OWNER, verb, args, log_place()),
        };
        done_as(answer)
    }

    fn record(
        &mut self,
        desk: Desk,
        origin: &str,
        text: &str,
        level: u8,
        source: Option<&RowKey>,
    ) -> RowKey {
        self.put(
            desk,
            PUT_RECORD,
            &PutRecordInput {
                level,
                written_from: source.cloned().into_iter().collect(),
                ..stated_record(text, origin)
            },
        )
    }

    fn contact(&mut self, desk: Desk, label: &str, source: Option<&RowKey>) -> RowKey {
        self.put(
            desk,
            PUT_ENTITY,
            &PutEntityInput {
                written_from: source.cloned().into_iter().collect(),
                ..entity_input(KIND_CONTACT, "shared-contact", label, level::PRIVATE)
            },
        )
    }

    fn exchange(&mut self) {
        self.home.exchange(&mut self.peer.gate);
    }

    fn before_erase(&mut self, source: &RowKey, words: &[&str]) {
        self.exchange();
        self.home.rest();
        self.peer.rest();
        assert!(self.peer.rows().get(source).is_some());
        self.peer.assert_on_disk(words, true);
    }

    fn finish_sweep(&mut self, keys: &[&RowKey], words: &[&str]) {
        assert!(!self.peer.gate.store.markers(&SWEEP).is_empty());
        self.peer.rest();
        self.exchange();
        self.peer.rest();
        self.home.rest();
        assert!(self.peer.gate.store.markers(&SWEEP).is_empty());
        self.assert_absent(keys, words);
    }

    fn assert_absent(&mut self, keys: &[&RowKey], words: &[&str]) {
        let rows = self.peer.rows();
        for &key in keys {
            assert!(rows.get(key).is_none(), "{key:?}");
            let index = RowKey::new(index::TABLE_ROW, index::encode_row_key(key));
            assert!(rows.get(&index).is_none(), "{key:?}");
            assert!(
                matches!(mark_of(&rows, key), Some(Mark::Erased { .. })),
                "{key:?}"
            );
        }
        assert_wiped(&mut self.home, words);
        assert_wiped(&mut self.peer, words);
    }
}

fn assert_wiped(machine: &mut Lab, words: &[&str]) {
    machine.assert_on_disk(words, false);
    let rows = machine.rows();
    for word in words {
        let needle = word.as_bytes();
        assert!(
            !rows
                .raw_rows()
                .any(|(_, r)| r.body.windows(needle.len()).any(|w| w == needle)),
            "live row still contains {word}"
        );
    }
}

fn legacy(key: RowKey, row: core_rows::store::Row) -> Unit {
    Unit::Row(CarriedRow::new(key, row, MergeRule::LaterStamp, vec![]))
}

// A previous sender omitted the lineage on log-place records and contacts.
fn old_peer() -> (Copies, RowKey, [RowKey; 2]) {
    let mut pair = Copies::new();
    let src = pair.record(Here, "src", "restricted", level::RESTRICTED, None);
    let rows = [
        pair.record(Here, "rec", "derived", level::PRIVATE, Some(&src)),
        pair.contact(Here, "derived contact", Some(&src)),
    ];
    let only = pair.record(There, "peer-only", "untouched", level::PRIVATE, None);
    let Copies { mut home, mut peer } = pair;
    let t = home.next();
    let units = home
        .gate
        .units_for(peer.machine(), t)
        .into_iter()
        .map(|bytes| match decode_unit(&bytes).unwrap() {
            Unit::Row(c) if rows.contains(&c.key) => encode_unit(&legacy(c.key, c.row)),
            _ => bytes,
        })
        .collect();
    let report = peer.gate.receive(home.machine(), units, home.next());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let pair = Copies {
        home: home.reopen(),
        peer: peer.reopen(),
    };
    for key in &rows {
        assert!(lineage_of(&pair.home.rows(), key).is_some());
        let original = pair.home.rows().get(key).unwrap();
        assert_eq!(pair.peer.rows().get(key), Some(original));
        assert!(lineage_of(&pair.peer.rows(), key).is_none());
    }
    assert!(pair.peer.rows().get(&only).is_some());
    (pair, src, rows)
}

fn first_pass(sender: &mut Lab, receiver: &Lab) -> Vec<Vec<u8>> {
    let t = sender.next();
    let handing = sender.gate.units_owed(receiver.machine(), t, None, None);
    assert!(
        matches!(handing.pass, Pass::Full { .. }),
        "{:?}",
        handing.pass
    );
    handing.units
}

fn assert_preserved(before: Snapshot, after: &Snapshot) {
    use core_gate::kinds::{TABLE_LOCAL, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL};
    for (key, row) in before.raw_rows() {
        if key.table.is_under(&Name::new("memory.index"))
            || key.table == TABLE_RECEIPT_OF_ARRIVAL
            || key.table == TABLE_RECEIPT_LINE_HERE
            || (key.table == TABLE_LOCAL && key.key.starts_with(b"index.text_witness:"))
        {
            continue;
        }
        assert_eq!(after.get(&key), Some(row), "{key:?}");
    }
}

fn derived_from(view: &Snapshot, key: &RowKey, src: &RowKey) {
    let lineage = lineage_of(view, key).unwrap();
    assert!(lineage.sources.contains_key(src), "{key:?}");
}

#[test]
fn a_row_at_the_logs_place_without_its_lineage_gets_it_at_the_first_exchange() {
    let (Copies { mut home, mut peer }, src, rows) = old_peer();
    let before = peer.rows();
    let all = first_pass(&mut home, &peer);
    let report = peer.gate.receive(home.machine(), all, home.next());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let after = peer.rows();
    let reached = erase_statement(&after, &src);
    for key in rows {
        derived_from(&after, &key, &src);
        assert!(reached.keys().contains(&key));
    }
    assert_preserved(before, &after);
}

#[test]
fn a_unit_without_a_lineage_arriving_removes_nothing_a_machine_holds() {
    let (Copies { mut home, mut peer }, src, rows) = old_peer();
    let before = home.rows();
    let all = first_pass(&mut peer, &home);
    let offered: Vec<_> = all
        .iter()
        .filter(|raw| match decode_unit(raw).unwrap() {
            Unit::Row(c) if rows.contains(&c.key) => {
                assert!(c.with.iter().all(|(key, _)| key.table != TABLE_LINEAGE));
                true
            }
            _ => false,
        })
        .cloned()
        .collect();
    assert_eq!(offered.len(), 2);
    let t = home.next();
    let report = home.gate.receive(peer.machine(), offered, t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!((report.taken, report.known), (0, 2));
    assert!(report.receipts.is_empty());
    assert_eq!(home.rows().seq(), before.seq());

    let t = home.next();
    let report = home.gate.receive(peer.machine(), all, t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let after = home.rows();
    for key in rows {
        derived_from(&after, &key, &src);
        assert_eq!(
            after.get(&lineage_key(&key)),
            before.get(&lineage_key(&key))
        );
    }
    assert_preserved(before, &after);
}

fn erase_copies() -> Copies {
    let mut home = Lab::rooted();
    home.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let peer = home.pair_in_folder();
    Copies { home, peer }
}

fn erase_mark(pair: &mut Copies, key: &RowKey) -> Vec<u8> {
    let t = pair.home.next();
    let units = pair.home.gate.units_for(pair.peer.machine(), t);
    let mut marks = units
        .into_iter()
        .filter(|raw| match decode_unit(raw).unwrap() {
            Unit::Row(c) => {
                assert_ne!(c.key, *key, "erased row cannot leave");
                assert_ne!(c.key, mark_key_of(key), "a mark is not a plain row");
                false
            }
            Unit::EraseMark(m) => m.marked().as_ref() == Some(key),
            _ => false,
        });
    let mark = marks.next().expect("outgoing erase mark");
    assert!(marks.next().is_none());
    mark
}

#[test]
fn an_erase_on_one_machine_reaches_the_others_copy_of_a_row_at_the_logs_place() {
    let words = ["zylphorn", "kestrelvik", "bramquell"];
    let mut pair = erase_copies();
    let key = pair.record(Here, "direct", &words.join(" "), level::PRIVATE, None);
    pair.before_erase(&key, &words);
    let late = encode_unit(&legacy(key.clone(), pair.peer.rows().get(&key).unwrap()));
    confirm_erase_at_log(&mut pair.home, &key);
    erase_mark(&mut pair, &key);
    pair.home.rest();
    erase_mark(&mut pair, &key);
    pair.exchange();
    let peer = pair.peer.machine();
    assert!(
        pair.peer
            .rows()
            .owes_for(&SWEEP, &core_memory::erase_marker_key(&key))
    );
    assert!(!confirmations(&pair.peer.rows(), &key).contains(&peer));
    pair.peer.rest();
    assert!(pair.peer.gate.store.markers(&SWEEP).is_empty());
    assert!(confirmations(&pair.peer.rows(), &key).contains(&peer));
    assert_wiped(&mut pair.peer, &words);
    pair.exchange();
    pair.home.rest();
    pair.assert_absent(&[&key], &words);

    let t = pair.peer.next();
    let report = pair.peer.gate.receive(pair.home.machine(), vec![late], t);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == core_memory::words::ROW_ERASED),
        "{:?}",
        report.refused
    );
    assert!(pair.peer.rows().get(&key).is_none());
    let home = pair.home.rows();
    assert_eq!(
        erase_case(&home, &key).unwrap().0,
        PresenceState::ErasedCompleteInVault
    );
    assert!(!home.owes(&core_memory::words::WORK_ERASE_CARRY));
}

#[test]
fn an_erase_of_a_source_reaches_the_others_copy_of_a_row_at_the_logs_place_written_from_it() {
    let words = ["vornthal", "quendril", "melvorak"];
    let mut pair = erase_copies();
    let src = pair.record(Here, "src", words[0], level::PRIVATE, None);
    pair.exchange();
    let a = pair.record(Here, "a", words[1], level::PRIVATE, Some(&src));
    let b = pair.record(There, "b", words[2], level::PRIVATE, Some(&src));
    pair.before_erase(&src, &words);
    derived_from(&pair.peer.rows(), &a, &src);
    derived_from(&pair.home.rows(), &b, &src);
    confirm_erase_at_log(&mut pair.home, &src);
    pair.home.rest();
    let rows = [&src, &a, &b];
    for key in rows {
        assert!(pair.home.rows().get(key).is_none());
    }
    let mark = erase_mark(&mut pair, &src);
    let t = pair.peer.next();
    let report = pair.peer.gate.receive(pair.home.machine(), vec![mark], t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    pair.finish_sweep(&rows, &words);
}

#[test]
fn an_erase_reaches_the_copy_of_a_narrow_carriage_machine_at_the_logs_place() {
    let mut home = Lab::rooted();
    home.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let other = world("narrow-only");
    let peer = home.pair_in_folder_with_reach(Reach::At(other), ResidenceLevel::FollowWorlds);
    let machine = peer.machine();
    let carriage = Carriage::of(&home.gate.folded.grant, machine);
    assert!(!carriage.is_nothing());
    assert!(!carriage.admits(&log_place()));
    assert!(carriage.admits(&other));
    let holding = Holding {
        machine,
        level: Residence(3),
        carriage,
        compared_at: Some(Moment(50)),
    };
    home.plant(record_holding(&home.rows(), &holding));
    let who = who_else_holds(
        &home.rows(),
        home.machine(),
        &home.gate.folded.machine,
        &log_place(),
        &BTreeSet::from([machine]),
        0,
    );
    assert_ne!(who.machines.get(&machine), Some(&HolderAnswer::DoesNotHold));

    let mut pair = Copies { home, peer };
    let words = ["frelmwick", "thornvale"];
    let src = pair.record(Here, "src", words[0], level::PRIVATE, None);
    let derived = pair.record(Here, "derived", words[1], level::PRIVATE, Some(&src));
    pair.before_erase(&src, &words);
    assert!(pair.peer.rows().get(&derived).is_some());
    derived_from(&pair.peer.rows(), &derived, &src);
    confirm_erase_at_log(&mut pair.home, &src);
    pair.home.rest();
    pair.exchange();
    pair.finish_sweep(&[&src, &derived], &words);
    let (stage, _) = erase_case(&pair.home.rows(), &src).unwrap();
    assert!(matches!(
        stage,
        PresenceState::ErasedCompleteOnMachine | PresenceState::ErasedCompleteInVault
    ));
}

#[test]
fn two_machines_writing_one_key_of_a_both_stand_kind_at_the_logs_place_keep_both_versions() {
    let mut pair = Copies::new();
    let key = pair.contact(Here, "from-A", None);
    assert_eq!(pair.contact(There, "from-B", None), key);
    pair.exchange();
    for view in [pair.home.rows(), pair.peer.rows()] {
        let live = view.get(&key).unwrap();
        let beside = read_beside(&view, &key);
        assert_eq!(beside.len(), 1);
        assert!(read_seen(&view, &key).is_some());
        let labels = [&live, &beside[0].2].map(|row| row.read::<EntityBody>().unwrap().label);
        assert_eq!(
            BTreeSet::from(labels),
            BTreeSet::from(["from-A".to_string(), "from-B".to_string()])
        );
    }
}

const IDENTITY: [Name; 4] = [
    KIND_ERASE_CONFIRMATION,
    KIND_ARCHIVE_TAKEN,
    KIND_BROUGHT_BACK,
    KIND_LEGAL_COPY,
];

#[test]
fn every_core_kind_at_the_logs_place_but_the_four_leaves_as_the_same_unit_as_before() {
    let lab = Lab::rooted();
    let core = &lab.gate.tables.kinds;
    let content = [KIND_CLAIM, KIND_CONTACT, KIND_DOCUMENT_EDIT];
    let separate = [
        TABLE_ACT,
        core_pack::TABLE_CATALOGUE,
        TABLE_LINEAGE,
        TABLE_HOLDERS,
        TABLE_VERSIONS_SEEN,
        TABLE_VERSION_BESIDE,
        TABLE_MARK,
        TABLE_DELETE_MARK,
        TABLE_THIN_INDEX,
    ];
    let mut planted = Vec::new();
    for entry in core.iter() {
        let decl = &entry.what;
        if !decl.travels()
            || separate.contains(&decl.table)
            || IDENTITY.contains(&decl.name)
            || content.contains(&decl.name)
        {
            continue;
        }
        assert_eq!(
            rule_for(Some(decl), &decl.table, MergeRule::LaterStamp),
            MergeRule::LaterStamp,
            "{}",
            decl.name
        );
        let key = RowKey::new(decl.table.clone(), decl.name.as_str().as_bytes().to_vec());
        planted.push((decl.name.clone(), key));
    }
    for expected_name in [
        "vault.end",
        "replica.holding",
        "replica.follows",
        "replica.retained_row",
        "replica.home_handover",
        "grant.pass",
        "grant.guest",
        "grant.last_use",
        "checkin.answer_given",
        "checkin.mode_row",
        "checkin.erase_entry",
        "secret.capsule_registration",
        "setting.default",
        "setting.accepted",
        "setting.proposed",
        "setting.change",
        "pack.version_hash",
        "pack.auto_landed",
        "people.person",
        "people.invitation",
        "project.project",
        "project.revision",
        "project.card",
        "project.root",
        "gate.receipt",
        "gate.receipt_signature",
        "gate.receipt_place_opening",
        "gate.receipt_line",
        "gate.budget",
        "gate.relay.source",
        "gate.intent",
        "gate.heard",
        "gate.carry_session",
        "gate.run_cut",
        "gate.run_layout",
        "gate.run_fork",
        "gate.model_number",
        "gate.model_long",
        "gate.model_short",
    ] {
        assert!(
            planted
                .iter()
                .any(|(name, _)| name.as_str() == expected_name),
            "missing {expected_name}"
        );
    }
    let unknown = Name::new("unreadable.unknown_kind");
    planted.push((unknown.clone(), RowKey::new(unknown, b"unknown".to_vec())));

    // Opaque payloads isolate the carriage rule from each core kind's body format.
    let (store, mut handle) = Store::open_in_memory();
    handle.set_kinds(core).unwrap();
    let stamp = Stamp {
        who: id("owner"),
        when: Moment(10),
        basis: id("act"),
        machine: id("home"),
    };
    let mut batch = Batch::new().put(core_rows::store::storage_id_draft(
        id("storage-a"),
        world("w1"),
    ));
    for (name, key) in &planted {
        batch = batch.put(Draft::of(
            key.clone(),
            name.clone(),
            log_place(),
            &name.as_str(),
        ));
    }
    handle.apply(Change::from_batch(batch, &stamp)).unwrap();
    let view = store.snapshot();

    let peers = [
        ("full", Level::FullCopy, Carriage::whole_vault()),
        ("narrow", Level::FullCopy, Carriage::at(&[world("w1")])),
        ("shallow", Level::Shallow, Carriage::whole_vault()),
    ];
    let mut machines = MachinePart::default();
    let mut keys = Keystore::in_memory();
    let levels = peers.iter().map(|(name, level, _)| (*name, *level));
    for (name, level) in levels.chain([("home", Level::FullCopy)]) {
        let key = keys.generate();
        machines.admit(MachineRecord {
            id: MachineId(id(name)),
            key: keys.public(&key).unwrap(),
            class: core_machine::MachineClass::Yours,
            residence: level.residence(),
            standing: MachineStanding::In,
        });
    }
    for (peer, level, carriage) in peers {
        let wants = PeerWants {
            machine: MachineId(id(peer)),
            level,
            carriage,
            follows: BTreeSet::new(),
            places: BTreeSet::new(),
            since: None,
            predicted: BTreeSet::new(),
        };
        let units = units_for_peer(&view, &machines, &wants, Some(&core_pack::TABLE_CATALOGUE));
        for (kind, key) in &planted {
            let actual = units
                .iter()
                .find(|unit| matches!(unit, Unit::Row(c) if c.key == *key));
            let expected = legacy(key.clone(), view.get(key).unwrap());
            assert_eq!(actual, Some(&expected), "{peer} {kind}");
        }
    }
}

#[test]
fn the_four_replica_records_at_the_logs_place_leave_by_identity_and_a_repeat_changes_nothing() {
    let mut home = Lab::rooted();
    let mut peer = home.joined_peer();
    let asked = RowKey::new(core_rows::memory::TABLE_RECORD, b"asked".to_vec());
    let batch = confirm_here(&home.rows(), &asked, home.machine(), Moment(100));

    let manifest = id("manifest");
    let archived = ArchiveTaken {
        manifest,
        at: Moment(101),
        by: home.owner.0,
        files: 1,
        rows: 2,
        missing: 0,
    };
    let restored = BroughtBack {
        id: id("back"),
        from: KindOfCopy::VaultArchive,
        own: true,
        source_storage: id("source"),
        content: id("content"),
        at: Moment(102),
        by: home.owner.0,
        came_back: 2,
        retained: 0,
        retained_state: RetainedState::Nothing,
    };
    let legal = LegalCopyRecord {
        order: id("order"),
        made: Moment(103),
        rows: 3,
        content: id("legal-content"),
    };
    let archive = RowKey::by_id(TABLE_ARCHIVE_TAKEN, manifest);
    let back = RowKey::by_id(TABLE_BROUGHT_BACK, restored.id);
    let copy = RowKey::by_id(TABLE_LEGAL_COPY, legal.order);
    home.plant(
        batch
            .put(
                Draft::in_form(archive.clone(), KIND_ARCHIVE_TAKEN, log_place(), &archived)
                    .unwrap(),
            )
            .put(Draft::in_form(back.clone(), KIND_BROUGHT_BACK, log_place(), &restored).unwrap())
            .put(Draft::in_form(copy.clone(), KIND_LEGAL_COPY, log_place(), &legal).unwrap()),
    );
    assert!(confirmations(&home.rows(), &asked).contains(&home.machine()));
    let rows = home.rows();
    let confirmations = rows.scan(&TABLE_ERASE_CONFIRMATION, b"");
    let [(confirmation, _)] = confirmations.as_slice() else {
        panic!("one erase confirmation")
    };
    let keys = [
        RowKey::new(TABLE_ERASE_CONFIRMATION, confirmation.clone()),
        archive,
        back,
        copy,
    ];
    let t = home.next();
    let mut selected = Vec::new();
    for raw in home.gate.units_for(MachineId(peer.machine()), t) {
        let Unit::Row(row) = decode_unit(&raw).unwrap() else {
            continue;
        };
        if !keys.contains(&row.key) {
            continue;
        }
        let decl = home.gate.tables.kinds.get(&row.row.kind);
        assert!(IDENTITY.contains(&row.row.kind));
        assert_eq!(
            rule_for(decl, &row.key.table, MergeRule::LaterStamp),
            MergeRule::ByIdentity
        );
        assert_eq!(row.merge, MergeRule::ByIdentity);
        assert!(row.with.is_empty());
        assert!(row.digest_holds());
        assert_eq!(row.row, rows.get(&row.key).unwrap());
        selected.push(raw);
    }
    assert_eq!(selected.len(), 4);
    let first = peer.receive(home.machine(), selected.clone(), home.next());
    assert!(first.refused.is_empty(), "{:?}", first.refused);
    assert_eq!(first.taken, 4);
    let before = peer.store.snapshot();
    let again = peer.receive(home.machine(), selected, home.next());
    assert!(again.refused.is_empty(), "{:?}", again.refused);
    assert_eq!((again.taken, again.known), (0, 4));
    assert!(again.receipts.is_empty());
    let after = peer.store.snapshot();
    assert_eq!(after.seq(), before.seq());
    for key in keys {
        assert_eq!(after.get(&key), Some(before.get(&key).unwrap()));
    }
}
