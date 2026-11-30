//! The rules of Secret's own kinds of signed act (step 2, seam 3: "Secret: key wraps and custody
//! work"; 4.3: its part of the folded state is "wraps of a world's key; custody work the owner
//! asked for").
//!
//! The Gate folds: Vault checks the frame, People and Machine say what standing the signer had in
//! the state before the act, and this rule applies Secret's part. The standing and the machines
//! that may hold a world's key are handed in as values ([`ActFacts`]).
//!
//! TRIAL[secret-8]: `core_vault::SignedAct` is above Secret and cannot be named; the rule is built over the parts of an act Secret can name ([`ActParts`]: kind, payload, signer).
//!
//! The kinds are three: one machine's wraps of one world's key, an owner's request for custody
//! work, and the executor's result. Today's engine also has a cancel, an import mark of an export's
//! secrets and a piece of a permit set (`children/s2v-fold.md`); the design names none of them, so
//! they are left out.

use crate::envelope::Envelope;
use crate::{PublicKey, SecretId, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const WORLD_KEY_WRAPS: Name = Name::new("secret.world_key_wraps");
pub const CUSTODY_WORK_REQUEST: Name = Name::new("secret.custody_work_request");
pub const CUSTODY_WORK_RESULT: Name = Name::new("secret.custody_work_result");

/// The kinds of signed act whose rule is Secret's.
pub const ACT_KINDS: &[Name] = &[WORLD_KEY_WRAPS, CUSTODY_WORK_REQUEST, CUSTODY_WORK_RESULT];

/// A world's key sealed to one machine.
/// TRIAL[secret-10]: the rule judges wraps and Secret can now seal for a machine's receiving key (`seal_for_machine`), but no function here makes or opens a world's wrap yet, and `recipient` is the machine's signing key, not its receiving key: the port of the old `world_keys/wrap.rs` is owed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyWrap {
    pub recipient: PublicKey,
    pub sealed: Envelope,
}

/// The payload of [`WORLD_KEY_WRAPS`]: one machine's wraps of one world's key, at a generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldKeyWraps {
    pub world: Id,
    pub generation: u32,
    pub wraps: Vec<KeyWrap>,
}

/// Custody work the owner may ask of the machine that holds a value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustodyWork {
    /// The new value comes sealed to the executor.
    Rotate { secret: SecretId, value: Envelope },
    TakeBack { secret: SecretId },
    Erase { secret: SecretId },
}

/// The payload of [`CUSTODY_WORK_REQUEST`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyWorkRequest {
    pub request: Id,
    pub work: CustodyWork,
    /// The machine that holds the custody and does the work.
    pub executor: PublicKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkOutcome {
    Done,
    Refused(Name),
}

/// The payload of [`CUSTODY_WORK_RESULT`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyWorkResult {
    pub request: Id,
    pub outcome: WorkOutcome,
}

/// The wraps one machine holds for one world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrapsHeld {
    pub generation: u32,
    pub wraps: Vec<KeyWrap>,
}

/// One request for custody work, and its outcome once answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkHeld {
    pub work: CustodyWork,
    pub executor: PublicKey,
    pub asked_by: PublicKey,
    pub outcome: Option<WorkOutcome>,
}

/// Secret's part of the folded state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SecretPart {
    /// By (world, the machine that signed the wraps).
    pub world_keys: BTreeMap<(Id, PublicKey), WrapsHeld>,
    /// By request id.
    pub custody_work: BTreeMap<Id, WorkHeld>,
}

/// The parts of a signed act Secret can name.
#[derive(Clone, Copy, Debug)]
pub struct ActParts<'a> {
    pub kind: &'a Name,
    pub payload: &'a [u8],
    pub signer: &'a PublicKey,
}

/// The standing the signer's key had in the state before the act (People and Machine say it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerStanding {
    LiveOwner,
    AdmittedMachine,
    NoStanding,
}

