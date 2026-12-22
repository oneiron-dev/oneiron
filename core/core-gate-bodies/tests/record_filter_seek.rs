//! Record filtering, upkeep accounting, bounded range seeks, non-owner zero-read privacy,
//! and randomized partition/index-equivalence laws for `vault.receipts`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_bodies::core_body;
use core_gate_bodies::core_body::part_b::vault::{
    Did, RECEIPT_BY_TIME, RECEIPTS_PAGE, ReceiptListed, ReceiptsAsk, ReceiptsByGrantAsk,
    ReceiptsCountedPage, ReceiptsCursor, ReceiptsFilterAsk, ReceiptsOrder, ReceiptsPage,
    ReceiptsRecordAsk,
};
use core_gate_bodies::core_body::part_b::words::INPUT_UNREADABLE;
use core_gate_read::folded::Folded;
use core_gate_read::types::{CallId, CoreFacts, Receipt, ReceiptEnd, ReceiptId, Times};
use core_grant::HolderPerson;
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, RowIndex, RowKey, Stamp};
use core_store::{Snapshot, Store, WriteHandle, rows_read};
use core_vault::ActId;
use proofs_harness::proptest::prelude::*;
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};

// `rows_read()` is process-wide; serialize tests in this target.
static SERIAL: Mutex<()> = Mutex::new(());

const TABLE_RECEIPT: Name = Name::new("gate.receipt");
const TABLE_RECEIPT_LINE: Name = Name::new("gate.receipt_line");
const TABLE_RECEIPT_LINE_HERE: Name = Name::new("gate.receipt_line_here");

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.record_filter_seek"), &[label.as_bytes()])
}

