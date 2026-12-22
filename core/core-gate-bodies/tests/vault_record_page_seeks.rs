//! The registered body over real commits, with and without the time index. Gate-open and
//! signed Owner calls are tested on the Gate side of the crate boundary.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate_bodies::core_body::part_b::vault::{
    RECEIPTS_PAGE, ReceiptListed, ReceiptsAsk, ReceiptsByGrantAsk, ReceiptsCursor, ReceiptsOrder,
    ReceiptsPage, ReceiptsRecordAsk,
};
use core_gate_bodies::core_body::{self};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CallId, CoreFacts, Receipt, ReceiptEnd, ReceiptId, Times};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, RowIndex, RowKey, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle, rows_read};
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};

// rows_read is process-wide, even if cargo runs this target with multiple threads.
static SERIAL: Mutex<()> = Mutex::new(());

const TABLE_RECEIPT: Name = Name::new("gate.receipt");

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.vault_record_page_seeks"),
        &[label.as_bytes()],
    )
}

fn person(label: &str) -> PersonId {
    PersonId(id(label))
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

struct Bed {
    _serial: MutexGuard<'static, ()>,
    store: Store,
    handle: WriteHandle,
    folded: Folded,
    tables: core_pack::Tables,
    owner: PersonId,
    clock: u64,
}

impl Bed {
    fn new() -> Self {
        let guard = SERIAL.lock().unwrap();
        let owner = person("owner");
        let (store, handle) = Store::open_in_memory();
        let mut folded = Folded::empty();
        folded.people.admit(owner, PersonKind::Human);
        folded.people.admit(person("bob"), PersonKind::Human);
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

    /// A receipt head as the Gate stores it, with no line and no act: the list calls it a read.
    fn store_receipt(&mut self, label: &str, at: u64, under: Vec<Id>) -> Receipt {
        let actor = Holder::person(self.owner);
        let receipt = Receipt {
            id: ReceiptId(id(label)),
            call: CallId(id(&format!("call {label}"))),
            verb: Name::new("notes.find"),
            actor,
            for_whom: actor,
            place: place(),
            at: Moment(at),
            machine: id("machine"),
            under,
            end: ReceiptEnd::Applied,
            word: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: None,
            made_with: None,
            carried: None,
            cost: None,
        };
        let key = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
        let head = Draft::in_form(key, TABLE_RECEIPT, place(), &receipt).unwrap();
        self.apply(Batch::new().put(head));
        receipt
    }

    fn index(&mut self) {
        self.handle.keep_index(RowIndex {
            name: Name::new("gate.receipt_by_time"),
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

    fn answer<T: Serialize>(&self, actor: PersonId, view: &Snapshot, args: &T) -> Vec<u8> {
        let verb = core_body::all()
            .into_iter()
            .find(|v| v.decl.name.as_str() == "vault.receipts")
            .unwrap();
        let mut settings = std::collections::BTreeMap::new();
        settings.insert(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table());
        let at = Moment(self.clock);
        let cx = ActContext {
            actor: Holder::person(actor),
            for_whom: Holder::person(actor),
            place: place(),
            settings,
            at,
            act: id("list"),
            scope: ScopeValue::nothing(actor.into(), at),
        };
        let access = if core_grant::is_owner(actor, &self.folded.grant, &self.folded.people) {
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
        (verb.run)(&cx, view, &frame.encode(), &facts)
            .unwrap()
            .output
    }

    fn page(&self, view: &Snapshot, ask: &ReceiptsRecordAsk) -> ReceiptsPage {
        postcard::from_bytes(&self.answer(self.owner, view, ask)).unwrap()
    }
}

/// The first page of the stretch `from` to `to`, every Grant, in `order`, of `size`.
fn record(from: u64, to: u64, order: ReceiptsOrder, size: Option<usize>) -> ReceiptsRecordAsk {
    ReceiptsRecordAsk {
        from: Moment(from),
        to: Moment(to),
        after: None,
        under: None,
        order,
        size,
    }
}

fn listed(page: &ReceiptsPage) -> Vec<ReceiptId> {
    page.receipts.iter().map(|r| r.receipt).collect()
}

/// The cursor that names a listed receipt.
fn cursor_of(listed: &ReceiptListed) -> ReceiptsCursor {
    ReceiptsCursor {
        at: listed.at,
        receipt: listed.receipt,
    }
}

fn cursor(r: &Receipt) -> ReceiptsCursor {
    ReceiptsCursor {
        at: r.at,
        receipt: r.id,
    }
}

#[test]
fn ten_heads_at_either_end_or_deep_inside_do_not_read_the_vault() {
    use ReceiptsOrder::*;
    let mut bed = Bed::new();
    bed.index();
    let heads: Vec<_> = (0..50_000)
        .map(|n| cursor(&bed.store_receipt(&n.to_string(), n, vec![])))
        .collect();
    let view = bed.store.snapshot();
    assert_eq!(view.seq(), 50_000);
    for (order, start) in [(Oldest, 0), (Oldest, 49_000), (Newest, 49_000), (Newest, 0)] {
        let mut ask = record(0, u64::MAX, order, Some(10));
        let mut expected = heads.clone();
        if order == Newest {
            expected.reverse();
        }
        if start != 0 {
            ask.after = Some(expected[start - 1]);
        }
        let before = rows_read();
        let page = bed.page(&view, &ask);
        let delta = rows_read() - before;
        eprintln!("{order:?} offset {start}: {delta} rows");
        assert!(delta < 200, "read {delta} rows");
        let got: Vec<_> = page.receipts.iter().map(cursor_of).collect();
        assert_eq!(got, expected[start..start + 10]);
        assert_eq!(page.next, Some(expected[start + 9]));
    }
    let oversized = record(0, u64::MAX, Newest, Some(RECEIPTS_PAGE + 1));
    let page = bed.page(&view, &oversized);
    assert_eq!(page.receipts.len(), 500);
    assert_eq!(page.next, Some(heads[49_500]));
}

#[test]
fn the_same_snapshot_with_and_without_the_index_gives_identical_bytes() {
    let mut bed = Bed::new();
    let grant = id("grant");
    let mut cursors = Vec::new();
    for (i, at) in [0, 256, 255, 256, 256, 257, 300, u64::MAX]
        .into_iter()
        .enumerate()
    {
        let grants = if i % 3 == 0 { vec![] } else { vec![grant] };
        cursors.push(cursor(&bed.store_receipt(&i.to_string(), at, grants)));
    }
    let plain = bed.store.snapshot();
    bed.index();
    let kept = bed.store.snapshot();
    assert_eq!(plain.seq(), kept.seq());
    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        for under in [None, Some(grant)] {
            for after in std::iter::once(None).chain(cursors.iter().copied().map(Some)) {
                let ask = ReceiptsRecordAsk {
                    after,
                    under,
                    ..record(255, 257, order, Some(2))
                };
                let want = bed.answer(bed.owner, &plain, &ask);
                assert_eq!(bed.answer(bed.owner, &kept, &ask), want, "{ask:?}");
            }
        }
    }
    let old = ReceiptsAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: Some(cursors[3]),
    };
    let by = ReceiptsByGrantAsk {
        from: old.from,
        to: old.to,
        after: old.after,
        under: Some(grant),
    };
    assert_eq!(
        bed.answer(bed.owner, &kept, &old),
        bed.answer(bed.owner, &plain, &old)
    );
    assert_eq!(
        bed.answer(bed.owner, &kept, &by),
        bed.answer(bed.owner, &plain, &by)
    );
}

#[test]
fn an_older_head_enters_in_order_only_on_the_new_snapshot() {
    let mut bed = Bed::new();
    bed.index();
    let a = bed.store_receipt("first", 1, vec![]);
    let b = bed.store_receipt("last", u64::MAX, vec![]);
    let old = bed.store.snapshot();
    let ask = record(1, u64::MAX, ReceiptsOrder::Oldest, Some(5));
    let before = bed.page(&old, &ask);
    assert_eq!(listed(&before), [a.id, b.id]);
    let middle = bed.store_receipt("late", 400, vec![]);
    let now = bed.store.snapshot();
    assert_eq!(bed.page(&old, &ask), before);
    for (order, end, want) in [
        (ReceiptsOrder::Oldest, &b, [a.id, middle.id, b.id]),
        (ReceiptsOrder::Newest, &a, [b.id, middle.id, a.id]),
    ] {
        let mut ask = record(1, u64::MAX, order, Some(5));
        let page = bed.page(&now, &ask);
        assert_eq!(listed(&page), want);
        assert_eq!(page.next, None);
        ask.after = Some(cursor(end));
        let empty = bed.page(&now, &ask);
        assert!(empty.receipts.is_empty());
        assert_eq!(empty.next, None);
    }
}

#[test]
fn sparse_grants_are_filtered_before_the_cut_and_only_for_the_owner() {
    let mut bed = Bed::new();
    bed.index();
    let grant = id("grant");
    let mut matches = Vec::new();
    for n in 0..32 {
        let under = if n % 7 == 5 { vec![grant] } else { vec![] };
        let head = bed.store_receipt(&n.to_string(), n, under);
        if !head.under.is_empty() {
            matches.push(cursor(&head));
        }
    }
    let view = bed.store.snapshot();
    let mut ask = record(0, u64::MAX, ReceiptsOrder::Oldest, Some(2));
    ask.under = Some(grant);
    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        ask.order = order;
        ask.after = None;
        let first = bed.page(&view, &ask);
        assert_eq!(first.next, Some(matches[1]));
        ask.after = first.next;
        let second = bed.page(&view, &ask);
        assert_eq!(second.next, None);
        let all = first.receipts.iter().chain(&second.receipts);
        assert_eq!(all.map(cursor_of).collect::<Vec<_>>(), matches);
        matches.reverse();
    }
    ask.after = None;
    ask.under = Some(id("absent"));
    let empty = ReceiptsPage {
        receipts: vec![],
        next: None,
    };
    assert_eq!(bed.page(&view, &ask), empty);
    ask.under = None;
    let before = rows_read();
    let bytes = bed.answer(person("bob"), &view, &ask);
    assert_eq!(rows_read() - before, 0);
    assert_eq!(postcard::from_bytes::<ReceiptsPage>(&bytes).unwrap(), empty);
}
