//! What the tests of this binary share: the vault with the lens pack and the notes pack, two places, a note.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_notes::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("lens.test");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// Another world: a person who reaches it does not reach `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A rooted vault with the lens pack and the notes pack installed by the core's verb and a tick.
pub fn vault() -> Vault {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(pack_notes::declaration(), pack_notes::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&pack_notes::declaration());
    vault
}

/// The same vault with the test's own pack of pages: a row whose text can be written again.
pub fn vault_with_pages() -> Vault {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(crate::pages::declaration(), crate::pages::PagesBody);
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&crate::pages::declaration());
    vault
}

/// A note put through the notes pack's verb by `who` (none: the Owner) at `place`: the key of its record.
pub fn note(vault: &mut Vault, who: Option<KeyHandle>, place: Place, text: &str) -> RowKey {
    let put: PutOutput = vault.done_by(who, pack_notes::verbs::PUT, &PutArgs { text: text.into() }, place);
    record_key(RecordId(put.note))
}
