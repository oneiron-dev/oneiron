//! Conflicting writes to BothStand rows through Gate calls, sync and reopen.

use crate::laboratory::Desk::{Here, There};
use crate::laboratory::*;
use core_base::register::Name;
use core_decls::grant::{Holder, Reach, powers};
use core_gate::core_body::part_a::memory::{
    DELETE, DocumentEditForm, EDIT_DOCUMENT, ERASE, PUT_ENTITY, PUT_RECORD, PutEntityInput,
    PutRecordInput, READ_DOCUMENT, REDACT, Redaction, SEARCH, SearchHit,
};
use core_gate::core_body::part_b::replica_versions::{
    RowVersions, SETTLE_VERSIONS, SettleVersionsArgs, SettleVersionsDone, VERSIONS_BESIDE,
    VersionEntry, VersionsBesideArgs, VersionsBesideSeen,
};
use core_gate::receive::exchange_until_quiet;
use core_gate::{Gate, Ports, Receipt, Times};
use core_machine::MachineId;
use core_pack_api::Answer;
use core_replica::Unit;
use core_replica::versions_beside::{
    TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionId, erased_with, is_versions_beside_table,
    seen_key, version_beside_key,
};
use core_rows::memory::{Source, TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, BlobHash, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_store::ReadTrace;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const PACK_NAME: Name = Name::new("bstand");
const KIND_BOTH: Name = Name::new("bstand.note");
const KIND_PLAIN: Name = Name::new("bstand.plain");
const KIND_ENTITY_BOTH: Name = Name::new("bstand.card");
const KIND_ENTITY_LATER: Name = Name::new("bstand.card_later");
const KIND_SRC_RECORD: Name = Name::new("bstand.source_rec");

const VERB_WRITE: Name = Name::new("bstand.write");
const VERB_READ: Name = Name::new("bstand.read");
const VERB_DELETE: Name = Name::new("bstand.delete");
const VERB_WRITE_PLAIN: Name = Name::new("bstand.write_plain");
const VERB_READ_PLAIN: Name = Name::new("bstand.read_plain");
const VERB_WRITE_BLOB: Name = Name::new("bstand.write_blob");

fn note_key(id: &str) -> RowKey {
    RowKey::new(KIND_BOTH, id.as_bytes().to_vec())
}

fn both_stand_pack() -> Pack {
    let mut d = declared(PACK_NAME, &[VERB_READ, VERB_READ_PLAIN]);
    for verb in [VERB_WRITE, VERB_DELETE, VERB_WRITE_PLAIN, VERB_WRITE_BLOB] {
        d.verbs.push(writes(&PACK_NAME, &verb));
    }
    let entity = |kind| KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document: None });
    d.kinds = vec![
        table(&KIND_BOTH)
            .read_by(ReaderRule::AnyoneInThePlace)
            .both_stand(),
        table(&KIND_PLAIN).read_by(ReaderRule::AnyoneInThePlace),
        entity(KIND_ENTITY_BOTH).both_stand(),
        entity(KIND_ENTITY_LATER),
        KindDecl::new(KIND_SRC_RECORD, TABLE_RECORD, Shape::Record),
    ];
    pack_of(d, |run| {
        let verb = run.verb;
        let plain = *verb == VERB_WRITE_PLAIN || *verb == VERB_READ_PLAIN;
        let kind = if plain { KIND_PLAIN } else { KIND_BOTH };
        let key = |id: String| RowKey::new(kind.clone(), id.into_bytes());
        if *verb == VERB_READ || *verb == VERB_READ_PLAIN {
            let text = run
                .view
                .get(&key(run.args()))
                .map(|r| String::from_utf8(r.body).unwrap());
            return Ok(says(&text));
        }
        if *verb == VERB_DELETE {
            let row = key(run.args());
            let _ = run.view.get(&row);
            return Ok(Answer {
                batch: Batch::new().delete(row),
                ..Answer::default()
            });
        }
        let (id, text, blob) = if *verb == VERB_WRITE_BLOB {
            let (id, text, bytes): (String, String, Vec<u8>) = run.args();
            (id, text, Some(bytes))
        } else {
            let (id, text) = run.args();
            (id, text, None)
        };
        let row = key(id);
        // Reading first makes successive local writes causally related.
        let _ = run.view.get(&row);
        let blob = blob.map(|bytes| run.core.stage_blob(&bytes)).transpose()?;
        let draft = Draft::new(row.clone(), kind, run.cx.place, text.into_bytes());
        let batch = Batch::new().put(draft);
        Ok(match blob {
            Some(hash) => Answer {
                batch: batch.use_blob(row, hash),
                ..says(&hash)
            },
            None => Answer {
                batch,
                ..Answer::default()
            },
        })
    })
}

fn notes() -> Desks {
    let mut lab = Lab::with_packs(vec![both_stand_pack()]);
    let there = lab.pair_in_full_with_ports(Ports::default());
    Desks { lab, there }
}

fn one(seen: VersionsBesideSeen) -> RowVersions {
    let [row]: [RowVersions; 1] = seen.rows.try_into().expect("one row with versions beside");
    row
}

