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
//!   of what it holds, which the picked machine makes with `Gate::mark_full_copy` (Replica's
//!   `mark_full_copy`, signed with that machine's own key), and the step the route runs,
//!   `hand_over_step`;
//! - whether a copy is proved full for an export, `fullness_here`.
//!
//! Those three need the Gate itself (its keystore, a raw snapshot, the level `receive` reads): they
//! are in `core-gate`, `src/core_body/part_b/replica.rs`, under the path they had before the cut.

use super::{args, draft, effects, needs_handle, needs_root, output, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::{classes, effects as guarded};
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_base::fingerprint::Purpose;
use core_replica::copies::{
    BringIn, BroughtIn, HandOverFacts, HandOverOnCompare, HandedOver, ImageForm, KIND_ACT_NO_OTHER_MACHINE_LEFT, NoOtherMachineLeft, OpenSealedHere,
    SavedImage, SealForMachine, SignedFullCopyMark, TakeOut, VaultArchive, WholeView,
};
use core_gate_read::crypto_policy::store_registration;
use core_secret::{CapsuleContext, FileKey, KeyHandle, Keystore, PolicyRead, Protects, PublicKey, ReceivingKey, Registration};
use core_decls::setting::Loss;
use core_rows::store::{Batch, KindDecl, View};
use core_vault::SignedAct;
use core_vault::checkpoint::QuorumPolicy;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const EXPORT: Name = Name::new("replica.export");
pub const EXPORT_WITH_SECRETS: Name = Name::new("replica.export_with_secrets");
pub const IMPORT: Name = Name::new("replica.import");

/// The Owner's kept values beside the files of an archive taken with [`EXPORT_WITH_SECRETS`]: Secret's sealed bundle
/// (`core_secret::custody::SealedValues`, bound to the archive's id), and the 32 bytes that open it. Neither is in
/// the archive's signed manifest (the bundle is bound to the manifest's fingerprint); the Owner keeps the key where
/// he likes, and puts it back beside the bundle for the bring-in.
pub const FILE_SEALED_VALUES: &str = "secrets.sealed";
pub const FILE_VALUES_KEY: &str = "secrets.key";
pub const SEAL_IMAGE: Name = Name::new("replica.seal_image");
pub const HAND_OVER_HOME: Name = Name::new("replica.hand_over_home");
pub const NO_OTHER_MACHINE_LEFT: Name = Name::new("replica.no_other_machine_left");
pub const SAY_FOLLOWS: Name = Name::new("replica.say_follows");
pub const THIN_INDEX: Name = Name::new("replica.thin_index");

/// Input of `replica.thin_index`: optional kind filter (`scope.room`, `tasks.task`, `notes.note`, ...).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinIndexArgs {
    #[serde(default)]
    pub kind: Option<Name>,
}

/// One item visible to the caller in the thin index: what exists, its title and its time,
/// without any body, document, or turns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinIndexItem {
    pub key: core_rows::store::RowKey,
    pub kind: Name,
    pub place: core_rows::scope::Place,
    pub title: String,
    pub time: core_rows::scope::Moment,
    /// True when the full row is locally held on this machine; false when only the thin index line is held.
    pub local: bool,
}

/// Output of `replica.thin_index`: all rooms, tasks, notes and entities visible to this caller at the act's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinIndexSeen {
    pub items: Vec<ThinIndexItem>,
}

/// `replica.say_follows` (its input form `replica.say_follows_args`): what this machine follows,
/// in Replica's row `replica.follows` (worlds, places, the start of its window, what it opened).
/// Every sender reads the machine's own word inside the Grant and the level (RP-6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayFollowsArgs {
    pub worlds: BTreeSet<core_base::fingerprint::Id>,
    pub since: Option<core_rows::scope::Moment>,
    pub opened: BTreeSet<core_rows::store::RowKey>,
    #[serde(deserialize_with = "read_places")]
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub places: BTreeSet<core_rows::scope::Place>,
}

