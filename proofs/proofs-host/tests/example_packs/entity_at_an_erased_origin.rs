//! An entity put again at an erased origin through the Gate's door (ENTRES-N6; the key an erase closed stays closed
//! for good), and the archived reads: the `library` pack's topic, written from a page.

use super::home;
use super::library::{TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{ClaimId, EntityId, RecordId, TABLE_ENTITY, claim_key, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::refused;

fn topic(page: Id, text: &str) -> TopicArgs {
    TopicArgs { name: "a topic".into(), text: text.into(), page, made_up_view: false }
}
