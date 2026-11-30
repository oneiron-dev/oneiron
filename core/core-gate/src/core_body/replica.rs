//! Replica's verbs (step 2, seam 2; step 3, 1.13; "What a bare node can do" items 4 and 9): take
//! the whole vault out as an archive; bring an archive in; seal an image; hand the home machine
//! over; say that no other machine is left (the owner's word that joins a restored copy).
//!
//! Replica's moves over copies read EVERY row of a moment (`core_replica::copies::WholeView`, a raw
//! snapshot), and three of them sign or seal with a key (the archive's manifest, the image, the
//! hand-over's seal). A `CoreVerbFn` is handed a narrowed `&dyn View` and no keystore, so these
//! verbs are declared here and run by the Gate through the `*_outside_body` functions below; their
//! `CoreVerbFn` refuses with `gate.body_needs_handle`.
//!
//! The owner's own export is never held back (DESIGN.md part 5, "Not limits"): it reaches the
//! guarded effect "secrets out in bulk" and the loss "a secret leaving" only when it carries
//! secrets, so it is two verbs, and Check-in's `OwnerOwnAct::OwnExport` lets his own go unasked.
//!
//! Join B gave the Gate's side of three values that had no source (NOTES-JOIN-B.md):
//! - the hand-over's input form, [`HandOverArgs`]: the machine the owner picks and its signed mark
//!   of what it holds, which the picked machine makes with [`Gate::mark_full_copy`] (Replica's
//!   `mark_full_copy`, signed with that machine's own key), and the step the route runs,
//!   [`hand_over_step`];
//! - whether a copy is proved full for an export, [`fullness_here`].

use super::{args, draft, effects, needs_handle, needs_root, output, write};
use crate::Gate;
use crate::types::{CoreAnswer, CoreFacts, CoreVerb, ReadState, Times};
use core_checkin::{classes, effects as guarded};
use core_pack::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_machine::{MachineId, MachinePart};
use core_replica::copies::{
    BringIn, BroughtIn, Fullness, HandOverFacts, HandedOver, ImageForm, KIND_ACT_NO_OTHER_MACHINE_LEFT, NoOtherMachineLeft, SavedImage,
    SignedFullCopyMark, TakeOut, VaultArchive, WholeView,
};
use core_secret::{FileKey, KeyHandle, Keystore, PublicKey};
use core_setting::Loss;
use core_store::{Batch, KindDecl, View};
use core_vault::SignedAct;
use core_vault::checkpoint::QuorumPolicy;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const EXPORT: Name = Name::new("replica.export");
pub const EXPORT_WITH_SECRETS: Name = Name::new("replica.export_with_secrets");
pub const IMPORT: Name = Name::new("replica.import");
pub const SEAL_IMAGE: Name = Name::new("replica.seal_image");
pub const HAND_OVER_HOME: Name = Name::new("replica.hand_over_home");
pub const NO_OTHER_MACHINE_LEFT: Name = Name::new("replica.no_other_machine_left");
pub const SAY_FOLLOWS: Name = Name::new("replica.say_follows");

/// `replica.say_follows` (its input form `replica.say_follows_args`): what this machine follows,
/// in Replica's row `replica.follows` (the worlds, the start of its window, what it opened). The
/// row is the machine's own word; every sender reads it inside the Grant and the level (RP-6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayFollowsArgs {
    pub worlds: BTreeSet<core_base::fingerprint::Id>,
    pub since: Option<core_scope::Moment>,
    pub opened: BTreeSet<core_store::RowKey>,
}

/// `replica.hand_over_home` (its declared input form `replica.hand_over_args`): the machine the
/// owner picks as the new home, and that machine's signed mark of what its copy holds, which the
/// home judges against its own rows (RP-8: "Replica judges that B holds a full copy").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOverArgs {
    pub to: MachineId,
    pub mark: SignedFullCopyMark,
}

