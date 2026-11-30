//! Join B: the owner's own archive brought into an empty copy (step 3, 1.13 "A copy brought
//! back": "the owner's own vault archive, verified whole, and who made it | bring in | The owner:
//! one act through the Gate, in a fixed order ... | restored, not joined"), the empty copy's side,
//! as `Gate::answer_pairing` is the joining copy's side of a pairing.
//!
//! `call` cannot carry it: on an empty store `judge.rs` proves nobody (`people.key_not_bound`),
//! while Replica's `BringIn::owner_keys` asks for "the key the acting owner proved now, where the
//! fold (of this vault, or of the archive's own log on an empty store) says it is an owner's". So
//! this step proves the owner against the archive's own log: the key signs this copy's challenge
//! for the call, the manifest is signed by that key (Replica's "own"), and the archive's log, laid
//! over the empty store and folded, says the key is an owner key of an Owner. Then ONE commit
//! through the door: every row Replica lands with the stamp it had in the copy it came from
//! (`BroughtIn::first_stamps`, replica-copies-13), the rest under this act's stamp, with this
//! act's receipt. The copy is then "restored, not joined" (Replica's record).
// TRIAL[gate-jb-11]: the bring-in into an empty store is a step of its own beside `call` (an entry the four do not list), because `call` judges a caller only against this store's fold and an empty store folds nobody; its secrets and attached files are refused as `call`'s route refuses them (gate-j1-9).

use super::overlay::Overlay;
use super::{MadeWith, plan_of, read_back, read_local, rebuild_with};
use crate::folded::{FoldContext, Folded};
use crate::tables::core_decl;
use crate::types::{CallId, Origin, ReceiptEnd, Times};
use crate::{Gate, commit};
use core_decls::grant::Holder;
use core_people::Presented;
use core_base::register::Refusal;
use core_replica::copies::{BringIn, BringInReport, BroughtIn, VaultArchive};
use core_secret::PublicKey;
use core_rows::store::{Batch, KindDecl, Op, Row, Want};
use std::collections::{BTreeMap, BTreeSet};

/// The words a refusal of the bring-in can end in (joined by `open::words`).
pub mod words {
    use core_base::register::Name;
    /// The archive is not the owner's own: its manifest is not signed by the key that proved the
    /// call, or that key is no owner key of an Owner in the archive's log.
    pub const NOT_THE_OWNERS_ARCHIVE: Name = Name::new("gate.not_the_owners_archive");
    /// The proof of the call is not a key's signature over this copy's challenge.
    pub const PROOF_NOT_A_KEY: Name = Name::new("gate.bring_in_proof_not_a_key");
    /// The archive carries secrets or attached files, which no door of this build brings back.
    pub const ARCHIVE_CARRIES_VALUES: Name = Name::new("gate.archive_carries_values");
}

impl Gate {
    /// Brings the owner's own archive (`files`, as `replica.export` gave them) into this copy, which
    /// must be one that joins later and holds nothing yet (opened with `Start::Joining`: Replica's
    /// empty place). `presented` proves the owner for `call` against [`Gate::challenge_for`].
    pub fn bring_in_archive(&mut self, files: BTreeMap<String, Vec<u8>>, call: CallId, presented: &Presented, times: Times) -> Result<BringInReport, Refusal> {
        let view = self.store.snapshot();
        let joining = read_local(&view).is_none_or(|l| l.made_with == MadeWith::Joining);
        if !joining || self.folded.rooted {
            return Err(Refusal::new(super::words::NOT_A_JOINING_COPY, "an archive is brought in only into a copy that joins later, before it holds a vault"));
        }
        // The key that proves the call.
        let key = match presented {
            Presented::Key { key, signature } => {
                let message = self.challenge_for(call, times).message();
                if !core_secret::verify(key, core_people::proof::PURPOSE_CALLER_PROOF, &message, signature) {
                    return Err(Refusal::new(core_people::words::BAD_PROOF, "the signature is not over this copy's challenge for the call"));
                }
                *key
            }
            _ => return Err(Refusal::new(words::PROOF_NOT_A_KEY, "on an empty store only a key's signature can prove the owner")),
        };
        let archive = VaultArchive::from_files(files);
        let kinds: Vec<KindDecl> = self.tables.kinds.iter().map(|d| d.what.clone()).collect();
        let owner_keys: BTreeSet<PublicKey> = [key].into_iter().collect();
        let first = core_replica::copies::bring_in(&view, &archive, &BringIn { kinds: &kinds, owner_keys: &owner_keys, now: times.authority, by: key.id() })?;
        if !first.report.own {
            return Err(Refusal::new(words::NOT_THE_OWNERS_ARCHIVE, "the archive's manifest is not signed by the key that proved the call"));
        }
        // The archive's own log, laid over this store and folded: the key must be an owner key of
        // an Owner there.
        let mut laid = Overlay::new(&view);
        laid.take_in(first.batch());
        let folded = Folded::at_open(&laid, &FoldContext { tables: &self.tables, times, machine: self.machine, copy: &self.copy })?;
        // Whom the key proves is People's one answer (card T23), asked of the archive's own log as it stands: the
        // person must be an Owner there by Grant's answer, and the proof must carry owner-grade acts. The recovery
        // box's key alone, a limited key and a key of a person who is out prove no owner.
        let seen = core_people::SignerSeen { key, kit_second: false, at: core_people::At::Now };
        let owner = core_people::whom_signer_proves(&folded.people, &folded.rooting(), &seen)
            .filter(|proved| proved.owner_grade() && folded.owners().contains(&proved.person))
            .map(|proved| proved.person)
            .ok_or_else(|| Refusal::new(words::NOT_THE_OWNERS_ARCHIVE, "the key that proved the call proves no Owner at owner grade in the archive's log"))?;
        drop(laid);
        // Again, by the Owner the log names (the rows' stamps name who brought them in).
        let brought = core_replica::copies::bring_in(&view, &archive, &BringIn { kinds: &kinds, owner_keys: &owner_keys, now: times.authority, by: owner.0 })?;
        if !brought.secrets.is_empty() || !brought.attached.is_empty() {
            return Err(Refusal::new(words::ARCHIVE_CARRIES_VALUES, "an archive that carries secrets or files cannot be brought in (TRIAL[gate-j1-9])"));
        }
        let (batch, arrived) = with_first_stamps(&brought);
        let mut plan = plan_of(call, crate::core_body::part_b::replica::IMPORT, Holder::person(owner), Origin::Host, ReceiptEnd::Applied, batch);
        plan.arrived = arrived;
        commit::commit_at(self, plan, times)?;
        rebuild_with(self, &core_decl()?)?;
        read_back(self, times)?;
        Ok(brought.report)
    }
}

/// The bring-in's batch split for the door: every row Replica lands from the archive as an arriving
/// op with the stamp it had in the copy it came from, and the rest (Replica's record, the copy's
/// state, what is made again) in the batch the door stamps with this act's receipt. Every
/// expectation stays in the batch.
fn with_first_stamps(brought: &BroughtIn) -> (Batch, Vec<Op>) {
    let all = brought.batch();
    let mut rest = Batch { expects: all.expects, wants: Vec::new(), uses: all.uses };
    let mut arrived = Vec::new();
    for want in all.wants {
        match want {
            Want::Put(d) if brought.first_stamps.contains_key(&d.key) => {
                let stamp = brought.first_stamps[&d.key];
                arrived.push(Op::Put { key: d.key, row: Row { kind: d.kind, place: d.place, stamp, body: d.body } });
            }
            other => rest.wants.push(other),
        }
    }
    (rest, arrived)
}
