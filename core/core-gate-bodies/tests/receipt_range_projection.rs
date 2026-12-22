//! Indexed range walk (`vault::fold_receipt_range`), selective projection, missing-index
//! distinction, property oracle equivalence, and public cost witness with and without old history.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate_bodies::core_body;
use core_gate_bodies::core_body::part_b::vault::{
    Did, RECEIPT_BY_TIME, ReceiptListed, ReceiptRangeError, ReceiptsCountedPage, ReceiptsCursor,
    ReceiptsFilterAsk, ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk, fold_receipt_range,
};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CallId, CoreFacts, Receipt, ReceiptEnd, ReceiptId, Times};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, Row, RowIndex, RowKey, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle, rows_read};
use proofs_harness::proptest::prelude::*;
use serde::Serialize;
use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};

// `core_store::rows_read()` is process-wide; serialize tests that read it.
static SERIAL: Mutex<()> = Mutex::new(());

const TABLE_RECEIPT: Name = Name::new("gate.receipt");
const TABLE_RECEIPT_LINE: Name = Name::new("gate.receipt_line");

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.receipt_range_projection"),
        &[label.as_bytes()],
    )
}

fn person(label: &str) -> PersonId {
    PersonId(id(label))
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn cursor_of(r: &Receipt) -> ReceiptsCursor {
    ReceiptsCursor {
        at: r.at,
        receipt: r.id,
    }
}

fn receipt_index() -> RowIndex {
    RowIndex {
        name: RECEIPT_BY_TIME,
        table: TABLE_RECEIPT,
        keys: |row| {
            let Ok(head) = row.read_in_form::<Receipt>() else {
                return Default::default();
            };
            [ReceiptsCursor {
                at: head.at,
                receipt: head.id,
            }
            .index_key()]
            .into()
        },
    }
}

/// View wrapper forwarding only `get`, `scan`, `scan_range`, `seq`, `indexed`, and `indexed_range`,
/// counting index seeks, total fetched candidate rows (counting whole fetched batches including
/// discarded tails), and `gate.receipt` head scans independently of returned count.
struct CountingView<'a> {
    inner: &'a Snapshot,
    seeks: Cell<usize>,
    candidates_fetched: Cell<usize>,
    head_scans: Cell<usize>,
    missing_index_calls: Cell<usize>,
}

impl<'a> CountingView<'a> {
    fn new(inner: &'a Snapshot) -> Self {
        Self {
            inner,
            seeks: Cell::new(0),
            candidates_fetched: Cell::new(0),
            head_scans: Cell::new(0),
            missing_index_calls: Cell::new(0),
        }
    }

    fn seeks(&self) -> usize {
        self.seeks.get()
    }

    fn candidates_fetched(&self) -> usize {
        self.candidates_fetched.get()
    }

    fn head_scans(&self) -> usize {
        self.head_scans.get()
    }

    fn missing_index_calls(&self) -> usize {
        self.missing_index_calls.get()
    }
}

impl View for CountingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_RECEIPT {
            self.head_scans.set(self.head_scans.get() + 1);
        }
        self.inner.scan(table, prefix)
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_RECEIPT {
            self.head_scans.set(self.head_scans.get() + 1);
        }
        self.inner.scan_range(table, from, to, limit)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.inner.indexed(index, key)
    }

    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        let out = self.inner.indexed_range(index, lo, hi, limit, newest);
        if *index == RECEIPT_BY_TIME {
            match &out {
                Some(rows) => {
                    self.seeks.set(self.seeks.get() + 1);
                    self.candidates_fetched
                        .set(self.candidates_fetched.get() + rows.len());
                }
                None => {
                    self.missing_index_calls
                        .set(self.missing_index_calls.get() + 1);
                }
            }
        }
        out
    }
}

struct Bed {
    _serial: MutexGuard<'static, ()>,
    store: Store,
    handle: WriteHandle,
    folded: Folded,
    tables: core_pack::Tables,
    owner: PersonId,
    guest: PersonId,
    clock: u64,
}