/// The values the Gate hands this rule.
#[derive(Clone, Copy, Debug)]
pub struct ActFacts<'a> {
    pub signer: SignerStanding,
    /// The machines that may hold a world's key (step 2, 4.3, "Handed").
    pub may_hold: &'a BTreeSet<PublicKey>,
}

/// The payload bytes of an act of one of Secret's kinds.
pub fn encode_payload<T: Serialize>(payload: &T) -> Vec<u8> {
    postcard::to_allocvec(payload).expect("a payload encodes")
}

fn read<T: for<'a> Deserialize<'a>>(payload: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(payload).map_err(|_| Refusal::new(words::ACT_UNREADABLE, "the payload does not read as its kind's"))
}

fn standing(facts: &ActFacts<'_>, needs: SignerStanding, what: &str) -> Result<(), Refusal> {
    if facts.signer == needs {
        Ok(())
    } else {
        Err(Refusal::new(words::SIGNER_WITHOUT_STANDING, format!("{what} is signed by {needs:?}; this signer was {:?}", facts.signer)))
    }
}

/// Folds one act of Secret's kinds into Secret's part. The part changes only when the act counts;
/// a refusal says why it counts for nothing (or, with `secret.act_waits_for_proof`, that it waits).
pub fn fold_act(part: &mut SecretPart, act: ActParts<'_>, facts: &ActFacts<'_>) -> Result<(), Refusal> {
    if *act.kind == WORLD_KEY_WRAPS {
        let p: WorldKeyWraps = read(act.payload)?;
        standing(facts, SignerStanding::AdmittedMachine, "a world's key wraps")?;
        if p.wraps.is_empty() {
            return Err(Refusal::new(words::ACT_UNREADABLE, "wraps of a world's key name no machine"));
        }
        let mut seen = BTreeSet::new();
        for w in &p.wraps {
            if !facts.may_hold.contains(&w.recipient) {
                return Err(Refusal::new(words::RECIPIENT_MAY_NOT_HOLD, format!("{:?} may not hold this world's key", w.recipient)));
            }
            if !seen.insert(w.recipient) {
                return Err(Refusal::new(words::ACT_UNREADABLE, "a machine is named twice"));
            }
        }
        let key = (p.world, *act.signer);
        if part.world_keys.get(&key).is_some_and(|held| held.generation > p.generation) {
            return Err(Refusal::new(words::ACT_STALE, "an older generation of this world's key"));
        }
        part.world_keys.insert(key, WrapsHeld { generation: p.generation, wraps: p.wraps });
        Ok(())
    } else if *act.kind == CUSTODY_WORK_REQUEST {
        let p: CustodyWorkRequest = read(act.payload)?;
        standing(facts, SignerStanding::LiveOwner, "custody work")?;
        if !facts.may_hold.contains(&p.executor) {
            return Err(Refusal::new(words::RECIPIENT_MAY_NOT_HOLD, "the executor may not hold custody"));
        }
        if part.custody_work.contains_key(&p.request) {
            return Err(Refusal::new(words::ACT_REPEATED, "this request is already counted"));
        }
        part.custody_work.insert(p.request, WorkHeld { work: p.work, executor: p.executor, asked_by: *act.signer, outcome: None });
        Ok(())
    } else if *act.kind == CUSTODY_WORK_RESULT {
        let p: CustodyWorkResult = read(act.payload)?;
        standing(facts, SignerStanding::AdmittedMachine, "the result of custody work")?;
        let Some(held) = part.custody_work.get_mut(&p.request) else {
            return Err(Refusal::new(words::ACT_WAITS_FOR_PROOF, "the request of this result is not folded yet"));
        };
        if held.executor != *act.signer {
            return Err(Refusal::new(words::SIGNER_WITHOUT_STANDING, "only the executor the request names answers it"));
        }
        if held.outcome.is_some() {
            return Err(Refusal::new(words::ACT_REPEATED, "this request is already answered"));
        }
        held.outcome = Some(p.outcome);
        Ok(())
    } else {
        Err(Refusal::new(words::ACT_KIND_UNKNOWN, format!("{} is not a kind of Secret's", act.kind)))
    }
}