fn person(label: &str) -> PersonId {
    PersonId(id(label))
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WriteKind {
    Read,
    SignedAct,
    Line,
    LineHere,
}

#[derive(Clone, Debug)]
struct Spec {
    label: String,
    at: u64,
    verb: &'static str,
    actor: Holder,
    for_whom: Holder,
    under: Vec<Id>,
    end: ReceiptEnd,
    write: WriteKind,
}

struct Bed {
    _serial: Option<MutexGuard<'static, ()>>,
    store: Store,
    handle: WriteHandle,
    folded: Folded,
    tables: core_pack::Tables,
    owner: PersonId,
    bob: PersonId,
    clock: u64,
}

impl Bed {
    fn new() -> Self {
        Self::with_guard(Some(SERIAL.lock().unwrap()))
    }

    fn unguarded() -> Self {
        Self::with_guard(None)
    }

    fn with_guard(guard: Option<MutexGuard<'static, ()>>) -> Self {
        let owner = person("owner");
        let bob = person("bob");
        let (store, handle) = Store::open_in_memory();
        let mut folded = Folded::empty();
        folded.people.admit(owner, PersonKind::Human);
        folded.people.admit(bob, PersonKind::Human);
        let at = place();
        let (grant, _) = core_grant::rows::first_commit(
            owner,
            Vec::new(),
            [0; 32],
            &at,
            id("first"),
            &folded.people,
        )
        .unwrap();
        folded.grant = grant;
        let tables = core_pack::put_together(&core_pack::declaration_part(), &[]).unwrap();
        Self {
            _serial: guard,
            store,
            handle,
            folded,
            tables,
            owner,
            bob,
            clock: 100,
        }
    }

    fn apply(&mut self, batch: Batch) {
        self.clock += 1;
        let stamp = Stamp {
            who: id("who"),
            when: Moment(self.clock),
            basis: id("basis"),
            machine: id("machine"),
        };
        self.handle
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
    }

    fn index(&mut self) {
        self.handle.keep_index(RowIndex {
            name: RECEIPT_BY_TIME,
            table: TABLE_RECEIPT,
            keys: |row| {
                let Ok(head) = row.read_in_form::<Receipt>() else {
                    return Default::default();
                };
                let mut key = head.at.0.to_be_bytes().to_vec();
                key.extend(head.id.0.to_stored());
                [key].into()
            },
        });
    }

    fn store_spec(&mut self, spec: &Spec) -> Receipt {
        let acts = if spec.write == WriteKind::SignedAct {
            vec![ActId(id(&format!("act {}", spec.label)))]
        } else {
            Vec::new()
        };
        let receipt = Receipt {
            id: ReceiptId(id(&spec.label)),
            call: CallId(id(&format!("call {}", spec.label))),
            verb: Name::new(spec.verb),
            actor: spec.actor,
            for_whom: spec.for_whom,
            place: place(),
            at: Moment(spec.at),
            machine: id("machine"),
            under: spec.under.clone(),
            end: spec.end,
            word: None,
            changed: Vec::new(),
            acts,
            outer: None,
            proved: None,
            made_with: None,
            carried: None,
            cost: None,
        };
        let head = Draft::in_form(
            RowKey::by_id(TABLE_RECEIPT, receipt.id.0),
            TABLE_RECEIPT,
            place(),
            &receipt,
        )
        .unwrap();
        let mut batch = Batch::new().put(head);
        match spec.write {
            WriteKind::Line => {
                let key = RowKey::new(
                    TABLE_RECEIPT_LINE,
                    [receipt.id.0.to_stored(), id("row").to_stored()].concat(),
                );
                batch = batch.put(Draft::new(key, TABLE_RECEIPT_LINE, place(), vec![1]));
            }
            WriteKind::LineHere => {
                let key = RowKey::new(
                    TABLE_RECEIPT_LINE_HERE,
                    [receipt.id.0.to_stored(), id("row-here").to_stored()].concat(),
                );
                batch = batch.put(Draft::new(key, TABLE_RECEIPT_LINE_HERE, place(), vec![2]));
            }
            WriteKind::Read | WriteKind::SignedAct => {}
        }
        self.apply(batch);
        receipt
    }

    fn answer_as<T: Serialize>(
        &self,
        actor: Holder,
        view: &Snapshot,
        args: &T,
    ) -> Result<Vec<u8>, Refusal> {
        let verb = core_body::all()
            .into_iter()
            .find(|v| v.decl.name.as_str() == "vault.receipts")
            .unwrap();
        let mut settings = std::collections::BTreeMap::new();
        settings.insert(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table());
        let at = Moment(self.clock);
        let cx = ActContext {
            actor,
            for_whom: actor,
            place: place(),
            settings,
            at,
            act: id("list"),
            scope: ScopeValue::nothing(actor.id, at),
        };
        let access = if actor
            .as_person()
            .is_some_and(|p| core_grant::is_owner(p, &self.folded.grant, &self.folded.people))
        {
            core_decls::grant::OwnerAccess::Direct
        } else {
            core_decls::grant::OwnerAccess::Closed
        };
        let owner_access_of = move || access;
        let facts = CoreFacts {
            folded: &self.folded,
            tables: &self.tables,
            machine: id("machine"),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            times: Times {
                recording: at,
                authority: at,
            },
            signer: None,
            large_bytes_of: &|_| Vec::new(),
            called_by: None,
            parent_fields: &[],
            children_in_vault: &|_, _| Vec::new(),
            owner_access_of: &owner_access_of,
        };
        let frame = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        (verb.run)(&cx, view, &frame.encode(), &facts).map(|a| a.output)
    }

    fn counted(&self, view: &Snapshot, ask: &ReceiptsFilterAsk) -> ReceiptsCountedPage {
        let bytes = self
            .answer_as(Holder::person(self.owner), view, ask)
            .unwrap();
        postcard::from_bytes(&bytes).unwrap()
    }
}

fn filter_ask(from: u64, to: u64) -> ReceiptsFilterAsk {
    ReceiptsFilterAsk {
        from: Moment(from),
        to: Moment(to),
        after: None,
        under: None,
        order: ReceiptsOrder::Oldest,
        size: None,
        acts_only: None,
        actor: None,
        non_applied: None,
    }
}

fn cursor_of(r: &Receipt) -> ReceiptsCursor {
    ReceiptsCursor {
        at: r.at,
        receipt: r.id,
    }
}

fn listed_cursor(r: &ReceiptListed) -> ReceiptsCursor {
    ReceiptsCursor {
        at: r.at,
        receipt: r.receipt,
    }
}

fn ids(page: &ReceiptsCountedPage) -> Vec<ReceiptId> {
    page.receipts.iter().map(|r| r.receipt).collect()
}

#[test]
fn owner_standing_is_checked_before_any_index_or_line_lookup_with_no_leak() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));
    let pack = Holder::pack(id("p1"));
    for n in 0..8 {
        bed.store_spec(&Spec {
            label: format!("tick-{n}"),
            at: 100 + n,
            verb: "gate.tick",
            actor: machine,
            for_whom: machine,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write: WriteKind::Read,
        });
        bed.store_spec(&Spec {
            label: format!("act-{n}"),
            at: 200 + n,
            verb: "notes.create",
            actor: owner,
            for_whom: owner,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write: WriteKind::Line,
        });
    }
    let populated = bed.store.snapshot();
    let empty_bed = Bed::unguarded();
    let empty_view = empty_bed.store.snapshot();

    let asks = [
        filter_ask(0, 1_000),
        ReceiptsFilterAsk {
            acts_only: Some(true),
            size: Some(2),
            ..filter_ask(0, 1_000)
        },
        ReceiptsFilterAsk {
            acts_only: Some(false),
            order: ReceiptsOrder::Newest,
            size: Some(2),
            ..filter_ask(0, 1_000)
        },
        ReceiptsFilterAsk {
            actor: Some(owner),
            non_applied: Some(true),
            ..filter_ask(0, 1_000)
        },
    ];
    for caller in [Holder::person(bed.bob), machine, pack] {
        for ask in &asks {
            let empty_owner_bytes = empty_bed
                .answer_as(Holder::person(empty_bed.owner), &empty_view, ask)
                .unwrap();
            let before = rows_read();
            let non_owner_bytes = bed.answer_as(caller, &populated, ask).unwrap();
            assert_eq!(
                rows_read() - before,
                0,
                "non-owner {caller:?} must read 0 rows for {ask:?}"
            );
            assert_eq!(
                non_owner_bytes, empty_owner_bytes,
                "non-owner bytes must match empty stretch for {ask:?}"
            );
            let page: ReceiptsCountedPage = postcard::from_bytes(&non_owner_bytes).unwrap();
            assert!(page.receipts.is_empty());
            assert_eq!(page.next, None);
            assert_eq!(page.upkeep, ask.is_counted().then_some(0));
        }
    }
}

