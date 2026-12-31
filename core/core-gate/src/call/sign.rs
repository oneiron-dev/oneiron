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

use crate::Gate;
use crate::judge::ProvedActor;
use crate::types::{ActDraft, ReadState, Times};
use core_base::register::{Name, Refusal};
use core_people::ProofKind;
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
pub(crate) const OTHER_SIGNERS: &[(Name, MustSign)] =
    &[(core_vault::part::KIND_ROOT_HANDED_ON, MustSign::VaultRoot)];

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
        Signer::ActingKey
        | Signer::OwnerGradeKey
        | Signer::OurHost
        | Signer::NamedKey
        | Signer::Machine => MustSign::ActingKey,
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
        let theirs = core_people::ActDraft {
            kind: draft.kind.clone(),
            payload: draft.payload.clone(),
        };
        let signer = match core_people::signer_for(people, &theirs) {
            Some(s) => gate_key_for(s),
            None => OTHER_SIGNERS
                .iter()
                .find(|(kind, _)| *kind == draft.kind)
                .map_or(MustSign::ActingKey, |(_, s)| *s),
        };
        DraftToSign {
            draft: draft.clone(),
            signer,
        }
    }
}

/// The key this machine holds that speaks for `actor`, if any (`CoreFacts::signer`).
// TRIAL[gate-g6-15]: the Gate keeps one signing key; a nested call's act, a pack's and anyone's whose key is not this machine's are given no acting key, so their drafts end in `gate.no_key_here`.
pub(crate) fn signer_for(
    gate: &Gate,
    folded: &crate::folded::Folded,
    actor: &ProvedActor,
) -> Option<(KeyHandle, PublicKey)> {
    let key = gate.signing_key?;
    let public = gate.keystore.public(&key)?;
    let speaks = match actor {
        // Start B (step 2, 4.5): our host's key signs for the signed-in Owner while no owner key is
        // enrolled; Grant's rule says for whom a key signs, the same rule the fold reads (gate-jb-9).
        ProvedActor::Person(p)
            if core_grant::person_signing(
                &folded.grant,
                &folded.people,
                &folded.rooting(),
                &public,
            )
            .ok()
                == Some(p.person) =>
        {
            true
        }
        // Card T23: a caller proved by a sign-in alone holds no key. This machine's own key signs,
        // and the act names the caller as its actor ([`named_actor`]); the fold counts it only
        // while this machine holds the power to sign people in.
        ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. }
            if p.kind == ProofKind::SignIn =>
        {
            let own = crate::open::read_machine_key(&gate.store.snapshot())
                .filter(|k| folded.machine.machine_of_key(k).is_some())?;
            return gate
                .keystore
                .holds(&KeyHandle(own.id()))
                .then_some((KeyHandle(own.id()), own));
        }
        ProvedActor::Person(_) => false,
        ProvedActor::Machine(m) if folded.machine.machine_of_key(&public) == Some(*m) => true,
        ProvedActor::Machine(m) if m.0 == gate.machine => {
            let own = folded
                .machine
                .record(m)
                .map(|r| r.key.clone())
                .or_else(|| crate::open::read_machine_key(&gate.store.snapshot()))
                .filter(|k| folded.machine.machine_of_key(k) == Some(*m))?;
            let handle = KeyHandle(own.id());
            return gate.keystore.holds(&handle).then_some((handle, own));
        }
        ProvedActor::Machine(_) => false,
        ProvedActor::Pack(_) | ProvedActor::Carried { .. } | ProvedActor::Invitee { .. } => false,
    };
    speaks.then_some((key, public))
}

/// The person an act signed with `signer` names as its actor (card T23): the proved caller, when
/// the key that signs is a machine's (the caller signed in and holds no key here). `None`: the act
/// is its signer's own.
fn named_actor(
    folded: &crate::folded::Folded,
    actor: &ProvedActor,
    signer: &PublicKey,
) -> Option<core_base::fingerprint::Id> {
    match actor {
        ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. }
            if folded.machine.machine_of_key(signer).is_some() =>
        {
            Some(p.person.0)
        }
        _ => None,
    }
}

fn no_key(why: &str) -> Refusal {
    Refusal::new(crate::words::NO_KEY_HERE, why.to_string())
}

