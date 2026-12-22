//! The model, each person's contribution, and the file have different lifetimes.

mod support;

use core_gate::core_body::part_a::setting;
use core_memory::lineage::lineage_of;
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey, View};
use pack_keepsake::forms::{Reply, ReplyState};
use pack_keepsake::{PACK, declaration, kinds};
use proofs_host::{Build, LetIn, Vault, decode, done};
use std::collections::BTreeSet;
use support::decision;

fn home() -> Place {
    core_vault::log::log_place()
}

fn open(pack: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), pack));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn person(who: &LetIn) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, who.person.0)
}

fn set(vault: &mut Vault, key: Name, value: bool) {
    let answer = vault.set(None, key, Value::Bool(value));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn switch(vault: &mut Vault, verb: Name) {
    done(vault.owner_answer(verb.clone(), &PACK, home()), &verb);
}

fn vote(
    vault: &mut Vault,
    who: &LetIn,
    verb: Name,
    id: Id,
    words: &str,
    place: Place,
) -> ReplyState {
    let answer = vault.call_as(&who.key, verb.clone(), &decision(id, words), place);
    decode::<Reply>(&done(answer, &verb).0).state
}

fn parts(id: Id) -> Vec<u8> {
    let mut prefix = id.to_stored().to_vec();
    prefix.push(b'/');
    prefix
}

fn link(id: Id, slot: u64) -> RowKey {
    let mut key = parts(id);
    key.extend_from_slice(b"p/");
    key.extend_from_slice(&slot.to_be_bytes());
    RowKey::new(kinds::DECISION, key)
}

fn sources(view: &dyn View, key: &RowKey) -> BTreeSet<RowKey> {
    lineage_of(view, key)
        .map(|l| l.written_from)
        .unwrap_or_default()
}

fn check_file(vault: &mut Vault, bytes: &[u8], uses: u64) {
    let hash = BlobHash::of(bytes);
    let on_disk = vault.large_bytes_holding(bytes);
    assert_eq!(on_disk.len(), usize::from(uses != 0), "{on_disk:?}");
    let store = vault.machine.closed_store();
    assert_eq!(store.blob_uses(&hash), uses);
    assert_eq!(
        store.blob(&hash).unwrap().as_deref(),
        (uses != 0).then_some(bytes)
    );
    drop(store);
    vault.reopen();
}