#[test]
fn filtered_seeks_at_either_end_and_deep_inside_fifty_thousand_heads_stay_bounded() {
    use ReceiptsOrder::*;
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));
    let mut acts = Vec::new();
    for n in 0..50_000u64 {
        let (verb, actor, write) = if n % 5 == 0 {
            ("gate.tick", machine, WriteKind::Read)
        } else if n % 5 == 1 {
            ("notes.find", owner, WriteKind::Read)
        } else {
            ("notes.create", owner, WriteKind::SignedAct)
        };
        let r = bed.store_spec(&Spec {
            label: format!("h-{n}"),
            at: n,
            verb,
            actor,
            for_whom: actor,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write,
        });
        if write == WriteKind::SignedAct {
            acts.push(cursor_of(&r));
        }
    }
    let view = bed.store.snapshot();
    assert_eq!(acts.len(), 30_000);

    for (order, start) in [
        (Oldest, 0usize),
        (Oldest, 29_000),
        (Newest, 0),
        (Newest, 29_000),
    ] {
        let mut expected = acts.clone();
        if order == Newest {
            expected.reverse();
        }
        let ask = ReceiptsFilterAsk {
            after: start.checked_sub(1).map(|i| expected[i]),
            order,
            size: Some(10),
            acts_only: Some(true),
            ..filter_ask(0, u64::MAX)
        };
        let before = rows_read();
        let page = bed.counted(&view, &ask);
        let delta = rows_read() - before;
        eprintln!("filtered {order:?} offset {start}: {delta} rows");
        assert!(delta < 200, "read {delta} rows");
        let got: Vec<_> = page.receipts.iter().map(listed_cursor).collect();
        assert_eq!(got, expected[start..start + 10]);
        assert_eq!(page.next, Some(expected[start + 9]));
        assert!(page.upkeep.is_some());
    }
    let oversized = ReceiptsFilterAsk {
        order: Newest,
        size: Some(RECEIPTS_PAGE + 17),
        acts_only: Some(true),
        ..filter_ask(0, u64::MAX)
    };
    let clamped = bed.counted(&view, &oversized);
    assert_eq!(clamped.receipts.len(), RECEIPTS_PAGE);
    assert!(clamped.next.is_some());
    assert!(clamped.upkeep.is_some());
}

#[test]
fn acts_only_recognizes_signed_acts_and_both_line_sources_and_has_no_scan_cap() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));

    let signed = bed.store_spec(&Spec {
        label: "signed".into(),
        at: 10,
        verb: "people.invite",
        actor: owner,
        for_whom: owner,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        write: WriteKind::SignedAct,
    });
    // > RECEIPTS_PAGE (600) intervening reads and upkeep entries: no artificial cap!
    for n in 0..300u64 {
        bed.store_spec(&Spec {
            label: format!("read-{n}"),
            at: 20 + 2 * n,
            verb: "notes.find",
            actor: owner,
            for_whom: owner,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write: WriteKind::Read,
        });
        bed.store_spec(&Spec {
            label: format!("tick-{n}"),
            at: 21 + 2 * n,
            verb: if n % 2 == 0 { "gate.tick" } else { "gate.hear" },
            actor: machine,
            for_whom: machine,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write: WriteKind::Read,
        });
    }
    let travelling = bed.store_spec(&Spec {
        label: "line".into(),
        at: 700,
        verb: "notes.create",
        actor: owner,
        for_whom: owner,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        write: WriteKind::Line,
    });
    let local = bed.store_spec(&Spec {
        label: "line-here".into(),
        at: 710,
        verb: "setting.set",
        actor: owner,
        for_whom: owner,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        write: WriteKind::LineHere,
    });
    let view = bed.store.snapshot();

    let ask = ReceiptsFilterAsk {
        acts_only: Some(true),
        size: Some(3),
        ..filter_ask(0, 1_000)
    };
    let page = bed.counted(&view, &ask);
    assert_eq!(ids(&page), vec![signed.id, travelling.id, local.id]);
    assert!(page.receipts.iter().all(|r| r.did == Did::Act));
    assert_eq!(page.next, None);
    assert_eq!(page.upkeep, Some(300));
}