/// The handle and public key of the key `signer` names for this act. A key is used only when the
/// keystore holds it: the Gate never signs with a key it does not keep.
fn key_for(
    gate: &Gate,
    read: &ReadState,
    actor: &ProvedActor,
    signer: MustSign,
) -> Result<(KeyHandle, PublicKey), Refusal> {
    match signer {
        MustSign::ActingKey => signer_for(gate, &read.folded, actor)
            .ok_or_else(|| no_key("the key that must sign this act is not kept on this machine")),
        MustSign::RecoveryRootOfActor => {
            let ProvedActor::Person(p) = actor else {
                return Err(no_key("only a person's own recovery root signs this act"));
            };
            let root = read
                .folded
                .people
                .recovery_root_of(&p.person)
                .ok_or_else(|| no_key("the person has no recovery root"))?;
            // The caller proved with the root itself: the Gate signs with no key the caller did not present.
            if !matches!(p.kind, ProofKind::Key { key, .. } if key == root) {
                return Err(Refusal::new(
                    core_people::words::NO_RECOVERY_ROOT,
                    "this act is signed by the person's recovery root, and the caller did not prove with it",
                ));
            }
            let handle = KeyHandle(root.id());
            gate.keystore
                .public(&handle)
                .map(|public| (handle, public))
                .ok_or_else(|| no_key("the recovery root is not kept on this machine"))
        }
        MustSign::NewKey => Err(no_key(
            "this act is signed by a key with no standing before it, which only its holder's device keeps (call::invitee)",
        )),
        MustSign::VaultRoot => {
            let root = read
                .folded
                .vault
                .root()
                .map(|r| r.key)
                .ok_or_else(|| no_key("the vault has no root key in force"))?;
            let handle = KeyHandle(root.id());
            gate.keystore
                .public(&handle)
                .map(|public| (handle, public))
                .ok_or_else(|| no_key("the vault's root key is not kept on this machine"))
        }
    }
}

/// The use a draft's signature is made for (the switch's design, part 12): the root hands on
/// under its own rule, an act that writes the crypto policy is a policy act signed in format 2
/// under its rule, and every other act is a frequent act. This is also the use a caller's own
/// device is told to sign a frame for (`Gate::acts_to_sign`).
pub fn signature_use_of(kind: &Name, payload: &[u8]) -> core_secret::SignatureUse {
    if *kind == core_vault::part::KIND_ROOT_HANDED_ON {
        // The root hands the root on under the root's own rule (the switch's design, part 12).
        core_secret::SignatureUse::Root
    } else if core_gate_read::crypto_policy::writes_the_policy(kind, payload) {
        core_secret::SignatureUse::PolicyAct
    } else {
        core_secret::SignatureUse::FrequentAct
    }
}

/// The use this machine signs an act for with a key it keeps: the act's own use when the signer has PINS in
/// Vault's fold (`VaultPart::pins_of`, what the act is judged by; the log's pins hold them too), else a frequent act
/// (format 1). A dual record of a key with no pins proves nothing to any machine
/// and Vault's frame counts none, so such a key signs classically and the fold's line says what that is worth:
/// an act on the policy below the line in force is refused there, in the policy's own word.
pub(crate) fn use_signed_here(
    pins: Option<&core_secret::SignerKeys>,
    kind: &Name,
    payload: &[u8],
) -> core_secret::SignatureUse {
    pins.map_or(core_secret::SignatureUse::FrequentAct, |_| {
        signature_use_of(kind, payload)
    })
}

/// Whether an act a caller's own device handed in counts as signed FOR THE USE it was asked for, by the device
/// key's TRUSTED pins as this machine's fold holds them (never by a key the act carries): with pins, an act of a
/// use that writes a dual record must be that record under the pinned keys, and any other act counts as the
/// frame counts it; a key with no pins signs format 1 alone, and the fold's line decides what that is worth.
pub(crate) fn device_signed_for(
    act: &SignedAct,
    use_of: core_secret::SignatureUse,
    pins: Option<&core_secret::SignerKeys>,
) -> bool {
    match pins {
        Some(pinned) if core_secret::rule_of(use_of).written.is_some() => act
            .verify_verdict(pinned)
            .meets(core_secret::rule_of(use_of)),
        pinned => act.counts(pinned),
    }
}

/// Signs the drafts in order, each with the key [`DraftToSign::of`] names for it. The first names
/// the heads of the log as its parents; each later one names the one before; each signer's
/// number counts on from its last act in the log and from the drafts it signed before in this run.
pub(crate) fn sign_drafts(
    gate: &Gate,
    read: &ReadState,
    actor: &ProvedActor,
    drafts: &[ActDraft],
    times: Times,
) -> Result<Vec<SignedAct>, Refusal> {
    sign_in_order(gate, read, actor, None, drafts, times)
}

