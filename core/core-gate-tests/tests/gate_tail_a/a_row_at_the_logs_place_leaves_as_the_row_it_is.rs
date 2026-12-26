//! Proofs through the Gate for row `a-row-at-the-logs-place-leaves-as-the-row-it-is`.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_decls::grant::Reach;
use core_decls::setting::Value;
use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{
    ERASE, PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput,
};
use core_gate::receive::Pass;
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_gate::tick::TickBudget;
use core_machine::{
    MachineId, MachinePart, MachineRecord, MachineStanding, Residence, ResidenceLevel,
};
use core_memory::shapes::{KIND_CLAIM, KIND_DOCUMENT_EDIT, KIND_RECORD, TABLE_LINEAGE, TABLE_MARK};
use core_memory::{
    KIND_CONTACT, Mark, PresenceState, erase_case, erase_statement, index, lineage_key, lineage_of,
    mark_key_of, mark_of,
};
use core_replica::copies::KindOfCopy;
use core_replica::copies::rows::{
    ArchiveTaken, BroughtBack, KIND_ARCHIVE_TAKEN, KIND_BROUGHT_BACK, KIND_LEGAL_COPY,
    LegalCopyRecord, RetainedState, TABLE_ARCHIVE_TAKEN, TABLE_BROUGHT_BACK, TABLE_LEGAL_COPY,
};
use core_replica::holding::{Carriage, EraseConfirmation, HolderAnswer, Holding, record_holding};
use core_replica::versions_beside::{read_beside, read_seen};
use core_replica::{
    CarriedRow, KIND_ERASE_CONFIRMATION, Level, MergeRule, PeerWants, TABLE_DELETE_MARK,
    TABLE_ERASE_CONFIRMATION, TABLE_THIN_INDEX, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, Unit,
    decode as decode_unit, encode as encode_unit, rule_for, units_for_peer, who_else_holds,
};
use core_rows::memory::{EntityBody, Source, TABLE_HOLDERS};
use core_rows::scope::{Moment, level};
use core_rows::store::{Batch, Change, Draft, Row, RowKey, Stamp, View};
use core_secret::Keystore;
use core_store::Store;
use core_vault::log::{TABLE_ACT, log_place};
use laboratory::*;
use std::collections::{BTreeMap, BTreeSet};

fn put_record_at_log(
    a: &mut Lab,
    peer: Option<&mut core_gate::Gate>,
    origin: &[u8],
    text: &str,
    row_level: u8,
    written_from: Vec<RowKey>,
) -> RowKey {
    let input = PutRecordInput {
        kind: KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: row_level,
        written_from,
        origin: origin.to_vec(),
        occurred: None,
    };
    let ans = match peer {
        Some(g) => a.call_on_peer_at(g, OWNER, PUT_RECORD, &input, log_place()),
        None => a.call_at(OWNER, PUT_RECORD, &input, log_place()),
    };
    decode(&done(ans).0)
}

fn put_contact_at_log(
    a: &mut Lab,
    peer: Option<&mut core_gate::Gate>,
    origin: &[u8],
    label: &str,
    written_from: Vec<RowKey>,
) -> RowKey {
    let input = PutEntityInput {
        kind: KIND_CONTACT,
        origin: origin.to_vec(),
        label: label.into(),
        fields: BTreeMap::new(),
        level: level::PRIVATE,
        written_from,
    };
    let ans = match peer {
        Some(g) => a.call_on_peer_at(g, OWNER, PUT_ENTITY, &input, log_place()),
        None => a.call_at(OWNER, PUT_ENTITY, &input, log_place()),
    };
    decode(&done(ans).0)
}

/// Begins and confirms `memory.erase` for `key` at `log_place()` on `a`.
/// Runs one tick step so `erase_begin` lands (without assuming a network path port to peers).
fn confirm_erase_at_log(a: &mut Lab, key: &RowKey) {
    let ans = a.call_at(OWNER, ERASE, key, log_place());
    if let CallAnswer::Held { held, receipt } = ans {
        done(a.answer(OWNER, held, core_checkin::Reply::ApproveOnce));
        let t = a.next();
        let report = a.gate.tick(t, TickBudget { max_steps: 1 });
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == core_gate::ReceiptEnd::Applied),
            "erase must apply after Owner confirmation: {:?}",
            report.receipts
        );
    } else {
        done(ans);
    }
}