#[test]
fn actor_uses_receipt_actor_not_for_whom_and_runs_before_upkeep() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let bob = Holder::person(bed.bob);
    let machine = Holder::machine(id("m1"));
    let pack = Holder::pack(id("p1"));
    let g1 = id("grant-1");

    // Bob acting for Owner: must match actor=bob, NOT actor=owner.
    let bob_for_owner = bed.store_spec(&Spec {
        label: "bob-for-owner".into(),
        at: 100,
        verb: "notes.create",
        actor: bob,
        for_whom: owner,
        under: vec![g1],
        end: ReceiptEnd::Applied,
        write: WriteKind::Line,
    });
    // Owner acting for Bob: must match actor=owner, NOT actor=bob.
    let owner_for_bob = bed.store_spec(&Spec {
        label: "owner-for-bob".into(),
        at: 200,
        verb: "notes.create",
        actor: owner,
        for_whom: bob,
        under: vec![g1],
        end: ReceiptEnd::Applied,
        write: WriteKind::Line,
    });
    // Pack acting for Owner.
    let pack_act = bed.store_spec(&Spec {
        label: "pack-act".into(),
        at: 250,
        verb: "notes.create",
        actor: pack,
        for_whom: owner,
        under: vec![g1],
        end: ReceiptEnd::Applied,
        write: WriteKind::Line,
    });
    // Upkeep by machine, without g1 and with g1.
    bed.store_spec(&Spec {
        label: "tick-no-grant".into(),
        at: 300,
        verb: "gate.tick",
        actor: machine,
        for_whom: machine,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        write: WriteKind::Read,
    });
    bed.store_spec(&Spec {
        label: "hear-with-grant".into(),
        at: 350,
        verb: "gate.hear",
        actor: machine,
        for_whom: machine,
        under: vec![g1],
        end: ReceiptEnd::Applied,
        write: WriteKind::Read,
    });
    // Upkeep attributed to bob under g1 (edge case to verify actor precedes upkeep).
    bed.store_spec(&Spec {
        label: "tick-bob".into(),
        at: 400,
        verb: "gate.tick",
        actor: bob,
        for_whom: owner,
        under: vec![g1],
        end: ReceiptEnd::Applied,
        write: WriteKind::Read,
    });
    let view = bed.store.snapshot();

    let by_owner = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            actor: Some(owner),
            ..filter_ask(0, 1_000)
        },
    );
    assert_eq!(ids(&by_owner), vec![owner_for_bob.id]);
    assert_eq!(by_owner.upkeep, Some(0));

    let by_bob = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            actor: Some(bob),
            ..filter_ask(0, 1_000)
        },
    );
    assert_eq!(ids(&by_bob), vec![bob_for_owner.id]);
    assert_eq!(by_bob.upkeep, Some(1));

    let by_pack = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            actor: Some(pack),
            ..filter_ask(0, 1_000)
        },
    );
    assert_eq!(ids(&by_pack), vec![pack_act.id]);
    assert_eq!(by_pack.upkeep, Some(0));

    // `under` precedes `actor` and upkeep: machine with g1 sees only `hear-with-grant`.
    let by_machine_g1 = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            under: Some(g1),
            actor: Some(machine),
            ..filter_ask(0, 1_000)
        },
    );
    assert!(by_machine_g1.receipts.is_empty());
    assert_eq!(by_machine_g1.upkeep, Some(1));

    let by_machine_all = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            actor: Some(machine),
            ..filter_ask(0, 1_000)
        },
    );
    assert!(by_machine_all.receipts.is_empty());
    assert_eq!(by_machine_all.upkeep, Some(2));
}