fn versions<const N: usize>(seen: VersionsBesideSeen) -> [VersionEntry; N] {
    one(seen)
        .versions
        .try_into()
        .expect("expected version count")
}

impl Desks {
    fn versions(
        &mut self,
        desk: Desk,
        who: Option<&Device>,
        key: Option<&RowKey>,
        place: Place,
    ) -> VersionsBesideSeen {
        let args = VersionsBesideArgs { row: key.cloned() };
        done_as(self.call_at(desk, who, VERSIONS_BESIDE, &args, place))
    }

    fn same_versions(
        &mut self,
        people: [Option<&Device>; 2],
        key: Option<&RowKey>,
        place: Place,
    ) -> VersionsBesideSeen {
        let here = self.versions(Here, people[0], key, place);
        assert_eq!(here, self.versions(There, people[1], key, place));
        here
    }

    fn apart(&mut self, id: &str, there: Option<&Device>, a: &str, b: &str, place: Place) {
        done(self.call_at(Here, OWNER, VERB_WRITE, &(id, a), place));
        done(self.call_at(There, there, VERB_WRITE, &(id, b), place));
    }

    #[track_caller]
    fn read_note(
        &mut self,
        desk: Desk,
        who: Option<&Device>,
        id: &str,
        place: Place,
        expected: Option<&str>,
    ) -> Receipt {
        let (bytes, receipt) = done(self.call_at(desk, who, VERB_READ, &id, place));
        assert_eq!(decode::<Option<String>>(&bytes).as_deref(), expected);
        receipt
    }

    fn settled_note(
        &mut self,
        there: Option<&Device>,
        id: &str,
        place: Place,
        expected: Option<&str>,
    ) {
        for (desk, who) in [(Here, OWNER), (There, there)] {
            let receipt = self.read_note(desk, who, id, place, expected);
            assert!(receipt.versions_beside.is_empty());
            assert!(
                !serde_json::to_string(&receipt)
                    .unwrap()
                    .contains("versions_beside")
            );
        }
        assert!(
            self.same_versions([OWNER, there], Some(&note_key(id)), place)
                .rows
                .is_empty()
        );
    }

    fn settle(
        &mut self,
        desk: Desk,
        who: Option<&Device>,
        args: SettleVersionsArgs,
        place: Place,
    ) -> SettleVersionsDone {
        let answer = self.call_at(desk, who, SETTLE_VERSIONS, &args, place);
        let settled: SettleVersionsDone = done_as(answer);
        assert_eq!(settled.row, args.row);
        assert_eq!(settled.kept.is_some(), args.keep.is_some());
        settled
    }
}

fn keep(row: &RowKey, id: VersionId, let_go: Vec<VersionId>) -> SettleVersionsArgs {
    SettleVersionsArgs {
        row: row.clone(),
        keep: Some(id),
        let_go,
    }
}

fn bob(desks: &mut Desks) -> Device {
    desks.lab.let_in_agent_on(
        "Bob",
        &[
            VERB_WRITE,
            VERB_READ,
            VERB_DELETE,
            VERB_WRITE_PLAIN,
            VERB_READ_PLAIN,
            powers::READ,
        ],
        MachineId(desks.there.machine()),
    )
}

#[test]
fn versions_beside_stand() {
    let mut desks = notes();
    let place = world("shared");
    let bob = bob(&mut desks);
    desks.meet();

    let key = note_key("note");
    desks.apart("note", Some(&bob), "owner-earlier", "agent-later", place);
    desks.meet();
    for (desk, who) in [(Here, OWNER), (There, Some(&bob))] {
        let receipt = desks.read_note(desk, who, "note", place, Some("agent-later"));
        assert_eq!(receipt.versions_beside, [key.clone()]);
    }
    let row = one(desks.same_versions([OWNER, Some(&bob)], None, place));
    assert_eq!(row.key, key);
    assert_eq!(row.kind, KIND_BOTH);
    assert!(!row.deleted);
    let [later, earlier]: [VersionEntry; 2] = row.versions.try_into().unwrap();
    assert!(later.at_key && !earlier.at_key);
    assert_eq!(later.body, b"agent-later");
    assert_eq!(
        (later.who, later.machine),
        (bob.person.0, desks.there.machine())
    );
    assert_eq!(earlier.body, b"owner-earlier");
    assert_eq!(
        (earlier.who, earlier.machine),
        (desks.lab.owner.0, desks.lab.gate.machine())
    );
    assert!(earlier.moment < later.moment);

    let choice = keep(&key, earlier.id, vec![later.id]);
    assert_eq!(
        desks
            .settle(There, Some(&bob), choice, place)
            .remaining_beside,
        0
    );
    let t = desks.lab.next();
    assert!(exchange_until_quiet(&mut desks.there, &mut desks.lab.gate, t, 12).quiet);
    desks.settled_note(Some(&bob), "note", place, Some("owner-earlier"));
    for gate in [&desks.lab.gate, &desks.there] {
        assert_eq!(
            gate.store.snapshot().get(&key).unwrap().stamp.who,
            desks.lab.owner.0
        );
    }

    done(
        desks
            .lab
            .call_at(OWNER, VERB_WRITE, &("note", "after-meeting"), place),
    );
    desks.meet();
    desks.settled_note(OWNER, "note", place, Some("after-meeting"));

    for (desk, who, text) in [(Here, OWNER, "plain-a"), (There, Some(&bob), "plain-b")] {
        done(desks.call_at(desk, who, VERB_WRITE_PLAIN, &("plain", text), place));
    }
    desks.meet();
    for (desk, who) in [(Here, OWNER), (There, Some(&bob))] {
        let (out, receipt) = done(desks.call_at(desk, who, VERB_READ_PLAIN, &"plain", place));
        assert_eq!(decode::<Option<String>>(&out).as_deref(), Some("plain-b"));
        assert!(receipt.versions_beside.is_empty());
    }
    let plain = RowKey::new(KIND_PLAIN, b"plain".to_vec());
    assert!(
        desks
            .same_versions([OWNER; 2], Some(&plain), place)
            .rows
            .is_empty()
    );
}