/// Seeds A and B on disk in the exact state left by the old program:
/// A holds a restricted source, a derived `memory.record` (`LaterStamp`) with lineage, and a
/// derived `memory.contact` (`BothStand`) with lineage, all at `log_place()`.
/// B holds the exact same rows WITHOUT their lineages (delivered as the old `behind.rs` early
/// return emitted them: `MergeRule::LaterStamp` with empty `with`), plus an unrelated local row.
fn seed_old_program_state() -> (Lab, Lab, RowKey, RowKey, RowKey, RowKey) {
    let mut a = Lab::rooted();
    let mut b = a.pair_in_folder();

    let src = put_record_at_log(
        &mut a,
        None,
        b"repair/src",
        "restricted source at log",
        level::RESTRICTED,
        Vec::new(),
    );
    let rec = put_record_at_log(
        &mut a,
        None,
        b"repair/rec",
        "derived record at log",
        level::PRIVATE,
        vec![src.clone()],
    );
    let ent = put_contact_at_log(
        &mut a,
        None,
        b"repair/ent",
        "derived contact at log",
        vec![src.clone()],
    );

    // An unrelated row on B that must remain untouched across the repair exchange.
    let b_only = put_record_at_log(
        &mut a,
        Some(&mut b.gate),
        b"repair/b-only",
        "stays untouched on B",
        level::PRIVATE,
        Vec::new(),
    );

    // Deliver A's rows to B as the old program emitted them: empty `with` and `LaterStamp` for
    // the derived rows at `log_place()`.
    let t = a.next();
    let old_units: Vec<Vec<u8>> = a
        .gate
        .units_for(b.machine(), t)
        .into_iter()
        .map(|bytes| {
            let unit = decode_unit(&bytes).expect("valid unit");
            match unit {
                Unit::Row(c) if c.key == rec || c.key == ent => encode_unit(&Unit::Row(
                    CarriedRow::new(c.key, c.row, MergeRule::LaterStamp, Vec::new()),
                )),
                other => encode_unit(&other),
            }
        })
        .collect();
    let t2 = a.next();
    let recv = b.gate.receive(a.machine(), old_units, t2);
    assert!(recv.refused.is_empty(), "{:?}", recv.refused);

    // Preconditions: A holds both rows and their lineages; B holds the rows with NO lineages.
    assert!(lineage_of(&a.rows(), &rec).is_some());
    assert!(lineage_of(&a.rows(), &ent).is_some());
    assert_eq!(b.rows().get(&rec), a.rows().get(&rec));
    assert_eq!(b.rows().get(&ent), a.rows().get(&ent));
    assert!(lineage_of(&b.rows(), &rec).is_none());
    assert!(lineage_of(&b.rows(), &ent).is_none());
    assert!(b.rows().get(&b_only).is_some());

    (a, b, src, rec, ent, b_only)
}

fn is_arrival_or_index_key(key: &RowKey) -> bool {
    key.table.is_under(&Name::new("memory.index"))
        || key.table == core_gate::kinds::TABLE_RECEIPT_OF_ARRIVAL
        || key.table == core_gate::kinds::TABLE_RECEIPT_LINE_HERE
        || (key.table == core_gate::kinds::TABLE_LOCAL
            && key.key.starts_with(b"index.text_witness:"))
}

fn live_rows_hold_word(view: &core_store::Snapshot, word: &str) -> bool {
    let needle = word.as_bytes();
    view.raw_rows()
        .any(|(_, r)| r.body.windows(needle.len()).any(|w| w == needle))
}

#[test]
fn a_row_at_the_logs_place_without_its_lineage_gets_it_at_the_first_exchange() {
    let (a, b, src, rec, ent, b_only) = seed_old_program_state();

    // Open both Gates anew from disk so the first exchange starts fresh (base = None).
    let mut a = a.reopen();
    let mut b = b.reopen();

    let b_before: BTreeMap<RowKey, Row> = b.rows().raw_rows().collect();
    let rec_before = b_before.get(&rec).cloned().expect("rec on B");
    let ent_before = b_before.get(&ent).cloned().expect("ent on B");
    let b_only_before = b_before.get(&b_only).cloned().expect("b_only on B");

    // First exchange after fresh open: `units_owed` with `base = None` runs a whole pass.
    let t1 = a.next();
    let handing = a.gate.units_owed(b.machine(), t1, None, None);
    assert!(
        matches!(handing.pass, Pass::Full { .. }),
        "first exchange of a fresh open must be a whole pass: {:?}",
        handing.pass
    );
    let t2 = a.next();
    let report = b.gate.receive(a.machine(), handing.units, t2);
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    // After the first exchange, B holds both lineages and erase reaches both derived rows.
    let b_after_view = b.rows();
    let rec_lin = lineage_of(&b_after_view, &rec)
        .expect("after the first exchange B holds the lineage of memory.record at log_place()");
    assert!(rec_lin.sources.contains_key(&src));
    let ent_lin = lineage_of(&b_after_view, &ent)
        .expect("after the first exchange B holds the lineage of memory.contact at log_place()");
    assert!(ent_lin.sources.contains_key(&src));
    let reached = erase_statement(&b_after_view, &src);
    assert!(reached.keys().contains(&rec));
    assert!(reached.keys().contains(&ent));

    // The rows themselves and everything else previously held on B are unchanged.
    assert_eq!(b_after_view.get(&rec).as_ref(), Some(&rec_before));
    assert_eq!(b_after_view.get(&ent).as_ref(), Some(&ent_before));
    assert_eq!(b_after_view.get(&b_only).as_ref(), Some(&b_only_before));
    for (k, before_row) in &b_before {
        if is_arrival_or_index_key(k) {
            continue;
        }
        assert_eq!(
            b_after_view.get(k).as_ref(),
            Some(before_row),
            "existing row {k:?} on B must remain unchanged by lineage repair"
        );
    }
}

