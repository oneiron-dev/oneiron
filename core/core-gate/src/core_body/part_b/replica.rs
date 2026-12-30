//! Replica's verbs at the Gate: the steps of them that need the Gate itself (its keystore, a raw snapshot, the level
//! `receive` reads), and so cannot be in `core-gate-bodies`, which never names the Gate. Everything else of Replica's verbs
//! is that crate's `core_body::part_b::replica`, re-exported here, so the path `core_body::part_b::replica` reads as before
//! the cut.
//!
//! Join B gave the Gate's side of three values that had no source (NOTES-JOIN-B.md): the hand-over's input form
//! `HandOverArgs` (in the bodies' crate), whose signed mark the picked machine makes with [`Gate::mark_full_copy`]; the step
//! the route runs, [`hand_over_step`]; and whether a copy is proved full for an export, [`fullness_here`].

#![allow(
    dead_code,
    reason = "as in `core_body/part_b.rs`, where these stood before the cut: `hand_over_step` is the step that `call/hands.rs` (`Step::HandOverHome`) refuses `gate.hands_not_built` in place of, and the walk calls it; `fullness_here` is for the export's route"
)]

pub use core_gate_bodies::core_body::part_b::replica::*;

use crate::Gate;
use crate::core_body::part_b::args;
use crate::types::{CoreAnswer, ReadState, Times};
use core_base::register::Refusal;
use core_machine::{MachineId, MachinePart};
use core_pack_api::ActContext;
use core_replica::copies::{Fullness, HandOverFacts, HandedOver, SignedFullCopyMark};
use core_secret::{KeyHandle, Keystore};
use core_rows::store::KindDecl;

opened! {
/// The hand-over's step on the home machine, for `call`'s route of `replica.hand_over_home`
/// (`call/hands.rs`, step `HandOverHome`, which refuses `gate.hands_not_built` until it calls this):
/// the input form decoded; the kinds of the tables; Machine's part as the fold has it; this
/// machine's own key (the adopting machine checks the seal against the key Machine's record of
/// the old home names, so it is the machine's key, not the owner's); the image sealed under
/// Secret's file key of this copy's storage id. The answer's batch is Replica's record ("sealed,
/// not yet adopted": this machine freezes from that commit on); the image goes to the host after
/// the commit, as an archive does (`After::ForHost(handed.image.to_bytes())`).
// TRIAL[gate-jb-3]: no notion says which key seals the hand-over's image nor how the new home gets it: Secret's `FileKey` never leaves its keystore and Secret has no door that wraps a file key for another machine's public key, so the image is sealed under this copy's file key and the new home cannot open it to adopt.
pub fn hand_over_step(gate: &mut Gate, read: &ReadState, cx: &ActContext, input: &[u8]) -> Result<(CoreAnswer, HandedOver), Refusal> {
    let a: HandOverArgs = args(&HAND_OVER_HOME, input)?;
    let kinds: Vec<KindDecl> = read.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let me = MachineId(read.machine);
    let key = machine_key_here(&gate.keystore, &read.folded.machine, me)?;
    let image_key = gate.keystore.file_key(read.copy.storage)?;
    let facts = HandOverFacts { kinds: &kinds, machines: &read.folded.machine, me, to: a.to, mark: &a.mark };
    hand_over_outside_body(&read.snapshot, &facts, &image_key, &gate.keystore, &key, cx)
}
}

/// This machine's own key, by Machine's record of it in the fold, when the keystore here holds it.
pub(crate) fn machine_key_here(keystore: &Keystore, machines: &MachinePart, me: MachineId) -> Result<KeyHandle, Refusal> {
    machines
        .record(&me)
        .map(|r| KeyHandle(r.key.id()))
        .filter(|k| keystore.holds(k))
        .ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "this machine's own key, the one its profile names, is not in the keystore here"))
}

impl Gate {
    /// The one place of the Gate that finds this machine's own signing key in its keystore,
    /// writing nothing to the log or store and never minting a second key.
    ///
    /// Checks in order:
    /// 1. Machine's folded record for this machine (a rooted vault or a paired copy once its log
    ///    arrived);
    /// 2. `self.signing_key` (a joining copy after `answer_pairing`, live or reopened before its
    ///    log arrives);
    /// 3. The `gate.local` machine-key row made before the first commit (card T26: a vault with
    ///    no root yet, `Start::NoRootYet`, or any copy that stored that row);
    /// 4. Kept signing keys in `self.keystore` matching `MachineId::of_key(public) == me`
    ///    (excluding ephemeral recovery-kit keys).
    ///
    /// Every candidate is checked against `self.keystore` and `MachineId::of_key(&public) == me`,
    /// so an owner key, a host key, or another machine's key is never returned.
    pub(crate) fn own_machine_key(&self) -> Option<KeyHandle> {
        let me = MachineId(self.machine);
        let matches_me = |k: &KeyHandle| {
            self.keystore
                .public(k)
                .is_some_and(|public| MachineId::of_key(&public) == me)
        };
        if let Some(k) = self
            .folded
            .machine
            .record(&me)
            .map(|r| KeyHandle(r.key.id()))
            .filter(matches_me)
        {
            return Some(k);
        }
        if let Some(k) = self.signing_key.filter(matches_me) {
            return Some(k);
        }
        crate::open::read_machine_key(&self.store.snapshot())
            .map(|p| KeyHandle(p.id()))
            .filter(matches_me)
            .or_else(|| {
                self.keystore
                    .find_key(|public| MachineId::of_key(public) == me)
            })
    }