#[derive(Clone, Copy)]
enum Delivery {
    Once,
    Twice,
    WithoutCatalogue,
}

fn deliver(from: &mut Gate, to: &mut Gate, t: Times, how: Delivery) {
    let mut units = from.units_for(MachineId(to.machine()), t);
    if matches!(how, Delivery::WithoutCatalogue) {
        units.retain(|raw| !matches!(core_replica::decode(raw), Ok(Unit::Catalogue(_))));
    }
    let mut send = |units| {
        let report = to.receive(MachineId(from.machine()), units, t);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    };
    if matches!(how, Delivery::Twice) {
        send(units.clone());
    }
    send(units);
}

#[test]
fn replay_order_reopen_and_absent_catalogue_preserve_only_the_last_local_write() {
    use Delivery::*;
    let mut desks = notes();
    let place = world("shared");
    let pack = both_stand_pack();
    let dir = tempfile::tempdir().unwrap();
    let mut c = desks
        .lab
        .pair_in_full_in_folder(&dir, std::slice::from_ref(&pack));
    let mut d = desks.lab.pair_in_full_with_ports(Ports::default());
    let mut e = desks.lab.pair_in_full();
    let bob = bob(&mut desks);
    for _ in 0..2 {
        desks.meet();
        desks.lab.exchange(&mut c);
        desks.lab.exchange(&mut d);
        let t = desks.lab.next();
        deliver(&mut desks.lab.gate, &mut e, t, WithoutCatalogue);
    }
    assert!(e.tables.kinds.get(&KIND_BOTH).is_none());

    let key = note_key("r2");
    done(
        desks
            .lab
            .call_at(OWNER, VERB_WRITE, &("r2", "a-step-1"), place),
    );
    desks.apart("r2", Some(&bob), "a-step-2", "b-only", place);
    let t = desks.lab.next();
    deliver(&mut desks.lab.gate, &mut c, t, Once);
    deliver(&mut desks.there, &mut c, desks.lab.next(), Once);
    deliver(&mut desks.there, &mut d, desks.lab.next(), Once);
    let t = desks.lab.next();
    deliver(&mut desks.lab.gate, &mut d, t, Twice);
    let t = desks.lab.next();
    deliver(&mut desks.lab.gate, &mut e, t, WithoutCatalogue);
    deliver(&mut desks.there, &mut e, desks.lab.next(), WithoutCatalogue);
    desks.meet();

    for desk in [Here, There] {
        let receipt = desks.read_note(desk, OWNER, "r2", place, Some("b-only"));
        assert_eq!(receipt.versions_beside, [key.clone()]);
    }
    let seen = desks.same_versions([OWNER; 2], Some(&key), place);
    let row = one(seen.clone());
    let [b, a]: [VersionEntry; 2] = row.versions.try_into().unwrap();
    assert_eq!(b.body, b"b-only");
    assert_eq!(a.body, b"a-step-2");

    let check_list = |lab: &mut Lab, gate: &mut Gate| {
        let args = VersionsBesideArgs {
            row: Some(key.clone()),
        };
        let (raw, _) = done(lab.call_on_peer_at(gate, OWNER, VERSIONS_BESIDE, &args, place));
        assert_eq!(decode::<VersionsBesideSeen>(&raw), seen);
    };
    let check = |lab: &mut Lab, gate: &mut Gate| {
        let (raw, receipt) = done(lab.call_on_peer_at(gate, OWNER, VERB_READ, &"r2", place));
        assert_eq!(decode::<Option<String>>(&raw).as_deref(), Some("b-only"));
        assert_eq!(receipt.versions_beside, [key.clone()]);
        check_list(lab, gate);
    };
    check(&mut desks.lab, &mut c);
    check(&mut desks.lab, &mut d);
    c.keystore.save().unwrap();
    drop(c);
    let mut c = reopen_peer_in_folder(&dir, &[pack], desks.lab.next());
    check(&mut desks.lab, &mut c);
    assert!(e.tables.kinds.get(&KIND_BOTH).is_none());
    check_list(&mut desks.lab, &mut e);
}

