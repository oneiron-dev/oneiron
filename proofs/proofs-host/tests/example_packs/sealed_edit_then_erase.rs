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
    let hits: Vec<SearchHit> = vault.owner(SEARCH, &SearchQuery { words: Some(word.into()), vector: None, tables: Vec::new(), limit: 0 }, home());
    hits.into_iter().map(|hit| hit.key).collect()
}

/// The promise "an entity that is shown is found by the words that stand": a leaflet reads "the heron stands
/// zebra-quartz", the last word by an edit written from a page. The page is redacted (the edit is sealed and the
/// leaflet leaves the index), then erased (the sealed edit goes). After the ticks the leaflet is found by "heron"
/// again, and no table of the vault holds the word of the edit that went.
#[test]
fn a_leaflet_whose_sealed_edit_goes_with_the_erase_of_its_source_is_found_again_by_its_standing_words() {
    let mut vault = vault();
    let page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a sighting".into() }, home());
    let page = record_key(RecordId(page));
    let put = PutEntityInput { kind: kinds::LEAFLET, origin: b"leaflet/heron".to_vec(), label: "field notes".into(), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let leaflet: RowKey = owner(&mut vault, PUT_ENTITY, &put);
    let entity = EntityId(Id::from_stored(&leaflet.key).expect("an entity's key is its id"));
    let edit = |offset: usize, insert: &str, written_from: Vec<RowKey>| EditDocumentInput { entity, offset, remove: 0, insert: insert.into(), source: Source::UserStated, written_from };
    let _: RowKey = owner(&mut vault, EDIT_DOCUMENT, &edit(0, "the heron stands", Vec::new()));
    let _: RowKey = owner(&mut vault, EDIT_DOCUMENT, &edit(16, " zebra-quartz", vec![page.clone()]));
    assert_eq!((found(&mut vault, "heron"), found(&mut vault, "zebra-quartz")), (vec![leaflet.clone()], vec![leaflet.clone()]), "the leaflet is found by the words of both edits");

    let redacted = vault.owner_frame(REDACT, frame(&Redaction { key: page.clone(), text: "taken back".into() }), home());
    vault.done_or_confirmed(redacted, &REDACT);
    assert!(found(&mut vault, "heron").is_empty() && found(&mut vault, "zebra-quartz").is_empty(), "while one edit is sealed the leaflet is found by no word");

    vault.erase(&page, home());
    vault.ticks(8);
    assert_eq!(found(&mut vault, "heron"), [leaflet], "after the erase and the ticks the leaflet is found by the words that stand");
    assert!(found(&mut vault, "zebra-quartz").is_empty(), "and by no word of the edit that went");
    assert_eq!(vault.tables_holding(b"zebra-quartz"), Vec::<String>::new(), "no table of the vault holds the word of the erased edit");
}