#[test]
fn a_unit_without_a_lineage_arriving_removes_nothing_a_machine_holds() {
    let (a, b, src, rec, ent, _b_only) = seed_old_program_state();

    // Open both Gates anew from disk.
    let mut a = a.reopen();
    let mut b = b.reopen();

    let a_seq_before = a.rows().seq();
    let a_before: BTreeMap<RowKey, Row> = a.rows().raw_rows().collect();
    let rec_lin_before = a_before
        .get(&lineage_key(&rec))
        .cloned()
        .expect("A holds rec lineage");
    let ent_lin_before = a_before
        .get(&lineage_key(&ent))
        .cloned()
        .expect("A holds ent lineage");

    // B's first-exchange pass carries `rec` and `ent` with NO lineage in `with`.
    let t1 = b.next();
    let handing = b.gate.units_owed(a.machine(), t1, None, None);
    assert!(
        matches!(handing.pass, Pass::Full { .. }),
        "first exchange of a fresh open must be a whole pass"
    );
    let mut lineage_less_units = Vec::new();
    for raw in &handing.units {
        if let Ok(Unit::Row(c)) = decode_unit(raw)
            && (c.key == rec || c.key == ent)
        {
            assert!(
                !c.with.iter().any(|(k, _)| k.table == TABLE_LINEAGE),
                "B holds no lineage for {:?}",
                c.key
            );
            lineage_less_units.push(raw.clone());
        }
    }
    assert_eq!(
        lineage_less_units.len(),
        2,
        "B must offer both rec and ent without lineages"
    );

    // 1. Delivering B's lineage-less units for `rec` and `ent` to A writes nothing at all.
    let t2 = a.next();
    let r_pair = a.gate.receive(b.machine(), lineage_less_units, t2);
    assert!(r_pair.refused.is_empty(), "{:?}", r_pair.refused);
    assert_eq!(
        r_pair.taken, 0,
        "lineage-less arrival must change nothing on A"
    );
    assert_eq!(r_pair.known, 2);
    assert!(r_pair.receipts.is_empty());
    assert_eq!(a.rows().seq(), a_seq_before);

    // 2. Delivering B's entire pass to A removes and changes nothing A previously held.
    let t3 = a.next();
    let r_all = a.gate.receive(b.machine(), handing.units, t3);
    assert!(r_all.refused.is_empty(), "{:?}", r_all.refused);
    let a_after = a.rows();
    assert_eq!(
        a_after.get(&lineage_key(&rec)).as_ref(),
        Some(&rec_lin_before)
    );
    assert_eq!(
        a_after.get(&lineage_key(&ent)).as_ref(),
        Some(&ent_lin_before)
    );
    assert!(
        lineage_of(&a_after, &rec).is_some_and(|l| l.sources.contains_key(&src)),
        "A keeps rec lineage"
    );
    assert!(
        lineage_of(&a_after, &ent).is_some_and(|l| l.sources.contains_key(&src)),
        "A keeps ent lineage"
    );
    for (k, before_row) in &a_before {
        if is_arrival_or_index_key(k) {
            continue;
        }
        assert_eq!(
            a_after.get(k).as_ref(),
            Some(before_row),
            "existing row {k:?} on A must not be removed or changed"
        );
    }
}