/// `replica.import`: the archive's files, as `VaultArchive::from_files` takes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportArgs {
    pub files: BTreeMap<String, Vec<u8>>,
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let copies = [effects::COPIES];
    vec![
        CoreVerb { decl: write(EXPORT, "replica.nothing", "replica.vault_archive", classes::REVERSIBLE_WORK, Undo::OneWay, &copies, &[], EXPORT), run: export },
        CoreVerb {
            decl: write(
                EXPORT_WITH_SECRETS,
                "replica.nothing",
                "replica.vault_archive",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &[effects::COPIES, guarded::SECRETS_OUT_IN_BULK],
                &[Loss::SecretLeaving],
                EXPORT_WITH_SECRETS,
            ),
            run: export,
        },
        // One act of the owner, into an empty place only (Replica's rule).
        CoreVerb { decl: write(IMPORT, "replica.import_args", "replica.bring_in_report", classes::REVERSIBLE_WORK, Undo::Unstated, &copies, &[], IMPORT), run: import },
        CoreVerb { decl: write(SEAL_IMAGE, "replica.nothing", "replica.saved_image", classes::REVERSIBLE_WORK, Undo::OneWay, &copies, &[], SEAL_IMAGE), run: seal_image },
        // Only a full copy becomes the home (DESIGN.md part 5: data with no copy).
        CoreVerb {
            decl: write(HAND_OVER_HOME, "replica.hand_over_args", "replica.hand_over_record", classes::REVERSIBLE_WORK, Undo::Unstated, &copies, &[Loss::DataWithNoCopy], HAND_OVER_HOME),
            run: hand_over_home,
        },
        // The owner's word joins a restored copy as the vault: work that was waiting starts.
        // TRIAL[verbs-b-24]: the owner's word lets a restored copy start sends and paid work (DESIGN.md part 5: "a restored copy that has not joined a live machine starts nothing", carriers money and one-way sends), yet the verb makes no money leave and has nothing to quote; Pack declares a loss of money only with a quote, so the word declares none.
        // A paired machine says, for itself, what it follows: under the one power pairing gives
        // (`machine.hold`), so the Grant that lets it hold a place lets it say what it wants there.
        CoreVerb {
            decl: write(SAY_FOLLOWS, "replica.say_follows_args", "replica.nothing", classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SAY_FOLLOWS }, &copies, &[], core_machine::powers::HOLD),
            run: say_follows,
        },
        CoreVerb {
            decl: write(NO_OTHER_MACHINE_LEFT, "replica.nothing", "replica.nothing", classes::REVERSIBLE_WORK, Undo::OneWay, &copies, &[], NO_OTHER_MACHINE_LEFT),
            run: no_other_machine_left,
        },
    ]
}

/// Replica's `say_follows` for the machine that calls: only a machine for itself (Replica refuses
/// another machine's row), and only worlds its Grant admits (`Carriage::of`, as `receive` reads it).
fn say_follows(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: SayFollowsArgs = args(&SAY_FOLLOWS, input)?;
    let this = super::this_machine(facts);
    if cx.actor != core_grant::Holder::machine(this.0) {
        return Err(Refusal::new(core_replica::words::NOT_OWN_FOLLOWS, "a machine says only what it follows itself, on itself"));
    }
    let carries = core_replica::Carriage::of(&facts.folded.grant, this);
    let follows = core_replica::Follows { machine: this, worlds: a.worlds, since: a.since, opened: a.opened, at: cx.at };
    let batch = core_replica::say_follows(view, this, &carries, &follows)?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn export(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&EXPORT, "every row of the moment (a whole view), the owner's secrets opened, and the key that signs the manifest", "core_body::part_b::replica::export_outside_body"))
}

fn import(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&IMPORT, "every row of the moment (a whole view)", "core_body::part_b::replica::import_outside_body"))
}

fn seal_image(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&SEAL_IMAGE, "a whole view and the image's file key", "core_body::part_b::replica::seal_image_outside_body"))
}

fn hand_over_home(_cx: &ActContext, _view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    Err(needs_handle(&HAND_OVER_HOME, "a whole view, the image's file key and the home machine's key", "core_body::part_b::replica::hand_over_outside_body"))
}

// TRIAL[verbs-b-25]: Replica's export, import, image and hand-over read a `WholeView` (every row, of every kind, unnarrowed) and sign or seal with keys; the fixed `CoreVerbFn` is handed a narrowed `&dyn View` and no keystore. Built as functions of their own for the Gate; the body form needs a variant for the core's whole-vault verbs.