/// The pack tap: the key this machine keeps that signs for `person`, the person whose install act named the agent
/// a pack's body admits. `None` when no key here speaks for them. It can NOT sign as anyone else: the fold judges
/// the act as that person's own, under their powers.
pub(crate) fn key_of_person(
    gate: &Gate,
    folded: &crate::folded::Folded,
    person: core_people::PersonId,
) -> Option<(KeyHandle, PublicKey)> {
    let key = gate.signing_key?;
    let public = gate.keystore.public(&key)?;
    (core_grant::person_signing(&folded.grant, &folded.people, &folded.rooting(), &public).ok()
        == Some(person))
    .then_some((key, public))
}

/// [`sign_drafts`] with every draft signed by `key` ([`key_of_person`]), in order, as that key's own acts.
pub(crate) fn sign_drafts_with(
    gate: &Gate,
    read: &ReadState,
    actor: &ProvedActor,
    key: (KeyHandle, PublicKey),
    drafts: &[ActDraft],
    times: Times,
) -> Result<Vec<SignedAct>, Refusal> {
    sign_in_order(gate, read, actor, Some(key), drafts, times)
}

fn sign_in_order(
    gate: &Gate,
    read: &ReadState,
    actor: &ProvedActor,
    fixed: Option<(KeyHandle, PublicKey)>,
    drafts: &[ActDraft],
    times: Times,
) -> Result<Vec<SignedAct>, Refusal> {
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    // THE GATE ON THE RAISE, first: a build that does not allow it signs no act asking a line above 1, and no offer of
    // a key's pins but the root's own (the pins of a second key are not built yet). An offer a body drafted from pins
    // the caller handed in is left out, not refused: the act it was offered for is signed at line 1 without it, so a
    // device that always hands its pins in is never stuck.
    let kept = keep_exact_drafts(read, drafts);
    let drafts = kept.as_slice();
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    // The close names what it drops: a draft that closes the policy's window is signed only when its own value names
    // every live capsule it drops (grammar 2's `drops`), on every way of signing.
    check_exact_policy_writes(read, drafts)?;
    let Some(vault) = read.folded.vault.vault() else {
        return Err(Refusal::new(
            crate::core_body::part_b::words::NEEDS_ROOT,
            "a signed act of the authority log needs a rooted vault",
        ));
    };
    let mut next_seq: BTreeMap<PublicKey, u64> = BTreeMap::new();
    let mut parents = core_vault::log::heads(&read.snapshot);
    parents.sort();
    let mut out = Vec::with_capacity(drafts.len());
    // The keys whose pins THIS run offered: an offer already in the log was vouched by nobody here, so it never
    // spares the offer the act that binds the key must name as its parent.
    let mut offered: Vec<PublicKey> = Vec::new();
    let to_sign_all = prepare_exact_drafts(&read.folded.people, drafts);
    for to_sign in to_sign_all {
        // "Sign this first": the acting key is on the caller's own device. The act is the device's to sign, one
        // act a round: it is framed here, and taken only as the device signed exactly that frame for this call.
        if let Some(device) = own_device_key(gate, read, actor)
            .filter(|_| fixed.is_none() && to_sign.signer == MustSign::ActingKey)
        {
            // The device's key is not kept here: its pins come in with the verb's arguments, or the door says so.
            check_exact_bound_pins(read, drafts, &to_sign.draft, &offered)?;
            let seq = next_seq
                .entry(device)
                .or_insert_with(|| read.folded.vault.seq_of(&device).map_or(0, |(n, _)| n));
            *seq += 1;
            // Judged by the device key's pins for the use this act is signed for (a policy act: its dual record). The
            // pins are the FOLD's (`VaultPart::pins_of`), the ones the act is judged by: the log also holds a pin the
            // fold refused (a key's pin act after its first act), under which every dual act would count for nothing.
            let (use_of, pins) = (
                signature_use_of(&to_sign.draft.kind, &to_sign.draft.payload),
                read.folded.vault.pins_of(&device),
            );
            let framed = ActBody {
                vault: Some(vault),
                kind: to_sign.draft.kind,
                payload: to_sign.draft.payload,
                signer: device,
                seq: *seq,
                parents,
                at: times.authority,
                actor: None,
            };
            let act = gate.own_key.signed_as_framed(framed, &|act| {
                gate.with_mldsa87(|| device_signed_for(act, use_of, pins.as_ref()))
            })?;
            parents = vec![act.id()];
            offered.extend(core_vault::offered_pins(&act).map(|(key, _)| key));
            out.push(act);
            continue;
        }
        let (key, public) = match fixed.clone() {
            Some(fixed) => fixed,
            None => key_for(gate, read, actor, to_sign.signer)?,
        };
        // THE PIN BEFORE THE BINDING (the switch review, a key bound after a raise): a draft that enrols, binds or holds a
        // way back for a key with no pins is preceded by the offer of that key's own pins, made here where this
        // machine keeps the key and signed by the key that signs the draft, so the act that binds the key builds on
        // exactly these pins (Vault's `take_pins_at_binding`). Where the key is not kept here the verb hands its pins
        // in (`EnrolPinnedKeyArgs`, `BindOwnKeyArgs`); an Owner's key that comes with none while line 2 stands is
        // refused ([`pins_or_refusal`]).
        if let Some(bound) = key_the_draft_binds(&to_sign.draft).filter(|(_, bound)| {
            read.tables.line_raise_allowed
                && read.folded.vault.pins_of(bound).is_none()
                && !offered.contains(bound)
        }) {
            match core_vault::signer_pinned(&gate.keystore, &KeyHandle(bound.1.id()), vault) {
                Some(pinned) => {
                    let seq = next_seq
                        .entry(public)
                        .or_insert_with(|| read.folded.vault.seq_of(&public).map_or(0, |(n, _)| n));
                    *seq += 1;
                    let payload = postcard::to_allocvec(&core_vault::part::PinOffered {
                        pinned,
                        key: bound.1,
                    })
                    .expect("a pin encodes");
                    let body = ActBody {
                        vault: Some(vault),
                        kind: core_vault::part::KIND_SIGNER_PINNED,
                        payload,
                        signer: public,
                        seq: *seq,
                        parents,
                        at: times.authority,
                        actor: None,
                    };
                    let act = SignedAct::sign_for_use(
                        body,
                        &gate.keystore,
                        &key,
                        core_secret::SignatureUse::FrequentAct,
                    )
                    .ok_or_else(|| {
                        no_key("the keystore did not sign the offer of the key's pins")
                    })?;
                    parents = vec![act.id()];
                    out.push(act);
                    offered.push(bound.1);
                }
                None => pins_or_refusal(read, drafts, &to_sign.draft, bound.0)?,
            }
        }
        let seq = next_seq
            .entry(public)
            .or_insert_with(|| read.folded.vault.seq_of(&public).map_or(0, |(n, _)| n));
        *seq += 1;
        let named = if fixed.is_none() && to_sign.signer == MustSign::ActingKey {
            named_actor(&read.folded, actor, &public)
        } else {
            None
        };
        let use_of = use_signed_here(
            read.folded.vault.pins_of(&public).as_ref(),
            &to_sign.draft.kind,
            &to_sign.draft.payload,
        );
        let body = ActBody {
            vault: Some(vault),
            kind: to_sign.draft.kind,
            payload: to_sign.draft.payload,
            signer: public,
            seq: *seq,
            parents,
            at: times.authority,
            actor: named,
        };
        let act = SignedAct::sign_for_use(body, &gate.keystore, &key, use_of)
            .ok_or_else(|| no_key("the keystore did not sign with the key this act needs"))?;
        parents = vec![act.id()];
        offered.extend(core_vault::offered_pins(&act).map(|(key, _)| key));
        out.push(act);
    }
    Ok(out)
}