#[test]
fn non_applied_keeps_every_non_applied_end_and_counts_upkeep_before_filters() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));

    let all_ends = [
        ReceiptEnd::Applied,
        ReceiptEnd::Refused,
        ReceiptEnd::Held,
        ReceiptEnd::Dropped,
        ReceiptEnd::IntentWritten,
        ReceiptEnd::OutcomeRecorded,
        ReceiptEnd::FirstCommit,
        ReceiptEnd::Received,
        ReceiptEnd::ReadLeft,
    ];
    let mut expected_non_applied = Vec::new();
    for (i, end) in all_ends.into_iter().enumerate() {
        let r = bed.store_spec(&Spec {
            label: format!("end-{i}"),
            at: 100 + i as u64 * 10,
            verb: "notes.create",
            actor: owner,
            for_whom: owner,
            under: Vec::new(),
            end,
            write: WriteKind::Line,
        });
        if end != ReceiptEnd::Applied {
            expected_non_applied.push(r.id);
        }
    }
    // Upkeep with Applied+Read and Refused+Line: BOTH must be counted and omitted before
    // `acts_only` and `non_applied`.
    bed.store_spec(&Spec {
        label: "tick-applied-read".into(),
        at: 105,
        verb: "gate.tick",
        actor: machine,
        for_whom: machine,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        write: WriteKind::Read,
    });
    bed.store_spec(&Spec {
        label: "hear-refused-act".into(),
        at: 115,
        verb: "gate.hear",
        actor: machine,
        for_whom: machine,
        under: Vec::new(),
        end: ReceiptEnd::Refused,
        write: WriteKind::Line,
    });
    let view = bed.store.snapshot();

    let page = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            acts_only: Some(true),
            non_applied: Some(true),
            ..filter_ask(0, 1_000)
        },
    );
    assert_eq!(ids(&page), expected_non_applied);
    assert_eq!(page.next, None);
    assert_eq!(page.upkeep, Some(2));
}

#[test]
fn upkeep_lookahead_never_double_counts_and_charges_tails_in_both_orders() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));

    let put = |bed: &mut Bed, label: &str, at: u64, verb: &'static str, write: WriteKind| {
        let actor = if matches!(verb, "gate.tick" | "gate.hear") {
            machine
        } else {
            owner
        };
        bed.store_spec(&Spec {
            label: label.into(),
            at,
            verb,
            actor,
            for_whom: actor,
            under: Vec::new(),
            end: ReceiptEnd::Applied,
            write,
        })
    };

    // Sequence: [U1, M1, U2, M2, U3, Read1, U4, M3, U5, Read2, U6]
    put(&mut bed, "u1", 10, "gate.tick", WriteKind::Read);
    let m1 = put(&mut bed, "m1", 20, "notes.create", WriteKind::Line);
    put(&mut bed, "u2", 30, "gate.hear", WriteKind::Read);
    let m2 = put(&mut bed, "m2", 40, "notes.create", WriteKind::Line);
    put(&mut bed, "u3", 50, "gate.tick", WriteKind::Read);
    put(&mut bed, "r1", 60, "notes.find", WriteKind::Read);
    put(&mut bed, "u4", 70, "gate.hear", WriteKind::Read);
    let m3 = put(&mut bed, "m3", 80, "notes.create", WriteKind::Line);
    put(&mut bed, "u5", 90, "gate.tick", WriteKind::Read);
    put(&mut bed, "r2", 100, "notes.find", WriteKind::Read);
    put(&mut bed, "u6", 110, "gate.hear", WriteKind::Read);
    let view = bed.store.snapshot();

    // Oldest, size=2, acts_only=Some(true):
    // Page 1: [m1, m2], next=Some(m2), upkeep=Some(2) (u1, u2; u3 & u4 discarded after m3 seen!)
    // Page 2: [m3], next=None, upkeep=Some(4) (u3, u4, u5, u6 through exhaustion!)
    let mut ask = ReceiptsFilterAsk {
        order: ReceiptsOrder::Oldest,
        size: Some(2),
        acts_only: Some(true),
        ..filter_ask(0, 200)
    };
    let p1 = bed.counted(&view, &ask);
    assert_eq!(ids(&p1), vec![m1.id, m2.id]);
    assert_eq!(p1.next, Some(cursor_of(&m2)));
    assert_eq!(p1.upkeep, Some(2));

    ask.after = p1.next;
    let p2 = bed.counted(&view, &ask);
    assert_eq!(ids(&p2), vec![m3.id]);
    assert_eq!(p2.next, None);
    assert_eq!(p2.upkeep, Some(4));
    assert_eq!(p1.upkeep.unwrap() + p2.upkeep.unwrap(), 6);

    // Exact page size (size=3) followed by nonmatch + all-upkeep tail [u5, r2, u6]:
    let exact = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            order: ReceiptsOrder::Oldest,
            size: Some(3),
            acts_only: Some(true),
            ..filter_ask(0, 200)
        },
    );
    assert_eq!(ids(&exact), vec![m1.id, m2.id, m3.id]);
    assert_eq!(exact.next, None);
    assert_eq!(exact.upkeep, Some(6));

    // Newest, size=2, acts_only=Some(true):
    // Reverse: [u6, r2, u5, m3, u4, r1, u3, m2, u2, m1, u1]
    // Page 1: [m3, m2], next=Some(m2), upkeep=Some(4) (u6, u5, u4, u3; u2 discarded!)
    // Page 2: [m1], next=None, upkeep=Some(2) (u2, u1 through exhaustion!)
    let mut rev = ReceiptsFilterAsk {
        order: ReceiptsOrder::Newest,
        size: Some(2),
        acts_only: Some(true),
        ..filter_ask(0, 200)
    };
    let rp1 = bed.counted(&view, &rev);
    assert_eq!(ids(&rp1), vec![m3.id, m2.id]);
    assert_eq!(rp1.next, Some(cursor_of(&m2)));
    assert_eq!(rp1.upkeep, Some(4));

    rev.after = rp1.next;
    let rp2 = bed.counted(&view, &rev);
    assert_eq!(ids(&rp2), vec![m1.id]);
    assert_eq!(rp2.next, None);
    assert_eq!(rp2.upkeep, Some(2));
    assert_eq!(rp1.upkeep.unwrap() + rp2.upkeep.unwrap(), 6);

    // All-upkeep subwindow (0 matches, 2 upkeep: u5, u6):
    let tail_only = bed.counted(
        &view,
        &ReceiptsFilterAsk {
            acts_only: Some(true),
            ..filter_ask(85, 200)
        },
    );
    assert!(tail_only.receipts.is_empty());
    assert_eq!(tail_only.next, None);
    assert_eq!(tail_only.upkeep, Some(2));
}

