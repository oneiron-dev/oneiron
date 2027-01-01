//! Document verbs on a page owned by another pack.

mod bundle;
mod fixture;
mod layout_line;
mod mend;
mod text_door;

use core_gate::types::Receipt;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use fixture::{home, pages, read, vault};
use pack_document_editing::{
    PACK, body, declaration,
    forms::{self, *},
    keys, kinds, verbs, words,
};
use proofs_host::{LetIn, Vault, decode, done, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";
const DUSK: &str = "the heron stood in the shallows at dusk";

fn page(v: &mut Vault, name: &str, text: &str) -> DocumentId {
    pages::write(v, pages::PAGE, name, text, vec![])
}

fn tree(
    v: &mut Vault,
    entity: EntityId,
    archived: bool,
) -> (Version, Vec<ForkSeen>, Vec<HeadMoveSeen>) {
    let args = ReadArgs::Tree { entity, archived };
    let DocumentSeen::Tree {
        head,
        forks,
        head_moves,
        ..
    } = v.owner(verbs::READ, &args, home())
    else {
        panic!("tree")
    };
    (head, forks, head_moves)
}

fn fork_args(head: DocumentId, proposal: Option<Id>, reason: Option<&str>) -> ForkArgs {
    ForkArgs {
        entity: head.entity,
        at: None,
        proposal,
        reason: reason.map(str::to_owned),
    }
}

fn rewrite_args(entity: EntityId, text: &str, proposal: Option<Id>) -> RewriteArgs {
    RewriteArgs {
        entity,
        at: None,
        text: text.into(),
        proposal,
        reason: None,
        sources: vec![],
    }
}

fn proposal(fork: &Forked) -> AcceptArgs {
    AcceptArgs::Proposal {
        entity: fork.fork.entity,
        proposal: fork.proposal,
        how: AcceptHow::Merge,
        each: vec![],
    }
}

fn edit(
    v: &mut Vault,
    who: Option<&LetIn>,
    document: DocumentId,
    placement: Placement,
    quote: &str,
    text: &str,
) -> EditArgs {
    let original = read(v, document).text;
    let start = original[..original.find(quote).unwrap()].chars().count() as u32;
    let end = start + quote.chars().count() as u32;
    let make = AnchorArgs::Make {
        document,
        at: None,
        start,
        end,
    };
    let AnchorSeen::Made(anchor) = v.done_by(who.map(|p| p.key), verbs::ANCHOR, &make, home())
    else {
        panic!("anchor on {quote}")
    };
    assert_eq!(anchor.quote, quote);
    let change = AnchoredEdit {
        placement,
        anchor,
        text: text.into(),
    };
    EditArgs {
        document,
        edits: vec![change],
        sources: vec![],
    }
}

fn dusk_edit(v: &mut Vault, document: DocumentId) -> EditArgs {
    edit(
        v,
        None,
        document,
        Placement::ReplaceQuotedSpan,
        "dawn",
        "dusk",
    )
}

fn entity_key(entity: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.id())
}

// Stop at the committing tick. Later cleanup must not be able to satisfy the erase checks.
fn erase(v: &mut Vault, key: &RowKey) -> Receipt {
    v.erase_confirmed(key, home());
    (0..8)
        .find_map(|_| v.ticks(1).into_iter().find(|r| r.changed.contains(key)))
        .expect("erase committed in eight ticks")
}

fn erase_with_body_off(v: &mut Vault, key: &RowKey, markers: &[&[u8]]) -> Receipt {
    let off = v.owner_answer(
        core_pack::verbs::SWITCH_OFF,
        &PACK,
        core_vault::log::log_place(),
    );
    done(off, &core_pack::verbs::SWITCH_OFF);
    let receipt = erase(v, key);
    for marker in markers {
        assert!(
            v.tables_holding(marker).is_empty(),
            "row still holds {marker:?}"
        );
        assert!(
            v.large_bytes_holding(marker).is_empty(),
            "blob still holds {marker:?}"
        );
    }
    receipt
}

include!("gate.rs");