#[test]
fn an_erase_on_one_machine_reaches_the_others_copy_of_a_row_at_the_logs_place() {
    const WORDS: [&str; 3] = ["zylphorn", "kestrelvik", "bramquell"];
    let mut a = Lab::rooted();
    a.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let mut b = a.pair_in_folder();

    let row = put_record_at_log(
        &mut a,
        None,
        b"erase/direct",
        &WORDS.join(" "),
        level::PRIVATE,
        Vec::new(),
    );
    a.exchange(&mut b.gate);
    a.rest();
    b.rest();

    assert!(b.rows().get(&row).is_some(), "B holds the row before erase");
    let before_b = b.unpacked();
    for word in WORDS {
        assert!(
            before_b.holds(word.as_bytes()),
            "{word} must be present on B's disk before erase"
        );
    }
    let old_copy_unit = encode_unit(&Unit::Row(CarriedRow::new(
        row.clone(),
        b.rows().get(&row).unwrap(),
        MergeRule::LaterStamp,
        Vec::new(),
    )));

    // Begin erase on A (after Owner confirmation).
    confirm_erase_at_log(&mut a, &row);

    // Before purge completes, RP-4 forbids sending the row itself, and its mark must leave as
    // `Unit::EraseMark` (not as a plain `Unit::Row`).
    let t_mid = a.next();
    let mid_units: Vec<Unit> = a
        .gate
        .units_for(b.machine(), t_mid)
        .into_iter()
        .map(|bytes| decode_unit(&bytes).expect("unit"))
        .collect();
    assert!(
        !mid_units
            .iter()
            .any(|u| matches!(u, Unit::Row(c) if c.key == row)),
        "row kept out by an erase mark at log_place() must never leave A"
    );
    assert!(
        mid_units
            .iter()
            .any(|u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&row))),
        "erase mark at log_place() must leave A as Unit::EraseMark"
    );

    // Finish purge and sweep on A; verify the outgoing mark unit stays `Unit::EraseMark`.
    a.rest();
    let t_post = a.next();
    let post_units: Vec<Unit> = a
        .gate
        .units_for(b.machine(), t_post)
        .into_iter()
        .map(|bytes| decode_unit(&bytes).expect("unit"))
        .collect();
    assert!(
        post_units
            .iter()
            .any(|u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&row))),
        "after purge, erase mark at log_place() leaves A as Unit::EraseMark"
    );
    assert!(
        !post_units
            .iter()
            .any(|u| matches!(u, Unit::Row(c) if c.key == mark_key_of(&row))),
        "erase mark at log_place() must not leave as a plain Unit::Row"
    );

    // Exchange A -> B, sweep B, return confirmation to A, and finish on A.
    a.exchange(&mut b.gate);
    b.rest();
    a.exchange(&mut b.gate);
    a.rest();

    // On B: row, index entries, and every live byte are destroyed; erase mark and sweep marker stand;
    // late copy is refused with ROW_ERASED. On A: every byte is gone from disk.
    assert!(b.rows().get(&row).is_none(), "the bytes are destroyed on B");
    assert!(
        b.rows()
            .get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(&row)))
            .is_none(),
        "ME-8: index entries gone on B"
    );
    assert!(
        matches!(mark_of(&b.rows(), &row), Some(Mark::Erased { .. })),
        "RP-3: erase mark kept on B"
    );
    assert!(
        !b.gate
            .store
            .markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED)
            .is_empty(),
        "B owes arrived-erase carrier sweep"
    );
    let b_snap = b.rows();
    let after_a = a.unpacked();
    assert_eq!((after_a.unopened, &after_a.unlisted), (0, &Vec::new()));
    for word in WORDS {
        assert!(
            !live_rows_hold_word(&b_snap, word),
            "{word} must be in no live row on B"
        );
        assert!(
            !after_a.holds(word.as_bytes()),
            "{word} must be gone from every file on A"
        );
    }
    let t_late = b.next();
    let late = b.gate.receive(a.machine(), vec![old_copy_unit], t_late);
    assert!(
        late.refused
            .iter()
            .any(|r| r.word == core_memory::words::ROW_ERASED),
        "late arrival must be refused with ROW_ERASED: {:?}",
        late.refused
    );
    assert!(b.rows().get(&row).is_none());

    let (stage, _) = erase_case(&a.rows(), &row).expect("erase case on A");
    assert!(matches!(
        stage,
        PresenceState::ErasedCompleteOnMachine | PresenceState::ErasedCompleteInVault
    ));
}