#[test]
fn same_moment_ties_and_legacy_vs_counted_opt_in_work_cleanly() {
    let mut bed = Bed::new();
    bed.index();
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("m1"));
    let g1 = id("grant");

    // Put multiple acts and upkeep at the exact same moment.
    let mut same_moment_acts = Vec::new();
    for label in ["tie-a", "tie-b", "tie-c"] {
        same_moment_acts.push(bed.store_spec(&Spec {
            label: label.into(),
            at: 500,
            verb: "notes.create",
            actor: owner,
            for_whom: owner,
            under: vec![g1],
            end: ReceiptEnd::Applied,
            write: WriteKind::Line,
        }));
    }
    for label in ["tie-u1", "tie-u2"] {
        bed.store_spec(&Spec {
            label: label.into(),
            at: 500,
            verb: "gate.tick",
            actor: machine,
            for_whom: machine,
            under: vec![g1],
            end: ReceiptEnd::Applied,
            write: WriteKind::Read,
        });
    }
    same_moment_acts.sort_by_key(|r| r.id);
    let view = bed.store.snapshot();

    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        let mut ask = ReceiptsFilterAsk {
            order,
            size: Some(1),
            acts_only: Some(true),
            ..filter_ask(500, 500)
        };
        let mut collected = Vec::new();
        let mut upkeep_sum = 0;
        loop {
            let page = bed.counted(&view, &ask);
            collected.extend(ids(&page));
            upkeep_sum += page.upkeep.unwrap();
            if page.next.is_none() {
                break;
            }
            ask.after = page.next;
        }
        let mut want: Vec<ReceiptId> = same_moment_acts.iter().map(|r| r.id).collect();
        if order == ReceiptsOrder::Newest {
            want.reverse();
        }
        assert_eq!(collected, want);
        assert_eq!(upkeep_sum, 2);
    }

    // Legacy asks + ReceiptsFilterAsk with NO new selector preserve legacy ReceiptsPage bytes
    // (including gate.tick in `receipts` and omitting `upkeep`).
    let ask_old = ReceiptsAsk {
        from: Moment(500),
        to: Moment(500),
        after: None,
    };
    let ask_grant = ReceiptsByGrantAsk {
        from: Moment(500),
        to: Moment(500),
        after: None,
        under: Some(g1),
    };
    let ask_record = ReceiptsRecordAsk {
        from: Moment(500),
        to: Moment(500),
        after: None,
        under: Some(g1),
        order: ReceiptsOrder::Oldest,
        size: None,
    };
    let ask_filter_plain = ReceiptsFilterAsk {
        under: Some(g1),
        ..filter_ask(500, 500)
    };
    let owner_h = Holder::person(bed.owner);
    let b_old = bed.answer_as(owner_h, &view, &ask_old).unwrap();
    let b_grant = bed.answer_as(owner_h, &view, &ask_grant).unwrap();
    let b_record = bed.answer_as(owner_h, &view, &ask_record).unwrap();
    let b_plain = bed.answer_as(owner_h, &view, &ask_filter_plain).unwrap();
    assert_eq!(b_old, b_grant);
    assert_eq!(b_grant, b_record);
    assert_eq!(b_record, b_plain);
    let legacy_page: ReceiptsPage = postcard::from_bytes(&b_plain).unwrap();
    assert_eq!(legacy_page.receipts.len(), 5, "legacy includes upkeep");
    assert_eq!(b_plain, postcard::to_allocvec(&legacy_page).unwrap());

    // Explicit `acts_only: Some(false)` and `non_applied: Some(false)` opt into counted mode.
    for opt_in in [
        ReceiptsFilterAsk {
            acts_only: Some(false),
            ..filter_ask(500, 500)
        },
        ReceiptsFilterAsk {
            non_applied: Some(false),
            ..filter_ask(500, 500)
        },
    ] {
        let page = bed.counted(&view, &opt_in);
        assert_eq!(page.receipts.len(), 3);
        assert_eq!(page.upkeep, Some(2));
    }

    // `size: Some(0)` is refused before Owner check with 0 rows read.
    let zero = ReceiptsFilterAsk {
        size: Some(0),
        acts_only: Some(true),
        ..filter_ask(0, 1_000)
    };
    let before = rows_read();
    let refused = bed
        .answer_as(Holder::person(bed.bob), &view, &zero)
        .unwrap_err();
    assert_eq!(rows_read() - before, 0);
    assert_eq!(refused.word, INPUT_UNREADABLE);
}