/// Signs `drafts` strictly with `signer`, never substituting `gate.signing_key` or another
/// locally kept key for the same person. Every draft must be an acting-key act; when `signer`
/// is not kept in this machine's keystore, signing proceeds through device signing rounds
/// (`OwnKeyActs`) pinned strictly to `signer`.
pub(crate) fn sign_drafts_exact(
    gate: &Gate,
    read: &ReadState,
    signer: PublicKey,
    drafts: &[ActDraft],
    times: Times,
) -> Result<Vec<SignedAct>, Refusal> {
    let kept = keep_exact_drafts(read, drafts);
    let drafts = kept.as_slice();
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    check_exact_policy_writes(read, drafts)?;
    let Some(vault) = read.folded.vault.vault() else {
        return Err(Refusal::new(
            crate::core_body::part_b::words::NEEDS_ROOT,
            "a signed act of the authority log needs a rooted vault",
        ));
    };
    let to_sign_all = prepare_exact_drafts(&read.folded.people, drafts);
    if to_sign_all
        .iter()
        .any(|item| item.signer != MustSign::ActingKey)
    {
        return Err(no_key("a hand-over only signs acts of the answering key"));
    }
    let local = exact_local_key(gate, signer);
    let mut seq = read.folded.vault.seq_of(&signer).map_or(0, |(n, _)| n);
    let mut parents = core_vault::log::heads(&read.snapshot);
    parents.sort();
    let mut offered = Vec::new();
    let mut out = Vec::with_capacity(to_sign_all.len());
    for to_sign in to_sign_all {
        check_exact_bound_pins(read, drafts, &to_sign.draft, &offered)?;
        seq += 1;
        let framed = ActBody {
            vault: Some(vault),
            kind: to_sign.draft.kind,
            payload: to_sign.draft.payload,
            signer,
            seq,
            parents,
            at: times.authority,
            actor: None,
        };
        let act = sign_one_exact(gate, read, signer, local, framed)?;
        parents = vec![act.id()];
        offered.extend(core_vault::offered_pins(&act).map(|(key, _)| key));
        out.push(act);
    }
    Ok(out)
}