#[test]
fn an_erase_of_a_source_reaches_the_others_copy_of_a_row_at_the_logs_place_written_from_it() {
    const SRC_WORD: &str = "vornthal";
    const DA_WORD: &str = "quendril";
    const DB_WORD: &str = "melvorak";

    let mut a = Lab::rooted();
    a.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let mut b = a.pair_in_folder();

    let src = put_record_at_log(
        &mut a,
        None,
        b"erase-src/s",
        SRC_WORD,
        level::PRIVATE,
        Vec::new(),
    );
    a.exchange(&mut b.gate);

    // A derives `derived_a` from `src` at `log_place()`; B derives `derived_b` from `src` at `log_place()`.
    let derived_a = put_record_at_log(
        &mut a,
        None,
        b"erase-src/da",
        DA_WORD,
        level::PRIVATE,
        vec![src.clone()],
    );
    let derived_b = put_record_at_log(
        &mut a,
        Some(&mut b.gate),
        b"erase-src/db",
        DB_WORD,
        level::PRIVATE,
        vec![src.clone()],
    );

    a.exchange(&mut b.gate);
    a.rest();
    b.rest();

    assert!(
        lineage_of(&b.rows(), &derived_a).is_some_and(|l| l.sources.contains_key(&src)),
        "B holds lineage of derived_a naming src"
    );
    assert!(
        lineage_of(&a.rows(), &derived_b).is_some_and(|l| l.sources.contains_key(&src)),
        "A holds lineage of derived_b naming src"
    );
    let before_b = b.unpacked();
    assert!(before_b.holds(SRC_WORD.as_bytes()));
    assert!(before_b.holds(DA_WORD.as_bytes()));
    assert!(before_b.holds(DB_WORD.as_bytes()));

    // Erase the source on A.
    confirm_erase_at_log(&mut a, &src);
    a.rest();

    // A's own erase must already have reached `derived_b` (which arrived from B with its lineage).
    assert!(a.rows().get(&src).is_none());
    assert!(a.rows().get(&derived_a).is_none());
    assert!(a.rows().get(&derived_b).is_none());

    // Deliver ONLY `src`'s own `Unit::EraseMark` to B first so B's own lineage reach must destroy
    // `derived_a` (which arrived from A) on B!
    let t = a.next();
    let src_erase_mark: Vec<Vec<u8>> = a
        .gate
        .units_for(b.machine(), t)
        .into_iter()
        .filter(|bytes| {
            matches!(
                decode_unit(bytes),
                Ok(Unit::EraseMark(m)) if m.marked().as_ref() == Some(&src)
            )
        })
        .collect();
    assert_eq!(src_erase_mark.len(), 1, "one EraseMark for src");
    let t2 = b.next();
    let r = b.gate.receive(a.machine(), src_erase_mark, t2);
    assert!(r.refused.is_empty(), "{:?}", r.refused);

    // Complete sweeps and exchange confirmations.
    b.rest();
    a.exchange(&mut b.gate);
    b.rest();
    a.rest();

    for (label, key) in [
        ("src", &src),
        ("derived_a", &derived_a),
        ("derived_b", &derived_b),
    ] {
        assert!(b.rows().get(key).is_none(), "{label} must be gone on B");
        assert!(
            b.rows()
                .get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(key)))
                .is_none(),
            "index of {label} must be gone on B"
        );
        assert!(
            matches!(mark_of(&b.rows(), key), Some(Mark::Erased { .. })),
            "erase mark of {label} stands on B"
        );
    }
    assert!(
        !b.gate
            .store
            .markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED)
            .is_empty(),
        "B owes arrived-erase carrier sweep"
    );
    let b_snap = b.rows();
    let after_a = a.unpacked();
    assert_eq!((after_a.unopened, &after_a.unlisted), (0, &Vec::new()));
    for word in [SRC_WORD, DA_WORD, DB_WORD] {
        assert!(
            !live_rows_hold_word(&b_snap, word),
            "{word} must be in no live row on B"
        );
        assert!(
            !after_a.holds(word.as_bytes()),
            "{word} must be gone from every file on A"
        );
    }
}

#[test]
fn two_machines_writing_one_key_of_a_both_stand_kind_at_the_logs_place_keep_both_versions() {
    let mut a = Lab::rooted();
    let mut b = a.pair_in_folder();

    let origin = b"both-stand-at-log/shared";
    let key_a = put_contact_at_log(&mut a, None, origin, "from-machine-A", Vec::new());
    let key_b = put_contact_at_log(
        &mut a,
        Some(&mut b.gate),
        origin,
        "from-machine-B",
        Vec::new(),
    );
    assert_eq!(key_a, key_b, "both machines wrote the same BothStand key");

    a.exchange(&mut b.gate);

    for (machine_name, view) in [("A", a.rows()), ("B", b.rows())] {
        let live = view
            .get(&key_a)
            .unwrap_or_else(|| panic!("{machine_name}: winning version stands at key"));
        let beside = read_beside(&view, &key_a);
        assert_eq!(
            beside.len(),
            1,
            "{machine_name}: concurrent version stands beside at log_place()"
        );
        assert!(
            read_seen(&view, &key_a).is_some(),
            "{machine_name}: versions_seen recorded"
        );
        let live_label = live.read::<EntityBody>().expect("live entity").label;
        let beside_label = beside[0]
            .2
            .read::<EntityBody>()
            .expect("beside entity")
            .label;
        let labels: BTreeSet<String> = [live_label, beside_label].into_iter().collect();
        assert_eq!(
            labels,
            BTreeSet::from(["from-machine-A".to_string(), "from-machine-B".to_string()]),
            "{machine_name}: both concurrent versions are kept intact"
        );
    }
}