#[derive(Clone, Debug)]
struct PropEntry {
    at: u64,
    verb_kind: u8,
    actor_kind: u8,
    for_whom_kind: u8,
    has_grant: bool,
    end_kind: u8,
    write_kind: u8,
}

#[derive(Clone, Debug)]
struct PropCase {
    entries: Vec<PropEntry>,
    from: u64,
    to: u64,
    use_grant: bool,
    newest: bool,
    size: usize,
    acts_only: Option<bool>,
    actor_filter: Option<u8>,
    non_applied: Option<bool>,
}

fn prop_entry() -> impl Strategy<Value = PropEntry> {
    (
        0u64..10,
        0u8..5,
        0u8..3,
        0u8..3,
        any::<bool>(),
        0u8..4,
        0u8..4,
    )
        .prop_map(
            |(at, verb_kind, actor_kind, for_whom_kind, has_grant, end_kind, write_kind)| {
                PropEntry {
                    at,
                    verb_kind,
                    actor_kind,
                    for_whom_kind,
                    has_grant,
                    end_kind,
                    write_kind,
                }
            },
        )
}

fn prop_case() -> impl Strategy<Value = PropCase> {
    (
        prop::collection::vec(prop_entry(), 0..30),
        0u64..10,
        0u64..10,
        any::<bool>(),
        any::<bool>(),
        1usize..=6,
        prop::option::of(any::<bool>()),
        prop::option::of(0u8..3),
        prop::option::of(any::<bool>()),
    )
        .prop_map(
            |(entries, a, b, use_grant, newest, size, acts_only, actor_filter, non_applied)| {
                PropCase {
                    entries,
                    from: a.min(b),
                    to: a.max(b),
                    use_grant,
                    newest,
                    size,
                    acts_only,
                    actor_filter,
                    non_applied,
                }
            },
        )
}

fn holder_for(bed: &Bed, kind: u8) -> Holder {
    match kind {
        0 => Holder::person(bed.owner),
        1 => Holder::person(bed.bob),
        _ => Holder::machine(id("prop-machine")),
    }
}

fn end_for(kind: u8) -> ReceiptEnd {
    match kind {
        0 => ReceiptEnd::Applied,
        1 => ReceiptEnd::Refused,
        2 => ReceiptEnd::Held,
        _ => ReceiptEnd::Dropped,
    }
}

fn write_for(kind: u8) -> WriteKind {
    match kind {
        0 => WriteKind::Read,
        1 => WriteKind::SignedAct,
        2 => WriteKind::Line,
        _ => WriteKind::LineHere,
    }
}

fn verb_for(kind: u8) -> &'static str {
    match kind {
        0 => "gate.tick",
        1 => "gate.hear",
        2 => "notes.create",
        3 => "notes.find",
        _ => "vault.read",
    }
}