    /// The public half of this machine's own door and peer signing key, if held in this keystore
    /// and matching `self.machine`. Used to key host signer caches without copying seed material.
    pub fn machine_signer_key(&self) -> Option<core_secret::PublicKey> {
        self.own_machine_key().and_then(|k| self.keystore.public(&k))
    }

    /// This machine's own key, lent to the host to sign under Replica's peer proof alone
    /// (`core_replica::path::PURPOSE_PEER_PROOF`): the door that is handed another machine's units proves with it that
    /// it is this machine, beside the Gate's loop. Comes from [`Gate::own_machine_key`]; `None`
    /// when the keystore here keeps no such key.
    pub fn peer_signer(&self) -> Option<core_secret::PurposeSigner> {
        self.own_machine_key()
            .and_then(|k| self.keystore.signer_for(&k, core_replica::path::PURPOSE_PEER_PROOF))
    }

    /// This machine's own key, lent to the host to bind its transport identity (an iroh endpoint, OF-535) under
    /// `core_replica::path::PURPOSE_TRANSPORT_BINDING` alone, and to derive that identity's secret from
    /// (`PurposeSigner::derive_secret` under `core_replica::path::PURPOSE_TRANSPORT_SECRET`). Comes from
    /// [`Gate::own_machine_key`]; `None` when the keystore here keeps no such key.
    pub fn transport_binding_signer(&self) -> Option<core_secret::PurposeSigner> {
        self.own_machine_key()
            .and_then(|k| self.keystore.signer_for(&k, core_replica::path::PURPOSE_TRANSPORT_BINDING))
    }

    /// This machine's own key, lent to the host to prove its outside WebSocket door over a
    /// sealed TLS 1.3 channel binding under [`core_machine::PURPOSE_WS_DOOR_PROOF`] alone.
    /// Comes from [`Gate::own_machine_key`]; `None` when the keystore here keeps no key whose
    /// [`MachineId::of_key`] is this machine.
    pub fn ws_door_signer(&self) -> Option<core_secret::PurposeSigner> {
        self.own_machine_key()
            .and_then(|k| self.keystore.signer_for(&k, core_machine::PURPOSE_WS_DOOR_PROOF))
    }

