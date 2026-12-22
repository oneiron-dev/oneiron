//! `vault.receipts` newest first and in a page of the size asked (`ReceiptsRecordAsk`): its
//! order and cursor, its bound, its Owners-only answer, and the older forms answering as before.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_bodies::core_body::part_b::vault::{
    Did, RECEIPTS_PAGE, ReceiptListed, ReceiptsAsk, ReceiptsByGrantAsk, ReceiptsCursor,
    ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk,
};
use core_gate_bodies::core_body::part_b::words::INPUT_UNREADABLE;
use core_gate_bodies::core_body::{self};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CallId, CoreFacts, Receipt, ReceiptEnd, ReceiptId, Times};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use core_store::{Store, WriteHandle};
use serde::Serialize;

const TABLE_RECEIPT: Name = Name::new("gate.receipt");

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.vault_record_newest_first"),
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
    store: Store,
    handle: WriteHandle,
    folded: Folded,
    tables: core_pack::Tables,
    owner: PersonId,
    clock: u64,
}

impl Bed {
    fn new(owner: PersonId, others: &[PersonId]) -> Self {
        let (store, handle) = Store::open_in_memory();
        let mut folded = Folded::empty();
        folded.people.admit(owner, PersonKind::Human);
        for other in others {
            folded.people.admit(*other, PersonKind::Human);
        }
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

    /// The answer of `vault.receipts` as the core registers it: its output bytes, or its refusal.
    fn answer<T: Serialize>(
        &self,
        actor: PersonId,
        act: &str,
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
            actor: Holder::person(actor),
            for_whom: Holder::person(actor),
            place: place(),
            settings,
            at,
            act: id(act),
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
        (verb.run)(&cx, &self.store.snapshot(), &frame.encode(), &facts).map(|a| a.output)
    }

    fn page<T: Serialize>(&self, actor: PersonId, act: &str, args: &T) -> ReceiptsPage {
        postcard::from_bytes(&self.answer(actor, act, args).unwrap()).unwrap()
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

/// The bytes of a last page of these receipts, every field as the list gives a stored read.
fn page_bytes(receipts: &[&Receipt]) -> Vec<u8> {
    let receipts = receipts
        .iter()
        .map(|r| ReceiptListed {
            at: r.at,
            did: Did::Read,
            verb: r.verb.clone(),
            actor: r.actor,
            call: r.call,
            outer: r.outer,
            end: r.end,
            receipt: r.id,
        })
        .collect();
    postcard::to_allocvec(&ReceiptsPage {
        receipts,
        next: None,
    })
    .unwrap()
}

/// Three receipts stored at one moment; their ids, the smallest first.
fn three_at_one_moment(bed: &mut Bed, at: u64) -> Vec<ReceiptId> {
    let mut ids: Vec<ReceiptId> = ["one", "two", "three"]
        .iter()
        .map(|label| bed.store_receipt(label, at, Vec::new()).id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn newest_first_pages_one_moment_by_the_largest_receipt_id_first() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let mut want = three_at_one_moment(&mut bed, 2_000);
    want.reverse();
    let ask = record(1_000, 3_000, ReceiptsOrder::Newest, Some(2));
    let first = bed.page(owner, "page one", &ask);
    assert_eq!(listed(&first), want[..2].to_vec());
    assert!(first.receipts.iter().all(|r| r.at == Moment(2_000)));
    assert_eq!(first.next, Some(cursor_of(first.receipts.last().unwrap())));
    let second_ask = ReceiptsRecordAsk {
        after: first.next,
        ..ask
    };
    let second = bed.page(owner, "page two", &second_ask);
    assert_eq!(listed(&second), want[2..].to_vec());
    assert_eq!(second.next, None);
}

#[test]
fn oldest_first_pages_the_size_asked_by_the_smallest_receipt_id_first() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let want = three_at_one_moment(&mut bed, 2_000);
    let ask = record(1_000, 3_000, ReceiptsOrder::Oldest, Some(2));
    let first = bed.page(owner, "page one", &ask);
    assert_eq!(listed(&first), want[..2].to_vec());
    assert_eq!(first.next, Some(cursor_of(first.receipts.last().unwrap())));
    let second_ask = ReceiptsRecordAsk {
        after: first.next,
        ..ask
    };
    let second = bed.page(owner, "page two", &second_ask);
    assert_eq!(listed(&second), want[2..].to_vec());
    assert_eq!(second.next, None);
}

#[test]
fn a_later_receipt_stored_between_pages_repeats_nothing_of_the_first_page() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let mut want = three_at_one_moment(&mut bed, 2_000);
    want.reverse();
    let ask = record(1_000, 9_000, ReceiptsOrder::Newest, Some(2));
    let first = bed.page(owner, "page one", &ask);
    assert_eq!(listed(&first), want[..2].to_vec());
    let later = bed.store_receipt("later", 5_000, Vec::new());
    let second_ask = ReceiptsRecordAsk {
        after: first.next,
        ..ask
    };
    let second = bed.page(owner, "page two", &second_ask);
    assert_eq!(listed(&second), want[2..].to_vec());
    assert_eq!(second.next, None);
    let first_ids = listed(&first);
    assert!(listed(&second).iter().all(|r| !first_ids.contains(r)));
    // The later receipt is in the stretch: a new walk lists it first.
    let again = bed.page(owner, "page one again", &ask);
    assert_eq!(listed(&again), vec![later.id, want[0]]);
}

#[test]
fn a_page_of_size_zero_is_refused_as_a_bad_form_and_one_is_the_least() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let mut want = three_at_one_moment(&mut bed, 2_000);
    for order in [ReceiptsOrder::Oldest, ReceiptsOrder::Newest] {
        let zero = bed.answer(owner, "size zero", &record(1_000, 3_000, order, Some(0)));
        assert_eq!(zero.map_err(|refused| refused.word), Err(INPUT_UNREADABLE));
    }
    let one = bed.page(
        owner,
        "size one",
        &record(1_000, 3_000, ReceiptsOrder::Newest, Some(1)),
    );
    want.reverse();
    assert_eq!(listed(&one), want[..1].to_vec());
    assert!(one.next.is_some());
}

#[test]
fn a_size_past_the_cap_gives_at_most_a_full_page_and_a_cursor_to_the_rest() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let mut want: Vec<ReceiptId> = (0..RECEIPTS_PAGE + 3)
        .map(|n| {
            bed.store_receipt(&format!("r{n}"), 1_000 + n as u64, Vec::new())
                .id
        })
        .collect();
    want.reverse();
    let ask = record(0, u64::MAX, ReceiptsOrder::Newest, Some(RECEIPTS_PAGE + 25));
    let first = bed.page(owner, "page one", &ask);
    assert_eq!(first.receipts.len(), RECEIPTS_PAGE);
    assert!(first.next.is_some());
    assert_eq!(listed(&first), want[..RECEIPTS_PAGE].to_vec());
    let no_size = record(0, u64::MAX, ReceiptsOrder::Newest, None);
    assert_eq!(bed.page(owner, "no size", &no_size), first);
    let rest_ask = ReceiptsRecordAsk {
        after: first.next,
        ..ask
    };
    let rest = bed.page(owner, "page two", &rest_ask);
    assert_eq!(listed(&rest), want[RECEIPTS_PAGE..].to_vec());
    assert_eq!(rest.next, None);
}