fn keep_exact_drafts(read: &ReadState, drafts: &[ActDraft]) -> Vec<ActDraft> {
    drafts
        .iter()
        .filter(|draft| {
            read.tables.line_raise_allowed
                || draft.kind != core_vault::part::KIND_SIGNER_PINNED
                || postcard::from_bytes::<core_vault::part::PinOffered>(&draft.payload).is_err()
        })
        .cloned()
        .collect()
}

fn check_exact_policy_writes(read: &ReadState, drafts: &[ActDraft]) -> Result<(), Refusal> {
    for draft in drafts
        .iter()
        .filter(|d| core_gate_read::crypto_policy::writes_the_policy(&d.kind, &d.payload))
    {
        let written = core_setting::SettingActPayload::values_written(
            &draft.kind,
            &draft.payload,
            &core_secret::policy::KEY_CRYPTO_POLICY,
        );
        core_secret::policy::line_raise_built(&written, read.tables.line_raise_allowed)?;
        core_gate_read::crypto_policy::close_names_its_drops(&read.snapshot, &written)?;
    }
    Ok(())
}

fn prepare_exact_drafts(people: &core_people::PeoplePart, drafts: &[ActDraft]) -> Vec<DraftToSign> {
    let mut all: Vec<DraftToSign> = drafts.iter().map(|d| DraftToSign::of(people, d)).collect();
    // A body's offer of a key's pins is signed by the key that signs the act it is offered for, the next draft, when
    // that draft binds the offered key: that act builds on it and so vouches for it. An offer before any other draft
    // keeps its own signer.
    for i in (1..all.len()).rev() {
        let offered_key =
            postcard::from_bytes::<core_vault::part::PinOffered>(&all[i - 1].draft.payload)
                .ok()
                .map(|offer| offer.key);
        let binds_it = offered_key.is_some_and(|key| {
            key_the_draft_binds(&all[i].draft).is_some_and(|(_, bound)| bound == key)
        });
        if all[i - 1].draft.kind == core_vault::part::KIND_SIGNER_PINNED && binds_it {
            all[i - 1].signer = all[i].signer;
        }
    }
    all
}

fn exact_local_key(gate: &Gate, signer: PublicKey) -> Option<KeyHandle> {
    let handle = KeyHandle(signer.id());
    (gate.keystore.public(&handle) == Some(signer)).then_some(handle)
}

fn check_exact_bound_pins(
    read: &ReadState,
    drafts: &[ActDraft],
    draft: &ActDraft,
    offered: &[PublicKey],
) -> Result<(), Refusal> {
    if let Some((person, _)) = key_the_draft_binds(draft)
        .filter(|(_, bound)| read.folded.vault.pins_of(bound).is_none() && !offered.contains(bound))
    {
        pins_or_refusal(read, drafts, draft, person)?;
    }
    Ok(())
}