#[test]
fn every_core_kind_at_the_logs_place_but_the_four_leaves_as_the_same_unit_as_before() {
    let lab = Lab::rooted();
    let core_kinds = &lab.gate.tables.kinds;

    let the_four: BTreeSet<Name> = BTreeSet::from([
        KIND_ERASE_CONFIRMATION,
        KIND_ARCHIVE_TAKEN,
        KIND_BROUGHT_BACK,
        KIND_LEGAL_COPY,
    ]);
    let content_both_stand: BTreeSet<Name> =
        BTreeSet::from([KIND_CLAIM, KIND_CONTACT, KIND_DOCUMENT_EDIT]);
    let pre_return_or_mark_tables: BTreeSet<Name> = BTreeSet::from([
        TABLE_ACT,
        core_pack::TABLE_CATALOGUE,
        TABLE_LINEAGE,
        TABLE_HOLDERS,
        TABLE_VERSIONS_SEEN,
        TABLE_VERSION_BESIDE,
        TABLE_MARK,
        TABLE_DELETE_MARK,
        TABLE_THIN_INDEX,
    ]);

    // Verify no fifth core kind exists whose rule diverges from LaterStamp at log_place().
    let mut kinds_to_check = Vec::new();
    for entry in core_kinds.iter() {
        let decl = &entry.what;
        if !decl.travels() || pre_return_or_mark_tables.contains(&decl.table) {
            continue;
        }
        if the_four.contains(&decl.name) || content_both_stand.contains(&decl.name) {
            continue;
        }
        assert_eq!(
            rule_for(Some(decl), &decl.table, MergeRule::LaterStamp),
            MergeRule::LaterStamp,
            "unexpected fifth core kind changing merge rule at log_place(): {}",
            decl.name
        );
        kinds_to_check.push(decl.clone());
    }

    // Confirm every travelling core kind found by grep at `log_place()` / `copies_place()` /
    // `vault_place()` is covered by `kinds_to_check`.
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
            kinds_to_check
                .iter()
                .any(|k| k.name.as_str() == expected_name),
            "expected core kind missing from checked set: {expected_name}"
        );
    }

    // Seed one row at log_place() for EVERY checked core kind, plus one unknown/unreadable kind
    // (CONDITION NOT READ).
    let (store, mut handle) = Store::open_in_memory();
    handle.set_kinds(core_kinds).expect("core kinds set");
    let stamp = Stamp {
        who: id("owner"),
        when: Moment(10),
        basis: id("act"),
        machine: id("m-a"),
    };
    let mut batch = Batch::new().put(core_rows::store::storage_id_draft(
        id("storage-a"),
        world("w1"),
    ));
    let mut planted: Vec<(Name, RowKey)> = Vec::new();
    for (idx, decl) in kinds_to_check.iter().enumerate() {
        let key = RowKey::new(
            decl.table.clone(),
            format!("e1/{idx}/{}", decl.name).into_bytes(),
        );
        let payload = format!("body-{idx}");
        batch = batch.put(Draft::of(
            key.clone(),
            decl.name.clone(),
            log_place(),
            &payload,
        ));
        planted.push((decl.name.clone(), key));
    }
    let unknown_kind = Name::new("unreadable.unknown_kind");
    let unknown_key = RowKey::new(unknown_kind.clone(), b"e1/unknown".to_vec());
    batch = batch.put(Draft::of(
        unknown_key.clone(),
        unknown_kind.clone(),
        log_place(),
        &"opaque".to_string(),
    ));
    planted.push((unknown_kind, unknown_key));

    handle
        .apply(Change::from_batch(batch, &stamp))
        .expect("core rows apply");
    let view = store.snapshot();

    let mut machines = MachinePart::default();
    let mut ks = Keystore::in_memory();
    for (name, res) in [
        ("m-a", 6u8),
        ("m-full", 6),
        ("m-narrow", 6),
        ("m-shallow", 2),
    ] {
        let h = ks.generate();
        machines.admit(MachineRecord {
            id: MachineId(id(name)),
            key: ks.public(&h).unwrap(),
            class: core_machine::MachineClass::Yours,
            residence: Residence(res),
            standing: MachineStanding::In,
        });
    }

    let peers = [
        (
            "full",
            PeerWants {
                machine: MachineId(id("m-full")),
                level: Level::FullCopy,
                carriage: Carriage::whole_vault(),
                follows: BTreeSet::new(),
                since: None,
                predicted: BTreeSet::new(),
            },
        ),
        (
            "narrow",
            PeerWants {
                machine: MachineId(id("m-narrow")),
                level: Level::FullCopy,
                carriage: Carriage::at(&[world("w1")]),
                follows: BTreeSet::new(),
                since: None,
                predicted: BTreeSet::new(),
            },
        ),
        (
            "shallow",
            PeerWants {
                machine: MachineId(id("m-shallow")),
                level: Level::Shallow,
                carriage: Carriage::whole_vault(),
                follows: BTreeSet::new(),
                since: None,
                predicted: BTreeSet::new(),
            },
        ),
    ];

    for (peer_label, wants) in &peers {
        let units = units_for_peer(&view, &machines, wants, Some(&core_pack::TABLE_CATALOGUE));
        for (kind_name, key) in &planted {
            let row = view.get(key).expect("planted row");
            let expected = Unit::Row(CarriedRow::new(
                key.clone(),
                row,
                MergeRule::LaterStamp,
                Vec::new(),
            ));
            let actual = units
                .iter()
                .find(|u| matches!(u, Unit::Row(c) if c.key == *key))
                .unwrap_or_else(|| {
                    panic!("{peer_label}: missing unit for {kind_name} at log_place()")
                });
            assert_eq!(
                actual, &expected,
                "{peer_label}: unit for {kind_name} at log_place() must equal the unit before"
            );
        }
    }
}

