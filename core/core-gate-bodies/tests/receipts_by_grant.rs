//! `vault.receipts` read by Grant: the optional `under` filter, its pages and
//! its Owners-only answer, against the verb as the core registers it.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate_bodies::core_body::part_b::vault::ReceiptsPage;
use core_gate_bodies::core_body::{self};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CoreFacts, ReceiptId, Times};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Stamp};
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
        folded.grant = grant.into();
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
        let grant_basis = if core_grant::is_owner(actor, &self.folded.grant, &self.folded.people) {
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