// Postcard arguments are positional. Old calls end after `opened`, so accept an absent
// trailing set, but never turn a truncated place into an empty filter.
fn read_places<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeSet<core_rows::scope::Place>, D::Error> {
    use serde::de::{SeqAccess, Visitor, value::SeqAccessDeserializer};

    struct Places<'a>(&'a mut bool);

    impl<'de> Visitor<'de> for Places<'_> {
        type Value = BTreeSet<core_rows::scope::Place>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a set of followed places")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
            *self.0 = true;
            BTreeSet::deserialize(SeqAccessDeserializer::new(seq))
        }
    }

    let mut started = false;
    match d.deserialize_seq(Places(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(BTreeSet::new())
        }
        result => result,
    }
}

/// The input of the hand-over before card T26: the machine the owner picks as the new home, and that machine's signed
/// mark of what its copy holds, which the home judges against its own rows.
// TRIAL[join-t26-gate]: kept, with `hand_over_outside_body`, while the Gate's `hand_over_step` (`core-gate/src/core_body/part_b/replica.rs`) calls them; both go when the step hands `HandOverOnCompare`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOverArgs {
    pub to: MachineId,
    pub mark: SignedFullCopyMark,
}

/// The input of the hand-over by card T26: the machine the Owner picks as the next home, and the record of the
/// compare between this home, frozen, and that machine, signed by both (`Gate::compare_with_home` on the copy,
/// `Gate::countersign_compare` on the home). The home judges the record against its own rows as they stand at the
/// act: it can NOT make a copy full that the record does not prove full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOverOnCompareArgs {
    pub to: MachineId,
    pub compare: core_replica::copies::CompareRecord,
}

/// `replica.import`: the archive's files, as `VaultArchive::from_files` takes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportArgs {
    pub files: BTreeMap<String, Vec<u8>>,
}

