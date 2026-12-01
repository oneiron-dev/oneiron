//! The signed acts a core verb asks for (`CoreAnswer::acts`): the Gate signs each, in order, each
//! naming the one before among its parents (NOTES-VERBS-B, verbs-b-9: the frame demands the
//! signer's next number with its last act among the ancestors), and the commit appends and folds
//! them in the act's one commit.
//!
//! Who signs a draft is carried beside it ([`DraftToSign`]): for People's kinds People says it
//! (`core_people::signer_for`, which reads the payload where the kind alone does not say); for
//! Vault's hand-on of the root, the root in force ([`OTHER_SIGNERS`]); every other kind is signed
//! by the acting key.
//!
//! The acting key is the key this machine signs with (`Gate::signing_key`, a handle into the
//! keystore), and only when it speaks for the actor: a person's key bound to that person, or a
//! machine's own key. The fold would otherwise judge the act as someone else's.

use crate::judge::ProvedActor;
use crate::types::{ActDraft, ReadState, Times};
use crate::Gate;
use core_people::ProofKind;
use core_base::register::{Name, Refusal};
use core_secret::{KeyHandle, PublicKey};
use core_vault::{ActBody, SignedAct};
use std::collections::BTreeMap;

/// Which key must sign a signed act of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MustSign {
    /// The key this machine signs with, when it speaks for the actor.
    ActingKey,
    /// The acting person's live recovery root (People, VA-7: "only the person's live recovery root
    /// starts the way back in"), and only for a caller who proved with that very key.
    RecoveryRootOfActor,
    /// The vault's root key in force (Vault: the root is handed on by the root).
    VaultRoot,
    /// A key with no standing before the act (People's `Signer::NewKey`, the invitee's accept):
    /// the invitee's own device signs it (`call::invitee`); the Gate never does.
    NewKey,
}

/// The kinds outside People whose rule names a signer other than the acting key. Closed: any
/// other kind that is not People's is signed by the acting key.
pub(crate) const OTHER_SIGNERS: &[(Name, MustSign)] = &[(core_vault::part::KIND_ROOT_HANDED_ON, MustSign::VaultRoot)];

/// The Gate's key for People's signer of a draft. The acting key stands for every signer this
/// machine can only be: the acting person's key (`ActingKey`, `NamedKey`), the executing Owner's
/// owner key (`OwnerGradeKey`: whether the key is owner-grade is the fold's and Check-in's), our
/// host's key (`OurHost`) and this machine's key (`Machine`), each the one key it signs with.
// TRIAL[gate-a2-3]: the Gate keeps one signing key (gate-g6-15), so People's `OwnerGradeKey`, `OurHost`, `NamedKey` and `Machine` are all the key this machine signs with; the fold judges whether it counts.
fn gate_key_for(signer: core_people::Signer) -> MustSign {
    use core_people::Signer;
    match signer {
        Signer::RecoveryRoot => MustSign::RecoveryRootOfActor,
        Signer::VaultRoot => MustSign::VaultRoot,
        Signer::NewKey => MustSign::NewKey,
        Signer::ActingKey | Signer::OwnerGradeKey | Signer::OurHost | Signer::NamedKey | Signer::Machine => MustSign::ActingKey,
    }
}

/// A draft with the key that must sign it.
#[derive(Clone, Debug)]
pub(crate) struct DraftToSign {
    pub draft: ActDraft,
    pub signer: MustSign,
}

impl DraftToSign {
    /// The draft with its signer: People's (`signer_for`, as `people` stands), else
    /// [`OTHER_SIGNERS`], else the acting key.
    pub(crate) fn of(people: &core_people::PeoplePart, draft: &ActDraft) -> DraftToSign {
        let theirs = core_people::ActDraft { kind: draft.kind.clone(), payload: draft.payload.clone() };
        let signer = match core_people::signer_for(people, &theirs) {
            Some(s) => gate_key_for(s),
            None => OTHER_SIGNERS.iter().find(|(kind, _)| *kind == draft.kind).map_or(MustSign::ActingKey, |(_, s)| *s),
        };
        DraftToSign { draft: draft.clone(), signer }
    }
}

/// The key this machine holds that speaks for `actor`, if any (`CoreFacts::signer`).
// TRIAL[gate-g6-15]: the Gate keeps one signing key; a nested call's act, a pack's and anyone's whose key is not this machine's are given no acting key, so their drafts end in `gate.no_key_here`.
pub(crate) fn signer_for(gate: &Gate, folded: &crate::folded::Folded, actor: &ProvedActor) -> Option<(KeyHandle, PublicKey)> {
    let key = gate.signing_key?;
    let public = gate.keystore.public(&key)?;
    let speaks = match actor {
        // Start B (step 2, 4.5): our host's key signs for the signed-in Owner while no owner key is
        // enrolled; Grant's rule says for whom a key signs, the same rule the fold reads (gate-jb-9).
        ProvedActor::Person(p) if core_grant::person_signing(&folded.grant, &folded.people, &folded.rooting(), &public).ok() == Some(p.person) => true,
        // Card T23: a caller proved by a sign-in alone holds no key. This machine's own key signs,
        // and the act names the caller as its actor ([`named_actor`]); the fold counts it only
        // while this machine holds the power to sign people in.
        ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. } if p.kind == ProofKind::SignIn => {
            let own = crate::open::read_machine_key(&gate.store.snapshot()).filter(|k| folded.machine.machine_of_key(k).is_some())?;
            return gate.keystore.holds(&KeyHandle(own.id())).then_some((KeyHandle(own.id()), own));
        }
        ProvedActor::Person(_) => false,
        ProvedActor::Machine(m) => folded.machine.machine_of_key(&public) == Some(*m),
        ProvedActor::Pack(_) | ProvedActor::Carried { .. } | ProvedActor::Invitee { .. } => false,
    };
    speaks.then_some((key, public))
}

