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

/// The hand-over's step on the home machine, for `call`'s route of `replica.hand_over_home`
/// (`call/hands.rs`, step `HandOverHome`, which refuses `gate.hands_not_built` until it calls this):
/// the input form decoded; the kinds of the tables; Machine's part as the fold has it; this
/// machine's own key (the adopting machine checks the seal against the key Machine's record of
/// the old home names, so it is the machine's key, not the owner's); the image sealed under
/// Secret's file key of this copy's storage id. The answer's batch is Replica's record ("sealed,
/// not yet adopted": this machine freezes from that commit on); the image goes to the host after
/// the commit, as an archive does (`After::ForHost(handed.image.to_bytes())`).
// TRIAL[gate-jb-3]: no notion says which key seals the hand-over's image nor how the new home gets it: Secret's `FileKey` never leaves its keystore and Secret has no door that wraps a file key for another machine's public key, so the image is sealed under this copy's file key and the new home cannot open it to adopt.
#[doc(hidden)]
pub fn hand_over_step(gate: &mut Gate, read: &ReadState, cx: &ActContext, input: &[u8]) -> Result<(CoreAnswer, HandedOver), Refusal> {
    let a: HandOverArgs = args(&HAND_OVER_HOME, input)?;
    let kinds: Vec<KindDecl> = read.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let me = MachineId(read.machine);
    let key = machine_key_here(&gate.keystore, &read.folded.machine, me)?;
    let image_key = gate.keystore.file_key(read.copy.storage)?;
    let facts = HandOverFacts { kinds: &kinds, machines: &read.folded.machine, me, to: a.to, mark: &a.mark };
    hand_over_outside_body(&read.snapshot, &facts, &image_key, &gate.keystore, &key, cx)
}

/// This machine's own key, by Machine's record of it in the fold, when the keystore here holds it.
fn machine_key_here(keystore: &Keystore, machines: &MachinePart, me: MachineId) -> Result<KeyHandle, Refusal> {
    machines
        .record(&me)
        .map(|r| KeyHandle(r.key.id()))
        .filter(|k| keystore.holds(k))
        .ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "this machine's own key, the one its profile names, is not in the keystore here"))
}

impl Gate {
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
    let carries = core_replica::Carriage::of(&read.folded.grant, me);
    core_replica::copies::export_fullness(&read.snapshot, &read.folded.machine, me, level, &carries)
}