#[test]
fn a_delete_hides_the_concurrent_edit_until_settled_either_way() {
    let mut desks = notes();
    let place = world("deleted");
    let bob = bob(&mut desks);
    let key = note_key("deleted");
    done(
        desks
            .lab
            .call_at(OWNER, VERB_WRITE, &("deleted", "before-delete"), place),
    );
    desks.meet();

    for (edit, restore) in [("b-unseen-edit", true), ("b-let-go", false)] {
        done(desks.lab.call_at(OWNER, VERB_DELETE, &"deleted", place));
        done(desks.call_at(There, Some(&bob), VERB_WRITE, &("deleted", edit), place));
        desks.meet();
        for (desk, who) in [(Here, OWNER), (There, Some(&bob))] {
            desks.read_note(desk, who, "deleted", place, None);
        }
        let row = one(desks.same_versions([OWNER, Some(&bob)], Some(&key), place));
        assert!(row.deleted);
        let [version]: [VersionEntry; 1] = row.versions.try_into().unwrap();
        assert!(!version.at_key);
        assert_eq!(version.body, edit.as_bytes());
        assert_eq!(
            (version.who, version.machine),
            (bob.person.0, desks.there.machine())
        );
        if restore {
            desks.settle(There, Some(&bob), keep(&key, version.id, vec![]), place);
            let t = desks.lab.next();
            assert!(exchange_until_quiet(&mut desks.there, &mut desks.lab.gate, t, 12).quiet);
            for gate in [&desks.lab.gate, &desks.there] {
                assert_eq!(
                    gate.store.snapshot().get(&key).unwrap().stamp.who,
                    bob.person.0
                );
            }
        } else {
            let drop = SettleVersionsArgs {
                row: key.clone(),
                keep: None,
                let_go: vec![version.id],
            };
            desks.settle(Here, OWNER, drop, place);
            desks.meet();
        }
        desks.settled_note(Some(&bob), "deleted", place, restore.then_some(edit));
    }
}

#[test]
fn concurrent_settles_apart_and_unnamed_arrival_stays_beside() {
    let mut desks = notes();
    let place = world("settle");
    let mut c = desks.lab.pair_in_full_with_ports(Ports::default());
    desks.meet();
    desks.lab.exchange(&mut c);

    let key = note_key("cs");
    desks.apart("cs", OWNER, "x", "y", place);
    desks.meet();
    let [y, x] = versions::<2>(desks.same_versions([OWNER; 2], Some(&key), place));
    assert_eq!(x.body, b"x");
    assert_eq!(y.body, b"y");
    desks.settle(Here, OWNER, keep(&key, x.id, vec![y.id]), place);
    desks.settle(There, OWNER, keep(&key, y.id, vec![x.id]), place);
    desks.meet();
    let [a, b] = versions::<2>(desks.same_versions([OWNER; 2], Some(&key), place));
    assert_eq!(
        BTreeSet::from([a.body, b.body]),
        BTreeSet::from([x.body, y.body])
    );

    let key = note_key("unnamed");
    desks.apart("unnamed", OWNER, "v1", "v2", place);
    done(
        desks
            .lab
            .call_on_peer_at(&mut c, OWNER, VERB_WRITE, &("unnamed", "v3-arrived"), place),
    );
    desks.meet();
    desks.lab.exchange(&mut c);
    let [third, second, first] = versions::<3>(desks.versions(Here, OWNER, Some(&key), place));
    assert_eq!(third.body, b"v3-arrived");
    let choice = keep(&key, first.id, vec![second.id]);
    assert_eq!(desks.settle(Here, OWNER, choice, place).remaining_beside, 1);
    let [kept, beside] = versions::<2>(desks.versions(Here, OWNER, Some(&key), place));
    assert_eq!(kept.body, b"v1");
    assert_eq!(beside.id, third.id);
}

#[test]
fn reader_visibility_unauthorized_settle_and_never_waits() {
    let mut desks = notes();
    let open = world("open");
    let secret = world("secret");
    let alice = desks.lab.let_in("Alice", &[]);
    desks
        .lab
        .give_at(alice.holder(), &[powers::READ, VERB_READ], open);
    let bob = desks.lab.let_in_agent_on(
        "Bob",
        &[VERB_WRITE, VERB_READ, powers::READ],
        MachineId(desks.there.machine()),
    );
    desks.lab.asks_first(bob.person, true);
    desks.meet();

    let key = note_key("split");
    for (desk, place, text) in [(Here, secret, "secret-words"), (There, open, "open-words")] {
        done(desks.call_at(desk, OWNER, VERB_WRITE, &("split", text), place));
    }
    desks.meet();
    let receipt = desks.read_note(Here, OWNER, "split", open, Some("open-words"));
    assert_eq!(receipt.versions_beside, [key.clone()]);
    let [shown, hidden] = versions::<2>(desks.versions(Here, OWNER, Some(&key), open));
    let alice = Some(&alice);
    let receipt = desks.read_note(Here, alice, "split", open, Some("open-words"));
    assert!(receipt.versions_beside.is_empty());
    assert!(
        desks
            .versions(Here, alice, Some(&key), open)
            .rows
            .is_empty()
    );
    let choice = keep(&key, shown.id, vec![hidden.id]);
    let refusal = refused(desks.lab.call_at(alice, SETTLE_VERSIONS, &choice, open));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);

    let key = note_key("no-wait");
    desks.apart("no-wait", OWNER, "w1", "w2", open);
    desks.meet();
    let [later, earlier] = versions::<2>(desks.versions(There, OWNER, Some(&key), open));
    let choice = keep(&key, earlier.id, vec![later.id]);
    assert_eq!(
        desks
            .settle(There, Some(&bob), choice, open)
            .remaining_beside,
        0
    );
}