    /// Checks whether `peer` presenting `key` is admitted to link with this machine over the
    /// outside door:
    /// - this vault must still be serving (VA-4);
    /// - `key` must derive `peer`, and `peer` must not be this machine itself;
    /// - on a joined, rooted copy, `peer` must hold a standing (`In`) machine record in the vault
    ///   with that exact `key`;
    /// - on a joining copy before the log arrives, only the exact machine whose pairing link this
    ///   copy answered (`LocalRow::pairing.shown_on`) is admitted (and no vault rows exist here to
    ///   hand out while unjoined).
    pub fn verify_peer_membership(
        &self,
        peer: MachineId,
        key: &core_secret::PublicKey,
    ) -> Result<(), Refusal> {
        self.serves()?;
        if MachineId::of_key(key) != peer {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the peer's signing key does not match its machine id",
            ));
        }
        if peer == MachineId(self.machine) {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "a machine cannot open a peer link to itself",
            ));
        }
        if !self.copy.joined || !self.folded.rooted {
            let expected = crate::open::read_local(&self.store.snapshot())
                .and_then(|local| local.pairing)
                .map(|offer| offer.shown_on);
            if expected == Some(peer) {
                return Ok(());
            }
            return Err(Refusal::new(
                core_machine::words::UNKNOWN_MACHINE,
                "the dialling machine is not in the vault",
            ));
        }
        if let Some(record) = self.folded.machine.record(&peer) {
            if record.standing != core_machine::MachineStanding::In {
                return Err(Refusal::new(
                    crate::judge::words::MACHINE_NOT_STANDING,
                    "the dialling machine is not standing in the vault",
                ));
            }
            if &record.key != key {
                return Err(Refusal::new(
                    core_people::words::BAD_PROOF,
                    "the dialling machine's key does not match its record in the vault",
                ));
            }
            return Ok(());
        }
        Err(Refusal::new(
            core_machine::words::UNKNOWN_MACHINE,
            "the dialling machine is not in the vault",
        ))
    }

    /// True while `peer` remains permitted to keep an open peer link with this machine (either
    /// standing in the vault once joined and rooted, or the answered pairing link's issuer before
    /// the log arrives).
    pub fn is_peer_machine_standing(&self, peer: MachineId) -> bool {
        if self.serves().is_err() || peer == MachineId(self.machine) {
            return false;
        }
        if !self.copy.joined || !self.folded.rooted {
            return crate::open::read_local(&self.store.snapshot())
                .and_then(|local| local.pairing)
                .is_some_and(|offer| offer.shown_on == peer);
        }
        self.folded
            .machine
            .record(&peer)
            .is_some_and(|record| record.standing == core_machine::MachineStanding::In)
    }

    /// This machine's signed mark of what its copy holds (Replica's `mark_full_copy`, signed with
    /// this machine's own key, the one Machine's fold names for it): the value the owner hands the
    /// home machine in [`HandOverArgs`] when he picks this machine as the new home. It reads every
    /// row and writes nothing.
    pub fn mark_full_copy(&self, times: Times) -> Result<SignedFullCopyMark, Refusal> {
        let view = self.store.snapshot();
        let kinds: Vec<KindDecl> = self.tables.kinds.iter().map(|d| d.what.clone()).collect();
        let me = MachineId(self.machine);
        let key = machine_key_here(&self.keystore, &self.folded.machine, me)?;
        core_replica::copies::mark_full_copy(&view, &kinds, me, &self.keystore, &key, times.authority)
    }
}

/// Whether the copy an export is read from is proved full, for `call`'s route of `replica.export`
/// (`call/hands.rs`, step `Export`): Replica's `export_fullness` (its third pass, item 7: not
/// joined, no; the home, yes; the one machine in, yes; any other machine only at the full-copy
/// level with a whole, unnarrowed Grant and caught up against the home, RP-11). The Gate hands it
/// this machine's level in force and its carriage (gate-j1-7 and gate-jb-4 closed; replica-29).
pub(crate) fn fullness_here(read: &ReadState) -> Fullness {
    let me = MachineId(read.machine);
    let level = crate::receive::handed::level_in_force(&read.snapshot, &read.tables, &read.folded.grant, me, read.times.authority);
    let carries = core_replica::Carriage::of_at(&read.folded.grant, me, read.times.authority);
    core_replica::copies::export_fullness(&read.snapshot, &read.folded.machine, me, level, &carries)
}

/// The hand-over's step by card T26, for `call`'s route of `replica.hand_over_home` (`call/hands.rs`, step
/// `HandOverHome`): the record of the compare both machines signed, judged against what the next home holds NOW
/// (its level in force and what its Grant carries); the image sealed for the next home's ACTIVE receiving key
/// under the encryption policy read on this act's snapshot; the image's registration and the draft that names its
/// key records in the answer. A seal that must wait refuses with `secret.seal_waits_for_policy`, on which `call`
/// parks the act. It reads this machine's rows and can NOT reach another machine's.
pub(crate) fn hand_over_on_compare_step(gate: &Gate, read: &ReadState, cx: &ActContext, input: &[u8]) -> Result<(CoreAnswer, HandedOver), Refusal> {
    let a: HandOverOnCompareArgs = args(&HAND_OVER_HOME, input)?;
    let kinds: Vec<KindDecl> = read.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let me = MachineId(read.machine);
    let key = machine_key_here(&gate.keystore, &read.folded.machine, me)?;
    let facts = core_replica::copies::HandOverOnCompare { kinds: &kinds, local: LOCAL_TO_ONE_MACHINE, machines: &read.folded.machine, me, to: a.to, compare: &a.compare };
    let level = crate::receive::handed::level_in_force(&read.snapshot, &read.tables, &read.folded.grant, a.to, read.times.authority);
    let carries = core_replica::Carriage::of_at(&read.folded.grant, a.to, read.times.authority);
    hand_over_on_compare_outside_body(&read.snapshot, &facts, (level, &carries), &read.crypto_policy(), &gate.keystore, &key, cx)
}

/// The kinds the Gate writes for one machine alone though they are declared to travel, left out of a compare with
/// the home on both sides: none today (a receipt of an arrival has a kind of its own that stays, card T21).
pub(crate) const LOCAL_TO_ONE_MACHINE: &[core_base::register::Name] = &[];