impl Bed {
    fn new() -> Self {
        let guard = SERIAL.lock().unwrap();
        let owner = person("owner");
        let guest = person("guest");
        let (store, handle) = Store::open_in_memory();
        let mut folded = Folded::empty();
        folded.people.admit(owner, PersonKind::Human);
        folded.people.admit(guest, PersonKind::Human);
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
            guest,
            clock: 100,
        }
    }

    fn keep_time_index(&mut self) {
        self.handle.keep_index(receipt_index());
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

    fn make_receipt(
        &self,
        label: &str,
        at: u64,
        verb: &'static str,
        actor: Holder,
        under: Vec<Id>,
        end: ReceiptEnd,
    ) -> Receipt {
        Receipt {
            id: ReceiptId(id(label)),
            call: CallId(id(&format!("call {label}"))),
            verb: Name::new(verb),
            actor,
            for_whom: actor,
            place: place(),
            at: Moment(at),
            machine: id("machine"),
            under,
            end,
            word: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: None,
            made_with: None,
            carried: None,
            cost: None,
        }
    }

    fn store_receipt(
        &mut self,
        label: &str,
        at: u64,
        verb: &'static str,
        actor: Holder,
        under: Vec<Id>,
        end: ReceiptEnd,
        with_line: bool,
    ) -> Receipt {
        let receipt = self.make_receipt(label, at, verb, actor, under, end);
        let key = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
        let head = Draft::in_form(key, TABLE_RECEIPT, place(), &receipt).unwrap();
        let mut batch = Batch::new().put(head);
        if with_line {
            let line_key = RowKey::new(
                TABLE_RECEIPT_LINE,
                [receipt.id.0.to_stored(), id("row").to_stored()].concat(),
            );
            batch = batch.put(Draft::new(line_key, TABLE_RECEIPT_LINE, place(), vec![1]));
        }
        self.apply(batch);
        receipt
    }

    fn store_bulk_history(&mut self, count: usize, start_at: u64, verb: &'static str) {
        let actor = Holder::person(self.owner);
        let mut batch = Batch::new();
        for i in 0..count {
            let label = format!("old-history-{i}");
            let receipt = self.make_receipt(
                &label,
                start_at + i as u64,
                verb,
                actor,
                Vec::new(),
                ReceiptEnd::Applied,
            );
            let key = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
            let head = Draft::in_form(key, TABLE_RECEIPT, place(), &receipt).unwrap();
            batch = batch.put(head);
            if (i + 1) % 1000 == 0 {
                self.apply(batch);
                batch = Batch::new();
            }
        }
        if !batch.is_empty() {
            self.apply(batch);
        }
    }

    fn call_vault_receipts<T: Serialize>(
        &self,
        actor: PersonId,
        view: &dyn View,
        args: &T,
    ) -> Vec<u8> {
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Projected {
    at: Moment,
    receipt: ReceiptId,
    verb: Name,
}

fn project_verb<'a>(target: &'a str) -> impl FnMut(&Receipt) -> Option<Projected> + 'a {
    move |head: &Receipt| {
        (head.verb.as_str() == target).then(|| Projected {
            at: head.at,
            receipt: head.id,
            verb: head.verb.clone(),
        })
    }
}