fn record(lab: &mut Lab, place: Place, text: &str) -> RowKey {
    let args = PutRecordInput {
        kind: KIND_SRC_RECORD,
        ..stated_record(text, lab.clock.to_le_bytes())
    };
    lab.read_at(OWNER, PUT_RECORD, &args, place)
}

fn entity(kind: Name, origin: &str, label: &str, source: Option<&RowKey>) -> PutEntityInput {
    PutEntityInput {
        written_from: source.cloned().into_iter().collect(),
        ..entity_input(kind, origin, label, level::PRIVATE)
    }
}

#[test]
fn erase_wipes_versions_beside_and_redaction_seals_derived_version() {
    let mut desks = notes();
    let place = world("mem");
    desks.meet();
    let apart = |desks: &mut Desks, origin: &str, source: Option<&RowKey>| {
        for (desk, label, source) in [
            (Here, "earlier", source),
            (There, "independent-later", None),
        ] {
            let args = entity(KIND_ENTITY_BOTH, origin, label, source);
            done(desks.call_at(desk, OWNER, PUT_ENTITY, &args, place));
        }
        desks.meet();
        core_memory::entity_key(core_memory::entity_id(&KIND_ENTITY_BOTH, origin.as_bytes()))
    };

    let key = apart(&mut desks, "erased", None);
    let [_, _] = versions::<2>(desks.same_versions([OWNER; 2], Some(&key), place));
    let erase = desks.lab.call_at(OWNER, ERASE, &key, place);
    desks.lab.applied_offline(erase);
    desks.meet();
    assert!(
        desks
            .same_versions([OWNER; 2], Some(&key), place)
            .rows
            .is_empty()
    );
    for gate in [&desks.lab.gate, &desks.there] {
        let rows = gate.store.snapshot();
        assert!(rows.get(&seen_key(&key)).is_none());
        assert!(rows.scan(&TABLE_VERSION_BESIDE, &[]).is_empty());
    }

    let member = desks.lab.let_in("Member", &[powers::READ]);
    let source = record(&mut desks.lab, place, "sensitive-source");
    desks.meet();
    let key = apart(&mut desks, "derived", Some(&source));
    let [_, derived] = versions::<2>(desks.same_versions([Some(&member); 2], Some(&key), place));
    let [_, owner] = versions::<2>(desks.versions(Here, OWNER, Some(&key), place));
    assert_eq!(owner, derived);
    let beside = version_beside_key(&key, derived.id);
    let args = Redaction {
        key: source,
        text: "[redacted]".into(),
    };
    let redact = desks.lab.call_at(OWNER, REDACT, &args, place);
    desks.lab.applied_offline(redact);
    desks.meet();
    for gate in [&desks.lab.gate, &desks.there] {
        let lineage = core_memory::lineage_of(&gate.store.snapshot(), &beside).unwrap();
        assert_eq!(lineage.sealed, Some(core_memory::SealCause::SourceRedacted));
    }
    assert!(
        desks
            .same_versions([Some(&member); 2], Some(&key), place)
            .rows
            .is_empty()
    );
}

#[test]
fn measure_real_vault_byte_cost_1_vs_2_machines() {
    let mut desks = notes();
    let place = world("cost");
    desks.meet();
    let key = seen_key(&note_key("cost"));
    done(desks.call_at(Here, OWNER, VERB_WRITE, &("cost", "v1"), place));
    let rows = desks.lab.rows();
    assert!(rows.get(&key).is_none());
    assert!(rows.scan(&TABLE_VERSIONS_SEEN, &[]).is_empty());

    desks.meet();
    done(desks.call_at(There, OWNER, VERB_WRITE, &("cost", "v2"), place));
    desks.meet();
    let row = desks.lab.rows().get(&key).unwrap();
    let body = row.body.len();
    let stored = core_rows::form::encode(&(&key, &row)).unwrap().len();
    println!(
        "REAL_VAULT_MEASURED_COST: 1_machine_extra_bytes=0 | 2_machines: body={body} bytes ({:.1} bytes/machine), key={} bytes, full_stored_row={stored} bytes",
        body as f64 / 2.0,
        key.key.len()
    );
    assert!((1..130).contains(&body));
}