#[test]
fn the_four_replica_records_at_the_logs_place_leave_by_identity_and_a_repeat_changes_nothing() {
    let mut a = Lab::rooted();
    let mut b = a.pair_in_full();
    a.exchange(&mut b);

    // Plant one valid row of each of the four Shape::Record replica kinds at log_place().
    let asked = RowKey::new(core_rows::memory::TABLE_RECORD, b"e2/asked".to_vec());
    let mut conf_key_bytes = postcard::to_allocvec(&asked).unwrap();
    conf_key_bytes.extend_from_slice(&a.machine().0.to_stored());
    let k_conf = RowKey::new(TABLE_ERASE_CONFIRMATION, conf_key_bytes);
    let d_conf = Draft::in_form(
        k_conf.clone(),
        KIND_ERASE_CONFIRMATION,
        log_place(),
        &EraseConfirmation {
            asked,
            machine: a.machine(),
            at: Moment(100),
        },
    )
    .unwrap();

    let manifest = id("e2/manifest");
    let k_arc = RowKey::by_id(TABLE_ARCHIVE_TAKEN, manifest);
    let d_arc = Draft::in_form(
        k_arc.clone(),
        KIND_ARCHIVE_TAKEN,
        log_place(),
        &ArchiveTaken {
            manifest,
            at: Moment(101),
            by: a.owner.0,
            files: 1,
            rows: 2,
            missing: 0,
        },
    )
    .unwrap();

    let bb_id = id("e2/brought-back");
    let k_bb = RowKey::by_id(TABLE_BROUGHT_BACK, bb_id);
    let d_bb = Draft::in_form(
        k_bb.clone(),
        KIND_BROUGHT_BACK,
        log_place(),
        &BroughtBack {
            id: bb_id,
            from: KindOfCopy::VaultArchive,
            own: true,
            source_storage: id("e2/source"),
            content: id("e2/content"),
            at: Moment(102),
            by: a.owner.0,
            came_back: 2,
            retained: 0,
            retained_state: RetainedState::Nothing,
        },
    )
    .unwrap();

    let order = id("e2/order");
    let k_legal = RowKey::by_id(TABLE_LEGAL_COPY, order);
    let d_legal = Draft::in_form(
        k_legal.clone(),
        KIND_LEGAL_COPY,
        log_place(),
        &LegalCopyRecord {
            order,
            made: Moment(103),
            rows: 3,
            content: id("e2/legal-content"),
        },
    )
    .unwrap();

    a.plant(Batch::new().put(d_conf).put(d_arc).put(d_bb).put(d_legal));

    let four = [
        (KIND_ERASE_CONFIRMATION, k_conf),
        (KIND_ARCHIVE_TAKEN, k_arc),
        (KIND_BROUGHT_BACK, k_bb),
        (KIND_LEGAL_COPY, k_legal),
    ];

    let t = a.next();
    let encoded_all = a.gate.units_for(MachineId(b.machine()), t);
    let mut encoded_four = Vec::new();
    for (kind, key) in &four {
        let expected_rule = rule_for(
            a.gate.tables.kinds.get(kind),
            &key.table,
            MergeRule::LaterStamp,
        );
        assert_eq!(expected_rule, MergeRule::ByIdentity);
        let raw = encoded_all
            .iter()
            .find(|bytes| matches!(decode_unit(bytes), Ok(Unit::Row(c)) if c.key == *key))
            .unwrap_or_else(|| panic!("missing outgoing unit for {kind}"));
        let Unit::Row(c) = decode_unit(raw).unwrap() else {
            unreachable!()
        };
        assert_eq!(
            c.merge,
            MergeRule::ByIdentity,
            "{kind} at log_place() must leave with MergeRule::ByIdentity"
        );
        assert!(
            c.with.is_empty(),
            "{kind} at log_place() must carry no companion"
        );
        assert!(c.digest_holds(), "{kind} digest holds");
        encoded_four.push(raw.clone());
    }

    // First arrival through the Gate's own receive: all four land cleanly.
    let t1 = a.next();
    let first = b.receive(a.machine(), encoded_four.clone(), t1);
    assert!(first.refused.is_empty(), "{:?}", first.refused);
    assert_eq!(first.taken, 4);
    let snap_after_first = b.store.snapshot();
    let seq_after_first = snap_after_first.seq();
    let rows_after_first: Vec<Row> = four
        .iter()
        .map(|(kind, key)| {
            snap_after_first
                .get(key)
                .unwrap_or_else(|| panic!("{kind} landed on B"))
        })
        .collect();

    // Exact repeat through the Gate's own receive: changes nothing (zero writes, zero receipts).
    let t2 = a.next();
    let repeat = b.receive(a.machine(), encoded_four, t2);
    assert!(repeat.refused.is_empty(), "{:?}", repeat.refused);
    assert_eq!(repeat.taken, 0, "exact repeat of the four changes nothing");
    assert_eq!(repeat.known, 4);
    assert!(repeat.receipts.is_empty());
    let snap_after_repeat = b.store.snapshot();
    assert_eq!(snap_after_repeat.seq(), seq_after_first);
    for ((kind, key), before_row) in four.iter().zip(&rows_after_first) {
        assert_eq!(
            snap_after_repeat.get(key).as_ref(),
            Some(before_row),
            "{kind} unchanged on repeat"
        );
    }
}

