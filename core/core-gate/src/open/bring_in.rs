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
// TRIAL[gate-jb-11]: the bring-in into an empty store is a step of its own beside `call` (an entry the four do not list), because `call` judges a caller only against this store's fold and an empty store folds nobody; its secrets in the open are refused as `call`'s route refuses them (gate-j1-9); its attached files come back, each bound to the rows the manifest names.

use super::overlay::Overlay;
use super::{MadeWith, plan_of, read_back, read_local, rebuild_with};
use crate::folded::FoldContext;
use crate::tables::core_decl;
use crate::types::{CallId, Origin, ReceiptEnd, Times};
use crate::{Gate, commit};
use core_decls::grant::Holder;
use core_people::Presented;
use core_base::register::Refusal;
use core_replica::copies::{BringIn, BringInReport, BroughtIn, VaultArchive};
use core_secret::PublicKey;
use core_rows::store::{Batch, KindDecl, Op, Row, RowKey, Want};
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
    pub fn bring_in_archive(&mut self, mut files: BTreeMap<String, Vec<u8>>, call: CallId, presented: &Presented, times: Times) -> Result<BringInReport, Refusal> {
        let view = self.store.snapshot();
        let joining = read_local(&view).is_none_or(|l| l.made_with == MadeWith::Joining);
        if !joining || self.folded.rooted {
            return Err(Refusal::new(super::words::NOT_A_JOINING_COPY, "an archive is brought in only into a copy that joins later, before it holds a vault"));
        }
        // Nothing this Gate compared before stands over the rows that come in now.
        self.cleared.forget();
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
        // The Owner's kept values travel beside the archive's files, sealed and outside its manifest
        // (`replica.export_with_secrets`): the bundle, and the key that opens it.
        use crate::core_body::part_b::replica::{FILE_SEALED_VALUES, FILE_VALUES_KEY};
        let (sealed_values, values_key) = (files.remove(FILE_SEALED_VALUES), files.remove(FILE_VALUES_KEY));
        let archive = VaultArchive::from_files(files);
        let kinds: Vec<KindDecl> = self.tables.kinds.iter().map(|d| d.what.clone()).collect();
        let owner_keys: BTreeSet<PublicKey> = [key].into_iter().collect();
        let first = core_replica::copies::bring_in_with_zones(
            &view,
            &archive,
            &BringIn {
                kinds: &kinds,
                owner_keys: &owner_keys,
                now: times.authority,
                by: key.id(),
            },
            &self.known_zones,
        )?;
        if !first.report.own {
            return Err(Refusal::new(words::NOT_THE_OWNERS_ARCHIVE, "the archive's manifest is not signed by the key that proved the call"));
        }
        // The archive's own log, laid over this store and folded: the key must be an owner key of
        // an Owner there.
        let mut laid = Overlay::new(&view);
        laid.take_in(first.batch());
        let folded = self.with_mldsa87(|| {
            super::fold_at_open(
                &laid,
                &FoldContext {
                    tables: &self.tables,
                    times,
                    machine: self.machine,
                    copy: &self.copy,
                },
            )
        })?;
        // Whom the key proves is People's one answer (card T23), asked of the archive's own log as it stands: the
        // person must be an Owner there by Grant's answer, and the proof must carry owner-grade acts. The recovery
        // box's key alone, a limited key and a key of a person who is out prove no owner.
        let seen = core_people::SignerSeen::key_now(key);
        let owner = core_people::whom_signer_proves(&folded.people, &folded.rooting(), &seen)
            .filter(|proved| proved.owner_grade() && folded.owners().contains(&proved.person))
            .map(|proved| proved.person)
            .ok_or_else(|| Refusal::new(words::NOT_THE_OWNERS_ARCHIVE, "the key that proved the call proves no Owner at owner grade in the archive's log"))?;
        drop(laid);
        // Again, by the Owner the log names (the rows' stamps name who brought them in).
        let brought = core_replica::copies::bring_in_with_zones(
            &view,
            &archive,
            &BringIn {
                kinds: &kinds,
                owner_keys: &owner_keys,
                now: times.authority,
                by: owner.0,
            },
            &self.known_zones,
        )?;
        if !brought.secrets.is_empty() {
            return Err(Refusal::new(words::ARCHIVE_CARRIES_VALUES, "an archive that carries secrets in the open cannot be brought in (TRIAL[gate-j1-9])"));
        }
        let (mut batch, mut arrived) = with_first_stamps(&brought);
        // His kept values: the bundle opens only with its key and only for this archive, and Secret keeps each value
        // again in this machine's keystore under the id it had, so the handles in the archive's rows name it again.
        // The keystore is saved before the commit that writes the custody records.
        if let Some(sealed) = sealed_values {
            let unreadable = |why: &str| Refusal::new(core_secret::words::ARCHIVE_UNREADABLE, why.to_string());
            let values = core_secret::custody::SealedValues::from_bytes(&sealed).ok_or_else(|| unreadable("the sealed values beside the archive do not read"))?;
            let key: [u8; 32] = values_key.and_then(|key| key.try_into().ok()).ok_or_else(|| unreadable("the sealed values came without the 32 bytes that open them (the file secrets.key beside them)"))?;
            let id = archive.id().ok_or_else(|| unreadable("the archive has no manifest"))?;
            let ask = core_secret::custody::ImportAsk { archive: id, by: owner.0, now: times.authority };
            for kept in core_secret::custody::import_values(&mut self.keystore, &values, &core_secret::custody::ArchiveKey::from_bytes(key), ask)? {
                batch = batch.put(crate::core_body::part_b::secret::record_draft(&kept.record));
            }
        }
        // The archive's files: each staged in the Store before the commit, which binds one use of it (replica-28:
        // no row of an archive names the file it uses); the staging's hold is given back once the commit ended.
        let mut staged = Vec::new();
        for (_, bytes) in brought.files_to_stage() {
            match commit::stage_blob(self, bytes) {
                Ok(hash) => staged.push(hash),
                Err(refusal) => {
                    staged.iter().for_each(|hash| commit::unstage_blob(self, hash));
                    return Err(refusal);
                }
            }
        }
        // Bound to each row the manifest names that lands here, so that the row's reader reads its bytes again; a
        // file with no such row keeps one use of its own, and its bytes stay.
        let landed: BTreeSet<RowKey> = arrived.iter().filter_map(|op| if let Op::Put { key, .. } = op { Some(key.clone()) } else { None }).collect();
        for hash in &staged {
            let rows: Vec<&RowKey> = brought.attached_to.iter().filter(|(key, h)| h == hash && landed.contains(key)).map(|(key, _)| key).collect();
            if rows.is_empty() {
                arrived.push(Op::UseBlob { hash: *hash });
            }
            arrived.extend(rows.into_iter().map(|key| Op::UseBlobFor { key: key.clone(), hash: *hash }));
        }
        let mut plan = plan_of(call, crate::core_body::part_b::replica::IMPORT, Holder::person(owner), Origin::Host, ReceiptEnd::Applied, batch);
        plan.arrived = arrived;
        let committed = commit::commit_at(self, plan, times);
        staged.iter().for_each(|hash| commit::unstage_blob(self, hash));
        committed?;
        // The archive of an older build may carry the access records of the Owner's reads: they leave as after an open.
        self.standing_access = Default::default();
        // So may it carry the lines that name a row of the Gate's own receipts.
        self.peer_receipt_lines = Default::default();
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
                arrived.push(Op::Put { key: d.key, row: Row::new(d.kind, d.place, stamp, d.body).with_readers(d.readers) });
            }
            other => rest.wants.push(other),
        }
    }
    (rest, arrived)
}