#[test]
fn promoted_version_beside_serves_own_blob_and_never_leaks_unadmitted_blob() {
    use core_gate::core_body::part_b::{machine, replica::SayFollowsArgs};
    use core_machine::ResidenceLevel;
    use core_rows::store::ByteRange;

    let shared = world("blob-shared");
    let secret = world("blob-secret");
    let mut desks = notes();
    let mut c = desks.lab.pair_shallow(Reach::At(shared), Ports::default());
    let machine = MachineId(c.machine());
    desks.lab.give_at(
        Holder::machine(c.machine()),
        &[core_machine::powers::HOLD],
        core_setting::store_place(&core_setting::SettingPlace::Vault),
    );
    desks.lab.owner(
        machine::SET_RESIDENCE,
        &machine::ResidenceArgs {
            machine,
            level: ResidenceLevel::FollowWorlds,
        },
    );
    desks.meet();
    desks.lab.exchange(&mut c);
    c.say_follows(
        SayFollowsArgs {
            worlds: [shared.world].into(),
            places: Default::default(),
            since: None,
            opened: Default::default(),
        },
        desks.lab.next(),
    )
    .unwrap();
    desks.lab.exchange(&mut c);

    let id = "cross-place-blob";
    let key = note_key(id);
    let payload = b"shared-blob-payload-visible-to-c".as_slice();
    let mut write = |desk, place, text: &str, bytes: &[u8]| -> BlobHash {
        let args = (id, text, bytes);
        done_as(desks.call_at(desk, OWNER, VERB_WRITE_BLOB, &args, place))
    };
    let visible = write(Here, shared, "shared-text", payload);
    let hidden = write(
        There,
        secret,
        "secret-text",
        b"secret-blob-payload-forbidden-to-c",
    );
    desks.meet();
    let rows = desks.lab.rows();
    assert_eq!(rows.get(&key).unwrap().place, secret);
    assert_eq!(rows.blobs_of_row(&key), [hidden]);

    let t = desks.lab.next();
    let gate = &mut desks.lab.gate;
    let promoted = gate
        .units_for(machine, t)
        .into_iter()
        .find_map(|unit| match core_replica::decode(&unit).unwrap() {
            Unit::Row(row) if row.key == key => Some(row),
            _ => None,
        })
        .expect("the admitted version is sent");
    assert_eq!(promoted.row.place, shared);
    assert!(promoted.uses.iter().any(|u| u.hash == visible));
    assert!(promoted.uses.iter().all(|u| u.hash != hidden));
    for (k, v) in &promoted.with {
        if k.table == TABLE_VERSIONS_SEEN {
            assert_ne!(v.place, secret);
        }
    }
    let ask = |hash| {
        core_replica::encode_ask(&core_replica::PieceAsk {
            row: key.clone(),
            hash,
            from: 0,
            len: 1024,
        })
    };
    let refusal = gate.piece_for(machine, &ask(hidden), t).unwrap_err();
    assert_eq!(refusal.word, core_replica::words::NO_SUCH_LARGE_BYTES);
    let bytes = gate.piece_for(machine, &ask(visible), t).unwrap();
    assert_eq!(core_replica::decode_piece(&bytes).unwrap().bytes, payload);

    assert!(exchange_until_quiet(gate, &mut c, t, 12).quiet);
    let rows = c.store.snapshot();
    assert_eq!(rows.get(&key).unwrap().place, shared);
    assert_eq!(rows.blobs_of_row(&key), [visible]);
    let range = ByteRange {
        from: 0,
        len: payload.len() as u64,
    };
    assert_eq!(
        c.store.blob_range(&visible, range).unwrap().as_deref(),
        Some(payload)
    );
    assert_eq!(c.store.blob_len(&hidden).unwrap(), None);
}

fn assert_unsettleable(lab: &mut Lab, place: Place, key: &RowKey, vid: VersionId, word: Name) {
    let before = lab.rows().get(key);
    let settle = keep(key, vid, vec![]);
    let err = refused(lab.call_at(OWNER, SETTLE_VERSIONS, &settle, place));
    assert_eq!(err.word, word, "{}", key.table);
    assert_eq!(lab.rows().get(key), before);
}

#[test]
fn settle_versions_refuses_later_stands_records_undeclared_and_core_tables() {
    use core_memory::words::{NOT_SHOWN, WRONG_SHAPE};

    let mut lab = Lab::with_packs(vec![both_stand_pack()]);
    let place = world("settle-guard");
    let (_, receipt) = done(lab.call_at(
        OWNER,
        VERB_WRITE_PLAIN,
        &("plain", "only-later-stands"),
        place,
    ));
    let plain = RowKey::new(KIND_PLAIN, b"plain".to_vec());
    let source = record(&mut lab, place, "immutable-record");
    let mut put = |args: PutEntityInput| {
        done(lab.call_at(OWNER, PUT_ENTITY, &args, place));
        core_memory::entity_key(core_memory::entity_id(&args.kind, &args.origin))
    };
    let both = put(entity(
        KIND_ENTITY_BOTH,
        "both",
        "with lineage",
        Some(&source),
    ));
    let later = put(entity(KIND_ENTITY_LATER, "later", "later-entity", None));
    let lineage = core_memory::lineage_key(&both);
    let receipt = RowKey::by_id(Name::new("gate.receipt"), receipt.id.0);
    let rows = lab.rows();
    let id = |key: &RowKey| VersionId::of_row(&rows.get(key).unwrap());
    let lvid = id(&lineage);

    for (key, word) in [
        (&plain, WRONG_SHAPE),
        (&source, NOT_SHOWN),
        (&lineage, NOT_SHOWN),
        (&receipt, NOT_SHOWN),
        (&later, WRONG_SHAPE),
    ] {
        assert_unsettleable(&mut lab, place, key, id(key), word);
    }
    for key in [
        core_memory::mark_key_of(&both),
        core_memory::holders_key(&both),
        seen_key(&both),
        version_beside_key(&both, lvid),
        RowKey::new(Name::new("memory.index.row"), b"x".to_vec()),
    ] {
        assert_unsettleable(&mut lab, place, &key, lvid, NOT_SHOWN);
    }
    let unknown = RowKey::new(Name::new("unknown.table"), b"k".to_vec());
    assert_unsettleable(&mut lab, place, &unknown, id(&plain), WRONG_SHAPE);
}