fn sign_one_exact(
    gate: &Gate,
    read: &ReadState,
    signer: PublicKey,
    local: Option<KeyHandle>,
    framed: ActBody,
) -> Result<SignedAct, Refusal> {
    if let Some(handle) = local {
        let use_of = use_signed_here(
            read.folded.vault.pins_of(&signer).as_ref(),
            &framed.kind,
            &framed.payload,
        );
        return SignedAct::sign_for_use(framed, &gate.keystore, &handle, use_of)
            .ok_or_else(|| no_key("the keystore did not sign with the exact answering key"));
    }
    let use_of = signature_use_of(&framed.kind, &framed.payload);
    let pins = read.folded.vault.pins_of(&signer);
    gate.own_key.signed_as_framed(framed, &|act| {
        gate.with_mldsa87(|| device_signed_for(act, use_of, pins.as_ref()))
    })
}

/// The person and the key a People draft enrols, binds to that person, or holds a way back for: the acts after which
/// the key may speak for the person. `None` for every other draft (a recovery root's enrolment among them).
fn key_the_draft_binds(draft: &ActDraft) -> Option<(core_people::PersonId, PublicKey)> {
    use core_people::acts::{
        HumanBinding, KIND_HUMAN_BINDING, KIND_KEY_ENROLLED, KIND_WAY_BACK_HELD, KeyEnrolment,
        WayBackHeld,
    };
    match &draft.kind {
        k if *k == KIND_KEY_ENROLLED => postcard::from_bytes::<KeyEnrolment>(&draft.payload)
            .ok()
            .filter(|e| e.class != core_people::KeyClass::RecoveryRoot)
            .map(|e| (e.person, e.key)),
        k if *k == KIND_HUMAN_BINDING => postcard::from_bytes::<HumanBinding>(&draft.payload)
            .ok()
            .map(|b| (b.person, b.key)),
        k if *k == KIND_WAY_BACK_HELD => postcard::from_bytes::<WayBackHeld>(&draft.payload)
            .ok()
            .map(|h| (h.person, h.new_key)),
        _ => None,
    }
}

/// THE GATE'S DOOR on a key that comes with no pins (the switch review, a key bound after a raise): while the policy in
/// force asks line 2 or above, an enrolment or a binding of a key for a person who is an Owner is refused in Vault's
/// word `vault.pin_first` unless the key's pins were offered before it; People cannot read Secret's line, the Gate
/// reads both. A key from a build before pins is told the same: its device hands its pins in. An Owner's way back is
/// asked the same at its start (`WayBackPinnedArgs`): its landing binds an owner key, which the fold counts only pinned.
/// The person's standing is asked AFTER the commit: an Owner as folded, or made one by a give of the Owner's role among
/// `drafts`. The door is the early, kind refusal; the fold judges every binding by the same rule (S1 of the pin line).
fn pins_or_refusal(
    read: &ReadState,
    drafts: &[ActDraft],
    draft: &ActDraft,
    person: core_people::PersonId,
) -> Result<(), Refusal> {
    use core_people::acts::{KIND_HUMAN_BINDING, KIND_KEY_ENROLLED, KIND_WAY_BACK_HELD};
    let binds = [KIND_KEY_ENROLLED, KIND_HUMAN_BINDING, KIND_WAY_BACK_HELD].contains(&draft.kind);
    let made_owner_here = |d: &ActDraft| {
        d.kind == core_grant::fold::act_kinds::GIVE
            && postcard::from_bytes::<core_grant::fold::Give>(&d.payload).is_ok_and(|g| {
                g.role == Some(core_grant::roles::OWNER)
                    && core_grant::HolderPerson::as_person(&g.holder) == Some(person)
            })
    };
    if !binds
        || !(core_grant::is_owner(person, &read.folded.grant, &read.folded.people)
            || drafts.iter().any(made_owner_here))
    {
        return Ok(());
    }
    let line = core_secret::policy::line_asked(&read.crypto_policy().value)
        .unwrap_or(core_secret::SIGNATURE_FORMAT);
    if line < core_secret::SIGNATURE_FORMAT_DUAL {
        return Ok(());
    }
    let why = format!(
        "line {line} of the signature policy stands and this Owner's key holds no pins: its device hands in its own proof of its post-quantum keys (`core_vault::signer_pinned`, made where the key is kept), offered before the act that binds it"
    );
    Err(Refusal::new(core_vault::words::PIN_FIRST, why))
}

