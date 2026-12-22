//! `vault.receipts` read by Grant: the optional `under` filter, its pages and
//! its Owners-only answer, against the verb as the core registers it.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate_bodies::core_body::part_b::vault::{
    RECEIPTS_PAGE, ReceiptsAsk, ReceiptsByGrantAsk, ReceiptsPage,
};
use core_gate_bodies::core_body::{self};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CallId, CoreFacts, Receipt, ReceiptEnd, ReceiptId, Times};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use core_store::{Store, WriteHandle};
use serde::Serialize;

const TABLE_RECEIPT: Name = Name::new("gate.receipt");

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.receipts_by_grant"), &[label.as_bytes()])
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

    fn call_bytes<T: Serialize>(&self, actor: PersonId, act: &str, args: &T) -> Vec<u8> {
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
        let answer = (verb.run)(&cx, &self.store.snapshot(), &frame.encode(), &facts).unwrap();
        answer.output
    }

    fn call<T: Serialize>(&self, actor: PersonId, act: &str, args: &T) -> ReceiptsPage {
        postcard::from_bytes(&self.call_bytes(actor, act, args)).unwrap()
    }
}

fn listed(page: &ReceiptsPage) -> Vec<ReceiptId> {
    page.receipts.iter().map(|r| r.receipt).collect()
}

#[test]
fn filter_by_grant_returns_only_receipts_under_that_grant() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let g1 = id("grant one");
    let g2 = id("grant two");
    bed.store_receipt("g2 only", 2_000, vec![g2]);
    let first = bed.store_receipt("g1 early", 1_000, vec![g1]);
    let both = bed.store_receipt("both", 3_000, vec![g1, g2]);
    bed.store_receipt("none", 4_000, Vec::new());
    let second = bed.store_receipt("g1 later", 1_500, vec![g1]);
    let ask = ReceiptsByGrantAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
        under: Some(g1),
    };
    let page = bed.call(owner, "by grant", &ask);
    assert_eq!(listed(&page), vec![first.id, second.id, both.id]);
    assert_eq!(page.next, None);
}

#[test]
fn unfiltered_and_legacy_asks_return_identical_pages() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let g1 = id("grant one");
    let g2 = id("grant two");
    let a = bed.store_receipt("a", 1_000, vec![g1]);
    let b = bed.store_receipt("b", 2_000, vec![g2]);
    let c = bed.store_receipt("c", 3_000, vec![g1, g2]);
    let d = bed.store_receipt("d", 4_000, Vec::new());
    bed.store_receipt("outside", 9_000, vec![g1]);
    let by_grant = ReceiptsByGrantAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
        under: None,
    };
    let legacy = ReceiptsAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
    };
    let new_bytes = bed.call_bytes(owner, "unfiltered", &by_grant);
    let old_bytes = bed.call_bytes(owner, "legacy", &legacy);
    assert_eq!(new_bytes, old_bytes);
    let page: ReceiptsPage = postcard::from_bytes(&new_bytes).unwrap();
    assert_eq!(listed(&page), vec![a.id, b.id, c.id, d.id]);
    assert_eq!(page.next, None);
}

#[test]
fn pagination_and_page_cap_hold_inside_the_grant_filter() {
    let owner = person("owner");
    let mut bed = Bed::new(owner, &[]);
    let g1 = id("grant one");
    let g2 = id("grant two");
    let mut want: Vec<ReceiptId> = Vec::new();
    for n in 0..RECEIPTS_PAGE + 3 {
        let at = 1_000 + 2 * n as u64;
        let r = bed.store_receipt(&format!("g1 {n}"), at, vec![g1]);
        want.push(r.id);
        bed.store_receipt(&format!("g2 {n}"), at + 1, vec![g2]);
    }
    let ask = ReceiptsByGrantAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
        under: Some(g1),
    };
    let first = bed.call(owner, "page one", &ask);
    assert_eq!(first.receipts.len(), RECEIPTS_PAGE);
    assert!(first.next.is_some());
    assert_eq!(listed(&first), want[..RECEIPTS_PAGE].to_vec());
    let second_ask = ReceiptsByGrantAsk {
        after: first.next,
        ..ask
    };
    let second = bed.call(owner, "page two", &second_ask);
    assert_eq!(second.receipts.len(), 3);
    assert_eq!(second.next, None);
    assert_eq!(listed(&second), want[RECEIPTS_PAGE..].to_vec());
    let mut joined = listed(&first);
    joined.extend(listed(&second));
    assert_eq!(joined, want);
}

#[test]
fn a_non_owner_gets_an_empty_page_even_with_a_grant_filter() {
    let owner = person("owner");
    let bob = person("bob");
    let mut bed = Bed::new(owner, &[bob]);
    let g1 = id("grant one");
    bed.store_receipt("g1 only", 1_000, vec![g1]);
    let ask = ReceiptsByGrantAsk {
        from: Moment(500),
        to: Moment(5_000),
        after: None,
        under: Some(g1),
    };
    let page = bed.call(bob, "not owner", &ask);
    assert_eq!(
        page,
        ReceiptsPage {
            receipts: Vec::new(),
            next: None
        }
    );
}

#[test]
fn the_receipts_ask_form_is_walked_as_receipts_by_grant_ask() {
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    assert_eq!(walked.twice(), Vec::<Name>::new());
    let found: Vec<&Walked> = walked
        .0
        .iter()
        .filter(|(name, _)| name.as_str() == "vault.receipts_ask")
        .map(|(_, form)| form)
        .collect();
    assert_eq!(found.len(), 1);
    let want = Walked::Form(std::any::type_name::<
        core_gate_bodies::core_body::part_b::vault::ReceiptsFilterAsk,
    >());
    assert_eq!(found[0], &want);
}