/// The export, run by the Gate with the raw snapshot, the owner's secrets it opened (none for
/// `replica.export`), and this machine's key. One batch: Replica's record that an archive was taken.
pub(crate) fn export_outside_body(
    whole: &dyn WholeView,
    out: &TakeOut<'_>,
    keystore: &Keystore,
    signer: &KeyHandle,
) -> Result<(VaultArchive, CoreAnswer), Refusal> {
    let (archive, batch) = core_replica::copies::take_out(whole, out, keystore, signer)?;
    Ok((archive, CoreAnswer { output: Vec::new(), batch, acts: Vec::new() }))
}

/// Bringing an archive in. Its seven steps (step 2, 3.2 item 4) are joined in their fixed order
/// into ONE batch, which "passes the Gate once". Two things do not fit in that batch: the owner's
/// secrets (`BroughtIn::secrets`) go through Secret's `put`, which needs the keystore, and the
/// attached files (`BroughtIn::attached`) are staged as the Store's large bytes. Both are given
/// back beside the answer for the Gate to put in the same commit.
pub(crate) fn import_outside_body(whole: &dyn WholeView, input: &[u8], cx: &BringIn<'_>) -> Result<(CoreAnswer, BroughtIn), Refusal> {
    let a: ImportArgs = args(&IMPORT, input)?;
    let archive = VaultArchive::from_files(a.files);
    let brought = core_replica::copies::bring_in(whole, &archive, cx)?;
    let report = ReportSeen::of(&brought);
    let answer = CoreAnswer { output: output(&report), batch: brought.batch(), acts: Vec::new() };
    Ok((answer, brought))
}

/// What an import answers: what came back and what was retained, by kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSeen {
    pub own: bool,
    pub acts: u64,
    pub came_back: BTreeMap<Name, u64>,
    pub retained: BTreeMap<Name, u64>,
}

impl ReportSeen {
    fn of(b: &BroughtIn) -> ReportSeen {
        ReportSeen { own: b.report.own, acts: b.report.acts, came_back: b.report.came_back.clone(), retained: b.report.retained.clone() }
    }
}

pub(crate) fn seal_image_outside_body(
    whole: &dyn WholeView,
    kinds: &[KindDecl],
    key: &FileKey,
    quorum: Option<QuorumPolicy>,
    cx: &ActContext,
) -> Result<SavedImage, Refusal> {
    core_replica::copies::seal_image(whole, ImageForm::Backup, kinds, key, quorum, cx.at)
}

/// The hand-over of the home on the old home machine: its record in the batch; the sealed image is
/// a value the Gate sends to the new home only after the batch has landed (RP-9).
pub(crate) fn hand_over_outside_body(
    whole: &dyn WholeView,
    facts: &HandOverFacts<'_>,
    image_key: &FileKey,
    keystore: &Keystore,
    key: &KeyHandle,
    cx: &ActContext,
) -> Result<(CoreAnswer, HandedOver), Refusal> {
    let handed = core_replica::copies::hand_over(whole, facts, image_key, keystore, key, cx.at)?;
    let answer = CoreAnswer { output: Vec::new(), batch: handed.batch.clone(), acts: Vec::new() };
    Ok((answer, handed))
}