#[test]
fn property_indexed_equals_unindexed_and_pages_partition_matches_and_upkeep() {
    let _guard = SERIAL.lock().unwrap();
    let held = proofs_harness::hold("record_filter_partition", prop_case(), |case| {
        let mut bed = Bed::unguarded();
        let g1 = id("prop-grant");
        let mut stored: Vec<(Receipt, WriteKind)> = Vec::new();
        for (i, e) in case.entries.iter().enumerate() {
            let spec = Spec {
                label: format!("p-{i}"),
                at: e.at,
                verb: verb_for(e.verb_kind),
                actor: holder_for(&bed, e.actor_kind),
                for_whom: holder_for(&bed, e.for_whom_kind),
                under: if e.has_grant { vec![g1] } else { Vec::new() },
                end: end_for(e.end_kind),
                write: write_for(e.write_kind),
            };
            stored.push((bed.store_spec(&spec), spec.write));
        }
        let plain = bed.store.snapshot();
        bed.index();
        let indexed = bed.store.snapshot();

        let order = if case.newest {
            ReceiptsOrder::Newest
        } else {
            ReceiptsOrder::Oldest
        };
        let actor_filter = case.actor_filter.map(|k| holder_for(&bed, k));
        let under = case.use_grant.then_some(g1);
        let mut ask = ReceiptsFilterAsk {
            from: Moment(case.from),
            to: Moment(case.to),
            after: None,
            under,
            order,
            size: Some(case.size),
            acts_only: case.acts_only,
            actor: actor_filter,
            non_applied: case.non_applied,
        };
        let counted = ask.is_counted();

        // Build reference ordering, expected matches, and expected total upkeep.
        let mut ordered = stored.clone();
        ordered.sort_by(|(a, _), (b, _)| {
            let ord = (a.at, a.id).cmp(&(b.at, b.id));
            if case.newest { ord.reverse() } else { ord }
        });
        let mut want_ids = Vec::new();
        let mut want_upkeep = 0u64;
        for (r, write) in &ordered {
            if r.at < ask.from || r.at > ask.to {
                continue;
            }
            if under.is_some_and(|g| !r.under.contains(&g)) {
                continue;
            }
            if actor_filter.is_some_and(|a| r.actor != a) {
                continue;
            }
            let upkeep = matches!(r.verb.as_str(), "gate.tick" | "gate.hear");
            if counted && upkeep {
                want_upkeep += 1;
                continue;
            }
            if ask.non_applied == Some(true) && r.end == ReceiptEnd::Applied {
                continue;
            }
            let is_act = *write != WriteKind::Read;
            if ask.acts_only == Some(true) && !is_act {
                continue;
            }
            want_ids.push(r.id);
        }

        // Walk every page and verify indexed == unindexed bytes, pagination, and exact upkeep sum.
        let owner_h = Holder::person(bed.owner);
        let mut got_ids = Vec::new();
        let mut got_upkeep = 0u64;
        let mut steps = 0usize;
        loop {
            steps += 1;
            if steps > case.entries.len() + 2 {
                return Err("pagination did not terminate".into());
            }
            let plain_bytes = bed.answer_as(owner_h, &plain, &ask).unwrap();
            let idx_bytes = bed.answer_as(owner_h, &indexed, &ask).unwrap();
            if plain_bytes != idx_bytes {
                return Err("indexed and unindexed bytes differ".into());
            }
            let page: ReceiptsCountedPage = postcard::from_bytes(&idx_bytes).unwrap();
            if page.receipts.len() > case.size {
                return Err("page exceeded size".into());
            }
            if counted {
                let Some(u) = page.upkeep else {
                    return Err("counted page missing upkeep".into());
                };
                got_upkeep += u;
            } else {
                if page.upkeep.is_some() {
                    return Err("legacy page must omit upkeep".into());
                }
                let legacy = ReceiptsPage {
                    receipts: page.receipts.clone(),
                    next: page.next,
                };
                if idx_bytes != postcard::to_allocvec(&legacy).unwrap() {
                    return Err("legacy bytes changed".into());
                }
            }
            got_ids.extend(ids(&page));
            match page.next {
                Some(cursor) => {
                    if page.receipts.len() != case.size {
                        return Err("non-full page returned next cursor".into());
                    }
                    if Some(cursor) != page.receipts.last().map(listed_cursor) {
                        return Err("cursor does not match last item".into());
                    }
                    ask.after = Some(cursor);
                }
                None => break,
            }
        }
        if got_ids != want_ids {
            return Err(format!(
                "matches differ: got {got_ids:?}, want {want_ids:?}"
            ));
        }
        if counted && got_upkeep != want_upkeep {
            return Err(format!("upkeep sum {got_upkeep} != expected {want_upkeep}"));
        }
        Ok(())
    });
    if let Err(fault) = held {
        panic!("{fault}");
    }
}
