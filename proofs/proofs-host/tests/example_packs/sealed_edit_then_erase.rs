//! An Entity one of whose edits is SEALED and then goes, through the Gate (the second reading of the second fan-out
//! run, MED 3): the commit of the erase owes the entity's index entry (`memory.index.owed`), the commit check takes
//! that marker from the core's body, and the tick drains it. Nothing by hand: call, confirm, tick, search.

use super::library::{PageArgs, kinds, verbs};
use super::memory_from_a_body::vault;
use super::home;
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, REDACT, Redaction, SEARCH, SearchHit, SearchQuery};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityId, RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use proofs_host::{Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The frame of one of Memory's own verbs: the verb reads its place from the input.
pub(super) fn frame<T: Serialize>(args: &T) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// One of Memory's own verbs called by the Owner and done: its output.
pub(super) fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), frame(args), home()), &verb).0)
}

fn found(vault: &mut Vault, word: &str) -> Vec<RowKey> {
    // A read acts at the call's place and names none in its input.
    let query = SearchQuery {
        words: Some(word.into()),
        vector: None,
        tables: Vec::new(),
        limit: 0,
        inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = vault.owner(SEARCH, &query, home());
    hits.into_iter().map(|hit| hit.key).collect()
}