/// The key that signs the actor's own acts, as a core verb's body is told it (`CoreFacts::signer`): the key this
/// machine signs with when it speaks for the actor, else the key on the actor's own device, which signs through
/// "sign this first" ([`OwnKeyActs`]). `None`: nobody's key signs for this actor here.
pub(crate) fn acting_key(gate: &Gate, read: &ReadState, actor: &ProvedActor) -> Option<PublicKey> {
    signer_for(gate, &read.folded, actor)
        .map(|(_, public)| public)
        .or_else(|| own_device_key(gate, read, actor))
}

/// The key on a device of the caller's own that must sign their act: a person proved by a key that this machine
/// does not keep, where no key this machine signs with speaks for them. `None` for everyone else.
fn own_device_key(gate: &Gate, read: &ReadState, actor: &ProvedActor) -> Option<PublicKey> {
    match actor {
        ProvedActor::Person(p) => match p.kind {
            ProofKind::Key { key, .. }
                if !gate.keystore.holds(&KeyHandle(key.id()))
                    && signer_for(gate, &read.folded, actor).is_none() =>
            {
                Some(key)
            }
            _ => None,
        },
        _ => None,
    }
}

/// "Sign this first" (card T23: the door by which a key on a person's own device signs an act through `call`; the
/// invitee's accept shows the same two steps). The Gate keeps no key of that device, so a call whose act that key
/// must sign is answered `gate.sign_this_first` and writes nothing; the frame to sign is kept here under the
/// call's id ([`Gate::acts_to_sign`]). The caller's device signs exactly that frame, hands it in
/// ([`Gate::hand_signed_acts`]) and tells the SAME call again: the act is taken only when it is one this Gate asked
/// for under that call's id, still the frame this run makes (the same kind, payload, signer, number and parents),
/// signed no later than now, and verifies. It lands in the call's one commit, once: the call's id then answers
/// its first answer. Each call's frames, and what was handed in for it, are kept under that call's id alone, so two
/// callers whose devices are asked to sign at the same moment each find their own frames (M2-08); a close forgets them
/// and the caller asks again.
/// It can NOT sign for anyone: the act is its signer's own, and the fold judges it as that key's act.
#[derive(Default)]
pub(crate) struct OwnKeyActs(std::sync::Mutex<OwnKeyState>);

#[derive(Default)]
struct OwnKeyState {
    /// The host's call that runs now, and whether this run asked its device to sign.
    running: Option<crate::CallId>,
    asked_now: bool,
    /// The frames asked of a device, under the call that asked: one list for each call still waiting for its device.
    asked: BTreeMap<crate::CallId, Vec<ActBody>>,
    /// What a device signed, handed in under the call it was signed for, for that call's next telling.
    handed: BTreeMap<crate::CallId, Vec<SignedAct>>,
}