/// The person an act signed with `signer` names as its actor (card T23): the proved caller, when
/// the key that signs is a machine's (the caller signed in and holds no key here). `None`: the act
/// is its signer's own.
fn named_actor(folded: &crate::folded::Folded, actor: &ProvedActor, signer: &PublicKey) -> Option<core_base::fingerprint::Id> {
    match actor {
        ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. } if folded.machine.machine_of_key(signer).is_some() => Some(p.person.0),
        _ => None,
    }
}

fn no_key(why: &str) -> Refusal {
    Refusal::new(crate::words::NO_KEY_HERE, why.to_string())
}

/// The handle and public key of the key `signer` names for this act. A key is used only when the
/// keystore holds it: the Gate never signs with a key it does not keep.
fn key_for(gate: &Gate, read: &ReadState, actor: &ProvedActor, signer: MustSign) -> Result<(KeyHandle, PublicKey), Refusal> {
    match signer {
        MustSign::ActingKey => signer_for(gate, &read.folded, actor).ok_or_else(|| no_key("the key that must sign this act is not kept on this machine")),
        MustSign::RecoveryRootOfActor => {
            let ProvedActor::Person(p) = actor else {
                return Err(no_key("only a person's own recovery root signs this act"));
            };
            let root = read.folded.people.recovery_root_of(&p.person).ok_or_else(|| no_key("the person has no recovery root"))?;
            // The caller proved with the root itself: the Gate signs with no key the caller did not present.
            if !matches!(p.kind, ProofKind::Key { key, .. } if key == root) {
                return Err(Refusal::new(
                    core_people::words::NO_RECOVERY_ROOT,
                    "this act is signed by the person's recovery root, and the caller did not prove with it",
                ));
            }
            let handle = KeyHandle(root.id());
            gate.keystore.public(&handle).map(|public| (handle, public)).ok_or_else(|| no_key("the recovery root is not kept on this machine"))
        }
        MustSign::NewKey => Err(no_key("this act is signed by a key with no standing before it, which only its holder's device keeps (call::invitee)")),
        MustSign::VaultRoot => {
            let root = read.folded.vault.root().map(|r| r.key).ok_or_else(|| no_key("the vault has no root key in force"))?;
            let handle = KeyHandle(root.id());
            gate.keystore.public(&handle).map(|public| (handle, public)).ok_or_else(|| no_key("the vault's root key is not kept on this machine"))
        }
    }
}

/// Signs the drafts in order, each with the key [`DraftToSign::of`] names for it. The first names
/// the heads of the log as its parents; each later one names the one before; each signer's
/// number counts on from its last act in the log and from the drafts it signed before in this run.
pub(crate) fn sign_drafts(gate: &Gate, read: &ReadState, actor: &ProvedActor, drafts: &[ActDraft], times: Times) -> Result<Vec<SignedAct>, Refusal> {
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    let Some(vault) = read.folded.vault.vault() else {
        return Err(Refusal::new(crate::core_body::part_b::words::NEEDS_ROOT, "a signed act of the authority log needs a rooted vault"));
    };
    let mut next_seq: BTreeMap<PublicKey, u64> = BTreeMap::new();
    let mut parents = core_vault::log::heads(&read.snapshot);
    parents.sort();
    let mut out = Vec::with_capacity(drafts.len());
    for to_sign in drafts.iter().map(|d| DraftToSign::of(&read.folded.people, d)) {
        let (key, public) = key_for(gate, read, actor, to_sign.signer)?;
        let seq = next_seq.entry(public).or_insert_with(|| read.folded.vault.seq_of(&public).map_or(0, |(n, _)| n));
        *seq += 1;
        let named = if to_sign.signer == MustSign::ActingKey { named_actor(&read.folded, actor, &public) } else { None };
        let body = ActBody { vault: Some(vault), kind: to_sign.draft.kind, payload: to_sign.draft.payload, signer: public, seq: *seq, parents, at: times.authority, actor: named };
        let act = SignedAct::sign(body, &gate.keystore, &key).ok_or_else(|| no_key("the keystore did not sign with the key this act needs"))?;
        parents = vec![act.id()];
        out.push(act);
    }
    Ok(out)
}
