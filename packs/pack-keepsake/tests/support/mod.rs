//! Shared model and settings fixtures for keepsake acts.

use core_gate::core_body::part_a::setting;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::BlobHash;
use pack_keepsake::PARENTS_YES_REQUIRED;
use pack_keepsake::custody::MODEL_FILE_NAME;
use pack_keepsake::forms::{DecisionArgs, ProposalArgs, ProposalFile};
use proofs_host::Vault;

pub fn gguf_v3(tag: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + tag.len());
    bytes.extend_from_slice(b"GGUF");
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(tag);
    bytes
}

pub fn proposal(name: &str, parents: Vec<Id>, bytes: Vec<u8>) -> ProposalArgs {
    let hash = BlobHash::of(&bytes);
    ProposalArgs {
        name: name.into(),
        parents,
        corpus_hash: BlobHash::of(b"keepsake-corpus-v1"),
        items: 12,
        file: ProposalFile {
            name: MODEL_FILE_NAME.into(),
            hash,
            size: bytes.len() as u64,
            bytes,
        },
        stated: None,
        run: None,
    }
}

pub fn require_yes(vault: &mut Vault) {
    let answer = vault.set(None, PARENTS_YES_REQUIRED, Value::Bool(true));
    vault.done_or_confirmed(answer, &setting::SET);
}

pub fn decision(id: Id, words: &str) -> DecisionArgs {
    DecisionArgs {
        id,
        words: words.into(),
    }
}