/// The hand-over's step on the home machine, for `call`'s route of `replica.hand_over_home`
/// (`call/hands.rs`, step `HandOverHome`, which refuses `gate.hands_not_built` until it calls this):
/// the input form decoded; the kinds of the tables; Machine's part as the fold has it; this
/// machine's own key (the adopting machine checks the seal against the key Machine's record of
/// the old home names, so it is the machine's key, not the owner's); the image sealed under
/// Secret's file key of this copy's storage id. The answer's batch is Replica's record ("sealed,
/// not yet adopted": this machine freezes from that commit on); the image goes to the host after
/// the commit, as an archive does (`After::ForHost(handed.image.to_bytes())`).
// TRIAL[gate-jb-3]: no notion says which key seals the hand-over's image nor how the new home gets it: Secret's `FileKey` never leaves its keystore and Secret has no door that wraps a file key for another machine's public key, so the image is sealed under this copy's file key and the new home cannot open it to adopt.
pub(crate) fn hand_over_step(gate: &mut Gate, read: &ReadState, cx: &ActContext, input: &[u8]) -> Result<(CoreAnswer, HandedOver), Refusal> {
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

/// The owner's word: the draft of `replica.no_other_machine_left`, naming this copy. The row that
/// says "joined" needs the SIGNED act (`join_on_owners_word` checks its signer among the owner's
/// keys), so the Gate signs and folds the draft, then calls [`joined_after_signing`] in the same
/// commit.
// TRIAL[verbs-b-26]: a batch that depends on the signature of the act it comes with cannot be given by a body: the Gate must call back after signing (here, and for the invite's row, verbs-b-7).
fn no_other_machine_left(_cx: &ActContext, _view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&NO_OTHER_MACHINE_LEFT, facts)?;
    let vault = facts.folded.vault.vault().ok_or_else(|| Refusal::new(super::words::NEEDS_ROOT, "the vault has no id"))?;
    let word = NoOtherMachineLeft { storage: facts.copy.storage, vault };
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![draft(KIND_ACT_NO_OTHER_MACHINE_LEFT, &word)] })
}

/// The second half of the owner's word, after the Gate signed it.
pub(crate) fn joined_after_signing(view: &dyn View, act: &SignedAct, owner_keys: &BTreeSet<PublicKey>) -> Result<Batch, Refusal> {
    core_replica::copies::join_on_owners_word(view, act, owner_keys)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn the_owners_word_is_a_draft_naming_this_copy() {
        let mut bed = Bed::with_owner("ann");
        assert_eq!(word(bed.run(&verb("replica.no_other_machine_left"), person("ann"), "w", &())), super::super::words::NEEDS_ROOT);
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let chain = core_vault::start::start_a(&ks, &h, [7; 32], core_scope::Moment(1)).expect("start A");
        let mut vault = core_vault::VaultPart::made();
        core_vault::fold_frame(&mut vault, chain.first()).expect("the first act's frame");
        let ancestry = core_vault::Ancestry::of(chain.acts());
        core_vault::fold_act(&mut vault, chain.first(), &core_vault::Handed { ancestry: &ancestry, kit_anchor: None }).expect("the first act");
        bed.folded.vault = vault;
        bed.folded.rooted = true;
        let a = bed.run(&verb("replica.no_other_machine_left"), person("ann"), "w", &()).expect("the owner's word");
        assert_eq!(a.acts.len(), 1);
        assert_eq!(a.acts[0].kind, KIND_ACT_NO_OTHER_MACHINE_LEFT);
        let w: NoOtherMachineLeft = postcard::from_bytes(&a.acts[0].payload).unwrap();
        assert_eq!(w.storage, bed.facts().copy.storage);
        assert_eq!(w.vault, chain.vault());
    }

    #[test]
    fn the_whole_vault_verbs_say_they_need_a_whole_view() {
        let bed = Bed::with_owner("ann");
        for name in ["replica.export", "replica.export_with_secrets", "replica.import", "replica.seal_image", "replica.hand_over_home"] {
            assert_eq!(word(bed.run(&verb(name), person("ann"), "x", &())), super::super::words::BODY_NEEDS_HANDLE, "{name}");
        }
    }

    #[test]
    fn the_owners_export_goes_out_from_the_raw_snapshot_with_one_batch() {
        let bed = Bed::with_owner("ann");
        let mut ks = Keystore::in_memory();
        let key = ks.generate();
        let kinds: Vec<KindDecl> = core_people::kinds();
        let out = TakeOut {
            kinds: &kinds,
            open_forms: &core_replica::copies::NoOpenForms,
            secrets: &[],
            secrets_not_opened: &[],
            attached: &[],
            fullness: core_replica::copies::Fullness::ProvedFull,
            at: core_scope::Moment(200),
            by: person("ann").0,
        };
        let (archive, answer) = export_outside_body(&bed.store.snapshot(), &out, &ks, &key).expect("the export goes out");
        assert!(core_replica::copies::verify_archive(&archive).is_ok());
        assert!(!answer.batch.is_empty(), "Replica's record that an archive was taken");
    }
}