fn read_page(
    desks: &mut Desks,
    who: Option<&Device>,
    name: &str,
    place: Place,
) -> (Option<String>, Vec<RowKey>) {
    let [here, there] = desks
        .both(who, READ_DOCUMENT, &page(name), place)
        .map(|(text, receipt)| (decode(&text), receipt.versions_beside));
    assert_eq!(here, there, "both machines read {name:?} alike");
    here
}

fn finds_page(desks: &mut Desks, name: &str, word: &str, place: Place) -> bool {
    let query = word_query(TABLE_ENTITY, word);
    let key = core_memory::entity_key(page(name));
    let [here, there] = desks.both(OWNER, SEARCH, &query, place).map(|(hits, _)| {
        let hits: Vec<SearchHit> = decode(&hits);
        hits.iter().any(|hit| hit.key == key)
    });
    assert_eq!(here, there, "both machines find {name:?} alike by {word:?}");
    here
}

fn edits_beside(
    desks: &mut Desks,
    who: Option<&Device>,
    edit: Option<&RowKey>,
    place: Place,
) -> Vec<(VersionId, String)> {
    let seen = desks.same_versions([who; 2], edit, place);
    let versions = seen.rows.into_iter().flat_map(|row| row.versions);
    versions
        .map(|v| (v.id, decode::<core_memory::DocumentEdit>(&v.body).insert))
        .collect()
}

fn born_edit(desks: &Desks, name: &str) -> RowKey {
    core_memory::document_key(page(name), 0, desks.lab.owner.0)
}

#[test]
fn an_edit_of_the_old_form_written_apart_settles_and_its_text_is_indexed_anew() {
    let mut desks = Desks::with_pages();
    let place = world("pages");
    let mina = desks.lab.let_in("Mina", &[PUT_PAGE, powers::READ]);
    let reader = desks.lab.let_in("Reader", &[powers::READ]);
    desks.meet();
    for (name, kept, desk, who) in [
        ("earlier", 1, Here, OWNER),
        ("later", 0, There, Some(&mina)),
    ] {
        let edit = born_edit(&desks, name);
        desks.put(Here, name, Some("lantern"), place);
        desks.put(There, name, Some("compass"), place);
        desks.meet();
        let listed = edits_beside(&mut desks, OWNER, None, place);
        let (ids, words): (Vec<_>, Vec<_>) = listed.into_iter().unzip();
        assert_eq!(words, ["compass", "lantern"]);
        let marked = (Some(words[0].clone()), vec![edit.clone()]);
        assert_eq!(read_page(&mut desks, OWNER, name, place), marked);
        assert!(finds_page(&mut desks, name, &words[0], place));
        assert!(!finds_page(&mut desks, name, &words[1], place));

        let let_go = 1 - kept;
        let settle = keep(&edit, ids[kept], vec![ids[let_go]]);
        let powerless = desks.call_at(desk, Some(&reader), SETTLE_VERSIONS, &settle, place);
        assert_eq!(refused(powerless).word, core_grant::words::MISSING_POWER);
        done(desks.call_at(desk, who, SETTLE_VERSIONS, &settle, place));
        desks.meet();
        assert!(edits_beside(&mut desks, OWNER, None, place).is_empty());
        let settled = (Some(words[kept].clone()), Vec::new());
        assert_eq!(read_page(&mut desks, OWNER, name, place), settled);
        assert!(finds_page(&mut desks, name, &words[kept], place));
        assert!(!finds_page(&mut desks, name, &words[let_go], place));
    }
}

#[test]
fn settle_versions_refuses_a_text_and_a_layout_operation() {
    let mut lab = Lab::with_packs(vec![pages()]);
    let place = world("operations");
    done(lab.call_at(OWNER, PUT_PAGE, &("typed", None::<&str>), place));
    done(lab.call_at(OWNER, EDIT_DOCUMENT, &typed("typed", "words"), place));
    done(lab.call_at(OWNER, TITLE_PAGE, &("typed", Some("Words")), place));
    let rows = core_memory::document_rows(&lab.rows(), page("typed"));
    let kinds: BTreeSet<&str> = rows.iter().map(|(_, row)| row.kind.as_str()).collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["memory.document_op", "memory.layout_op"])
    );
    for (key, row) in rows {
        assert_unsettleable(
            &mut lab,
            place,
            &key,
            VersionId::of_row(&row),
            core_memory::words::WRONG_SHAPE,
        );
    }
}