#[test]
fn a_non_owner_gets_an_empty_page_newest_first_and_sized_too() {
    let owner = person("owner");
    let bob = person("bob");
    let mut bed = Bed::new(owner, &[bob]);
    three_at_one_moment(&mut bed, 2_000);
    let ask = record(1_000, 3_000, ReceiptsOrder::Newest, Some(2));
    let empty = ReceiptsPage {
        receipts: Vec::new(),
        next: None,
    };
    assert_eq!(bed.page(bob, "not owner", &ask), empty);
    assert_eq!(bed.page(owner, "owner", &ask).receipts.len(), 2);
}

#[test]
fn the_older_forms_answer_oldest_first_byte_for_byte_as_before() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let g1 = id("grant one");
    let late = bed.store_receipt("late", 3_000, vec![g1]);
    let early = bed.store_receipt("early", 1_000, Vec::new());
    let middle = bed.store_receipt("middle", 2_000, vec![g1]);
    bed.store_receipt("outside", 9_000, vec![g1]);
    let legacy = ReceiptsAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
    };
    let by_grant = ReceiptsByGrantAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
        under: None,
    };
    let want = page_bytes(&[&early, &middle, &late]);
    assert_eq!(bed.answer(owner, "legacy", &legacy), Ok(want.clone()));
    assert_eq!(bed.answer(owner, "by grant", &by_grant), Ok(want.clone()));
    let oldest = record(500, 5_000, ReceiptsOrder::Oldest, None);
    assert_eq!(bed.answer(owner, "record", &oldest), Ok(want));
    // After a cursor, and under a Grant, the older forms still list the oldest first.
    let rest = page_bytes(&[&middle, &late]);
    let legacy_after = ReceiptsAsk {
        after: Some(ReceiptsCursor {
            at: early.at,
            receipt: early.id,
        }),
        ..legacy
    };
    assert_eq!(
        bed.answer(owner, "legacy after", &legacy_after),
        Ok(rest.clone())
    );
    let under = ReceiptsByGrantAsk {
        under: Some(g1),
        ..by_grant
    };
    assert_eq!(bed.answer(owner, "under", &under), Ok(rest));
}

#[test]
fn the_grant_filter_holds_newest_first_across_pages() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let g1 = id("grant one");
    let g2 = id("grant two");
    let early = bed.store_receipt("g1 early", 1_000, vec![g1]);
    bed.store_receipt("g2 only", 2_000, vec![g2]);
    let both = bed.store_receipt("both", 3_000, vec![g1, g2]);
    bed.store_receipt("none", 4_000, Vec::new());
    let later = bed.store_receipt("g1 later", 3_500, vec![g1]);
    let ask = ReceiptsRecordAsk {
        under: Some(g1),
        ..record(500, 5_000, ReceiptsOrder::Newest, Some(2))
    };
    let first = bed.page(owner, "page one", &ask);
    assert_eq!(listed(&first), vec![later.id, both.id]);
    assert_eq!(first.next, Some(cursor_of(first.receipts.last().unwrap())));
    let second_ask = ReceiptsRecordAsk {
        after: first.next,
        ..ask
    };
    let second = bed.page(owner, "page two", &second_ask);
    assert_eq!(listed(&second), vec![early.id]);
    assert_eq!(second.next, None);
}