impl Gate {
    /// On the home: what it holds of the kinds that travel, at this commit (Replica's point of card T26). The host
    /// carries it to the copy that compares. It reads every row and writes nothing.
    pub fn home_point(&self, times: Times) -> core_replica::copies::HomePoint {
        let kinds: Vec<KindDecl> = self.tables.kinds.iter().map(|d| d.what.clone()).collect();
        core_replica::copies::point_at_home_leaving_out(&self.store.snapshot(), &kinds, LOCAL_TO_ONE_MACHINE, MachineId(self.machine), times.authority)
    }

    /// On the copy: compares what it holds with the home's point and signs the record with this machine's own key
    /// when it lacks no row of it (Replica's `compare_with_home`). Refused with the count of the rows it lacks.
    pub fn compare_with_home(&self, point: &core_replica::copies::HomePoint) -> Result<core_replica::copies::CompareRecord, Refusal> {
        let kinds: Vec<KindDecl> = self.tables.kinds.iter().map(|d| d.what.clone()).collect();
        let me = MachineId(self.machine);
        let key = machine_key_here(&self.keystore, &self.folded.machine, me)?;
        core_replica::copies::compare_with_home_leaving_out(&self.store.snapshot(), &kinds, LOCAL_TO_ONE_MACHINE, point, me, &self.keystore, &key)
    }

    /// On the home: checks that the record is of this point and signed by the copy it names, then signs too.
    pub fn countersign_compare(&self, point: &core_replica::copies::HomePoint, record: &core_replica::copies::CompareRecord) -> Result<core_replica::copies::CompareRecord, Refusal> {
        let key = machine_key_here(&self.keystore, &self.folded.machine, MachineId(self.machine))?;
        core_replica::copies::countersign_compare(point, record, &self.folded.machine, &self.keystore, &key)
    }

    /// This machine states its keys to the vault, each in a signed act of its own key, through the commit door: the
    /// key it receives sealed things with (`machine.receiving_key`, card T26: until then nothing can be sealed for
    /// it, the hand-over's image included) and the ML-DSA-87 key its receipts are signed with
    /// (`machine.signing_key_pinned`: until then another machine judges its receipts by the classical key alone).
    /// The private halves never leave this machine's keystore. A host calls it until [`Gate::states_its_keys`]; called again
    /// it states the same two keys again, which changes nothing (the same records, the same pin). It can NOT
    /// replace a key: a new receiving key is a new generation of the machine's key records.
    pub fn state_this_machines_keys(&mut self, times: Times) -> Result<(), Refusal> {
        let me = MachineId(self.machine);
        let key = machine_key_here(&self.keystore, &self.folded.machine, me)?;
        let vault = self.folded.vault.vault().ok_or_else(|| Refusal::new(crate::core_body::part_b::words::NEEDS_ROOT, "the vault has no id"))?;
        let receives = self.keystore.receiving_key()?;
        if !self.keystore.is_saved() {
            self.keystore.save()?;
        }
        let pin = core_machine::signing_pin::signing_pin_draft(&self.keystore, &key, vault).ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "this machine's own key is not in the keystore here"))?;
        let drafts = [core_machine::pairing::receiving_key_draft(me, receives), pin].map(crate::core_body::part_b::act);
        let read = self.read_state(times);
        // Signed with THIS MACHINE's own key, whatever key this machine signs people's acts with (on the machine that
        // made the vault that is the Owner's): Machine's fold counts both statements only from the machine itself.
        let public = self.keystore.public(&key).ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "this machine's own key is not in the keystore here"))?;
        let acts = crate::call::sign::sign_drafts_with(self, &read, &crate::judge::ProvedActor::Machine(me), (key, public), &drafts, times)?;
        let call = crate::CallId::of(&[b"this machine states its keys", &me.0.to_stored()]);
        let mut plan = crate::open::plan_of(call, crate::open::VERB_MACHINE_KEYS_STATED, core_decls::grant::Holder::machine(me.0), crate::types::Origin::Host, crate::types::ReceiptEnd::Applied, core_rows::store::Batch::new());
        plan.acts = acts;
        crate::commit::commit_at(self, plan, times).map(|_| ())
    }

    /// Whether the vault as this machine holds it has BOTH keys of [`Gate::state_this_machines_keys`] stated by this
    /// machine: its receiving key and the pin of the key its receipts are signed with. A vault written by a build
    /// that stated the receiving key alone answers false, so its host states them again: the receiving key it
    /// states again changes nothing and the pin that was missing is published.
    pub fn states_its_keys(&self) -> bool {
        let me = MachineId(self.machine);
        self.states_its_receiving_key() && self.folded.machine.has_pinned_a_signing_key(&me)
    }
}
