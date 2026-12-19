//! The witness of a commit (second pass, store-15).
//!
//! Secret sits below the Store and cannot name its commit answer. The proof of a commit is the
//! [`CommitWitness`] alone (card T27, SE-9: "only the Store's writer can make the proof of a
//! commit"): no crate can make a value that passes for one. [`CommitProof`] only carries it; what
//! an implementer says by itself counts for nothing in the moves of the two-phase order. at open the Gate asks this keystore for its one
//! [`CommitWitnessKey`] and hands it to the store's writer, which moves it in and keeps it. The
//! writer then witnesses each commit it proves: a tag, in the one envelope format, over the store's
//! name, the commit's number and the digests of the row bodies it put. Only the holder of the key
//! can make a tag that this keystore accepts, and the key is given once per process, so a type that
//! merely says yes has nothing to show, and a witness from another keystore or another store fails.
//!
//! The key lives in memory only: a proof is spent in the process that committed (a lend, a reveal,
//! a finished erase). After a restart there is a new key; what a crash left half done is finished
//! from the committed rows (`custody::resume_erases`), not from an old proof.

use super::Keystore;
use crate::custody::CommitProof;
use crate::envelope::{Envelope, Secret32, open_with, seal_with};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use std::collections::BTreeSet;
use std::fmt;

/// The purpose of a commit's witness tag.
pub const PURPOSE_COMMIT_WITNESS: Purpose = Purpose::new("secret.commit_witness");

/// What the keystore keeps of the witness key it gave.
pub(crate) struct WitnessHeld {
    store: Id,
    key: Secret32,
}

/// The capability to witness the commits of one store: made by [`Keystore::commit_witness_key`]
/// once per process, handed by the Gate to the store's writer at open. Not `Clone`, not serde; its
/// bytes never leave it.
pub struct CommitWitnessKey {
    store: Id,
    key: Secret32,
}

impl fmt::Debug for CommitWitnessKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CommitWitnessKey(store {})", self.store.short())
    }
}

fn statement(store: &Id, seq: u64, bodies: &BTreeSet<Id>) -> Vec<u8> {
    let mut b = Vec::with_capacity(33 + 8 + 4 + bodies.len() * 33);
    b.extend_from_slice(&store.to_stored());
    b.extend_from_slice(&seq.to_le_bytes());
    b.extend_from_slice(
        &u32::try_from(bodies.len())
            .expect("a commit puts fewer than 2^32 rows")
            .to_le_bytes(),
    );
    for d in bodies {
        b.extend_from_slice(&d.to_stored());
    }
    b
}

impl CommitWitnessKey {
    /// The name of the store whose commits this key witnesses.
    pub fn store(&self) -> Id {
        self.store
    }

    /// The witness of one commit: the commit's number and the digests
    /// ([`crate::committed_body_digest`]) of every row body it put. The store's writer calls this
    /// once the change is durable and readers see it, and puts the witness in its proof.
    pub fn witness<'a>(&self, seq: u64, bodies: impl IntoIterator<Item = &'a Id>) -> CommitWitness {
        let bodies: BTreeSet<Id> = bodies.into_iter().copied().collect();
        let tag = seal_with(
            &self.key.0,
            PURPOSE_COMMIT_WITNESS,
            &statement(&self.store, seq, &bodies),
            &[],
        );
        CommitWitness {
            store: self.store,
            seq,
            bodies,
            tag,
        }
    }
}

/// A witnessed commit: which store, which commit, which row bodies, and the tag under the store's
/// witness key. It holds no secret; only [`CommitWitnessKey::witness`] makes one.
#[derive(Clone, PartialEq, Eq)]
pub struct CommitWitness {
    store: Id,
    seq: u64,
    bodies: BTreeSet<Id>,
    tag: Envelope,
}

impl CommitWitness {
    pub fn store(&self) -> Id {
        self.store
    }
    pub fn seq(&self) -> u64 {
        self.seq
    }
    /// True when the witnessed commit put a row whose body has this digest.
    pub fn holds_body(&self, digest: &Id) -> bool {
        self.bodies.contains(digest)
    }
}

impl fmt::Debug for CommitWitness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CommitWitness(store {}, commit {}, {} bodies)",
            self.store.short(),
            self.seq,
            self.bodies.len()
        )
    }
}

/// A commit this keystore checked: the store that committed and the commit's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WitnessedCommit {
    pub store: Id,
    pub seq: u64,
}

impl Keystore {
    /// The one witness key of this keystore, for the store named `store` (the name the Gate gives
    /// it before it opens: the file key's name, or any id for a store in memory). Given once per
    /// process: a second ask is refused with `secret.witness_already_given`, so nobody but the
    /// store's writer that took it at open can witness a commit.
    // TRIAL[secret-14]: one witness key per keystore per process, so one keystore witnesses one store; the Gate holds the key between this call and the Store's, so the witness holds against code that forgets or lies, not against a Gate that keeps the key.
    pub fn commit_witness_key(&mut self, store: Id) -> Result<CommitWitnessKey, Refusal> {
        if let Some(held) = &self.witness {
            return Err(Refusal::new(
                words::WITNESS_ALREADY_GIVEN,
                format!(
                    "this keystore already gave its witness key, for the store {}",
                    held.store.short()
                ),
            ));
        }
        let key = Secret32::fresh();
        let given = CommitWitnessKey {
            store,
            key: key.copy(),
        };
        self.witness = Some(WitnessHeld { store, key });
        Ok(given)
    }

    /// The store whose commits this keystore witnesses, once it gave its witness key.
    pub fn witnessed_store(&self) -> Option<Id> {
        self.witness.as_ref().map(|h| h.store)
    }

    /// Checks that `proof` is a commit of the store this keystore witnesses, and that it put a row
    /// whose body has `digest`. Refused with `secret.witness_missing` when the proof carries no
    /// witness, `secret.witness_invalid` when the tag is not this keystore's (another keystore,
    /// another store, changed), and `secret.not_committed` when the commit did not put that row.
    pub fn verify_commit(
        &self,
        proof: &dyn CommitProof,
        digest: &Id,
    ) -> Result<WitnessedCommit, Refusal> {
        let w = self.checked_witness(proof)?;
        if !w.holds_body(digest) {
            return Err(Refusal::new(
                words::NOT_COMMITTED,
                "the witnessed commit did not put this row; no bytes before it",
            ));
        }
        Ok(WitnessedCommit {
            store: w.store,
            seq: w.seq,
        })
    }

    /// The proof's witness, once its tag is checked.
    pub(crate) fn checked_witness<'p>(
        &self,
        proof: &'p dyn CommitProof,
    ) -> Result<&'p CommitWitness, Refusal> {
        let w = proof.witness().ok_or_else(|| {
            Refusal::new(
                words::WITNESS_MISSING,
                "the proof carries no witness of the store's writer (store-15)",
            )
        })?;
        let held = self.witness.as_ref().ok_or_else(|| {
            Refusal::new(
                words::WITNESS_INVALID,
                "this keystore gave no witness key; it witnesses no store",
            )
        })?;
        if w.store != held.store {
            return Err(Refusal::new(
                words::WITNESS_INVALID,
                "the witness names another store than the one this keystore witnesses",
            ));
        }
        let opened = open_with(
            &held.key.0,
            PURPOSE_COMMIT_WITNESS,
            &statement(&w.store, w.seq, &w.bodies),
            w.tag.as_bytes(),
        );
        if opened.is_none_or(|plain| !plain.is_empty()) {
            return Err(Refusal::new(
                words::WITNESS_INVALID,
                "the witness's tag is not this keystore's",
            ));
        }
        Ok(w)
    }
}