/// What every export reaches: Replica's record that an archive was taken, and the export itself.
const EXPORT_EFFECTS: [Name; 2] = [effects::COPIES, effects::EXPORT];

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let copies = [effects::COPIES];
    vec![
        CoreVerb { decl: write(EXPORT, "replica.nothing", "replica.vault_archive", classes::REVERSIBLE_WORK, Undo::OneWay, &EXPORT_EFFECTS, &[], EXPORT), run: export },
        CoreVerb {
            decl: write(
                EXPORT_WITH_SECRETS,
                "replica.nothing",
                "replica.vault_archive",
                classes::REVERSIBLE_WORK,
                Undo::OneWay,
                &[effects::COPIES, effects::EXPORT, guarded::SECRETS_OUT_IN_BULK],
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
        CoreVerb {
            decl: core_pack_api::VerbDecl {
                power: core_decls::grant::powers::READ,
                ..core_pack_api::VerbDecl::read(
                    THIN_INDEX,
                    Name::new("replica.thin_index_args"),
                    Name::new("replica.thin_index_seen"),
                )
            },
            run: thin_index,
        },
    ]
}

/// `replica.thin_index`: lists every room, task, note and entity visible to the caller at `cx.place`
/// by title and time, combining folded room rosters (`scope.room` + `scope.room_description`), locally
/// held content entities (`memory.entity`), and thin index rows (`replica.thin_index`).
/// Strictly enforces caller identity, place scope, room roster membership, held-row `readers`, and
/// delete/erase/archive presence — never leaking rooms or held items the caller cannot see.
fn thin_index(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    use core_scope::ScopeValueRules;
    let a: ThinIndexArgs = args(&THIN_INDEX, input)?;
    let matches_kind = |kind: &Name| a.kind.as_ref().is_none_or(|wanted| wanted == kind);
    let mut items: Vec<ThinIndexItem> = Vec::new();
    let mut seen_targets: BTreeSet<core_rows::store::RowKey> = BTreeSet::new();

    // 1. Rooms: authorized identically to `scope.read_rooms`.
    let room_kind = core_scope::TABLE_ROOM;
    if matches_kind(&room_kind)
        && let Ok(person) = super::person_of(cx)
        && facts.folded.people.is_in(&person)
    {
        let standing = if facts.grant_basis().is_granted() {
            core_scope::VaultStanding::Owner
        } else {
            core_scope::VaultStanding::Other
        };
        for (_, row) in view.scan(&core_scope::TABLE_ROOM, b"") {
            let Ok(room) = core_scope::room::RoomRoster::from_bytes(&row.body) else {
                continue;
            };
            if !room.place().is_inside(&cx.place)
                || room.read_by(&person.0, standing, &core_rows::scope::Window::ALWAYS).is_none()
            {
                continue;
            }
            let key = core_rows::store::RowKey::by_id(core_scope::TABLE_ROOM, room.room());
            let title = core_scope::description::read(view, room.room())
                .and_then(|d| d.title)
                .unwrap_or_default();
            let time = room.made_at().unwrap_or(row.stamp.when);
            seen_targets.insert(key.clone());
            items.push(ThinIndexItem {
                key,
                kind: room_kind.clone(),
                place: *room.place(),
                title,
                time,
                local: true,
            });
        }
    }

    // 2. Locally held entities (tasks, notes, etc.): authorized via `core_memory::read_rows`.
    let filter = core_memory::read::Filter {
        kinds: a.kind.iter().cloned().collect(),
        inside: Some(cx.place),
        written: core_rows::scope::Window::ALWAYS,
    };
    for seen in core_memory::read_rows(view, &cx.scope, &core_rows::memory::TABLE_ENTITY, &filter, 0) {
        if let Some(body) = seen.row.read::<core_rows::memory::EntityBody>() {
            seen_targets.insert(seen.key.clone());
            items.push(ThinIndexItem {
                key: seen.key,
                kind: seen.row.kind,
                place: seen.row.place,
                title: body.label,
                time: seen.row.stamp.when,
                local: true,
            });
        }
    }

    // 3. Thin index rows (`replica.thin_index`) for unopened entities on a shallow machine.
    for (_, row) in view.scan(&core_replica::TABLE_THIN_INDEX, b"") {
        let Ok(entry) = row.read_in_form::<core_replica::ThinIndexEntry>() else {
            continue;
        };
        if seen_targets.contains(&entry.target)
            || view.get(&entry.target).is_some()
            || !matches_kind(&entry.kind)
        {
            continue;
        }
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        if !cx.scope.admits(&row.place, row.stamp.when, 0) {
            continue;
        }
        if !core_memory::readers_field_admits(view, &cx.scope, &row) {
            continue;
        }
        if core_memory::presence(view, &entry.target)
            .is_some_and(|p| p != core_memory::PresenceState::Shown)
        {
            continue;
        }
        seen_targets.insert(entry.target.clone());
        items.push(ThinIndexItem {
            key: entry.target,
            kind: entry.kind,
            place: row.place,
            title: entry.title,
            time: entry.time,
            local: false,
        });
    }

    items.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.key.cmp(&b.key)));
    Ok(CoreAnswer {
        output: output(&ThinIndexSeen { items }),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// Replica's `say_follows` for the machine that calls: only a machine for itself (Replica refuses
/// another machine's row), and only worlds and places its Grant admits (`Carriage::of_at`).
fn say_follows(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: SayFollowsArgs = args(&SAY_FOLLOWS, input)?;
    let this = super::this_machine(facts);
    if cx.actor != core_decls::grant::Holder::machine(this.0) {
        return Err(Refusal::new(core_replica::words::NOT_OWN_FOLLOWS, "a machine says only what it follows itself, on itself"));
    }
    let carries = core_replica::Carriage::of_at(&facts.folded.grant, this, cx.at);
    let follows = core_replica::Follows {
        machine: this,
        worlds: a.worlds,
        places: a.places,
        since: a.since,
        opened: a.opened,
        at: cx.at,
    };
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

/// The Gate supplies the facts on the same snapshot as the rows, including the uses of
/// attached files. Keep the counts beside the archive for the Gate's own notices.
pub fn export_outside_body(
    whole: &dyn WholeView,
    out: &TakeOut<'_>,
    personal: &core_replica::copies::PersonalRows<'_>,
    keystore: &Keystore,
    signer: &KeyHandle,
) -> Result<core_replica::copies::TakenOut, Refusal> {
    core_replica::copies::take_out_judged(whole, out, Some(personal), keystore, signer)
}

/// Bringing an archive in. Its seven steps (step 2, 3.2 item 4) are joined in their fixed order
/// into ONE batch, which "passes the Gate once". Two things do not fit in that batch: the owner's
/// secrets (`BroughtIn::secrets`) go through Secret's `put`, which needs the keystore, and the
/// attached files (`BroughtIn::attached`) are staged as the Store's large bytes. Both are given
/// back beside the answer for the Gate to put in the same commit.
/// Callers with civil zone rules use [`import_with_zones`].
pub fn import_outside_body(whole: &dyn WholeView, input: &[u8], cx: &BringIn<'_>) -> Result<(CoreAnswer, BroughtIn), Refusal> {
    import_with_zones(whole, input, cx, &core_schedule::NO_ZONE)
}

/// [`import_outside_body`] with the zone rules this machine knows, which Schedule's rebase of the stored wall times reads.
pub fn import_with_zones(whole: &dyn WholeView, input: &[u8], cx: &BringIn<'_>, zones: &core_schedule::KnownZones) -> Result<(CoreAnswer, BroughtIn), Refusal> {
    let a: ImportArgs = args(&IMPORT, input)?;
    let archive = VaultArchive::from_files(a.files);
    let brought = core_replica::copies::bring_in_with_zones(whole, &archive, cx, zones)?;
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

pub fn seal_image_outside_body(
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
pub fn hand_over_outside_body(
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

/// The purpose of Secret's seal of a hand-over's image for the next home.
// TRIAL[join-t26-seal-purpose]: Replica keeps the purposes of its hand-over private (`copies::home`) and names none for the seal; until it does, the seal's purpose is declared here.
pub const PURPOSE_IMAGE_FOR_NEXT_HOME: Purpose = Purpose::new("gate.image_for_next_home");

/// Secret's seal for a machine, as Replica's hand-over asks for it (card T26): under the receiving key the machine's
/// SIGNED key records name as active, read from Machine's part (`MachinePart::active_receiving_key`: the stated key,
/// or after a rotation the active generation of each part), and under the encryption policy the Gate read for THIS act
/// (`core_gate_read::crypto_policy::policy_read`; the switch's design, part 8): the policy's revision is the capsule's
/// object epoch. The seal is a fresh key wrapped for that one reader: no key of this machine is used and no file key
/// travels. A machine whose profile names no receiving key is sealed nothing. A seal that must wait for the policy
/// (an act on it that waits or is held, a conflict, a policy this build cannot read or cannot seal, a restored copy
/// that has not joined) seals nothing and refuses with `secret.seal_waits_for_policy`: the Gate parks the act on that
/// word and runs it again when the policy's row changes. Every capsule sealed through this value is kept WITH its
/// registration ([`SealedForItsProfile::registrations`]), for the batch of the act that asked.
pub struct SealedForItsProfile<'a> {
    machines: &'a core_machine::MachinePart,
    policy: &'a PolicyRead,
    registered: std::cell::RefCell<Vec<Registration>>,
}

impl<'a> SealedForItsProfile<'a> {
    pub fn new(machines: &'a core_machine::MachinePart, policy: &'a PolicyRead) -> SealedForItsProfile<'a> {
        SealedForItsProfile { machines, policy, registered: Default::default() }
    }

    /// The registration of every capsule sealed through this value, in the order of the seals: stored in the one
    /// batch that stores or sends the capsules (`core_gate_read::crypto_policy::store_registration`).
    pub fn registrations(self) -> Vec<Registration> {
        self.registered.into_inner()
    }
}

impl SealForMachine for SealedForItsProfile<'_> {
    fn seal_for(&self, to: MachineId, binding: &[u8], plain: &[u8]) -> Result<Vec<u8>, Refusal> {
        // The seal looks the machine's slot up in Machine's folded key records ITSELF and takes the active record of
        // each part: a staged or a retired record is never chosen, and the registration names the records sealed to.
        let receives_sealed = core_machine::PURPOSE_RECEIVES_SEALED;
        let records = CapsuleContext { key_records: Some(self.machines), expected_slot: Some((to.0, receives_sealed.as_str())), ..CapsuleContext::between_machines(Protects::Payload) };
        let (capsule, registration) = seal_under(self.policy, &records, &self.machines.active_receiving_key(&to)?, binding, plain)?;
        self.registered.borrow_mut().push(registration);
        Ok(capsule)
    }
}

fn seal_under(policy: &PolicyRead, records: &CapsuleContext<'_>, key: &ReceivingKey, binding: &[u8], plain: &[u8]) -> Result<(Vec<u8>, Registration), Refusal> {
    let (capsule, registration) = core_secret::seal_for(policy, records, key, PURPOSE_IMAGE_FOR_NEXT_HOME, binding, plain)?.sealed()?.into_parts();
    Ok((capsule.into_bytes(), registration))
}

/// The next home's open of what the old home sealed for it, with its own keystore (the step that calls Replica's
/// `adopt`), under the encryption policy the Gate read for this act, in EITHER form [`SealedForItsProfile`] writes:
/// `0x0101`, and the list form (where the policy writes a list other than X25519 + ML-KEM-1024) by the key records its
/// parts name, looked up in Machine's folded records for THIS machine's slot (`machine.receives_sealed`), the slot
/// the seal took them from. A seal and its open move together: no image the hand-over can seal is left unopenable.
/// A capsule whose point the policy in force does not read does not open, and is not consumed. It can NOT reach
/// another machine's private half, nor a record Machine does not answer as opening (staged, or not this machine's).
pub struct OpenedByThisMachine<'a> {
    pub keystore: &'a Keystore,
    pub policy: &'a PolicyRead,
    pub machines: &'a core_machine::MachinePart,
    pub this: MachineId,
}

impl OpenSealedHere for OpenedByThisMachine<'_> {
    fn open_sealed(&self, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        let envelope = core_secret::Envelope::from_bytes(sealed.to_vec())?;
        let receives_sealed = core_machine::PURPOSE_RECEIVES_SEALED;
        let context = core_secret::OpenContext { by_role: core_secret::CapsuleClass::BetweenYourMachines, declared: None, key_records: self.machines, slot: (self.this.0, receives_sealed.as_str()) };
        self.keystore.open_sealed_to_key_records(self.policy, &context, PURPOSE_IMAGE_FOR_NEXT_HOME, binding, &envelope).ok()
    }
}

/// The hand-over of the home on the old home machine by card T26. The Gate hands the record of the compare both
/// machines signed ([`HandOverOnCompare`]); Replica checks it, freezes this machine (its record says "sealed, not yet
/// adopted" from this batch on) and has the image sealed for the next home's receiving key. After the batch has landed
/// and BEFORE the image goes to the host, the Gate lands `core_replica::copies::offer_leaves` (the old home's signed
/// word that the offer left: the next home adopts only an offer that carries it) and sends the record that gives.
/// `held_now` is what the next home holds today, as the Gate reads it for an export: the level in force and what its
/// Grant carries. A compare signed before its Grant narrowed no longer makes its copy full. `policy` is the Gate's
/// read of the encryption policy for this act: the image is sealed under it, its registration is in the answer's
/// batch, and a seal that waits refuses with `secret.seal_waits_for_policy` (the Gate parks the act).
pub fn hand_over_on_compare_outside_body(
    whole: &dyn WholeView,
    facts: &HandOverOnCompare<'_>,
    held_now: (core_replica::Level, &core_replica::Carriage),
    policy: &PolicyRead,
    keystore: &Keystore,
    key: &KeyHandle,
    cx: &ActContext,
) -> Result<(CoreAnswer, HandedOver), Refusal> {
    core_replica::copies::judge_compare_as_held_now(whole, facts.machines, facts.compare, held_now.0, held_now.1)?;
    let seal = SealedForItsProfile::new(facts.machines, policy);
    let handed = core_replica::copies::hand_over_on_compare(whole, facts, &seal, keystore, key, cx.at)?;
    // The image's registration lands with the hand-over's record, in the one batch: the hand-over keeps it. The key
    // records the capsule names are said in the LOG too (`machine.key_records_named`, signed with this commit), so a
    // retirement of one of them is judged alike on every machine.
    let registrations = seal.registrations();
    let batch = registrations.iter().fold(handed.batch.clone(), |batch, registration| store_registration(batch, core_vault::log::log_place(), registration));
    let acts = registrations.iter().filter(|registration| !registration.key_records.is_empty()).map(|registration| super::act(core_machine::key_records_named_draft(registration.capsule, &registration.key_records))).collect();
    let answer = CoreAnswer { output: Vec::new(), batch, acts };
    Ok((answer, handed))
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
pub fn joined_after_signing(view: &dyn View, act: &SignedAct, owner_keys: &BTreeSet<PublicKey>) -> Result<Batch, Refusal> {
    core_replica::copies::join_on_owners_word(view, act, owner_keys)
}

#[cfg(test)]
mod replica_switch_tests;

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    #[test]
    fn say_follows_args_read_the_old_postcard_frame_and_the_trailing_places() {
        let mut input = SayFollowsArgs {
            worlds: BTreeSet::from([id("w")]),
            since: Some(core_rows::scope::Moment(10)),
            ..Default::default()
        };
        let old = frame(&(&input.worlds, input.since, &input.opened));
        assert_eq!(frame(&input), old);
        assert_eq!(args::<SayFollowsArgs>(&SAY_FOLLOWS, &old).unwrap(), input);

        input.places.insert(place());
        assert_eq!(args::<SayFollowsArgs>(&SAY_FOLLOWS, &frame(&input)).unwrap(), input);
        let mut truncated = postcard::to_allocvec(&input).unwrap();
        truncated.pop();
        assert!(postcard::from_bytes::<SayFollowsArgs>(&truncated).is_err());
    }

    #[test]
    fn the_owners_word_is_a_draft_naming_this_copy() {
        let mut bed = Bed::with_owner("ann");
        assert_eq!(word(bed.run(&verb("replica.no_other_machine_left"), person("ann"), "w", &())), super::super::words::NEEDS_ROOT);
        let mut ks = Keystore::in_memory();
        let h = ks.generate();
        let chain = core_vault::start::start_a(&ks, &h, [7; 32], core_rows::scope::Moment(1)).expect("start A");
        let mut vault = core_vault::VaultPart::made();
        core_vault::fold_frame(&mut vault, chain.first()).expect("the first act's frame");
        let ancestry = core_vault::Ancestry::of(chain.acts());
        core_vault::fold_act(&mut vault, chain.first(), &core_vault::Handed { ancestry: &ancestry, kit_anchor: None }).expect("the first act");
        bed.folded.vault = vault.into();
        bed.folded.rooted = true;
        let a = bed.run(&verb("replica.no_other_machine_left"), person("ann"), "w", &()).expect("the owner's word");
        assert_eq!(a.acts.len(), 1);
        assert_eq!(a.acts[0].kind, KIND_ACT_NO_OTHER_MACHINE_LEFT);
        let w: NoOtherMachineLeft = postcard::from_bytes(&a.acts[0].payload).unwrap();
        assert_eq!(w.storage, bed.facts().copy.storage);
        assert_eq!(w.vault, chain.vault());
    }

    /// Card T26: the hand-over's image is sealed for the NEXT home's receiving key and for nothing else. A machine
    /// whose signed profile names no receiving key is sealed nothing; what is sealed under a machine's receiving key
    /// opens with that machine's keystore, for that hand-over only, and with no other machine's.
    #[test]
    fn the_image_of_a_hand_over_is_sealed_for_the_next_homes_receiving_key_alone() {
        const NO_RECORDS: CapsuleContext<'static> = CapsuleContext::between_machines(Protects::Payload);
        use core_machine::{MachineClass, MachineRecord, MachineStanding, Residence};
        let mut bed = Bed::with_owner("ann");
        let mut next = Keystore::in_memory();
        let handle = next.generate();
        let key = next.public(&handle).unwrap();
        let m = MachineId::of_key(&key);
        bed.folded.machine.admit(MachineRecord { id: m, key, class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
        // Admitted by hand: no signed profile of this machine names a receiving key.
        let never_changed = PolicyRead::never_changed();
        assert_eq!(word(SealedForItsProfile::new(&bed.folded.machine, &never_changed).seal_for(m, b"this hand-over", b"the image")), core_machine::words::NO_RECEIVING_KEY);
        let receives = next.receiving_key().expect("the next home's receiving key");
        let (sealed, registration) = seal_under(&never_changed, &NO_RECORDS, &receives, b"this hand-over", b"the image").expect("sealed for the next home");
        assert!(!sealed.windows(9).any(|w| w == b"the image"));
        assert_eq!((registration.epoch, registration.recipient), (1, receives.id()), "revision 1 is the object epoch of a vault whose policy never changed");
        let opened_by = |keystore| OpenedByThisMachine { keystore, policy: &never_changed, machines: &bed.folded.machine, this: m };
        assert_eq!(opened_by(&next).open_sealed(b"this hand-over", &sealed).as_deref(), Some(&b"the image"[..]));
        assert_eq!(opened_by(&next).open_sealed(b"another hand-over", &sealed), None);
        let mut other = Keystore::in_memory();
        other.receiving_key().expect("another machine's receiving key");
        assert_eq!(opened_by(&other).open_sealed(b"this hand-over", &sealed), None);
    }

    #[test]
    fn the_whole_vault_verbs_say_they_need_a_whole_view() {
        let bed = Bed::with_owner("ann");
        for name in ["replica.export", "replica.export_with_secrets", "replica.import", "replica.seal_image", "replica.hand_over_home"] {
            assert_eq!(word(bed.run(&verb(name), person("ann"), "x", &())), super::super::words::BODY_NEEDS_HANDLE, "{name}");
        }
    }

    /// The door before the Owner's own export (card T10: his own export takes no confirm): an export SAYS that it is
    /// one. Both exports DECLARE the effect, so the door can hand Check-in the Owner's own export; no other verb of
    /// the core names it. `reaches` answers nothing more for a call of either: by its contract it answers only a
    /// guarded effect that the verb does not declare for every call, and the export's is neither.
    #[test]
    fn an_export_says_that_it_is_an_export_and_no_other_verb_does() {
        let bed = Bed::with_owner("ann");
        let cx = bed.cx(person("ann"), "export");
        for v in crate::core_body::all() {
            let is_export = v.decl.name == EXPORT || v.decl.name == EXPORT_WITH_SECRETS;
            assert_eq!(v.decl.effects.contains(&effects::EXPORT), is_export, "{}", v.decl.name);
            if is_export {
                let reached = crate::core_body::reaches(&v.decl.name, &cx, &bed.store.snapshot(), &frame(&()), &bed.facts()).unwrap();
                assert!(reached.is_empty(), "{} reaches nothing beyond what it declares: {reached:?}", v.decl.name);
            }
        }
        assert!(super::super::effect_decls().iter().any(|e| e.name == effects::EXPORT && !e.guarded), "declared, and no guard of its own");
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("replica.nothing"));
    // The archive, the sealed image and the hand-over's record go to the host beside the answer (`After::ForHost`,
    // `After::OfferLeaves`); the call's own output is empty, so these forms are bytes as they come.
    w.bytes(Name::new("replica.vault_archive"));
    w.form::<ImportArgs>(Name::new("replica.import_args"));
    w.form::<ReportSeen>(Name::new("replica.bring_in_report"));
    w.bytes(Name::new("replica.saved_image"));
    // Card T26: the Gate's step reads `HandOverOnCompareArgs` (`hand_over_on_compare_step`).
    w.form::<HandOverOnCompareArgs>(Name::new("replica.hand_over_args"));
    w.bytes(Name::new("replica.hand_over_record"));
    w.form::<SayFollowsArgs>(Name::new("replica.say_follows_args"));
    w.form::<ThinIndexArgs>(Name::new("replica.thin_index_args"));
    w.form::<ThinIndexSeen>(Name::new("replica.thin_index_seen"));
}