fn typed(name: &str, words: &str) -> DocumentEditForm {
    DocumentEditForm::splice(
        page(name),
        0,
        0,
        words.into(),
        Source::UserStated,
        Vec::new(),
    )
}

#[test]
fn an_erase_of_a_page_or_of_its_edit_takes_every_version_of_the_edit() {
    let mut desks = Desks::with_pages();
    let place = world("erased pages");
    for (name, stand) in [("a deleted edit", 1), ("its edit", 2), ("the page", 2)] {
        let edit = born_edit(&desks, name);
        desks.put(Here, name, Some("lantern"), place);
        desks.put(There, name, Some("compass"), place);
        if stand == 1 {
            let deleted = desks.lab.call_at(OWNER, DELETE, &edit, place);
            desks.lab.settled(deleted);
        }
        desks.meet();
        let beside = edits_beside(&mut desks, OWNER, None, place);
        assert_eq!(beside.len(), stand, "{name}: {beside:?}");

        let erased = match name {
            "its edit" => edit,
            _ => core_memory::entity_key(page(name)),
        };
        desks.erase(&erased, place);
        let listed = edits_beside(&mut desks, OWNER, None, place);
        assert!(listed.is_empty(), "{name}: {listed:?}");
        for gate in [&desks.lab.gate, &desks.there] {
            let beside = gate.store.snapshot().scan(&TABLE_VERSION_BESIDE, &[]);
            assert!(beside.is_empty(), "{name}: {beside:?}");
        }
    }
}

#[test]
fn a_version_of_an_edit_is_shown_only_with_its_whole_document() {
    let mut desks = Desks::with_pages();
    let (open, closed) = (world("open pages"), world("closed pages"));
    let mina = desks.lab.let_in("Mina", &[PUT_PAGE, powers::READ]);
    let alice = desks.lab.let_in("Alice", &[]);
    let of_the_open = [PUT_PAGE, powers::READ];
    desks.lab.give_at(alice.holder(), &of_the_open, open);
    let mut third = desks.lab.pair_in_full_with_packs(&[pages()]);
    desks.lab.exchange(&mut third);
    desks.meet();

    let another = ("another's edit", Some("ledger"));
    let (lab, mina) = (&mut desks.lab, Some(&mina));
    done(lab.call_on_peer_at(&mut third, mina, PUT_PAGE, &another, closed));
    for (name, here) in [("the version", closed), ("another's edit", open)] {
        desks.put(Here, name, Some("lantern"), here);
        desks.put(There, name, Some("compass"), open);
    }
    desks.lab.exchange(&mut third);
    desks.meet();
    for (name, text) in [("the version", Some("compass")), ("another's edit", None)] {
        let edit = born_edit(&desks, name);
        let owners = edits_beside(&mut desks, OWNER, Some(&edit), open);
        assert_eq!(owners.len(), 2, "{name}");
        let alice = Some(&alice);
        let read = (text.map(String::from), Vec::new());
        assert_eq!(read_page(&mut desks, alice, name, open), read);
        assert!(edits_beside(&mut desks, alice, Some(&edit), open).is_empty());
        let settle = keep(&edit, owners[0].0, vec![owners[1].0]);
        let answer = desks.call_at(Here, alice, SETTLE_VERSIONS, &settle, open);
        assert_eq!(refused(answer).word, core_memory::words::NOT_SHOWN);
    }
}

#[test]
fn a_page_typed_into_apart_has_no_version_beside_and_reads_no_more() {
    let mut desks = Desks::with_pages();
    let place = world("typed pages");
    desks.put(Here, "typed", None, place);
    desks.meet();
    for (desk, words) in [(Here, "lantern "), (There, "compass ")] {
        done(desks.call_at(desk, OWNER, EDIT_DOCUMENT, &typed("typed", words), place));
    }
    desks.meet();
    let (text, marked) = read_page(&mut desks, OWNER, "typed", place);
    let text = text.expect("the page reads");
    assert!(
        text.contains("lantern") && text.contains("compass"),
        "{text:?}"
    );
    assert!(marked.is_empty());
    assert!(edits_beside(&mut desks, OWNER, None, place).is_empty());
    for gate in [&desks.lab.gate, &desks.there] {
        let mut rows = gate.store.snapshot();
        assert!(rows.scan(&TABLE_VERSION_BESIDE, &[]).is_empty());
        assert!(rows.scan(&TABLE_VERSIONS_SEEN, &[]).is_empty());
        let parts = core_memory::document_rows(&rows, page("typed"));
        let mut erased: Vec<RowKey> = parts.into_iter().map(|(key, _)| key).collect();
        erased.push(core_memory::entity_key(page("typed")));
        let trace = Arc::new(Mutex::new(ReadTrace::default()));
        rows.attach_trace(trace.clone());
        assert!(erased_with(&rows, &erased, &BTreeSet::new()).is_empty());
        let read = trace.lock().unwrap();
        let tables = read.keys.iter().map(|key| &key.table);
        let tables = tables.chain(read.prefixes.iter().map(|(table, _)| table));
        let mut tables = tables.chain(&read.tables);
        assert!(tables.all(is_versions_beside_table), "{read:?}");
        assert!(read.ranges.is_empty() && !read.whole, "{read:?}");
    }
}