#[test]
fn selective_collector_rejections_consume_neither_slot_nor_lookahead() {
    let mut bed = Bed::new();
    bed.keep_time_index();
    let owner = Holder::person(bed.owner);

    // Out-of-window heads at 99 and 501; inclusive endpoints at 100 and 500;
    // tied moments at 250; rejected heads before, between, and spanning multiple batches after.
    bed.store_receipt(
        "before",
        99,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    let m0 = bed.store_receipt(
        "at-from",
        100,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    for i in 0..8 {
        bed.store_receipt(
            &format!("rej-a-{i}"),
            110 + i,
            "notes.find",
            owner,
            vec![],
            ReceiptEnd::Applied,
            false,
        );
    }
    let m1 = bed.store_receipt(
        "tie-a",
        250,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    bed.store_receipt(
        "tie-rej",
        250,
        "notes.find",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    let m2 = bed.store_receipt(
        "tie-b",
        250,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    let m3 = bed.store_receipt(
        "tie-c",
        250,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    for i in 0..12 {
        bed.store_receipt(
            &format!("rej-b-{i}"),
            300 + i,
            "notes.find",
            owner,
            vec![],
            ReceiptEnd::Applied,
            false,
        );
    }
    let m4 = bed.store_receipt(
        "at-to",
        500,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    for i in 0..12 {
        bed.store_receipt(
            &format!("rej-tail-{i}"),
            500,
            "notes.find",
            owner,
            vec![],
            ReceiptEnd::Applied,
            false,
        );
    }
    bed.store_receipt(
        "after",
        501,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );

    let snap = bed.store.snapshot();
    let mut expected = vec![m0.clone(), m1.clone(), m2.clone(), m3.clone(), m4.clone()];
    expected.sort_by_key(|r| (r.at, r.id));

    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        let mut want = expected.clone();
        if order == ReceiptsOrder::Newest {
            want.reverse();
        }

        // Exact size match followed only by rejected heads must answer `next == None`.
        let counting = CountingView::new(&snap);
        let (all, next) = fold_receipt_range(
            &counting,
            Moment(100),
            Moment(500),
            order,
            None,
            want.len(),
            &mut project_verb("notes.save"),
        )
        .unwrap();
        assert_eq!(counting.head_scans(), 0);
        assert!(counting.seeks() >= 1);
        assert_eq!(next, None, "rejected tail must not consume lookahead");
        let got_ids: Vec<_> = all.iter().map(|p| p.receipt).collect();
        let want_ids: Vec<_> = want.iter().map(|r| r.id).collect();
        assert_eq!(got_ids, want_ids);

        // Paginate across ties with size = 2: rejected heads consume neither slot nor lookahead,
        // and only the last admitted item advances the cursor.
        let mut cursor = None;
        let mut collected = Vec::new();
        let mut pages = 0;
        loop {
            let page_view = CountingView::new(&snap);
            let (items, next_cursor) = fold_receipt_range(
                &page_view,
                Moment(100),
                Moment(500),
                order,
                cursor,
                2,
                &mut project_verb("notes.save"),
            )
            .unwrap();
            assert_eq!(page_view.head_scans(), 0);
            assert!(page_view.seeks() >= 1);
            assert!(items.len() <= 2);
            if let Some(c) = next_cursor {
                let last = items.last().expect("next cursor requires an admitted item");
                assert_eq!(
                    c,
                    ReceiptsCursor {
                        at: last.at,
                        receipt: last.receipt
                    }
                );
            }
            collected.extend(items);
            pages += 1;
            cursor = next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(pages, 3);
        let got_ids: Vec<_> = collected.iter().map(|p| p.receipt).collect();
        assert_eq!(got_ids, want_ids);
    }

    // Late arrival enters in (at, receipt) order on a new snapshot without mutating the old one.
    let late = bed.store_receipt(
        "late-middle",
        200,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    let snap_after = bed.store.snapshot();

    let (old_vals, _) = fold_receipt_range(
        &snap,
        Moment(100),
        Moment(500),
        ReceiptsOrder::Oldest,
        None,
        10,
        &mut project_verb("notes.save"),
    )
    .unwrap();
    assert!(!old_vals.iter().any(|p| p.receipt == late.id));

    let (new_vals, next) = fold_receipt_range(
        &snap_after,
        Moment(100),
        Moment(500),
        ReceiptsOrder::Oldest,
        None,
        10,
        &mut project_verb("notes.save"),
    )
    .unwrap();
    assert_eq!(next, None);
    assert_eq!(new_vals.len(), 6);
    assert_eq!(new_vals[1].receipt, late.id);

    // Inverted range `[500, 100]` and single-moment `[u64::MAX, u64::MAX]` behave cleanly.
    let empty_view = CountingView::new(&snap_after);
    let (empty, empty_next) = fold_receipt_range(
        &empty_view,
        Moment(500),
        Moment(100),
        ReceiptsOrder::Oldest,
        None,
        5,
        &mut project_verb("notes.save"),
    )
    .unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty_next, None);
    assert_eq!(empty_view.seeks(), 1);
    assert_eq!(empty_view.head_scans(), 0);

    let max_r = bed.store_receipt(
        "at-max",
        u64::MAX,
        "notes.save",
        owner,
        vec![],
        ReceiptEnd::Applied,
        false,
    );
    let max_snap = bed.store.snapshot();
    let (max_vals, max_next) = fold_receipt_range(
        &max_snap,
        Moment(u64::MAX),
        Moment(u64::MAX),
        ReceiptsOrder::Newest,
        None,
        2,
        &mut project_verb("notes.save"),
    )
    .unwrap();
    assert_eq!(max_next, None);
    assert_eq!(max_vals.len(), 1);
    assert_eq!(max_vals[0].receipt, max_r.id);
}

#[test]
fn missing_index_is_distinguished_by_fold_while_legacy_verb_keeps_fallback() {
    let mut bed = Bed::new();
    let owner = Holder::person(bed.owner);
    let grant = id("grant-a");

    bed.store_receipt(
        "r1",
        10,
        "gate.tick",
        owner,
        vec![grant],
        ReceiptEnd::Applied,
        false,
    );
    let r2 = bed.store_receipt(
        "r2",
        20,
        "notes.save",
        owner,
        vec![grant],
        ReceiptEnd::Applied,
        true,
    );
    bed.store_receipt(
        "r3",
        30,
        "notes.find",
        owner,
        vec![grant],
        ReceiptEnd::Applied,
        false,
    );
    let r4 = bed.store_receipt(
        "r4",
        40,
        "notes.save",
        owner,
        vec![grant],
        ReceiptEnd::Refused,
        true,
    );

    let unindexed = bed.store.snapshot();

    // `fold_receipt_range` must return `Err(ReceiptRangeError::MissingIndex)` without any table scan.
    let uv = CountingView::new(&unindexed);
    let err = fold_receipt_range(
        &uv,
        Moment(0),
        Moment(100),
        ReceiptsOrder::Oldest,
        None,
        5,
        &mut project_verb("notes.save"),
    )
    .unwrap_err();
    assert_eq!(err, ReceiptRangeError::MissingIndex);
    assert_eq!(
        uv.head_scans(),
        0,
        "fold_receipt_range must never fall back to a head scan"
    );
    assert_eq!(uv.seeks(), 0);
    assert_eq!(uv.missing_index_calls(), 1);

    // Even on an inverted range, missing index is still reported cleanly.
    let uv_inv = CountingView::new(&unindexed);
    let inv_err = fold_receipt_range(
        &uv_inv,
        Moment(100),
        Moment(0),
        ReceiptsOrder::Newest,
        None,
        5,
        &mut project_verb("notes.save"),
    )
    .unwrap_err();
    assert_eq!(inv_err, ReceiptRangeError::MissingIndex);
    assert_eq!(uv_inv.head_scans(), 0);

    // Now install the index and compare legacy + counted `vault.receipts` output bytes.
    bed.keep_time_index();
    let indexed = bed.store.snapshot();

    let legacy_ask = ReceiptsRecordAsk {
        from: Moment(0),
        to: Moment(100),
        after: None,
        under: Some(grant),
        order: ReceiptsOrder::Newest,
        size: Some(2),
    };
    let legacy_unindexed_view = CountingView::new(&unindexed);
    let legacy_unindexed_bytes =
        bed.call_vault_receipts(bed.owner, &legacy_unindexed_view, &legacy_ask);
    assert_eq!(
        legacy_unindexed_view.head_scans(),
        1,
        "legacy verb retains scan fallback"
    );

    let legacy_indexed_view = CountingView::new(&indexed);
    let legacy_indexed_bytes =
        bed.call_vault_receipts(bed.owner, &legacy_indexed_view, &legacy_ask);
    assert_eq!(legacy_indexed_view.head_scans(), 0);
    assert!(legacy_indexed_view.seeks() >= 1);
    assert_eq!(legacy_unindexed_bytes, legacy_indexed_bytes);

    let decoded_legacy: ReceiptsPage = postcard::from_bytes(&legacy_indexed_bytes).unwrap();
    let expected_first = ReceiptListed {
        at: r4.at,
        did: Did::Act,
        verb: r4.verb.clone(),
        actor: r4.actor,
        call: r4.call,
        outer: r4.outer,
        end: r4.end,
        receipt: r4.id,
    };
    assert_eq!(decoded_legacy.receipts[0], expected_first);

    let counted_ask = ReceiptsFilterAsk {
        from: Moment(0),
        to: Moment(100),
        after: None,
        under: Some(grant),
        order: ReceiptsOrder::Oldest,
        size: Some(1),
        acts_only: Some(true),
        actor: Some(owner),
        non_applied: Some(false),
    };
    let cu_view = CountingView::new(&unindexed);
    let cu_bytes = bed.call_vault_receipts(bed.owner, &cu_view, &counted_ask);
    assert_eq!(cu_view.head_scans(), 1);

    let ci_view = CountingView::new(&indexed);
    let ci_bytes = bed.call_vault_receipts(bed.owner, &ci_view, &counted_ask);
    assert_eq!(ci_view.head_scans(), 0);
    assert_eq!(cu_bytes, ci_bytes);

    let counted_page: ReceiptsCountedPage = postcard::from_bytes(&ci_bytes).unwrap();
    assert_eq!(counted_page.receipts.len(), 1);
    assert_eq!(counted_page.receipts[0].receipt, r2.id);
    assert_eq!(counted_page.next, Some(cursor_of(&r2)));
    assert_eq!(counted_page.upkeep, Some(1));

    // Non-owner reads nothing in either indexed or unindexed mode.
    let guest_view = CountingView::new(&indexed);
    let guest_bytes = bed.call_vault_receipts(bed.guest, &guest_view, &legacy_ask);
    assert_eq!(guest_view.seeks(), 0);
    assert_eq!(guest_view.candidates_fetched(), 0);
    assert_eq!(guest_view.head_scans(), 0);
    assert_eq!(
        postcard::from_bytes::<ReceiptsPage>(&guest_bytes).unwrap(),
        ReceiptsPage {
            receipts: Vec::new(),
            next: None,
        }
    );
}

#[derive(Debug)]
struct Witness {
    returned: usize,
    visited: usize,
    candidates_fetched: usize,
    head_scans: usize,
    seeks: usize,
    rows_read: u64,
    next: Option<ReceiptsCursor>,
    ids: Vec<ReceiptId>,
}

fn build_window_bed(old_history_count: usize) -> Bed {
    let mut bed = Bed::new();
    bed.keep_time_index();
    if old_history_count > 0 {
        bed.store_bulk_history(old_history_count, 1, "notes.save");
    }
    let owner = Holder::person(bed.owner);
    let machine = Holder::machine(id("machine-upkeep"));

    // Window [100_000, 100_500]: 40 heads with a mix of upkeep, rejected reads, dense matches,
    // and sparse matches so batches fetch rejected heads and discarded tails.
    for i in 0..40u64 {
        let at = 100_000 + i * 10;
        let (verb, actor, with_line) = if i % 9 == 4 {
            ("notes.rare", owner, true)
        } else if i % 4 == 1 {
            ("notes.save", owner, true)
        } else if i % 5 == 0 {
            ("gate.tick", machine, false)
        } else {
            ("notes.find", owner, false)
        };
        bed.store_receipt(
            &format!("win-{i}"),
            at,
            verb,
            actor,
            Vec::new(),
            ReceiptEnd::Applied,
            with_line,
        );
    }
    bed
}

fn run_selective_witness(
    snap: &Snapshot,
    target_verb: &str,
    order: ReceiptsOrder,
    size: usize,
) -> Witness {
    let view = CountingView::new(snap);
    let before_rows = rows_read();
    let mut visited = 0usize;
    let mut project = project_verb(target_verb);
    let (items, next) = fold_receipt_range(
        &view,
        Moment(100_000),
        Moment(100_500),
        order,
        None,
        size,
        &mut |head| {
            visited += 1;
            project(head)
        },
    )
    .unwrap();
    let delta_rows = rows_read() - before_rows;
    Witness {
        returned: items.len(),
        visited,
        candidates_fetched: view.candidates_fetched(),
        head_scans: view.head_scans(),
        seeks: view.seeks(),
        rows_read: delta_rows,
        next,
        ids: items.into_iter().map(|p| p.receipt).collect(),
    }
}

fn print_witness(case: &str, history: &str, w: &Witness) {
    println!(
        "cost_witness case={case} history={history} returned={} candidates_fetched={} head_scans={} seeks={} rows_read={}",
        w.returned, w.candidates_fetched, w.head_scans, w.seeks, w.rows_read
    );
}

#[test]
fn public_cost_witness_with_and_without_old_out_of_window_history() {
    let without_bed = build_window_bed(0);
    let without_snap = without_bed.store.snapshot();
    drop(without_bed);

    let with_bed = build_window_bed(20_000);
    let with_snap = with_bed.store.snapshot();

    for (case, verb, order, size) in [
        (
            "selective_dense_oldest",
            "notes.save",
            ReceiptsOrder::Oldest,
            3,
        ),
        (
            "selective_dense_newest",
            "notes.save",
            ReceiptsOrder::Newest,
            3,
        ),
        (
            "selective_sparse_oldest",
            "notes.rare",
            ReceiptsOrder::Oldest,
            2,
        ),
        (
            "selective_sparse_newest",
            "notes.rare",
            ReceiptsOrder::Newest,
            2,
        ),
    ] {
        let w_none = run_selective_witness(&without_snap, verb, order, size);
        let w_old = run_selective_witness(&with_snap, verb, order, size);
        print_witness(case, "without_old_history", &w_none);
        print_witness(case, "with_20000_old_history", &w_old);

        assert_eq!(w_none.ids, w_old.ids, "{case}: identical projected items");
        assert_eq!(w_none.next, w_old.next, "{case}: identical cursor");
        assert_eq!(
            w_none.head_scans, 0,
            "{case}: zero full head scans without history"
        );
        assert_eq!(
            w_old.head_scans, 0,
            "{case}: zero full head scans with old history"
        );
        assert!(w_none.seeks >= 1, "{case}: at least one index seek");
        assert_eq!(
            w_none.seeks, w_old.seeks,
            "{case}: seek count must stay flat as out-of-window history grows"
        );
        assert_eq!(
            w_none.candidates_fetched, w_old.candidates_fetched,
            "{case}: fetched candidate rows (whole batches including discarded tails) must stay flat"
        );
        assert!(
            w_old.candidates_fetched > w_old.returned,
            "{case}: fetched candidates ({}) counted independently of returned ({})",
            w_old.candidates_fetched,
            w_old.returned
        );
        if w_old.next.is_some() {
            assert!(
                w_old.candidates_fetched > w_old.visited,
                "{case}: fetched candidates ({}) must include discarded batch tails beyond visited ({})",
                w_old.candidates_fetched,
                w_old.visited
            );
        }
    }

    // Also witness `vault.receipts` counted filtered query with vs without 20,000 old heads.
    let ask = ReceiptsFilterAsk {
        from: Moment(100_000),
        to: Moment(100_500),
        after: None,
        under: None,
        order: ReceiptsOrder::Newest,
        size: Some(3),
        acts_only: Some(true),
        actor: None,
        non_applied: Some(false),
    };
    let v_none = CountingView::new(&without_snap);
    let r_none_before = rows_read();
    let b_none = with_bed.call_vault_receipts(with_bed.owner, &v_none, &ask);
    let r_none = rows_read() - r_none_before;
    let p_none: ReceiptsCountedPage = postcard::from_bytes(&b_none).unwrap();

    let v_old = CountingView::new(&with_snap);
    let r_old_before = rows_read();
    let b_old = with_bed.call_vault_receipts(with_bed.owner, &v_old, &ask);
    let r_old = rows_read() - r_old_before;
    let p_old: ReceiptsCountedPage = postcard::from_bytes(&b_old).unwrap();

    println!(
        "cost_witness case=vault_receipts_counted_newest history=without_old_history returned={} candidates_fetched={} head_scans={} seeks={} rows_read={}",
        p_none.receipts.len(),
        v_none.candidates_fetched(),
        v_none.head_scans(),
        v_none.seeks(),
        r_none
    );
    println!(
        "cost_witness case=vault_receipts_counted_newest history=with_20000_old_history returned={} candidates_fetched={} head_scans={} seeks={} rows_read={}",
        p_old.receipts.len(),
        v_old.candidates_fetched(),
        v_old.head_scans(),
        v_old.seeks(),
        r_old
    );

    assert_eq!(b_none, b_old);
    assert_eq!(v_none.head_scans(), 0);
    assert_eq!(v_old.head_scans(), 0);
    assert_eq!(v_none.seeks(), v_old.seeks());
    assert_eq!(v_none.candidates_fetched(), v_old.candidates_fetched());
    assert!(v_old.candidates_fetched() > p_old.receipts.len());
}

#[derive(Clone, Debug)]
struct PropRow {
    at: u64,
    keep: bool,
}

#[derive(Clone, Debug)]
struct PropCase {
    rows: Vec<PropRow>,
    from: u64,
    to: u64,
    newest: bool,
    size: usize,
    after_choice: Option<usize>,
}

fn moment_strat() -> impl Strategy<Value = u64> {
    prop_oneof![
        1 => Just(0u64),
        1 => Just(u64::MAX),
        8 => 0u64..12,
    ]
}

fn prop_case() -> impl Strategy<Value = PropCase> {
    (
        prop::collection::vec((moment_strat(), any::<bool>()), 0..24),
        moment_strat(),
        moment_strat(),
        any::<bool>(),
        1usize..=6,
        prop::option::of(0usize..24),
    )
        .prop_map(|(rows, from, to, newest, size, after_choice)| PropCase {
            rows: rows
                .into_iter()
                .map(|(at, keep)| PropRow { at, keep })
                .collect(),
            from,
            to,
            newest,
            size,
            after_choice,
        })
}

#[test]
fn property_fold_receipt_range_matches_oracle_across_orders_ties_bounds_and_predicates() {
    let _guard = SERIAL.lock().unwrap();
    let held = proofs_harness::hold("fold_receipt_range_oracle", prop_case(), |case| {
        let (store, mut handle) = Store::open_in_memory();
        handle.keep_index(receipt_index());
        let owner = Holder::person(person("prop-owner"));

        let mut stored = Vec::with_capacity(case.rows.len());
        let mut batch = Batch::new();
        for (i, row) in case.rows.iter().enumerate() {
            let label = format!("p-{i}");
            let verb = if row.keep { "notes.keep" } else { "notes.skip" };
            let receipt = Receipt {
                id: ReceiptId(id(&label)),
                call: CallId(id(&format!("call-{label}"))),
                verb: Name::new(verb),
                actor: owner,
                for_whom: owner,
                place: place(),
                at: Moment(row.at),
                machine: id("machine"),
                under: Vec::new(),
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
            let draft = Draft::in_form(key, TABLE_RECEIPT, place(), &receipt).unwrap();
            batch = batch.put(draft);
            stored.push(receipt);
        }
        if !batch.is_empty() {
            let stamp = Stamp {
                who: id("who"),
                when: Moment(1),
                basis: id("basis"),
                machine: id("machine"),
            };
            handle.apply(Change::from_batch(batch, &stamp)).unwrap();
        }
        let snap = store.snapshot();

        let order = if case.newest {
            ReceiptsOrder::Newest
        } else {
            ReceiptsOrder::Oldest
        };
        let initial_after = case
            .after_choice
            .and_then(|idx| stored.get(idx % stored.len().max(1)))
            .map(cursor_of);

        let cmp = |a: (Moment, ReceiptId), b: (Moment, ReceiptId)| match order {
            ReceiptsOrder::Oldest => a.cmp(&b),
            ReceiptsOrder::Newest => b.cmp(&a),
        };

        let mut oracle: Vec<Receipt> = stored
            .iter()
            .filter(|r| case.from <= r.at.0 && r.at.0 <= case.to)
            .filter(|r| initial_after.is_none_or(|c| cmp((r.at, r.id), (c.at, c.receipt)).is_gt()))
            .filter(|r| r.verb.as_str() == "notes.keep")
            .cloned()
            .collect();
        oracle.sort_by(|a, b| cmp((a.at, a.id), (b.at, b.id)));

        let mut cursor = initial_after;
        let mut got = Vec::new();
        loop {
            let cv = CountingView::new(&snap);
            let (page, next) = fold_receipt_range(
                &cv,
                Moment(case.from),
                Moment(case.to),
                order,
                cursor,
                case.size,
                &mut |head| (head.verb.as_str() == "notes.keep").then_some(cursor_of(head)),
            )
            .map_err(|e| format!("unexpected error: {e:?}"))?;
            if cv.head_scans() != 0 {
                return Err(format!("head_scans was {}", cv.head_scans()));
            }
            if cv.seeks() == 0 {
                return Err("expected at least one indexed_range seek".into());
            }
            if page.len() > case.size {
                return Err(format!(
                    "page len {} exceeded size {}",
                    page.len(),
                    case.size
                ));
            }
            if let Some(next_c) = next {
                if page.len() != case.size {
                    return Err(format!(
                        "next cursor returned on short page len {}",
                        page.len()
                    ));
                }
                if page.last().copied() != Some(next_c) {
                    return Err("next cursor did not match last admitted item".into());
                }
            }
            got.extend(page);
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }

        let want: Vec<ReceiptsCursor> = oracle.iter().map(cursor_of).collect();
        if got != want {
            return Err(format!("got {got:?} != want {want:?}"));
        }
        Ok(())
    });
    assert!(held.is_ok(), "{held:?}");
}