impl OwnKeyActs {
    fn state(&self) -> std::sync::MutexGuard<'_, OwnKeyState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// A host's call starts: the frames asked from now on are asked under its id.
    pub(crate) fn runs(&self, call: crate::CallId) {
        let mut state = self.state();
        (state.running, state.asked_now) = (Some(call), false);
    }
    /// The tick resumes the held act of `call` after its yes (q58): its frames are asked under that call, as its
    /// seat's telling asks them, when no host's call runs now. True when it runs under `call` (then [`Self::ran`]).
    pub(crate) fn runs_if_idle(&self, call: crate::CallId) -> bool {
        let mut state = self.state();
        if state.running.is_some() {
            return false;
        }
        (state.running, state.asked_now) = (Some(call), false);
        true
    }
    /// True when the Gate itself asked a device to sign in the run of `call` that is going on: a refusal with the
    /// door's word from anywhere else (a pack's body can say any word) is a refusal like every other.
    pub(crate) fn asked_in_this_run(&self, call: crate::CallId) -> bool {
        let state = self.state();
        state.asked_now && state.running == Some(call)
    }
    /// The call ended: what was handed in for it is spent; its frames stay only while its answer still asks for them.
    /// Another call's frames and handed acts are that call's, and stay.
    pub(crate) fn ran(&self, call: crate::CallId, still_asked: bool) {
        let mut state = self.state();
        state.running = None;
        state.handed.remove(&call);
        if !still_asked {
            state.asked.remove(&call);
        }
    }
    pub(crate) fn asked(&self, call: crate::CallId) -> Vec<ActBody> {
        self.state().asked.get(&call).cloned().unwrap_or_default()
    }
    pub(crate) fn hand(&self, call: crate::CallId, acts: Vec<SignedAct>) {
        self.state().handed.insert(call, acts);
    }
    /// The act the device signed over exactly `framed` (its own moment of signing apart), or the refusal that asks
    /// for it, with the frame kept.
    fn signed_as_framed(
        &self,
        framed: ActBody,
        signed_for_its_use: &dyn Fn(&SignedAct) -> bool,
    ) -> Result<SignedAct, Refusal> {
        let not_running = || {
            no_key(
                "the key that must sign this act is on the caller's own device, and only a host's call asks a device to sign",
            )
        };
        let state = self.state();
        let call = state.running.ok_or_else(not_running)?;
        let asked_here = |body: &ActBody| {
            state
                .asked
                .get(&call)
                .is_some_and(|frames| frames.contains(body))
        };
        let fits = |act: &&SignedAct| {
            act.body.at <= framed.at
                && act.body
                    == ActBody {
                        at: act.body.at,
                        ..framed.clone()
                    }
                && asked_here(&act.body)
        };
        let candidates: Vec<SignedAct> = state
            .handed
            .get(&call)
            .into_iter()
            .flatten()
            .filter(fits)
            .cloned()
            .collect();
        drop(state);

        // Verification can take much longer than reading the frames. Never tie up other callers waiting on it.
        if let Some(act) = candidates.into_iter().find(|act| signed_for_its_use(act)) {
            return Ok(act);
        }
        let mut state = self.state();
        if state.running != Some(call) {
            return Err(not_running());
        }
        // The same frame asked again (its moment apart: the tick's resume after a yes, then the seat's telling) is
        // kept once: the device signs the first, which still fits.
        let frames = state.asked.entry(call).or_default();
        if !frames.iter().any(|kept| {
            *kept
                == ActBody {
                    at: kept.at,
                    ..framed.clone()
                }
        }) {
            frames.push(framed);
        }
        state.asked_now = true;
        Err(Refusal::new(
            crate::words::SIGN_THIS_FIRST,
            "this act is signed by the key on the caller's own device: sign the bytes this Gate keeps for the call, hand them in, and tell the same call again",
        ))
    }
}

#[test]
fn an_agents_risky_setting_waits_for_checkin_before_the_device_gets_a_frame() {
    use crate::core_body::part_a::setting::{SET, SlotValue, WriteMode};
    use crate::tables::{RECOVERY_WAIT_DEFAULT_MS, keys::RECOVERY_WAIT_MS};
    use crate::types::CallId;
    use core_decls::grant::Holder;
    use core_decls::setting::Value;
    use proofs_host::{
        Build, Reach, SettingPlace, Vault, done, log_place, openings::plain, refused,
    };

    let mut vault = Vault::open(Build::default());
    let agent = vault.let_in_agent("scout", None);
    let actor = Holder::person(agent.person);
    let power = proofs_host::setting_key_power(&RECOVERY_WAIT_MS).unwrap();
    vault.give(actor, None, &[SET, power], Reach::Vault);
    let slot = SlotValue {
        key: RECOVERY_WAIT_MS,
        place: SettingPlace::Vault,
        value: Value::Int(2 * RECOVERY_WAIT_DEFAULT_MS),
    };
    // The door sends a bare value. An explicit Pin reaches the guard even for a longer wait.
    let place = log_place();
    for (name, frame) in [
        ("value", plain(&slot)),
        ("pin", plain(&slot.with_mode(WriteMode::Pin))),
    ] {
        let call = CallId::of(&[name.as_bytes()]);
        let first = vault.call_named(name, &agent.key, SET, frame.clone(), place);
        let gate = vault.host().gate();
        assert!(gate.call_is_held_for(name, place, actor), "{first:?}");
        let proof = vault.proof_of(call, &agent.key);
        assert!(vault.host().acts_to_sign(call, &proof).is_empty());

        vault.answer_the_one_open_ask();
        let approved = vault.call_named(name, &agent.key, SET, frame.clone(), place);
        assert_eq!(refused(approved).word, crate::words::SIGN_THIS_FIRST);
        let proof = vault.proof_of(call, &agent.key);
        let frames = vault.host().acts_to_sign(call, &proof);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].signer, vault.public_key_of(&agent.key));
        let signed = vault.call_named_signed(name, &agent.key, SET, frame, place);
        done(signed, &SET);
    }
}

#[cfg(test)]
#[path = "sign_device_tests.rs"]
mod sign_device_tests;
