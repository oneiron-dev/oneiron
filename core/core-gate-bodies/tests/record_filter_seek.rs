//! Record filtering, upkeep accounting, bounded range seeks, non-owner zero-read privacy,
//! and randomized partition/index-equivalence laws for `vault.receipts`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_bodies::core_body;
use core_gate_bodies::core_body::part_b::vault::{
    RECEIPT_BY_TIME, ReceiptsCountedPage, ReceiptsFilterAsk, ReceiptsOrder,
};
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
        folded.grant = grant.into();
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
            partial: false,
            versions_beside: Vec::new(),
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
        let grant_basis = if actor
            .as_person()
            .is_some_and(|p| core_grant::is_owner(p, &self.folded.grant, &self.folded.people))
        {
            core_decls::grant::GrantBasis::Owner {
                grant: core_decls::grant::GrantId::of(&[b"test-owner"]),
            }
        } else {
            core_decls::grant::GrantBasis::None
        };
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
            live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
            grant_basis,
            heard_rows: None,
            person_labels_of: &|_| None,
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