#[test]
fn an_erase_reaches_the_copy_of_a_narrow_carriage_machine_at_the_logs_place() {
    const SRC_WORD: &str = "frelmwick";
    const DERIVED_WORD: &str = "thornvale";

    let mut a = Lab::rooted();
    a.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let other_world = world("narrow-only");
    let mut narrow =
        a.pair_in_folder_with_reach(Reach::At(other_world), ResidenceLevel::FollowWorlds);

    let narrow_carriage = Carriage::of(&a.gate.folded.grant, narrow.machine());
    assert!(
        !narrow_carriage.is_nothing(),
        "narrow machine has a standing Grant"
    );
    assert!(
        !narrow_carriage.admits(&log_place()),
        "narrow machine's Grant does NOT admit log_place() directly"
    );
    assert!(
        narrow_carriage.admits(&other_world),
        "narrow machine's Grant admits its own world"
    );

    // Record `narrow`'s holding on A and verify `who_else_holds` recognizes `narrow` as a holder
    // of `log_place()` (not `DoesNotHold`).
    let holding_batch = record_holding(
        &a.rows(),
        &Holding {
            machine: narrow.machine(),
            level: Residence(3),
            carriage: narrow_carriage,
            compared_at: Some(Moment(50)),
        },
    );
    a.plant(holding_batch);
    let who = who_else_holds(
        &a.rows(),
        a.machine(),
        &a.gate.folded.machine,
        &log_place(),
        &BTreeSet::from([narrow.machine()]),
        0,
    );
    assert_ne!(
        who.machines.get(&narrow.machine()),
        Some(&HolderAnswer::DoesNotHold),
        "narrow-carriage machine must not be reported DoesNotHold for log_place()"
    );

    // Write source and derived rows at log_place() on A and sync to narrow.
    let src = put_record_at_log(
        &mut a,
        None,
        b"f3/src",
        SRC_WORD,
        level::PRIVATE,
        Vec::new(),
    );
    let derived = put_record_at_log(
        &mut a,
        None,
        b"f3/derived",
        DERIVED_WORD,
        level::PRIVATE,
        vec![src.clone()],
    );
    a.exchange(&mut narrow.gate);
    a.rest();
    narrow.rest();

    assert!(
        narrow.rows().get(&src).is_some(),
        "narrow holds src at log_place()"
    );
    assert!(
        narrow.rows().get(&derived).is_some(),
        "narrow holds derived row at log_place()"
    );
    assert!(
        lineage_of(&narrow.rows(), &derived).is_some_and(|l| l.sources.contains_key(&src)),
        "narrow holds derived row's lineage at log_place()"
    );
    let before = narrow.unpacked();
    assert!(before.holds(SRC_WORD.as_bytes()));
    assert!(before.holds(DERIVED_WORD.as_bytes()));

    // Erase the source on A and sync to narrow; narrow sweeps and confirms.
    confirm_erase_at_log(&mut a, &src);
    a.rest();
    a.exchange(&mut narrow.gate);
    narrow.rest();
    a.exchange(&mut narrow.gate);
    a.rest();

    assert!(narrow.rows().get(&src).is_none(), "src gone on narrow");
    assert!(
        narrow.rows().get(&derived).is_none(),
        "derived gone on narrow"
    );
    assert!(
        narrow
            .rows()
            .get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(&src)))
            .is_none()
    );
    assert!(
        narrow
            .rows()
            .get(&RowKey::new(
                index::TABLE_ROW,
                index::encode_row_key(&derived)
            ))
            .is_none()
    );
    assert!(matches!(
        mark_of(&narrow.rows(), &src),
        Some(Mark::Erased { .. })
    ));
    assert!(matches!(
        mark_of(&narrow.rows(), &derived),
        Some(Mark::Erased { .. })
    ));

    assert!(
        !narrow
            .gate
            .store
            .markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED)
            .is_empty(),
        "narrow-carriage machine owes arrived-erase carrier sweep"
    );
    let narrow_snap = narrow.rows();
    assert!(
        !live_rows_hold_word(&narrow_snap, SRC_WORD),
        "source bytes must be gone on narrow-carriage machine"
    );
    assert!(
        !live_rows_hold_word(&narrow_snap, DERIVED_WORD),
        "derived bytes must be gone on narrow-carriage machine"
    );
    let after_a = a.unpacked();
    assert_eq!((after_a.unopened, &after_a.unlisted), (0, &Vec::new()));
    assert!(!after_a.holds(SRC_WORD.as_bytes()));
    assert!(!after_a.holds(DERIVED_WORD.as_bytes()));

    let (stage, _) = erase_case(&a.rows(), &src).expect("erase case on A");
    assert!(matches!(
        stage,
        PresenceState::ErasedCompleteOnMachine | PresenceState::ErasedCompleteInVault
    ));
}
