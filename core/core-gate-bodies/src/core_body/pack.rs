//! Bodies for the verbs declared by `core_pack::declaration_part()`. Installs are
//! checked against the current tables. The Gate rebuilds them after a catalogue
//! move, schedules jobs and supplies the local body inventory for the listings.

use super::super::part_b::pack_tap::{install_screen, stale_install};
use super::{answer, args, frame_args, read_answer};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::register::{Name, Refusal};
use core_decls::grant::{owner_open_key, powers};
use core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS;
use core_decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_gate_read::overlay::Overlay;
use core_grant::HolderPerson;
#[cfg(test)]
use core_grant::Reach;
use core_pack::verbs as pv;
use core_pack::{
    AutoLanded, BodyHere, CarriedGive, CatalogueRow, Here, PackState, UpgradeAsks, Verdict,
    Widening,
};
use core_pack_api::declaration::{InstallConsent, InstallImpact};
use core_pack_api::{ActContext, Declaration, Pin, PlaceFrom, VerbDecl};
use core_rows::store::{Batch, RowKey, View, Want};
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "pack/text_update.rs"]
pub mod text_update;

pub const LIST_CATALOGUE: Name = Name::new("pack.list_catalogue");
pub const LIST_VERBS: Name = Name::new("pack.list_verbs");
/// The verdict of the core's test run on a pack's candidate.
pub const RECORD_VERDICT: Name = Name::new("pack.record_verdict");
/// The pack's own Grant: the powers its declaration asks.
pub const GIVE_GRANT: Name = Name::new("pack.give_grant");

const F_NOTHING: Name = Name::new("pack.nothing");
const F_CATALOGUE: Name = Name::new("pack.catalogue_listing");
const F_VERBS: Name = Name::new("pack.verb_listing");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb {
            decl: pack_verb(&pv::INSTALL),
            run: install,
        },
        CoreVerb {
            decl: pack_verb(&pv::REPLACE),
            run: replace,
        },
        CoreVerb {
            decl: pack_verb(&pv::UPGRADE),
            run: upgrade,
        },
        CoreVerb {
            decl: pack_verb(&pv::ACCEPT_UPGRADE),
            run: accept_upgrade,
        },
        CoreVerb {
            decl: pack_verb(&pv::ACCEPT_NON_WIDENING_UPGRADES),
            run: accept_non_widening_upgrades,
        },
        CoreVerb {
            decl: pack_verb(&pv::LIFT_HOLD),
            run: lift_hold,
        },
        CoreVerb {
            decl: pack_verb(&pv::SWITCH_OFF),
            run: switch_off,
        },
        CoreVerb {
            decl: pack_verb(&pv::SWITCH_ON),
            run: switch_on,
        },
        CoreVerb {
            decl: pack_verb(&pv::REMOVE),
            run: remove,
        },
        CoreVerb {
            decl: list_catalogue_decl(),
            run: list_catalogue,
        },
        CoreVerb {
            decl: list_verbs_decl(),
            run: list_verbs,
        },
        CoreVerb {
            decl: record_verdict_decl(),
            run: record_verdict,
        },
        CoreVerb {
            decl: give_grant_decl(),
            run: give_grant,
        },
    ]
}

/// Recording a verdict moves the catalogue as an install does; a passing verdict makes the
/// candidate active, which a switch-off undoes.
// TRIAL[gate-ja-5]: the design has the core's test run give the verdict (step 3, 1.16 "test passes / test fails") and no notion runs a pack's tests; built: a verb by which a holder of its power records the verdict of a run made outside the core (gate-j2-12).
fn record_verdict_decl() -> VerbDecl {
    VerbDecl::write(
        RECORD_VERDICT,
        Name::new("pack.verdict_args"),
        Name::new("pack.catalogue_row"),
        core_checkin::classes::REVERSIBLE_WORK,
        core_pack_api::Undo::ByVerb {
            verb: pv::SWITCH_OFF,
        },
        &[core_pack::EFFECT_CATALOGUE],
    )
}

/// Giving a pack its Grant widens what it may do: judged like `grant.give`, under its power.
// TRIAL[gate-ja-6]: the contract says "given at install or later" without a move for "later"; built: the commit that brings the pack into force gives what its installer may give then (`give_in_force`, card T13), and this verb gives later, by a holder of `grant.give`; the Grant is an ordinary Grant held by the pack (`judge::pack_holder`), so `grant.show` shows it and `grant.take_back` takes it back.
fn give_grant_decl() -> VerbDecl {
    let effects = [
        crate::core_body::part_b::effects::GRANTS,
        core_checkin::effects::WORLD_WIDENING,
    ];
    VerbDecl {
        power: powers::GIVE,
        losses: vec![core_decls::setting::Loss::SecretLeaving],
        ..VerbDecl::write(
            GIVE_GRANT,
            Name::new("pack.grant_args"),
            Name::new("pack.nothing"),
            core_checkin::classes::WIDEN_OTHERS_GRANT,
            core_pack_api::Undo::ByVerb {
                verb: crate::core_body::part_b::grant::TAKE_BACK,
            },
            &effects,
        )
    }
}

/// `pack.record_verdict`: the pack and whether its test run passed. The verdict names the hash of
/// the candidate it judged (the catalogue's candidate, or the upgrade beside the pin).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictArgs {
    pub pack: Name,
    pub hash: core_pack_api::ContentHash,
    pub passed: bool,
}

/// `pack.give_grant`: the pack and where its Grant reaches. The powers are the declaration's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackGrantArgs {
    pub pack: Name,
    pub reach: core_grant::Reach,
}

fn record_verdict(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&RECORD_VERDICT, cx, view, input, facts)
}

/// The powers the pack's declaration in force asks, given to the pack as one ordinary Grant.
fn give_grant(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: PackGrantArgs = args(&give_grant_decl(), cx, input)?;
    let (rows, _) = core_pack::read_catalogue(view);
    let row = rows
        .into_iter()
        .find(|r| r.name() == &a.pack)
        .ok_or_else(|| {
            Refusal::new(
                core_pack::words::NOT_INSTALLED,
                format!("{} is not installed", a.pack),
            )
        })?;
    let pin = row.pin_in_force().ok_or_else(|| {
        Refusal::new(
            core_pack::words::NOT_INSTALLED,
            format!("{} has no declaration in force", a.pack),
        )
    })?;
    let decl = row.declaration(&pin.hash)?;
    if decl.grant_asked.powers.is_empty() {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("{} asks for no power", a.pack),
        ));
    }
    let give = core_grant::fold::Give::new(
        crate::judge::pack_holder(&a.pack),
        None,
        decl.grant_asked.powers.clone(),
        a.reach,
        core_grant::GrantKind::Ordinary,
    );
    let payload = core_grant::fold::payload(&give);
    crate::core_body::part_b::grant::grant_act(
        cx,
        view,
        facts,
        core_grant::act_kinds::GIVE,
        payload,
        &a.reach,
    )
}

/// The declaration Pack gives one of its eight install verbs.
fn pack_verb(name: &Name) -> VerbDecl {
    core_pack::declaration_part()
        .verbs
        .into_iter()
        .find(|v| &v.name == name)
        .expect("Pack's part of the core's declaration declares its eight install verbs")
}

fn list_catalogue_decl() -> VerbDecl {
    VerbDecl {
        power: powers::READ,
        place: PlaceFrom::Call,
        ..VerbDecl::read(LIST_CATALOGUE, F_NOTHING, F_CATALOGUE)
    }
}
// TRIAL[verbs-a-23]: the brief names this read `core.verbs.list`; `core` is no notion's prefix and the checks refuse it (`pack.not_under_own_name`), so it is Pack's, the owner of the tables of declarations.
fn list_verbs_decl() -> VerbDecl {
    VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(LIST_VERBS, F_NOTHING, F_VERBS)
    }
}

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// What an install verb answers: the catalogue row after the move (none once a candidate's row is
/// gone), and for an upgrade what the new version wants that the old did not (the Gate opens the
/// ask with it when it is not empty: PK-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueAnswer {
    pub row: Option<CatalogueRow>,
    pub widening: Option<Widening>,
    /// The powers the pack asks for itself that the commit bringing it into force did not give (its
    /// installer may not give them, or no longer): the Gate opens ONE ask for them, never a silent give.
    pub give_asked: Vec<Name>,
    /// The ports a removal halts (PK7): the Gate closes their routes in the removal's commit.
    pub halted: Vec<Name>,
    /// The names of the declaration that WAIT for a pack that is not installed (card T15; the verb a hook names
    /// exactly, a heard kind): the install is not refused for them, and the item that uses each one is not
    /// available here until that pack arrives. Told to whoever installs, replaces or upgrades, in the answer
    /// itself (the fan-out's ruling INSTALL-TELLS-THE-WAITS). Empty for every other move of the catalogue.
    pub waits: Vec<NameThatWaits>,
    /// Plain warning words: the act went through, and here is what to know (`core_decls::pack::warnings`). An install
    /// whose code came into force before its own tests passed (the hold is off) says `pack.code_not_tested_yet`; a lift
    /// of a hold on a pack nothing holds says `pack.nothing_was_held`. Empty for every other answer.
    pub warnings: Vec<Name>,
    /// Optional install detail is independent of the commit receipt and call-id replay.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub selection: Option<Selection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub receipt_requested: bool,
    pub receipt: Option<InstallImpact>,
    pub changed: Vec<Name>,
}

/// One name that waits ([`CatalogueAnswer::waits`]): the table that owns it, the name, and the verb, the job, the
/// hook or the pack that uses it (`core_pack_api::NameUsed`, in a form that is written).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameThatWaits {
    pub table: core_pack_api::NameTable,
    pub name: Name,
    pub by: Name,
}

impl CatalogueAnswer {
    fn of(row: Option<CatalogueRow>, widening: Option<Widening>) -> CatalogueAnswer {
        CatalogueAnswer {
            row,
            widening,
            give_asked: Vec::new(),
            halted: Vec::new(),
            waits: Vec::new(),
            warnings: Vec::new(),
            selection: None,
        }
    }
}

/// Whether a pack is active on this machine (PK-4), as `core_pack::here` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyHereAnswer {
    Active,
    PassedOn,
    NoPinInForce,
    Candidate,
    Off,
    Removed,
}

impl From<Here> for BodyHereAnswer {
    fn from(h: Here) -> BodyHereAnswer {
        match h {
            Here::Active => BodyHereAnswer::Active,
            Here::PassedOn => BodyHereAnswer::PassedOn,
            Here::NoPinInForce => BodyHereAnswer::NoPinInForce,
            Here::Candidate => BodyHereAnswer::Candidate,
            Here::Off => BodyHereAnswer::Off,
            Here::Removed => BodyHereAnswer::Removed,
        }
    }
}

/// Compiled declaration linked into this build that differs from `pin_in_force` and waits for
/// acceptance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingCompiledUpgrade {
    /// Exact `(pack, version, hash)` pin of the waiting compiled declaration.
    pub pin: Pin,
    /// True iff this waiting upgrade is eligible to land without asking more (`core_pack::can_auto_land`
    /// on an active, non-split-pin pack whose compiled body is present here).
    pub can_auto_land: bool,
    /// What the waiting declaration asks beyond the pin in force (empty when `can_auto_land` holds).
    pub asks: UpgradeAsks,
}

/// Input of `pack.accept_non_widening_upgrades`: exact `(pack, pin)` entries as the list read gave
/// them. Only named packs whose waiting compiled pin matches `(name, version, hash)` and passes
/// `core_pack::can_auto_land` are landed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptNonWideningUpgradesArgs {
    pub upgrades: Vec<Pin>,
}

/// One pack upgrade landed by `pack.accept_non_widening_upgrades`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandedUpgrade {
    pub pack: Name,
    pub from: core_pack_api::Version,
    pub to: core_pack_api::Version,
    pub pin: Pin,
}

/// Why a named `(pack, pin)` in `pack.accept_non_widening_upgrades` was NOT landed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpgradeSkipReason {
    /// The same pack was named more than once in one act.
    Duplicate,
    /// Reserved core or notion name.
    ReservedName,
    /// The pack is not installed in this vault.
    NotInstalled,
    /// The pack's catalogue row or held declaration cannot be read or proved.
    RowUnreadable,
    /// The pack is not active (`Off`, `Removed`, or `Candidate`).
    NotActive,
    /// The pack has pins standing apart; explicit `pack.accept_upgrade` is required.
    SplitPin,
    /// This build links no compiled declaration for this pack.
    NotLinkedHere,
    /// The pack is not waiting for an upgrade on this build (the linked pin is already in force).
    NotWaiting,
    /// The waiting compiled declaration linked in this build does not match the named `(pack, version, hash)`.
    PinMismatch { waiting: Pin },
    /// The linked declaration is not strictly newer than the version in force.
    NotNewer { in_force: core_pack_api::Version },
    /// The compiled body for the named pin is not present on this machine.
    BodyNotHere,
    /// The upgrade asks beyond the version in force (`!core_pack::can_auto_land`); stays waiting
    /// for `pack.accept_upgrade`.
    Widening { asks: UpgradeAsks },
    /// Failed catalogue or table install check.
    CheckFailed,
}

/// One named `(pack, pin)` left unlanded by `pack.accept_non_widening_upgrades`, with why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedUpgrade {
    pub pack: Name,
    pub named: Pin,
    pub reason: UpgradeSkipReason,
    pub why: String,
}

/// Output of `pack.accept_non_widening_upgrades`: every pack landed (`from -> to`) and every named
/// pack left waiting or skipped (with why, and with what it asks when widening).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptNonWideningUpgradesAnswer {
    pub landed: Vec<LandedUpgrade>,
    pub skipped: Vec<SkippedUpgrade>,
}

/// One pack of the catalogue, as an agent is told it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueEntry {
    pub name: Name,
    pub holder_id: core_base::fingerprint::Id,
    pub state: PackState,
    pub pin_in_force: Option<Pin>,
    pub upgrade: Option<Pin>,
    pub verdict: Option<Verdict>,
    /// `None`: the body of this verb is not told which bodies this machine has (TRIAL[verbs-a-18]).
    pub here: Option<BodyHereAnswer>,
    /// Setting classes the declaration in force asks for (`TrustAsked::setting_classes`),
    /// sorted lexicographically; `None` when no declaration in force can be read.
    pub setting_classes_asked: Option<Vec<Name>>,
    /// Non-widening compiled pack upgrades of this pack that landed automatically at open on this
    /// machine (`from -> to`), sorted by version.
    #[serde(default)]
    pub auto_landed: Vec<AutoLanded>,
    /// Compiled pack declaration linked into this build that differs from `pin_in_force` and waits
    /// for acceptance (gives the exact `(pack, pin)` for `pack.accept_non_widening_upgrades`).
    #[serde(default)]
    pub waiting_compiled_upgrade: Option<WaitingCompiledUpgrade>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueListing {
    pub packs: Vec<CatalogueEntry>,
    /// Catalogue rows that cannot be read: named, never read as absent.
    pub unreadable: Vec<RowKey>,
}

/// One verb in force, with its owner and what the Gate reads off it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbListed {
    pub name: Name,
    pub owner: Name,
    pub input: Name,
    pub output: Name,
    pub writes: bool,
    pub power: Name,
    pub effects: Vec<Name>,
    pub holds_on_silence: bool,
    /// Whether the verb can be called by name and the caller's Grant gives its power at this place.
    /// The Gate still judges each call when it is made. On a bench with no Gate: true.
    pub granted: bool,
    /// `None`: the verb runs here. Else its pack's body that matches the declaration in force is not on this machine,
    /// and a call is refused `gate.not_available_here` until it is (row hole-verbs-listed-when-passed-on: such a verb
    /// is listed, not hidden, so a seat can tell a pack that waits from a pack that is missing).
    pub not_here: Option<NotHereListed>,
    /// The separate Owner branch, not a Grant of the ordinary verb power.
    pub opening: Option<OpeningListed>,
    pub class: Option<Name>,
    pub spends: bool,
    /// Where the place of a call of the verb is read from, as declared: a caller of a verb that says `Input` names
    /// the place in the input's frame, and of one that says `Call` names none there.
    pub place: PlaceFrom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningListed {
    pub key: Name,
    pub opened: bool,
}

/// Why a listed verb does not run here ([`VerbListed::not_here`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotHereListed {
    /// The version of the pack's declaration in force in the vault, when this program links the pack under another.
    pub in_force: Option<core_pack_api::Version>,
    /// The version of the pack this program links, under another declaration than the one in force.
    pub linked: Option<core_pack_api::Version>,
    /// The act that brings the verb here: `pack.accept_upgrade` of the linked declaration, by a holder of
    /// `pack.power.accept_upgrade` (every Owner, or anyone an Owner gave it to), when this program links the pack under
    /// another declaration than the one in force; `None` when no body of the pack is here.
    pub waits_on: Option<Name>,
}

impl NotHereListed {
    /// A verb whose pack this program links under another declaration than the one in force: it waits on the one act
    /// that takes the linked declaration, `pack.accept_upgrade` by a holder of its Grant power.
    pub fn waits_for_upgrade(
        in_force: core_pack_api::Version,
        linked: core_pack_api::Version,
    ) -> NotHereListed {
        NotHereListed {
            in_force: Some(in_force),
            linked: Some(linked),
            waits_on: Some(pv::ACCEPT_UPGRADE),
        }
    }

    /// A verb whose pack has no body on this machine at all.
    pub fn no_body() -> NotHereListed {
        NotHereListed {
            in_force: None,
            linked: None,
            waits_on: None,
        }
    }
}

/// The catalogue as an agent is told it. With the bodies this machine has, each pack says whether
/// its verbs run here (PK-4); with the compiled declarations this build links, waiting upgrades
/// expose their exact `(pack, pin)` and whether `core_pack::can_auto_land` admits them.
/// State of this machine's saved Owner-proved `pack.catalogue` entry (`gate.local`
/// `proved_catalogue/<pack>`).
#[derive(Clone, Debug)]
pub enum ProvedCatalogueRecord {
    /// No `proved_catalogue/<pack>` row exists on this machine.
    Absent,
    /// A `proved_catalogue/<pack>` row exists and decoded into its stored `pack.catalogue` `Row`.
    Present(core_rows::store::Row),
    /// A `proved_catalogue/<pack>` row exists on disk, but its stored bytes do not decode.
    Unreadable,
}

/// Resolved Owner-proved base declaration to compare a waiting upgrade against on a rooted vault.
#[derive(Clone, Debug)]
pub enum ProvedBase {
    /// Unrooted vault, current catalogue row is already proved by signed `ACT_INSTALL` pins, or no
    /// saved `proved_catalogue` entry exists.
    None,
    /// Current catalogue row is unproved (e.g. locally auto-landed) and the last Owner-proved
    /// declaration was read cleanly from `proved_catalogue/<pack>`.
    Decl(Declaration),
    /// Current catalogue row is unproved and a saved `proved_catalogue/<pack>` entry exists, but
    /// either the stored row or its held declaration is unreadable/corrupt (fail closed).
    Unreadable,
}

/// Resolves the Owner-proved base declaration for `pack` on a rooted vault when its current
/// catalogue row is not proved by signed `ACT_INSTALL` pins.
pub fn resolve_proved_base(
    view: &dyn View,
    folded: &core_gate_read::folded::Folded,
    pack: &Name,
    saved_proved: &impl Fn(&Name) -> ProvedCatalogueRecord,
) -> ProvedBase {
    if !folded.rooted {
        return ProvedBase::None;
    }
    let row_key = core_pack::row_key(pack);
    let current_proved = view.get(&row_key).is_some_and(|current| {
        folded
            .pins
            .get(pack)
            .is_some_and(|pins| core_pack::proved_by_installs(&row_key, &current, pins))
    });
    if current_proved {
        return ProvedBase::None;
    }
    match saved_proved(pack) {
        ProvedCatalogueRecord::Absent => ProvedBase::None,
        ProvedCatalogueRecord::Unreadable => ProvedBase::Unreadable,
        ProvedCatalogueRecord::Present(saved) => {
            match core_pack::read_body(&saved.body).and_then(|saved_body| {
                saved_body
                    .declaration(&saved_body.choice.pin.hash)
                    .ok()
                    .filter(|d| d.pin() == saved_body.choice.pin)
            }) {
                Some(decl) => ProvedBase::Decl(decl),
                None => ProvedBase::Unreadable,
            }
        }
    }
}

fn merge_dedup<T: PartialEq>(mut first: Vec<T>, second: Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(first.len() + second.len());
    for item in first.drain(..).chain(second) {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// Merges two [`Widening`] diffs in deterministic, deduplicated order.
pub fn merge_widening(mut first: Widening, second: Widening) -> Widening {
    first.powers.extend(second.powers);
    first.setting_classes.extend(second.setting_classes);
    first.effects.extend(second.effects);
    first.losses = merge_dedup(first.losses, second.losses);
    first.presets.extend(second.presets);
    first.requests = merge_dedup(first.requests, second.requests);
    first.hooks.extend(second.hooks);
    first.ports_filled.extend(second.ports_filled);
    first.risky_asked.extend(second.risky_asked);
    first.port_calls.extend(second.port_calls);
    first.callers.extend(second.callers);
    first.reach.extend(second.reach);
    first.agents.extend(second.agents);
    first
}

/// Merges two [`UpgradeAsks`] diffs in deterministic, deduplicated order.
pub fn merge_upgrade_asks(first: UpgradeAsks, second: UpgradeAsks) -> UpgradeAsks {
    UpgradeAsks {
        widening: merge_widening(first.widening, second.widening),
        kind_readers_widened: merge_dedup(first.kind_readers_widened, second.kind_readers_widened),
        owner_only_texts_changed: merge_dedup(
            first.owner_only_texts_changed,
            second.owner_only_texts_changed,
        ),
        surface_widened: merge_dedup(first.surface_widened, second.surface_widened),
    }
}

pub(crate) fn listing(
    view: &dyn View,
    bodies: Option<&[BodyHere]>,
    compiled: Option<&[Declaration]>,
    proved: Option<(
        &core_gate_read::folded::Folded,
        &dyn Fn(&Name) -> ProvedCatalogueRecord,
    )>,
) -> CatalogueListing {
    let (rows, unreadable) = core_pack::read_catalogue(view);
    let auto_landed_all = core_pack::read_auto_landed(view);
    let packs = rows
        .into_iter()
        .map(|row| {
            let pin_in_force = row.pin_in_force();
            let in_force_decl = pin_in_force
                .as_ref()
                .and_then(|pin| row.declaration(&pin.hash).ok());
            let setting_classes_asked = in_force_decl
                .as_ref()
                .map(|decl| decl.trust_asked.setting_classes.iter().cloned().collect());
            let waiting_compiled_upgrade = compiled
                .filter(|_| matches!(row.state, PackState::Active | PackState::Off))
                .and_then(|cs| {
                    let pin = pin_in_force.as_ref()?;
                    let old = in_force_decl.as_ref()?;
                    let linked = cs
                        .iter()
                        .find(|d| d.name == *row.name() && d.pin() != *pin)?;
                    let body_ok = !linked.body.carries_code()
                        || bodies.is_none_or(|bs| {
                            bs.iter().any(|b| {
                                b.name == linked.name
                                    && b.version == linked.version
                                    && b.hash == linked.content_hash()
                            })
                        });
                    let mut can_auto_land = row.state == PackState::Active
                        && row.apart.is_none()
                        && !core_pack::is_reserved(row.name())
                        && old.pin() == *pin
                        && body_ok
                        && core_pack::can_auto_land(old, linked);
                    let mut asks = core_pack::upgrade_asks(old, linked);
                    if let Some((folded, saved_proved)) = proved {
                        match resolve_proved_base(view, folded, row.name(), &saved_proved) {
                            ProvedBase::None => {}
                            ProvedBase::Unreadable => {
                                can_auto_land = false;
                            }
                            ProvedBase::Decl(base_decl) => {
                                if !core_pack::can_auto_land(&base_decl, linked) {
                                    can_auto_land = false;
                                }
                                asks = merge_upgrade_asks(
                                    asks,
                                    core_pack::upgrade_asks(&base_decl, linked),
                                );
                            }
                        }
                    }
                    Some(WaitingCompiledUpgrade {
                        pin: linked.pin(),
                        can_auto_land,
                        asks,
                    })
                });
            let in_force_versions: BTreeSet<_> = row
                .was_in_force()
                .into_iter()
                .filter_map(|hash| row.declaration(&hash).ok().map(|d| d.version))
                .collect();
            let auto_landed = auto_landed_all
                .iter()
                .filter(|entry| {
                    entry.pack == *row.name()
                        && in_force_versions.contains(&entry.to)
                        && row.choice.saw.iter().any(|p| p.version == entry.from)
                })
                .cloned()
                .collect();
            CatalogueEntry {
                name: row.name().clone(),
                holder_id: crate::judge::pack_holder(row.name()).id,
                state: row.state,
                pin_in_force,
                upgrade: row.upgrade.as_ref().map(|u| u.pin.clone()),
                verdict: row.verdict,
                here: bodies.map(|b| core_pack::here(&row, b).into()),
                setting_classes_asked,
                auto_landed,
                waiting_compiled_upgrade,
            }
        })
        .collect();
    CatalogueListing { packs, unreadable }
}

/// The catalogue row a move's batch writes for `pack`.
fn row_after(batch: &Batch, pack: &Name) -> Option<CatalogueRow> {
    let key = core_pack::row_key(pack);
    batch.wants.iter().find_map(|w| match w {
        Want::Put(d) if d.key == key => core_pack::read_body(&d.body),
        _ => None,
    })
}

/// The declaration an install verb carries: its canonical bytes are the frame's arguments.
fn declaration(name: &Name, cx: &ActContext, input: &[u8]) -> Result<Declaration, Refusal> {
    Declaration::decode(&frame_args(&pack_verb(name), cx, input)?)
}

/// The declaration `batch` brings into force for `pack`, whether the pack was in force before
/// under another pin (an accepted upgrade), and the give the row carries for that hash. None for a
/// candidate, a pack switched off or on again (it keeps its pin), a removal, and a move that changes nothing.
fn comes_into_force(
    view: &dyn View,
    pack: &Name,
    batch: &Batch,
) -> Result<Option<(Declaration, bool, Option<CarriedGive>)>, Refusal> {
    let Some(after) = row_after(batch, pack) else {
        return Ok(None);
    };
    let before = core_pack::read_catalogue(view)
        .0
        .into_iter()
        .find(|r| r.name() == pack)
        .filter(|r| matches!(r.state, PackState::Active | PackState::Off));
    let Some(pin) = after
        .pin_in_force()
        .filter(|_| after.state == PackState::Active)
    else {
        return Ok(None);
    };
    if before
        .as_ref()
        .and_then(|r| r.pin_in_force())
        .is_some_and(|was| was == pin)
    {
        return Ok(None);
    }
    Ok(Some((
        after.declaration(&pin.hash)?,
        before.is_some(),
        after.gives.get(&pin.hash).cloned(),
    )))
}

/// Card T17: the first due rows of the jobs a declaration coming into force declares (Schedule's
/// `first_due_rows`), for the same commit, so the first tick after it runs them with no reopen. That
/// is an install with no code or with the hold off, a candidate's hold lifted, a passing verdict, and an accepted upgrade
/// that declares a new job. A job armed already (a pack removed and installed again, a job the old
/// pin had) is left as it is.
fn first_due_rows_with(
    view: &dyn View,
    tables: &core_pack::Tables,
    folded: &core_gate_read::folded::Folded,
    machine: core_base::fingerprint::Id,
    copy_storage: core_base::fingerprint::Id,
    recording: core_rows::scope::Moment,
    decl: &Declaration,
) -> Result<Batch, Refusal> {
    let jobs: Vec<_> = decl
        .jobs
        .iter()
        .filter(|j| {
            view.get(&core_schedule::DueKey::new(j.name.clone(), None).row_key())
                .is_none()
        })
        .cloned()
        .collect();
    // The cadence a job reads from a Setting: the value in force at the vault, or the default the
    // same declaration gives a key of its own (its row is written when the tables are built again).
    let mut in_force = core_schedule::InForce::new();
    for key in jobs.iter().flat_map(|j| j.keys()) {
        if tables.keys.get(&key).is_some() {
            in_force.insert(
                key.clone(),
                core_setting::value_in_force(
                    view,
                    &tables.keys,
                    &key,
                    &core_setting::ReadAt::vault(),
                )?
                .value,
            );
        } else if let Some(own) = decl.keys.iter().find(|k| k.name == key) {
            in_force.insert(key, own.default.clone());
        }
    }
    let arming = core_schedule::Arming {
        now: recording,
        place: crate::core_body::part_b::vault_place(),
        this_copy: copy_storage,
        armed_by: None,
    };
    // Only the home in force arms a pack's first due rows: with no home in force nobody is the home.
    let home = folded
        .machine
        .effective_home()
        .is_some_and(|h| h.0 == machine);
    core_schedule::first_due_rows(&jobs, &in_force, &arming, home)
}

fn first_due_rows(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &Declaration,
) -> Result<Batch, Refusal> {
    first_due_rows_with(
        view,
        facts.tables,
        facts.folded,
        facts.machine,
        facts.copy.storage,
        facts.times.recording,
        decl,
    )
}

/// Card T13, "The Grant and the jobs": a verdict is not a give. The commit that brings a pack into
/// force for the first time gives it the part of the Grant it asks for itself that the INSTALLER of
/// that hash may give by `grant.give` at that moment (the give the install act carried, `carried`):
/// they hold the power to give at the vault and each power given, now. The rest, and all of it when
/// the installer lost the power to give since the install, is answered as `beyond`, for ONE ask; a
/// power the pack holds already is neither. The one who makes the move (the core recording its test
/// run's verdict, a holder lifting the hold) never widens the give. A row that carries nobody gives
/// by the mover. A candidate is given nothing, so one that is refused or dropped keeps nothing.
// TRIAL[join-T13-give]: in a rooted vault a give is a signed act, and the installer signs one commit, the install's. Built: there the install's own commit signs the give ([`signed_at_install`]), so a candidate holds a standing Grant from its install (nothing of a candidate runs), a refused one keeps it until it is removed or replaced, and the installer's power is judged when the install is folded, not again at the commit that makes the hash active; a commit the installer does not make signs nothing and answers what the pack lacks as asked. Card T13 wants Grant's fold to count the give from the signed install act (`pack.install`), in force from the commit that makes its hash active. Grant's fold also asks that the giver may pass each power on and that no line maximum is wider; a body is handed no judgement of that, so such a give is still refused by the fold with its commit.
///
/// `anew`: the same commit ends every Grant the pack holds (a replace, [`grants_ended`]), so what the pack holds
/// before it is not counted and every asked power the installer may give is given again, for the new hash.
fn give_in_force(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &Declaration,
    carried: Option<&CarriedGive>,
    anew: bool,
) -> Result<(CoreAnswer, Vec<Name>), Refusal> {
    let reach = core_grant::Reach::Vault;
    let (table, chain) = (
        crate::core_body::part_b::grant::role_table(cx),
        crate::core_body::part_b::chain_of(&reach),
    );
    let holds = |holder: &core_decls::grant::Holder, power: &Name| {
        core_gate_read::judge::judge_with_max_hops_folded(
            facts.folded,
            &facts.tables.keys,
            holder,
            power,
            &reach,
            &table,
            &chain,
            facts.times.authority,
        )
        .is_yes()
    };
    let pack = crate::judge::pack_holder(&decl.name);
    let (giver, asked) = carried.map_or((cx.actor, &decl.grant_asked.powers), |c| {
        (c.installer, &c.powers)
    });
    let may_give = holds(&giver, &powers::GIVE) && (giver == cx.actor || !facts.folded.rooted);
    let (given, beyond): (
        std::collections::BTreeSet<Name>,
        std::collections::BTreeSet<Name>,
    ) = asked
        .iter()
        .filter(|p| anew || !holds(&pack, p))
        .cloned()
        .partition(|p| may_give && holds(&giver, p));
    let gives = match core_grant::fold::pack_give(pack.id, &given, reach.clone()) {
        Some(give) => crate::core_body::part_b::grant::grant_act(
            &ActContext {
                actor: giver,
                ..cx.clone()
            },
            view,
            facts,
            core_grant::act_kinds::GIVE,
            core_grant::fold::payload(&give),
            &reach,
        )?,
        None => CoreAnswer::default(),
    };
    Ok((gives, beyond.into_iter().collect()))
}

/// In a rooted vault, the candidate an install or a replace lands, with the give its row carries: its
/// installer signs the give in that act's own commit, the one commit they sign (see the mark on
/// [`give_in_force`]). With no root a candidate is given nothing.
fn signed_at_install(
    verb: &Name,
    facts: &CoreFacts<'_>,
    m: &Moved,
) -> Result<Option<(Declaration, Option<CarriedGive>)>, Refusal> {
    let landed = row_after(&m.batch, &m.pack).filter(|r| {
        facts.folded.rooted
            && [pv::INSTALL, pv::REPLACE].contains(verb)
            && r.state == PackState::Candidate
    });
    landed
        .map(|r| {
            Ok((
                r.declaration(&r.choice.pin.hash)?,
                r.gives.get(&r.choice.pin.hash).cloned(),
            ))
        })
        .transpose()
}

/// Card T13 ("The Grant and the jobs"), the commit door's one call after it signs a core verb's drafts: the Grant
/// each signed give of a catalogue move made is recorded on the pack's catalogue row against the hash that row has
/// chosen, in the same batch (Pack's `signed_give_came_with`). The judgement of a pack's power then tells a Grant
/// that came with a hash from one a holder gave later (`core_pack::grant_counts`): a candidate's Grant is inert, and
/// another hash installed under the same name inherits nothing. Only Pack's moves write a catalogue row, and the
/// one give such a move drafts is the give of that row's pack ([`give_in_force`]); `pack.give_grant`, a holder's
/// later give, writes no catalogue row and is not recorded. A batch that writes no catalogue row is as it was.
// TRIAL[join-grant-of-give]: the id of the Grant a give makes is Grant's rule (the fingerprint of the act's id); until Grant names it, it is written out here as in the Gate's fold.
pub fn signed_gives_came_with(batch: Batch, signed: &[core_vault::SignedAct]) -> Batch {
    let mut packs = batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) if d.key.table == core_pack::TABLE_CATALOGUE => {
            core_pack::read_body(&d.body).map(|row| row.name().clone())
        }
        _ => None,
    });
    let (Some(pack), None) = (packs.next(), packs.next()) else {
        return batch;
    };
    let gives = signed
        .iter()
        .filter(|act| act.body.kind == core_grant::act_kinds::GIVE);
    gives.fold(batch, |batch, give| {
        core_pack::signed_give_came_with(
            batch,
            &pack,
            core_grant::GrantId::of(&[&give.id().0.to_stored()]).0,
        )
    })
}

/// What a move of the catalogue comes to once the declaration it brings into force is joined.
struct Moved {
    pack: Name,
    row: Option<CatalogueRow>,
    widening: Option<Widening>,
    batch: Batch,
    acts: Vec<crate::types::ActDraft>,
    give_asked: Vec<Name>,
    /// The commit gives the pack a Grant: an effect of its own, judged as a give (see [`reaches`]).
    gives: bool,
    /// The names of the declaration that wait for a pack that is not installed ([`CatalogueAnswer::waits`]).
    waits: Vec<NameThatWaits>,
    /// [`CatalogueAnswer::warnings`].
    warnings: Vec<Name>,
    selection: Option<Selection>,
    reaches: BTreeSet<Name>,
}

/// The value in force at the vault of Pack's Setting [`HOLD_CODE_UNTIL_ITS_TESTS_PASS`]; an unreadable value reads on.
fn hold_code(view: &dyn View, facts: &CoreFacts<'_>) -> Result<bool, Refusal> {
    let value = core_setting::value_in_force(
        view,
        &facts.tables.keys,
        &HOLD_CODE_UNTIL_ITS_TESTS_PASS,
        &core_setting::ReadAt::vault(),
    )?
    .value;
    Ok(value != core_decls::setting::Value::Bool(false))
}

/// The warning an answer carries about `hash`, code in force on `row`: its own tests have not passed yet (the hold is
/// off), or they ran and failed (a failed verdict switches nothing off). Nothing for a pack with no code, code that
/// passed, or a hash not in force.
fn code_warnings(
    row: &CatalogueRow,
    hash: core_pack_api::ContentHash,
    carries_code: bool,
) -> Vec<Name> {
    use core_decls::pack::warnings::{CODE_NOT_TESTED_YET, CODE_TESTS_FAILED};
    if !carries_code || row.state != PackState::Active || row.choice.pin.hash != hash {
        return Vec::new();
    }
    match row.verdict.filter(|v| v.hash == hash) {
        Some(v) if v.passed => Vec::new(),
        Some(_) => vec![CODE_TESTS_FAILED],
        None => vec![CODE_NOT_TESTED_YET],
    }
}

/// Pack's check of a declaration about to come into force, with the check of the blocking hooks in force that
/// waited for one of its verbs: the powers each such hook's pack asks for are read from the catalogue here.
/// The answer: the names of the declaration that wait for a pack that is not installed (Pack's own answer).
fn check_install(
    view: &dyn View,
    tables: &core_pack::Tables,
    decl: &core_pack_api::Declaration,
) -> Result<Vec<NameThatWaits>, Refusal> {
    let waits = core_pack::check_install(tables, decl)?
        .into_iter()
        .map(|used| NameThatWaits {
            table: used.table,
            name: used.name,
            by: used.by,
        })
        .collect();
    let asked_by = |pack: &Name| {
        let row = core_pack::read_row(view, pack)
            .ok()
            .flatten()
            .map(|(_, row)| row);
        let in_force = row.and_then(|row| row.declaration(&row.pin_in_force()?.hash).ok());
        in_force
            .map(|declaration| declaration.grant_asked.powers)
            .unwrap_or_default()
    };
    core_pack::hooks_that_waited_ask_the_power(tables, decl, &asked_by)?;
    Ok(waits)
}

/// One of Pack's moves of the catalogue, with what the declaration it brings into force owes in the
/// same commit: the first due rows of its jobs, and at the first time the give of its own Grant. An
/// install and an upgrade carry the give of their hash on the row, by the act's proved actor, and whether no pack's body
/// made the call (only an act by the person's own hand names the agents the declaration brings).
/// Declaration-only installs keep their original bytes. New asks require a separate yes;
/// no byte inside a declaration can serve as one.
fn installing(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<(Declaration, Option<InstallImpact>), Refusal> {
    let bytes = frame_args(&pack_verb(&pv::INSTALL), cx, input)?;
    if let Ok(yes) = core_rows::form::decode::<InstallConsent>(&bytes) {
        let decl = Declaration::decode(&yes.preview.declaration)?;
        let screen = install_screen(cx, view, facts, &decl, &yes.preview)?;
        if screen.approval() != yes.approved {
            return Err(stale_install());
        }
        return Ok((decl, screen.impact));
    }
    let decl = Declaration::decode(&bytes)?;
    if decl.overrides().next().is_some() {
        return Err(stale_install());
    }
    Ok((decl, None))
}

fn apply_selection(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    out: &mut Moved,
    impact: InstallImpact,
) -> Result<(), Refusal> {
    use core_rows::store::Expected;
    if !impact.settings.is_empty()
        && impact.rollback.is_none()
        && !out.row.as_ref().is_some_and(|row| {
            row.state == PackState::Active && row.pin_in_force().as_ref() == Some(&impact.pin)
        })
    {
        return Err(stale_install());
    }
    if let Some(version) = impact.installed {
        out.batch = std::mem::take(&mut out.batch).expect(
            core_pack::catalogue::row_key(&out.pack),
            Expected::Version(version),
        );
    }
    if let (Some(resolved), Some(key), Some(package), Some(reference)) = (
        &impact.resolved,
        &impact.package,
        impact.package_version,
        impact.ref_version,
    ) {
        out.batch = std::mem::take(&mut out.batch)
            .expect(key.clone(), Expected::Version(package))
            .expect(resolved.reference.clone(), Expected::Version(reference));
    }
    let mut changed = Vec::new();
    for line in &impact.settings {
        if line.before == line.after {
            continue;
        }
        let write = super::setting::install_change(cx, view, facts, line)?;
        if line.risky
            || line.guard.is_some()
            || impact.switches_off.iter().any(|s| s.target == line.key)
        {
            out.reaches
                .insert(core_checkin::GuardedEffect::SecurityControlOff.name());
        }
        out.batch = std::mem::take(&mut out.batch).and(write.batch);
        out.acts.extend(write.acts);
        changed.push(line.key.clone());
    }
    out.selection = Some(Selection {
        receipt_requested: impact.receipt_requested,
        receipt: impact.receipt_requested.then_some(impact),
        changed,
    });
    Ok(())
}

fn moved(
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<Moved, Refusal> {
    let (mut waits, mut warnings) = (Vec::new(), Vec::new());
    let mut installs: Option<Declaration> = None;
    let mut selection = None;
    let (pack, row, widening, batch) = if *verb == pv::INSTALL {
        let (decl, impact) = installing(cx, view, input, facts)?;
        let rollback = impact.as_ref().is_some_and(|card| card.rollback.is_some());
        selection = impact;
        if rollback {
            let row = core_pack::read_row(view, &decl.name)?
                .map(|(_, row)| row)
                .ok_or_else(stale_install)?;
            (decl.name.clone(), Some(row), None, Batch::new())
        } else {
            installs = Some(decl.clone());
            waits = check_install(view, facts.tables, &decl)?;
            let (row, batch) =
                core_pack::install_given(view, &decl, hold_code(view, facts)?, cx.place)?;
            warnings = code_warnings(&row, decl.content_hash(), decl.body.carries_code());
            (
                decl.name.clone(),
                Some(row),
                None,
                core_pack::carry_give(batch, &decl, cx.actor, facts.called_by.is_none()),
            )
        }
    } else if *verb == pv::REPLACE {
        let decl = declaration(verb, cx, input)?;
        installs = Some(decl.clone());
        waits = check_install(view, facts.tables, &decl)?;
        text_update::owners_bring(cx, view, facts, &decl)?;
        let (row, batch) = core_pack::replace_judged(view, &decl, facts.live_held_of, cx.place)?;
        (
            decl.name.clone(),
            Some(row),
            None,
            core_pack::carry_give(batch, &decl, cx.actor, facts.called_by.is_none()),
        )
    } else if *verb == pv::UPGRADE {
        let decl = declaration(verb, cx, input)?;
        installs = Some(decl.clone());
        waits = check_install(view, facts.tables, &decl)?;
        text_update::owners_bring(cx, view, facts, &decl)?;
        let (widening, batch) =
            core_pack::upgrade_judged(view, &decl, facts.live_held_of, cx.place)?;
        (
            decl.name.clone(),
            None,
            Some(widening),
            core_pack::carry_give(batch, &decl, cx.actor, facts.called_by.is_none()),
        )
    } else if *verb == RECORD_VERDICT {
        let a: VerdictArgs = args(&record_verdict_decl(), cx, input)?;
        let batch = core_pack::record_verdict(
            view,
            &a.pack,
            Verdict {
                hash: a.hash,
                passed: a.passed,
            },
            cx.place,
        )?;
        // Only a verdict on code is recorded (a pack with no code owes no test run): a failed one in force is told.
        warnings = row_after(&batch, &a.pack)
            .map(|row| code_warnings(&row, a.hash, true))
            .unwrap_or_default();
        (a.pack, None, None, batch)
    } else {
        let pack: Name = args(&pack_verb(verb), cx, input)?;
        let step = if *verb == pv::LIFT_HOLD {
            core_pack::lift_hold
        } else if *verb == pv::SWITCH_OFF {
            core_pack::switch_off
        } else {
            core_pack::switch_on
        };
        let batch = step(view, &pack, cx.place)?;
        if *verb == pv::LIFT_HOLD && batch.is_empty() {
            warnings.push(core_decls::pack::warnings::NOTHING_WAS_HELD);
        }
        (pack, None, None, batch)
    };
    let row = row_after(&batch, &pack).or(row);
    let mut out = Moved {
        pack,
        row,
        widening,
        batch,
        acts: Vec::new(),
        give_asked: Vec::new(),
        gives: false,
        waits,
        warnings,
        selection: None,
        reaches: BTreeSet::new(),
    };
    let in_force = comes_into_force(view, &out.pack, &out.batch)?;
    if let Some((decl, ..)) = &in_force {
        // Need G50: a held candidate comes into force by a verdict or a lifted hold, checked against the tables in force
        // THEN (one filler of a keeper port among them), not only at its install; install, replace and upgrade ran it.
        if ![pv::INSTALL, pv::REPLACE, pv::UPGRADE].contains(verb) {
            check_install(view, facts.tables, decl)?;
        }
        out.batch = out.batch.and(first_due_rows(view, facts, decl)?);
        out.batch = out.batch.and(text_update::staged(cx, view, facts, decl));
    }
    let given_now = match in_force {
        Some((decl, upgrade, carried)) => Some((decl, carried)).filter(|_| !upgrade),
        None => signed_at_install(verb, facts, &out)?,
    };
    if let Some((decl, carried)) = given_now {
        let (given, beyond) = give_in_force(
            cx,
            view,
            facts,
            &decl,
            carried.as_ref(),
            *verb == pv::REPLACE,
        )?;
        out.gives = !(given.batch.is_empty() && given.acts.is_empty());
        // Card T13: with no root the give is rows of this same commit, and Grant makes its Grant from this act's
        // id, so it is recorded here against the hash it came with; a signed give is recorded by the commit door
        // once it is signed ([`signed_gives_came_with`]).
        let given_by_rows = !given.batch.is_empty();
        out.batch = out.batch.and(given.batch);
        if given_by_rows {
            out.batch = core_pack::grant_came_with(
                out.batch,
                &out.pack,
                decl.content_hash(),
                core_grant::GrantId::of(&[&cx.act.to_stored()]).0,
            );
        }
        out.acts = given.acts;
        out.give_asked = beyond;
    }
    if let Some(impact) = selection {
        apply_selection(cx, view, facts, &mut out, impact)?;
    }
    out.acts.splice(0..0, install_act(facts, installs.as_ref()));
    Ok(out)
}

/// PK-7 (F17): in a rooted vault an install, a replace, an upgrade and an accepted upgrade are each signed by their
/// installer as Pack's install act, naming the pin of the declaration they bring and its ordinary role presets, first
/// among the move's acts. Every machine folds it, so a catalogue row that arrives there is proved by it and ordinary
/// Check-in answer authority reads role presets from the log alone.
fn install_act(
    facts: &CoreFacts<'_>,
    decl: Option<&Declaration>,
) -> Option<crate::types::ActDraft> {
    let decl = decl.filter(|_| facts.folded.rooted)?;
    let presets = core_gate_read::opening::ordinary_role_presets_of(decl, facts.tables);
    Some(crate::types::ActDraft {
        kind: core_pack::ACT_INSTALL,
        payload: core_gate_read::opening::encode_pack_install_payload_with_presets(
            decl.pin(),
            None,
            &presets,
        ),
    })
}

fn intersect_presets(
    carried: &BTreeMap<Name, BTreeSet<Name>>,
    allowed: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> BTreeMap<Name, BTreeSet<Name>> {
    let Some(allowed) = allowed else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (role, powers) in carried {
        if let Some(allowed_powers) = allowed.get(role) {
            let kept: BTreeSet<Name> = powers.intersection(allowed_powers).cloned().collect();
            if !kept.is_empty() {
                out.insert(role.clone(), kept);
            }
        }
    }
    out
}

fn catalogue_move(
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let m = moved(verb, cx, view, input, facts)?;
    let seen = CatalogueAnswer {
        selection: m.selection,
        give_asked: m.give_asked,
        waits: m.waits,
        warnings: m.warnings,
        ..CatalogueAnswer::of(m.row, m.widening)
    };
    Ok(CoreAnswer {
        acts: m.acts,
        ..answer(&seen, m.batch)
    })
}

/// What THIS move of the catalogue reaches beyond its verb's declared effects: the give of the
/// pack's own Grant, when the move brings the pack into force and gives one. It is the effect
/// `pack.give_grant` declares (Grant's rows, a widening of what another may do), so the Gate's
/// judgement judges it as a give. The Gate asks it through [`crate::core_body::reaches`].
pub(crate) fn reaches(
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<std::collections::BTreeSet<Name>, Refusal> {
    let mut movement = if *verb == pv::ACCEPT_UPGRADE {
        accepted(cx, view, input, facts)?
    } else {
        moved(verb, cx, view, input, facts)?
    };
    if movement.gives {
        movement.reaches.extend(give_grant_decl().effects);
    }
    Ok(movement.reaches)
}

/// The verbs whose move can give the pack its own Grant: the ones that can bring a pack into force, and a replace,
/// whose candidate's give is signed in the replace's own commit in a rooted vault.
pub(crate) const BRING_INTO_FORCE: [Name; 5] = [
    pv::INSTALL,
    pv::REPLACE,
    pv::LIFT_HOLD,
    RECORD_VERDICT,
    pv::ACCEPT_UPGRADE,
];

fn install(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::INSTALL, cx, view, input, facts)
}

fn replace(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let m = moved(&pv::REPLACE, cx, view, input, facts)?;
    let out = answer(
        &CatalogueAnswer {
            give_asked: m.give_asked,
            waits: m.waits,
            ..CatalogueAnswer::of(m.row, m.widening)
        },
        m.batch,
    );
    // Another hash does not use the give of the hash it replaces: a Grant the candidate holds ends here, and the
    // replacement's own give (card T13: signed in this commit in a rooted vault) comes after those ends.
    let mut out = if out.batch.is_empty() {
        out
    } else {
        grants_ended(cx, view, facts, &m.pack, out)?
    };
    out.acts.extend(m.acts);
    Ok(out)
}

fn upgrade(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::UPGRADE, cx, view, input, facts)
}

/// Why a call of `pack.accept_upgrade` that holds no Grant of its power, or that another body made, takes nothing: it
/// names the Grant power, which every Owner holds and an Owner may give to anyone (a person or an agent).
pub fn upgrade_waits_why(pack: &Name) -> String {
    format!(
        "the changed declaration of the pack {pack} waits for pack.accept_upgrade: a direct call by a holder of {} (every Owner, or anyone an Owner gave it to) takes it",
        core_pack::verbs::ACCEPT_UPGRADE_POWER
    )
}

/// The same for `pack.accept_non_widening_upgrades`, which is judged under the same Grant power.
pub const NON_WIDENING_UPGRADES_WAIT_WHY: &str = concat!(
    "changed declarations of packs wait for pack.accept_non_widening_upgrades: ",
    "a direct call by a holder of pack.power.accept_upgrade ",
    "(every Owner, or anyone an Owner gave it to) takes them",
);

/// `pack.accept_upgrade` (need CODEH-N4): takes a pack's changed declaration in ONE act. The input is the
/// new declaration (the one this program links, as `pack.install` takes one). By a direct call of a holder of
/// `pack.power.accept_upgrade` alone (every Owner, or anyone an Owner gave it to; the Gate judges it before this body
/// runs): no pack's body moves a pin or widens a pack's Grant. In this one commit the pin moves to the new
/// declaration, the Grant that came with the old pin counts under the new hash, and the actual installer gives the
/// pack what the new declaration asks beyond what it holds and what that installer may give (recorded against the new
/// hash). The test run of new code stays owed and its verdict is recorded on the active row, as after
/// `pack.lift_hold`. A refusal writes nothing.
fn accept_upgrade(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let m = accepted(cx, view, input, facts)?;
    let seen = CatalogueAnswer {
        give_asked: m.give_asked,
        waits: m.waits,
        ..CatalogueAnswer::of(m.row, m.widening)
    };
    Ok(CoreAnswer {
        acts: m.acts,
        ..answer(&seen, m.batch)
    })
}

/// The move of [`accept_upgrade`], for its body and for what it reaches.
fn accepted(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<Moved, Refusal> {
    let decl = declaration(&pv::ACCEPT_UPGRADE, cx, input)?;
    if facts.called_by.is_some() || !facts.grant_basis().is_granted() {
        return Err(Refusal::new(
            core_pack::words::UPGRADE_WAITS,
            upgrade_waits_why(&decl.name),
        ));
    }
    let waits = check_install(view, facts.tables, &decl)?;
    // No `text_update::owners_bring` here: the Gate judged this call under pack.accept_upgrade's act power
    // (`ACCEPT_UPGRADE_POWER`), which is the power that decides the texts a pack keeps for the Owners too. A holder of it
    // by any Grant basis (an Owner's own, one an Owner gave, or the Owner's yes once) takes their changes with the rest.
    let (widening, batch) =
        core_pack::accept_declared_judged(view, &decl, facts.live_held_of, cx.place)?;
    let mut batch = batch.and(first_due_rows(view, facts, &decl)?);
    batch = batch.and(text_update::staged(cx, view, facts, &decl));
    let carried = CarriedGive {
        installer: cx.actor,
        powers: decl.grant_asked.powers.clone(),
        by_own_hand: true,
    };
    let (given, beyond) = give_in_force(cx, view, facts, &decl, Some(&carried), false)?;
    let gives = !(given.batch.is_empty() && given.acts.is_empty());
    let given_by_rows = !given.batch.is_empty();
    batch = batch.and(given.batch);
    if given_by_rows {
        batch = core_pack::grant_came_with(
            batch,
            &decl.name,
            decl.content_hash(),
            core_grant::GrantId::of(&[&cx.act.to_stored()]).0,
        );
    }
    let row = row_after(&batch, &decl.name);
    let acts = install_act(facts, Some(&decl))
        .into_iter()
        .chain(given.acts)
        .collect();
    Ok(Moved {
        pack: decl.name.clone(),
        row,
        widening: Some(widening),
        batch,
        acts,
        give_asked: beyond,
        gives,
        waits,
        warnings: Vec::new(),
        selection: None,
        reaches: BTreeSet::new(),
    })
}

fn decode_batch_args(
    cx: &ActContext,
    input: &[u8],
) -> Result<AcceptNonWideningUpgradesArgs, Refusal> {
    let raw = frame_args(&pack_verb(&pv::ACCEPT_NON_WIDENING_UPGRADES), cx, input)?;
    postcard::take_from_bytes(&raw)
        .ok()
        .and_then(|(v, rest)| rest.is_empty().then_some(v))
        .ok_or_else(|| {
            Refusal::new(
                super::words::INPUT_UNREADABLE,
                "pack.accept_non_widening_upgrades: unreadable arguments",
            )
        })
}

fn describe_upgrade_asks(
    pack: &Name,
    to: core_pack_api::Version,
    from: core_pack_api::Version,
    asks: &UpgradeAsks,
) -> String {
    let detail = asks.summary();
    if detail.is_empty() {
        format!("the upgrade of {pack} {to} asks beyond {from} and waits for pack.accept_upgrade")
    } else {
        format!(
            "the upgrade of {pack} {to} asks beyond {from} ({detail}) and waits for pack.accept_upgrade"
        )
    }
}

/// Gate-less bench body of `pack.accept_non_widening_upgrades`; through `Gate::call`,
/// [`accept_non_widening_upgrades_with`] runs with the build's compiled declarations and bodies.
fn accept_non_widening_upgrades(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    accept_non_widening_upgrades_with(
        cx,
        view,
        input,
        facts,
        &[],
        &[],
        |_| ProvedCatalogueRecord::Absent,
        |_| Ok(facts.tables.clone()),
    )
}

fn skipped_upgrade(
    named: Pin,
    reason: UpgradeSkipReason,
    why: impl Into<String>,
) -> SkippedUpgrade {
    SkippedUpgrade {
        pack: named.name.clone(),
        named,
        reason,
        why: why.into(),
    }
}

fn check_proved_catalogue_base(
    view: &dyn View,
    folded: &core_gate_read::folded::Folded,
    named: &Pin,
    linked: &Declaration,
    saved_proved: &impl Fn(&Name) -> ProvedCatalogueRecord,
) -> Result<(), SkippedUpgrade> {
    match resolve_proved_base(view, folded, &named.name, saved_proved) {
        ProvedBase::None => Ok(()),
        ProvedBase::Unreadable => Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::RowUnreadable,
            "saved Owner-proved catalogue row is unreadable",
        )),
        ProvedBase::Decl(base_decl) => {
            if !core_pack::can_auto_land(&base_decl, linked) {
                let asks = core_pack::upgrade_asks(&base_decl, linked);
                let why = format!(
                    "widens beyond last Owner-proved declaration ({}): {}",
                    base_decl.version,
                    describe_upgrade_asks(&linked.name, linked.version, base_decl.version, &asks)
                );
                return Err(skipped_upgrade(
                    named.clone(),
                    UpgradeSkipReason::Widening { asks },
                    why,
                ));
            }
            Ok(())
        }
    }
}

fn classify_named_upgrade<'a>(
    view: &dyn View,
    folded: &core_gate_read::folded::Folded,
    named: &Pin,
    seen_packs: &mut BTreeSet<Name>,
    compiled: &'a [Declaration],
    bodies: &[Pin],
    saved_proved: &impl Fn(&Name) -> ProvedCatalogueRecord,
) -> Result<&'a Declaration, SkippedUpgrade> {
    if !seen_packs.insert(named.name.clone()) {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::Duplicate,
            "pack was named more than once in the same act",
        ));
    }
    if core_pack::is_reserved(&named.name) {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::ReservedName,
            "core or notion name cannot be upgraded as a pack",
        ));
    }
    let row = match core_pack::read_row(view, &named.name) {
        Ok(Some((_, row))) => row,
        Ok(None) => {
            return Err(skipped_upgrade(
                named.clone(),
                UpgradeSkipReason::NotInstalled,
                "pack is not installed in this vault",
            ));
        }
        Err(r) => {
            return Err(skipped_upgrade(
                named.clone(),
                UpgradeSkipReason::RowUnreadable,
                r.why,
            ));
        }
    };
    if row.state != PackState::Active {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::NotActive,
            format!("pack is {:?}, not active", row.state),
        ));
    }
    if row.apart.is_some() {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::SplitPin,
            "pack has pins standing apart; use pack.accept_upgrade to pick explicitly",
        ));
    }
    let Some(pin_in_force) = row.pin_in_force() else {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::NotActive,
            "pack has no pin in force",
        ));
    };
    let Some(linked) = compiled.iter().find(|d| d.name == named.name) else {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::NotLinkedHere,
            "this build links no compiled declaration for this pack",
        ));
    };
    let linked_pin = linked.pin();
    if linked_pin == pin_in_force {
        let why = if *named == pin_in_force {
            format!(
                "{} {} is already in force and not waiting",
                named.name, pin_in_force.version
            )
        } else {
            format!(
                "{} is not waiting on this build ({} is in force and linked; named {} {})",
                named.name,
                pin_in_force.version,
                named.version,
                named.hash.short()
            )
        };
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::NotWaiting,
            why,
        ));
    }
    if linked_pin != *named {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::PinMismatch {
                waiting: linked_pin.clone(),
            },
            format!(
                "waiting declaration for {} is {} ({}), which does not match named {} ({})",
                named.name,
                linked_pin.version,
                linked_pin.hash.short(),
                named.version,
                named.hash.short()
            ),
        ));
    }
    if linked.version <= pin_in_force.version {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::NotNewer {
                in_force: pin_in_force.version,
            },
            format!(
                "{} {} is not newer than version in force {}",
                linked.name, linked.version, pin_in_force.version
            ),
        ));
    }
    if linked.body.carries_code() && !bodies.contains(&linked_pin) {
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::BodyNotHere,
            format!(
                "compiled body for {} {} is not on this machine",
                linked.name, linked.version
            ),
        ));
    }
    let old = match row.declaration(&pin_in_force.hash) {
        Ok(d) if d.pin() == pin_in_force => d,
        _ => {
            return Err(skipped_upgrade(
                named.clone(),
                UpgradeSkipReason::RowUnreadable,
                "held declaration does not match pin in force",
            ));
        }
    };
    if !core_pack::can_auto_land(&old, linked) {
        let asks = core_pack::upgrade_asks(&old, linked);
        let why = describe_upgrade_asks(&linked.name, linked.version, old.version, &asks);
        return Err(skipped_upgrade(
            named.clone(),
            UpgradeSkipReason::Widening { asks },
            why,
        ));
    }
    check_proved_catalogue_base(view, folded, named, linked, saved_proved)?;
    Ok(linked)
}

struct Upgrades<T> {
    landed: Vec<T>,
    skipped: Vec<SkippedUpgrade>,
    tables: Option<core_pack::Tables>,
}

// Planning and execution must accept the same dependency order. A failed candidate cannot
// change the tables or the overlay. Retry it only after another pin has changed the catalogue.
fn resolve_upgrades<'d, T>(
    mut over: Overlay<'_>,
    tables: &core_pack::Tables,
    mut pending: Vec<(Pin, &'d Declaration)>,
    stage: impl Fn(&mut Overlay<'_>, &core_pack::Tables, &'d Declaration) -> Result<T, Refusal>,
    rebuild_tables: impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal>,
) -> Upgrades<T> {
    let mut out = Upgrades {
        landed: Vec::new(),
        skipped: Vec::new(),
        tables: None,
    };
    while !pending.is_empty() {
        let count = pending.len();
        out.skipped.clear();
        pending.retain(|(named, linked)| {
            let linked = *linked;
            let current = out.tables.as_ref().unwrap_or(tables);
            let attempt = check_install(&over, current, linked).and_then(|_| {
                let mut next = over.clone();
                let entry = stage(&mut next, current, linked)?;
                let tables = rebuild_tables(&next)?;
                Ok((next, tables, entry))
            });
            match attempt {
                Ok((next, tables, entry)) => {
                    over = next;
                    out.tables = Some(tables);
                    out.landed.push(entry);
                    false
                }
                Err(r) => {
                    out.skipped.push(skipped_upgrade(
                        named.clone(),
                        UpgradeSkipReason::CheckFailed,
                        r.why,
                    ));
                    true
                }
            }
        });
        if pending.len() == count {
            break;
        }
    }
    out
}

/// Verified canonical non-empty set of non-widening waiting pack upgrade pins.
///
/// Cannot be constructed from raw caller-supplied `args.upgrades` or from an empty set: callers
/// build one via [`Self::plan`] against the machine's compiled declarations, bodies, catalogue,
/// Owner-proved catalogue base, install checks, first-due scheduling, and rebuilt tables, or via
/// [`Self::from_approved`] when reloading a saved local approval record whose digest is verified
/// against a signed `checkin.once_yes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedBatchUpgradePins(Vec<Pin>);

impl VerifiedBatchUpgradePins {
    /// Plans the canonical non-empty set of named upgrades that currently pass every
    /// non-widening, proved-base, body, install, first-due, and table-rebuild check.
    /// Returns `None` when zero named pins are eligible.
    #[allow(clippy::too_many_arguments)]
    pub fn plan(
        view: &dyn View,
        folded: &core_gate_read::folded::Folded,
        tables: &core_pack::Tables,
        machine: core_base::fingerprint::Id,
        copy_storage: core_base::fingerprint::Id,
        recording: core_rows::scope::Moment,
        place: core_rows::scope::Place,
        upgrades: &[Pin],
        compiled: &[Declaration],
        bodies: &[Pin],
        saved_proved: impl Fn(&Name) -> ProvedCatalogueRecord,
        rebuild_tables: impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal>,
    ) -> Option<Self> {
        let over = Overlay::new(view);
        let mut seen_packs = BTreeSet::new();
        let mut pending: Vec<(Pin, &Declaration)> = Vec::new();
        for named in upgrades {
            if let Ok(linked) = classify_named_upgrade(
                &over,
                folded,
                named,
                &mut seen_packs,
                compiled,
                bodies,
                &saved_proved,
            ) {
                pending.push((named.clone(), linked));
            }
        }
        let eligible = resolve_upgrades(
            over,
            tables,
            pending,
            |over, tables, linked| {
                let (_, pack_batch) = core_pack::accept_non_widening(over, linked, place)?;
                let due = first_due_rows_with(
                    over,
                    tables,
                    folded,
                    machine,
                    copy_storage,
                    recording,
                    linked,
                )?;
                over.take_in(pack_batch.and(due));
                Ok(linked.pin())
            },
            rebuild_tables,
        );
        let canon = core_gate_read::opening::canonical_batch_upgrade_pins(&eligible.landed);
        Self::from_approved(canon)
    }

    /// Wraps a canonical non-empty approved pin list reloaded from a verified approval record.
    pub fn from_approved(pins: Vec<Pin>) -> Option<Self> {
        core_gate_read::opening::is_canonical_batch_upgrade_pins(&pins).then_some(Self(pins))
    }

    pub fn pins(&self) -> &[Pin] {
        &self.0
    }

    pub fn into_pins(self) -> Vec<Pin> {
        self.0
    }

    pub fn contains(&self, pin: &Pin) -> bool {
        self.0.contains(pin)
    }

    pub fn target_digest(&self) -> core_base::fingerprint::Id {
        core_gate_read::opening::OnceTarget::PackAcceptNonWideningUpgrades {
            pins: self.0.clone(),
        }
        .digest()
    }
}

/// Verified `ApproveOnce` context for executing one resumed `pack.accept_non_widening_upgrades`
/// call: constrains which pins may land under this approval and binds emitted signed acts directly
/// to the exact authorizing `checkin.once_yes` act id.
#[derive(Clone, Debug)]
pub struct BatchOnceContext<'a> {
    /// Exact `ActId.0` of the authorizing `checkin.once_yes` act on rooted vaults (`None` on
    /// unrooted vaults where no signed acts are emitted).
    pub once_id: Option<core_base::fingerprint::Id>,
    /// Verified non-empty canonical pin set committed at `ApproveOnce` time.
    pub approved_pins: &'a VerifiedBatchUpgradePins,
}

fn land_one_in_batch(
    cx: &ActContext,
    over: &mut Overlay<'_>,
    pass_facts: &CoreFacts<'_>,
    linked: &Declaration,
) -> Result<(LandedUpgrade, Batch), Refusal> {
    let (record, pack_batch) =
        core_pack::accept_non_widening_judged(over, linked, pass_facts.live_held_of, cx.place)?;
    let due = first_due_rows(over, pass_facts, linked)?;
    let staged = text_update::staged(cx, over, pass_facts, linked);
    let taken = over.take_in(pack_batch.and(due).and(staged));
    let landed = LandedUpgrade {
        pack: record.pack,
        from: record.from,
        to: record.to,
        pin: linked.pin(),
    };
    Ok((landed, taken))
}

/// `pack.accept_non_widening_upgrades`: in ONE act, takes every named waiting compiled pack
/// upgrade whose exact `(pack, pin)` (version + hash) matches the build's waiting declaration and
/// passes `core_pack::can_auto_land` (the exact same judge as `auto_land_packs`). Widening,
/// pin-mismatched, or otherwise ineligible packs stay waiting and are named in the answer with
/// why; unnamed waiting packs are never touched.
#[allow(clippy::too_many_arguments)]
pub fn accept_non_widening_upgrades_with(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    compiled: &[Declaration],
    bodies: &[Pin],
    saved_proved: impl Fn(&Name) -> ProvedCatalogueRecord,
    rebuild_tables: impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal>,
) -> Result<CoreAnswer, Refusal> {
    accept_non_widening_upgrades_with_once(
        cx,
        view,
        input,
        facts,
        compiled,
        bodies,
        None,
        saved_proved,
        rebuild_tables,
    )
}

/// Same as [`accept_non_widening_upgrades_with`] with an explicit verified [`BatchOnceContext`]
/// when executing under a single-use `ApproveOnce` authorization.
#[allow(clippy::too_many_arguments)]
pub fn accept_non_widening_upgrades_with_once(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    compiled: &[Declaration],
    bodies: &[Pin],
    batch_once: Option<&BatchOnceContext<'_>>,
    saved_proved: impl Fn(&Name) -> ProvedCatalogueRecord,
    rebuild_tables: impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal>,
) -> Result<CoreAnswer, Refusal> {
    let args = decode_batch_args(cx, input)?;
    if facts.called_by.is_some() || !facts.grant_basis().is_granted() {
        return Err(Refusal::new(
            core_pack::words::UPGRADE_WAITS,
            NON_WIDENING_UPGRADES_WAIT_WHY,
        ));
    }

    let over = Overlay::new(view);
    let mut seen_packs = BTreeSet::new();
    let mut skipped = Vec::new();
    let mut pending: Vec<(Pin, &Declaration)> = Vec::new();
    for named in args.upgrades {
        match classify_named_upgrade(
            &over,
            facts.folded,
            &named,
            &mut seen_packs,
            compiled,
            bodies,
            &saved_proved,
        ) {
            Ok(linked) => {
                if let Some(ctx) = batch_once
                    && !ctx.approved_pins.contains(&linked.pin())
                {
                    skipped.push(skipped_upgrade(
                        named,
                        UpgradeSkipReason::CheckFailed,
                        "pack pin was not in the approved non-widening upgrade batch",
                    ));
                } else {
                    pending.push((named, linked));
                }
            }
            Err(skip) => skipped.push(skip),
        }
    }

    let resolved = resolve_upgrades(
        over,
        facts.tables,
        pending,
        |over, tables, linked| {
            let current = CoreFacts {
                tables,
                grant_basis: facts.grant_basis.clone(),
                ..*facts
            };
            let (entry, taken) = land_one_in_batch(cx, over, &current, linked)?;
            Ok((entry, taken, linked))
        },
        rebuild_tables,
    );
    skipped.extend(resolved.skipped);
    let acts = if facts.folded.rooted {
        batch_install_acts(
            &resolved.landed,
            resolved.tables.as_ref().unwrap_or(facts.tables),
            facts.folded,
            batch_once,
        )
    } else {
        Vec::new()
    };
    let mut batch = Batch::new();
    let mut landed = Vec::with_capacity(resolved.landed.len());
    for (entry, taken, _) in resolved.landed {
        batch = batch.and(taken);
        landed.push(entry);
    }
    let seen = AcceptNonWideningUpgradesAnswer { landed, skipped };
    Ok(CoreAnswer {
        acts,
        ..answer(&seen, batch)
    })
}

// A single-use grant closes on the final signed install or on a separate close when
// no pin landed. Derive every role preset from the final tables, even for the first pin.
fn batch_install_acts(
    landed: &[(LandedUpgrade, Batch, &Declaration)],
    tables: &core_pack::Tables,
    folded: &core_gate_read::folded::Folded,
    batch_once: Option<&BatchOnceContext<'_>>,
) -> Vec<crate::types::ActDraft> {
    use core_gate_read::opening::{
        PackBatchOnceClose, PackBatchOnceWitness, encode_pack_batch_once_close_payload,
        encode_pack_install_payload_with_presets, ordinary_role_presets_of,
    };
    let once = batch_once.and_then(|ctx| ctx.once_id.map(|id| (id, ctx.approved_pins.pins())));
    if landed.is_empty()
        && let Some((once_id, pins)) = once
    {
        let close = PackBatchOnceClose {
            once_id,
            pins: pins.to_vec(),
        };
        return vec![crate::types::ActDraft {
            kind: core_pack::ACT_BATCH_ONCE_CLOSE,
            payload: encode_pack_batch_once_close_payload(&close),
        }];
    }
    let mut acts = Vec::with_capacity(landed.len());
    for (i, (entry, _, linked)) in landed.iter().enumerate() {
        let mut presets = ordinary_role_presets_of(linked, tables);
        let witness = once.map(|(once_id, pins)| PackBatchOnceWitness {
            once_id,
            pins: pins.to_vec(),
            close: i + 1 == landed.len(),
        });
        if witness.is_some() {
            presets = intersect_presets(&presets, folded.install_presets_of(&entry.pack));
        }
        acts.push(crate::types::ActDraft {
            kind: core_pack::ACT_INSTALL,
            payload: encode_pack_install_payload_with_presets(
                entry.pin.clone(),
                witness.as_ref(),
                &presets,
            ),
        });
    }
    acts
}

fn lift_hold(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::LIFT_HOLD, cx, view, input, facts)
}
fn switch_off(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::SWITCH_OFF, cx, view, input, facts)
}
fn switch_on(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    catalogue_move(&pv::SWITCH_ON, cx, view, input, facts)
}

/// `pack.remove` (PK7): Pack's one removal, which says the ports it halts, and in the same commit
/// the end of every Grant the pack holds: a Grant taken back ends a reserved job, a running job and
/// an open socket, so nothing of a removed pack, or of a candidate that is dropped, runs on.
fn remove(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let pack: Name = args(&pack_verb(&pv::REMOVE), cx, input)?;
    let (found, row) = core_pack::read_row(view, &pack)?.ok_or_else(|| {
        Refusal::new(
            core_pack::words::NOT_INSTALLED,
            format!("{pack} is not installed"),
        )
    })?;
    // The kinds the row still holds rows of, judged over the whole snapshot without serving row content into
    // the act's view: `core_pack::removal` consults `live` only for candidates or a staged upgrade (PK1).
    let live = if matches!(
        row.state,
        core_pack::PackState::Candidate | core_pack::PackState::RefusedCandidate
    ) || row.upgrade.is_some()
    {
        (facts.live_held_of)(&row)?
    } else {
        BTreeSet::new()
    };
    let core_pack::Removal { batch, halted } = core_pack::removal(&found, row, &live, cx.place)?;
    let out = answer(
        &CatalogueAnswer {
            halted,
            ..CatalogueAnswer::of(row_after(&batch, &pack), None)
        },
        batch,
    );
    grants_ended(cx, view, facts, &pack, out)
}

/// `out`, with the end of every Grant `pack` holds in the same commit, by the one who makes the move.
fn grants_ended(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    pack: &Name,
    mut out: CoreAnswer,
) -> Result<CoreAnswer, Refusal> {
    for grant in facts
        .folded
        .grant
        .standing_of(&crate::judge::pack_holder(pack))
    {
        let end = core_grant::fold::payload(&core_grant::fold::TakeBack { grant: grant.id });
        let ended = crate::core_body::part_b::grant::grant_act(
            cx,
            view,
            facts,
            core_grant::act_kinds::TAKE_BACK,
            end,
            &grant.reach,
        )?;
        out.batch = out.batch.and(ended.batch);
        out.acts.extend(ended.acts);
    }
    Ok(out)
}

/// The catalogue as an agent is told it on this machine: each pack says what it is here, by the
/// table of verbs (the core, always active, and every installed pack), else by Pack's own rule over
/// the bodies this machine has (PK-4).
pub fn listing_here(
    view: &dyn View,
    verbs: &crate::verbs::VerbTable,
    bodies: &[BodyHere],
) -> CatalogueListing {
    listing_here_inner(view, verbs, bodies, None, None)
}

/// [`listing_here`] enriched with this build's linked compiled declarations and rooted-vault
/// `proved_catalogue` lookup so each waiting upgrade carries its exact `(pack, pin)` and
/// `can_auto_land` / `asks` status matching `check_proved_catalogue_base`.
pub fn listing_here_with_compiled(
    view: &dyn View,
    verbs: &crate::verbs::VerbTable,
    bodies: &[BodyHere],
    compiled: &[Declaration],
    folded: &core_gate_read::folded::Folded,
    saved_proved: impl Fn(&Name) -> ProvedCatalogueRecord,
) -> CatalogueListing {
    listing_here_inner(
        view,
        verbs,
        bodies,
        Some(compiled),
        Some((folded, &saved_proved)),
    )
}

fn listing_here_inner(
    view: &dyn View,
    verbs: &crate::verbs::VerbTable,
    bodies: &[BodyHere],
    compiled: Option<&[Declaration]>,
    proved: Option<(
        &core_gate_read::folded::Folded,
        &dyn Fn(&Name) -> ProvedCatalogueRecord,
    )>,
) -> CatalogueListing {
    let mut out = listing(view, Some(bodies), compiled, proved);
    for entry in &mut out.packs {
        if let Some(here) = verbs.here_of(&entry.name) {
            entry.here = Some(here.into());
        }
    }
    out
}

/// A public verb and its own vault-level risky control must both be in force.
pub fn opening_control(tables: &core_pack::Tables, verb: &VerbDecl) -> Option<Name> {
    if verb.callers == core_pack_api::Callers::CoreOnly || verb.fills.is_some() {
        return None;
    }
    let key = owner_open_key(verb.name.as_str())?;
    let decl = tables.keys.get(&key)?;
    (tables.keys.owner_of(&key) == tables.verbs.owner_of(&verb.name)
        && decl.value_type == ValueType::Bool
        && decl.default == Value::Bool(false)
        && decl.strictest == Value::Bool(false)
        && decl.rule == CompareRule::FalseIsStricter
        && decl.set_by == SetBy::Risky
        && decl.places == [PlaceKind::Vault])
    .then_some(key)
}

/// Live `owner_open` keys are retired from verb listing. Grant act powers govern access.
pub struct Openings<'a>(std::marker::PhantomData<&'a ()>);

impl<'a> Openings<'a> {
    pub fn at(
        _view: &'a dyn View,
        _facts: &'a CoreFacts<'a>,
        _cx: &ActContext,
        _chain: &ParentChain,
        _direct_owner: bool,
        _self_person: bool,
    ) -> Self {
        Self(std::marker::PhantomData)
    }

    fn listed(&self, _verb: &VerbDecl) -> Option<OpeningListed> {
        None
    }
}

// The pack body check selects `core_body::pack`; the production module lives under part_a.
#[cfg(test)]
mod core_body {
    use super::super::testing::{Bench, output, registered, world};
    use super::{LIST_VERBS, Nothing, VerbListed};
    use core_people::PersonKind;

    #[test]
    fn pack_list_verbs_reads_no_retired_openings_for_a_non_owner() {
        let mut core = super::super::testing::core_declaration();
        core.keys.extend(core_grant::access::setting_keys());
        let mut b = Bench::of(&core);
        let caller = b.person("reader", PersonKind::Human);
        let list = registered(&LIST_VERBS);
        let (frame, cx) = b.framed(
            &list,
            caller,
            world(),
            postcard::to_allocvec(&Nothing).unwrap(),
        );
        let mut view = b.view();
        view.note_reads();
        let answer = (list.run)(&cx, &view, &frame, &b.facts()).unwrap();
        let verbs: Vec<VerbListed> = output(&answer);
        assert_eq!(verbs.len(), b.tables.verbs.len());
        assert!(verbs.iter().all(|verb| verb.opening.is_none()));
        assert!(view.reads_noted().unwrap().is_empty());
    }
}

/// Every verb in force on this machine: the table of verbs. A verb whose body is not here (DESIGN.md 4.3 item 12:
/// such a verb would be passed on, which is not built, so it is reported as not available here) is listed with
/// `not_here`, what `not_here` says of its pack (row hole-verbs-listed-when-passed-on); every other with none.
/// Core-only verbs and port fillers stay listed but are never `granted`, even to an Owner.
pub fn verbs_here(
    verbs: &crate::verbs::VerbTable,
    granted: impl Fn(&VerbDecl) -> bool,
    not_here: impl Fn(&Name) -> NotHereListed,
    openings: &Openings<'_>,
) -> Vec<VerbListed> {
    verbs
        .iter()
        .map(|row| {
            let callable = row.entry.decl.callers != core_pack_api::Callers::CoreOnly
                && row.entry.decl.fills.is_none();
            VerbListed {
                not_here: matches!(row.body, crate::verbs::VerbBody::NotHere)
                    .then(|| not_here(&row.owner)),
                granted: callable && granted(&row.entry.decl),
                opening: openings.listed(&row.entry.decl),
                name: row.entry.decl.name.clone(),
                owner: row.owner.clone(),
                input: row.entry.decl.input.clone(),
                output: row.entry.decl.output.clone(),
                writes: row.entry.decl.is_write(),
                power: row.entry.decl.power.clone(),
                effects: row.entry.decl.effects.clone(),
                holds_on_silence: row.entry.holds_on_silence,
                class: match &row.entry.decl.access {
                    core_pack_api::Access::Write { class, .. } => Some(class.clone()),
                    core_pack_api::Access::Read => None,
                },
                spends: row.entry.decl.money.is_some(),
                place: row.entry.decl.place,
            }
        })
        .collect()
}

// TRIAL[verbs-a-18]: `CoreFacts` carries neither the bodies this machine has nor the table of verbs, so the body cannot say whether a pack's verbs run here; through `call` the Gate's step answers instead (`listing_here`, `verbs_here`); this body answers only on a bench with no Gate.
fn list_catalogue(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    _facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&list_catalogue_decl(), cx, input)?;
    Ok(read_answer(&listing(view, None, None, None)))
}

// Outside the Gate step the body has the actor's signer, not the judged proof.
fn bench_owner(cx: &ActContext, facts: &CoreFacts<'_>) -> bool {
    let Some(person) = cx.actor.as_person() else {
        return false;
    };
    let folded = facts.folded;
    if !core_grant::is_owner(person, &folded.grant, &folded.people) {
        return false;
    }
    if !folded.rooted {
        return true;
    }
    let Some(key) = facts.signer else {
        return false;
    };
    core_people::whom_signer_proves(
        &folded.people,
        &folded.rooting(),
        &core_people::SignerSeen::key_now(key),
    )
    .is_some_and(|s| s.person == person && s.owner_grade())
}

fn list_verbs(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&list_verbs_decl(), cx, input)?;
    let chain = crate::core_body::chain_at(view, &cx.place)?;
    let self_person = facts.called_by.is_none() && cx.actor == cx.for_whom;
    let direct_owner = self_person && bench_owner(cx, facts);
    let openings = Openings::at(view, facts, cx, &chain, direct_owner, self_person);
    let verbs: Vec<VerbListed> = facts
        .tables
        .verbs
        .iter()
        .map(|d| VerbListed {
            granted: true,
            name: d.name.clone(),
            owner: d.owner.clone(),
            input: d.what.decl.input.clone(),
            output: d.what.decl.output.clone(),
            writes: d.what.decl.is_write(),
            power: d.what.decl.power.clone(),
            effects: d.what.decl.effects.clone(),
            holds_on_silence: d.what.holds_on_silence,
            not_here: None,
            opening: openings.listed(&d.what.decl),
            class: match &d.what.decl.access {
                core_pack_api::Access::Write { class, .. } => Some(class.clone()),
                core_pack_api::Access::Read => None,
            },
            spends: d.what.decl.money.is_some(),
            place: d.what.decl.place,
        })
        .collect();
    Ok(read_answer(&verbs))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, output, world};
    use super::*;
    use core_pack_api::{BodyForm, Version};
    use core_people::PersonKind;
    use core_rows::store::{KindDecl, Shape};

    fn notes(version: Version) -> Declaration {
        let mut d = Declaration::new(Name::new("notes"), version);
        d.body = BodyForm::None;
        d.kinds = vec![KindDecl::new(
            Name::new("notes.note"),
            Name::new("notes.note"),
            Shape::Table,
        )];
        d
    }

    fn asking(name: &'static str, kind: &'static str, body: BodyForm) -> Declaration {
        let mut d = notes(Version::new(1, 0, 0));
        (d.name, d.body) = (Name::new(name), body);
        d.kinds = vec![KindDecl::new(
            Name::new(kind),
            Name::new(kind),
            Shape::Table,
        )];
        d.grant_asked.powers.insert(Name::new("memory.read"));
        d
    }

    fn state_of(b: &mut Bench, who: core_decls::grant::Holder, pack: &str) -> Option<PackState> {
        let listing: CatalogueListing = b.ask(&LIST_CATALOGUE, who, world(), &Nothing);
        listing
            .packs
            .into_iter()
            .find(|p| p.name.as_str() == pack)
            .map(|p| p.state)
    }

    use super::super::testing::{core_declaration, put_together, registered};
    use core_base::fingerprint::Id;
    use core_decls::grant::Holder;
    use core_decls::setting::KeyDecl;
    use core_pack_api::declaration::{InstallPreview, InstallScreen, ReplaceTarget, SwitchOffAsk};
    use core_rows::store::{Draft, Expected, Row};

    const PROVIDER: Name = Name::new("setting.trial_provider");
    const STOCK: Value = Value::Name(Name::new("stock"));

    fn providers() -> (Bench, Holder, Declaration) {
        let mut core = core_declaration();
        core.keys
            .push(KeyDecl::new(PROVIDER, STOCK, STOCK, CompareRule::NotComparable).risky());
        let guard = core_checkin::GuardedEffect::Erase.switch_key().unwrap();
        core.keys.push(
            KeyDecl::new(
                guard,
                Value::Bool(true),
                Value::Bool(true),
                CompareRule::TrueIsStricter,
            )
            .risky(),
        );
        let (b, owner) = Bench::of(&core).with_owner();
        (b, owner, core)
    }

    fn select(name: Name, provider: Name) -> Declaration {
        let mut d = Declaration::new(name, Version::new(1, 0, 0));
        d.replaces.push(ReplaceTarget {
            target: PROVIDER,
            purpose: format!("prefer {provider}"),
            compatibility: STOCK,
            value: Value::Name(provider),
        });
        d
    }

    fn review(
        b: &mut Bench,
        who: Holder,
        decl: &Declaration,
        rollback: Option<Id>,
    ) -> Result<Vec<u8>, Refusal> {
        let preview = InstallPreview {
            declaration: decl.encode(),
            package: None,
            rollback,
            receipt_requested: true,
        };
        let raw = core_rows::form::encode(&preview).unwrap();
        let answer = b.call_raw(&core_pack_api::AGENTS_BROUGHT, who, world(), raw)?;
        let screen: InstallScreen = output(&answer);
        Ok(core_rows::form::encode(&InstallConsent {
            preview,
            approved: screen.approval(),
        })
        .unwrap())
    }

    fn provider_slot() -> RowKey {
        core_setting::value_row_key(&PROVIDER, &core_setting::SettingPlace::Vault)
    }

    fn stored(b: &Bench, d: &Declaration) -> (Row, CatalogueRow) {
        core_pack::read_row(&b.view(), &d.name).unwrap().unwrap()
    }

    #[test]
    fn adding_a_provider_is_not_selecting_it_and_only_the_current_authority_can_replace_stock() {
        let (mut b, owner, _) = providers();
        let other = b.person("other", PersonKind::Human);
        let provider = notes(Version::new(1, 0, 0));
        b.call_raw(&pv::INSTALL, owner, world(), provider.encode())
            .unwrap();
        assert_eq!(b.vault_value(&PROVIDER), STOCK);
        let choice = select(Name::new("select"), provider.name.clone());
        let approved = review(&mut b, owner, &choice, None).unwrap();
        let denied = b
            .call_raw(&pv::INSTALL, other, world(), approved.clone())
            .unwrap_err();
        assert_eq!(denied.word, core_grant::words::MISSING_POWER);
        assert_eq!(b.vault_value(&PROVIDER), STOCK);
        assert!(
            core_pack::read_row(&b.view(), &choice.name)
                .unwrap()
                .is_none()
        );

        let powers = [
            super::super::setting::SET,
            core_grant::setting_key_power(&PROVIDER).unwrap(),
        ];
        b.give(owner, other, powers, Reach::Vault);
        let stale = b
            .call_raw(&pv::INSTALL, other, world(), approved)
            .unwrap_err();
        assert_eq!(stale.word, core_gate_read::words::STALE);
        let approved = review(&mut b, other, &choice, None).unwrap();
        let installed: CatalogueAnswer =
            output(&b.call_raw(&pv::INSTALL, other, world(), approved).unwrap());
        let receipt = installed.selection.unwrap().receipt.unwrap();
        assert_eq!(
            receipt.settings[0].under,
            Some(b.folded.grant.standing_of(&other)[0].id.0)
        );
        assert_eq!(b.vault_value(&PROVIDER), Value::Name(provider.name));

        let basis = b.view().get(&provider_slot()).unwrap().stamp.basis;
        let undo = review(&mut b, owner, &choice, Some(basis)).unwrap();
        b.call_raw(&pv::INSTALL, owner, world(), undo).unwrap();
        assert_eq!(b.vault_value(&PROVIDER), STOCK);
        assert!(b.view().get(&provider_slot()).is_none());
        assert_eq!(
            core_setting::mark_in_force(&b.view(), &b.tables.keys, &PROVIDER).unwrap(),
            SetBy::Risky
        );
    }

    #[test]
    fn rollback_restores_only_settings_even_if_reinstallation_would_conflict() {
        let (mut b, owner, core) = providers();
        let guard = core_checkin::GuardedEffect::Erase.switch_key().unwrap();
        let run = Name::new("select.alpha.run");
        let mut alpha = select(Name::new("select.alpha"), Name::new("alpha"));
        alpha.body = BodyForm::Compiled;
        alpha.verbs.push(VerbDecl::read(
            run.clone(),
            alpha.name.clone(),
            alpha.name.clone(),
        ));
        alpha.jobs.push(core_decls::schedule::JobDecl::new(
            Name::new("select.alpha.tidy"),
            core_decls::schedule::When::Every { period_ms: 60_000 },
        ));
        alpha.grant_asked.powers.insert(Name::new("memory.read"));
        alpha.switches_off.push(SwitchOffAsk {
            target: guard.clone(),
            purpose: "cleanup".into(),
        });
        let due = core_schedule::DueKey::new(alpha.jobs[0].name.clone(), None).row_key();
        let install = |b: &mut Bench, pack: &Declaration| {
            let approved = review(b, owner, pack, None).unwrap();
            let installed: CatalogueAnswer =
                output(&b.call_raw(&pv::INSTALL, owner, world(), approved).unwrap());
            assert_eq!(installed.row.unwrap().state, PackState::Active);
            assert_eq!(b.vault_value(&PROVIDER), pack.replaces[0].value);
            b.view().get(&provider_slot()).unwrap().stamp.basis
        };
        let rollback = |b: &mut Bench, pack: &Declaration, basis, state| {
            let (row, before) = stored(b, pack);
            assert_eq!(before.state, state);
            assert_eq!(b.vault_value(&PROVIDER), pack.replaces[0].value);
            let undo = review(b, owner, pack, Some(basis)).unwrap();
            let reached = b.reaches_raw(&pv::INSTALL, owner, world(), undo.clone());
            assert!(!reached.contains(&crate::core_body::part_b::effects::GRANTS));
            let rolled = b.call_raw(&pv::INSTALL, owner, world(), undo).unwrap();
            let answer: CatalogueAnswer = output(&rolled);
            assert_eq!(answer.row.unwrap().state, state);
            assert_eq!(
                answer.selection.unwrap().changed.len(),
                pack.replaces.len() + pack.switches_off.len()
            );
            assert_eq!(b.vault_value(&PROVIDER), STOCK);
            let (after, status) = stored(b, pack);
            assert_eq!(status.state, state);
            assert_eq!(after.version(), row.version());
            assert!(!rolled.batch.wants.iter().any(|w| matches!(w, Want::Put(d) if
            d.key.table == core_pack::TABLE_CATALOGUE || d.key.table == core_grant::rows::TABLE_GRANT || d.key == due)));
            assert!(
                !rolled
                    .acts
                    .iter()
                    .any(|a| a.kind == core_pack::ACT_INSTALL
                        || a.kind == core_grant::act_kinds::GIVE)
            );
            assert!(b.view().get(&due).is_none());
            reached
        };

        let basis = install(&mut b, &alpha);
        assert_eq!(b.vault_value(&guard), Value::Bool(false));
        assert!(b.view().get(&due).is_some());
        b.tables = put_together(&core, std::slice::from_ref(&alpha)).unwrap();
        b.call(&pv::REMOVE, owner, world(), &alpha.name).unwrap();
        assert_eq!(b.vault_value(&guard), Value::Bool(false));
        let removed = stored(&b, &alpha);
        assert_eq!(removed.1.state, PackState::Removed);
        b.apply(owner.id, Batch::new().delete(due.clone())).unwrap();
        assert!(b.view().get(&due).is_none());

        let mut next = Declaration::new(Name::new("select"), Version::new(1, 0, 0));
        next.body = BodyForm::Compiled;
        next.verbs
            .push(VerbDecl::read(run, next.name.clone(), next.name.clone()));
        b.tables = put_together(&core, &[]).unwrap();
        b.call_raw(&pv::INSTALL, owner, world(), next.encode())
            .unwrap();
        b.tables = put_together(&core, &[next]).unwrap();
        assert_eq!(
            core_pack::check_install(&b.tables, &alpha)
                .unwrap_err()
                .word,
            core_pack::words::DECLARED_TWICE
        );
        let reached = rollback(&mut b, &alpha, basis, PackState::Removed);
        assert!(reached.contains(&core_checkin::GuardedEffect::SecurityControlOff.name()));
        assert_eq!(b.vault_value(&guard), Value::Bool(true));
        assert_eq!(stored(&b, &alpha).0.version(), removed.0.version());

        let off = select(Name::new("offpack"), Name::new("offpack"));
        let basis = install(&mut b, &off);
        b.call(&pv::SWITCH_OFF, owner, world(), &off.name).unwrap();
        rollback(&mut b, &off, basis, PackState::Off);

        let missing = select(Name::new("missingbytes"), Name::new("missingbytes"));
        let basis = install(&mut b, &missing);
        b.call(&pv::REMOVE, owner, world(), &missing.name).unwrap();
        let (row, mut stripped) = stored(&b, &missing);
        stripped.held.clear();
        let key = core_pack::catalogue::row_key(&missing.name);
        let stripped = Draft::of(key.clone(), core_pack::KIND_CATALOGUE, world(), &stripped);
        b.apply(
            owner.id,
            Batch::new()
                .expect(key, Expected::Version(row.version()))
                .put(stripped),
        )
        .unwrap();
        assert_eq!(
            review(&mut b, owner, &missing, Some(basis))
                .unwrap_err()
                .word,
            core_gate_read::words::STALE
        );
    }

    #[test]
    fn a_pack_is_installed_switched_off_and_on_and_removed_keeping_its_declaration() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let v1 = notes(Version::new(1, 0, 0));
        let installed: CatalogueAnswer =
            output(&b.call_raw(&pv::INSTALL, ana, world(), v1.encode()).unwrap());
        assert_eq!(
            installed.row.map(|r| r.state),
            Some(PackState::Active),
            "a pack with no code lands active"
        );
        assert_eq!(
            b.store.markers(&core_pack::WORK_REBUILD_VERB_TABLE).len(),
            1,
            "the table of verbs is built again"
        );
        assert_eq!(state_of(&mut b, ana, "notes"), Some(PackState::Active));

        let name = Name::new("notes");
        b.call(&pv::SWITCH_OFF, ana, world(), &name).unwrap();
        assert_eq!(state_of(&mut b, ana, "notes"), Some(PackState::Off));
        b.call(&pv::SWITCH_ON, ana, world(), &name).unwrap();
        let removed: CatalogueAnswer = b.ask(&pv::REMOVE, ana, world(), &name);
        let row = removed
            .row
            .expect("an active pack's row stays when it is removed");
        assert_eq!(row.state, PackState::Removed);
        assert!(
            row.declaration(&v1.content_hash()).is_ok(),
            "its declaration stays to explain its rows (PK-1)"
        );
    }

    fn hold_on(b: &mut Bench, owner: Holder) {
        let on = core_decls::setting::SlotValue {
            key: HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            place: core_setting::SettingPlace::Vault,
            value: Value::Bool(true),
        };
        b.call(&super::super::setting::SET, owner, world(), &on)
            .unwrap();
    }

    fn candidate(
        b: &mut Bench,
        owner: Holder,
        name: &'static str,
        kind: &'static str,
    ) -> Declaration {
        let d = asking(name, kind, BodyForm::Compiled);
        let response = b
            .call_raw(&pv::INSTALL, owner, world(), d.encode())
            .unwrap();
        let answer: CatalogueAnswer = output(&response);
        assert_eq!(answer.row.unwrap().state, PackState::Candidate);
        assert!(answer.warnings.is_empty());
        d
    }

    #[test]
    fn owner_can_lift_the_hold_on_compiled_code() {
        let (mut b, owner) = Bench::new().with_owner();
        hold_on(&mut b, owner);
        let tasks = candidate(&mut b, owner, "tasks", "tasks.task");
        let lifted: CatalogueAnswer = b.ask(&pv::LIFT_HOLD, owner, world(), &tasks.name);
        assert_eq!(lifted.row.unwrap().state, PackState::Active);
        assert!(lifted.warnings.is_empty());
    }

    fn verdict(d: &Declaration, passed: bool) -> VerdictArgs {
        VerdictArgs {
            pack: d.name.clone(),
            hash: d.content_hash(),
            passed,
        }
    }

    #[test]
    fn the_give_is_the_installers_whoever_brings_the_pack_into_force() {
        let (mut b, owner) = Bench::new().with_owner();
        let member = b.person("member", PersonKind::Human);
        hold_on(&mut b, owner);
        let core = Holder::machine(b.machine);
        let read = [Name::new("memory.read")];
        let tasks = candidate(&mut b, owner, "tasks", "tasks.task");
        let hash = tasks.content_hash();
        assert_eq!(stored(&b, &tasks).1.gives[&hash].installer, owner);
        let pass = verdict(&tasks, true);
        assert!(!b.reaches(&RECORD_VERDICT, core, world(), &pass).is_empty());
        let recorded = b.call(&RECORD_VERDICT, core, world(), &pass).unwrap();
        assert!(output::<CatalogueAnswer>(&recorded).give_asked.is_empty());
        let grants = stored(&b, &tasks).1.came_with;
        assert_eq!(grants.len(), 1);
        let (id, for_hash) = grants.into_iter().next().unwrap();
        assert_eq!(for_hash, hash);
        let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, id);
        assert!(
            recorded
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key == key))
        );

        let mail = candidate(&mut b, owner, "mail", "mail.message");
        let fail = verdict(&mail, false);
        assert!(b.reaches(&RECORD_VERDICT, core, world(), &fail).is_empty());
        b.call(&RECORD_VERDICT, core, world(), &fail).unwrap();
        let rejected = stored(&b, &mail).1;
        assert_eq!(rejected.state, PackState::RefusedCandidate);
        assert!(rejected.gives.is_empty());

        let mut lists = candidate(&mut b, owner, "lists", "lists.list");
        lists.version = Version::new(1, 0, 1);
        b.call_raw(&pv::REPLACE, member, world(), lists.encode())
            .unwrap();
        let gives = stored(&b, &lists).1.gives;
        assert_eq!(gives.len(), 1);
        assert_eq!(gives[&lists.content_hash()].installer, member);

        let asked = |b: &mut Bench, by, pack| {
            let pass = verdict(pack, true);
            assert!(b.reaches(&RECORD_VERDICT, by, world(), &pass).is_empty());
            let answer: CatalogueAnswer = b.ask(&RECORD_VERDICT, by, world(), &pass);
            assert_eq!(answer.give_asked, read);
            assert_eq!(answer.row.unwrap().state, PackState::Active);
        };
        asked(&mut b, owner, &lists);
        let feeds = candidate(&mut b, owner, "feeds", "feeds.feed");
        b.owner(member);
        asked(&mut b, core, &feeds);
    }

    #[test]
    fn an_accepted_upgrade_arms_its_new_job_in_the_same_commit() {
        let (mut b, owner) = Bench::new().with_owner();
        let v1 = notes(Version::new(1, 0, 0));
        b.call_raw(&pv::INSTALL, owner, world(), v1.encode())
            .unwrap();
        let mut v2 = notes(Version::new(2, 0, 0));
        v2.body = BodyForm::Compiled;
        let job = core_decls::schedule::JobDecl::new(
            Name::new("notes.tidy"),
            core_decls::schedule::When::Every { period_ms: 60_000 },
        );
        let due = core_schedule::DueKey::new(job.name.clone(), None).row_key();
        v2.jobs.push(job);
        b.call_raw(&pv::UPGRADE, owner, world(), v2.encode())
            .unwrap();
        assert!(b.view().get(&due).is_none());
        b.call(&RECORD_VERDICT, owner, world(), &verdict(&v2, true))
            .unwrap();
        assert!(b.view().get(&due).is_none());
        let accepted = b
            .call_raw(&pv::ACCEPT_UPGRADE, owner, world(), v2.encode())
            .unwrap();
        assert_eq!(stored(&b, &v2).1.pin_in_force(), Some(v2.pin()));
        assert!(
            accepted
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key == due))
        );
    }

    #[test]
    fn an_install_that_clashes_with_the_tables_in_force_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let mut bad = notes(Version::new(1, 0, 0));
        bad.name = Name::new("memory");
        bad.kinds.clear();
        for (bytes, reason) in [
            (bad.encode(), core_pack::words::RESERVED_NAME),
            (vec![1, 2, 3], core_pack::words::DECLARATION_UNREADABLE),
        ] {
            let denial = b.call_raw(&pv::INSTALL, ana, world(), bytes).unwrap_err();
            assert_eq!(denial.word, reason);
        }
    }

    #[test]
    fn every_verb_in_force_is_listed_with_its_owner() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let verbs: Vec<VerbListed> = b.ask(&LIST_VERBS, ana, world(), &Nothing);
        assert_eq!(verbs.len(), b.tables.verbs.len());
        let install = verbs
            .iter()
            .find(|v| v.name == pv::INSTALL)
            .expect("the install verb is listed");
        assert_eq!(install.owner, core_pack::CORE);
        assert!(install.writes);
    }

    #[test]
    fn batch_accept_body_requires_direct_granted_caller_and_valid_args() {
        let (mut b, owner) = Bench::new().with_owner();
        let member = b.person("member", PersonKind::Human);
        let empty = AcceptNonWideningUpgradesArgs {
            upgrades: Vec::new(),
        };
        assert_eq!(
            b.call(&pv::ACCEPT_NON_WIDENING_UPGRADES, member, world(), &empty)
                .unwrap_err()
                .word,
            core_pack::words::UPGRADE_WAITS
        );
        assert_eq!(
            b.call_raw(
                &pv::ACCEPT_NON_WIDENING_UPGRADES,
                owner,
                world(),
                vec![9, 8, 7]
            )
            .unwrap_err()
            .word,
            super::super::words::INPUT_UNREADABLE
        );
        let ans: AcceptNonWideningUpgradesAnswer =
            b.ask(&pv::ACCEPT_NON_WIDENING_UPGRADES, owner, world(), &empty);
        assert!(ans.landed.is_empty() && ans.skipped.is_empty());
    }

    fn rebuild(view: &dyn View) -> Result<core_pack::Tables, Refusal> {
        let (rows, unreadable) = core_pack::read_catalogue(view);
        assert!(unreadable.is_empty());
        let declarations: Vec<_> = rows
            .iter()
            .filter_map(|row| {
                let pin = row.pin_in_force()?;
                Some(row.declaration(&pin.hash).unwrap())
            })
            .collect();
        put_together(&core_declaration(), &declarations)
    }

    fn installed(packs: &[Declaration]) -> (Bench, Holder) {
        let (mut b, owner) = Bench::new().with_owner();
        for pack in packs {
            b.call_raw(&pv::INSTALL, owner, world(), pack.encode())
                .unwrap();
            b.tables = rebuild(&b.view()).unwrap();
        }
        (b, owner)
    }

    fn accept(
        b: &mut Bench,
        owner: Holder,
        compiled: &[Declaration],
        bodies: &[Pin],
        tables: impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal>,
    ) -> (AcceptNonWideningUpgradesAnswer, Vec<crate::types::ActDraft>) {
        let upgrades = compiled.iter().map(Declaration::pin).collect();
        let args = AcceptNonWideningUpgradesArgs { upgrades };
        let verb = registered(&pv::ACCEPT_NON_WIDENING_UPGRADES);
        let (frame, cx) = b.framed(&verb, owner, world(), postcard::to_allocvec(&args).unwrap());
        let facts = CoreFacts {
            grant_basis: b.grant_basis(&owner),
            ..b.facts()
        };
        let result = accept_non_widening_upgrades_with(
            &cx,
            &b.view(),
            &frame,
            &facts,
            compiled,
            bodies,
            |_| ProvedCatalogueRecord::Absent,
            tables,
        )
        .unwrap();
        let answer = output(&result);
        b.apply(owner.id, result.batch).unwrap();
        (answer, result.acts)
    }

    #[test]
    fn batch_accept_rebuilds_tables_per_pack_and_rejects_conflicting_pair_in_same_pass() {
        use core_pack_api::{HookAt, HookDecl, OutcomeKind, VerbPattern, VerbSelector};
        let beta = Name::new("beta");
        let v1 = Name::new("beta.v1");
        let v2 = Name::new("beta.v2");
        let before = core_pack::hooks::run_before(&v2);
        let mut a = Declaration::new(Name::new("alpha"), Version::new(1, 1, 0));
        a.body = BodyForm::Compiled;
        a.hooks.push(HookDecl {
            name: Name::new("alpha.guard_beta"),
            at: HookAt::Before(VerbSelector {
                verbs: vec![VerbPattern::Under(beta.clone())],
                keys: vec![],
            }),
            actors: vec![],
            priority: 0,
            outcomes: vec![OutcomeKind::Skip],
        });
        a.grant_asked.powers.extend([v1.clone(), before.clone()]);
        let mut b = Declaration::new(beta.clone(), a.version);
        b.body = BodyForm::Compiled;
        let read = |name| VerbDecl::read(name, beta.clone(), beta.clone());
        b.verbs.push(read(v1));

        let (mut bench, owner) = installed(&[b.clone(), a.clone()]);
        let mut next_a = a.clone();
        next_a.version = Version::new(1, 2, 0);
        next_a.grant_asked.powers.remove(&before);
        let mut next_b = b.clone();
        next_b.version = next_a.version;
        next_b.verbs.push(read(v2));
        assert!(core_pack::can_auto_land(&a, &next_a) && core_pack::can_auto_land(&b, &next_b));
        let bodies = [next_b.pin(), next_a.pin()];
        let (answer, _) = accept(&mut bench, owner, &[next_b, next_a], &bodies, rebuild);
        assert_eq!(answer.landed.len(), 1);
        assert_eq!(answer.landed[0].pin, bodies[0]);
        assert_eq!(answer.skipped.len(), 1);
        let skipped = &answer.skipped[0];
        assert_eq!(skipped.pack, a.name);
        assert_eq!(skipped.reason, UpgradeSkipReason::CheckFailed);
        assert!(skipped.why.contains("beta.v2"));
        assert_eq!(stored(&bench, &a).1.pin_in_force(), Some(a.pin()));
        rebuild(&bench.view()).unwrap();
    }

    fn next(decl: &Declaration) -> Declaration {
        Declaration {
            version: Version::new(1, 2, 0),
            ..decl.clone()
        }
    }

    fn reject<'a>(
        fail: &'a Declaration,
    ) -> impl Fn(&dyn View) -> Result<core_pack::Tables, Refusal> + 'a {
        move |view| {
            let (_, row) = core_pack::read_row(view, &fail.name)?.unwrap();
            if row.pin_in_force() == Some(fail.pin()) {
                return Err(Refusal::new(
                    Name::new("test.broken_tables"),
                    "simulated rebuild_tables failure",
                ));
            }
            rebuild(view)
        }
    }

    #[test]
    fn batch_accept_rolls_back_candidate_when_rebuild_tables_fails() {
        let a = asking("alpha", "alpha.item", BodyForm::None);
        let b = asking("beta", "beta.item", BodyForm::None);
        let (mut bench, owner) = installed(&[a.clone(), b.clone()]);
        let candidates = [next(&a), next(&b)];
        let (answer, _) = accept(&mut bench, owner, &candidates, &[], reject(&candidates[0]));
        assert_eq!(answer.landed.len(), 1);
        assert_eq!(answer.landed[0].pin, candidates[1].pin());
        assert_eq!(answer.skipped.len(), 1);
        let skipped = &answer.skipped[0];
        assert_eq!(skipped.pack, a.name);
        assert_eq!(skipped.reason, UpgradeSkipReason::CheckFailed);
        assert!(skipped.why.contains("simulated rebuild_tables failure"));
        assert_eq!(stored(&bench, &a).1.pin_in_force(), Some(a.pin()));
        assert_eq!(
            stored(&bench, &b).1.pin_in_force(),
            Some(candidates[1].pin())
        );
    }

    #[test]
    fn verified_batch_upgrade_pins_excludes_ineligible_and_once_target_digest_fails_closed() {
        use crate::core_body::opening::{once_target_digest, once_target_digest_with};
        use core_checkin::words::OTHER_EFFECT;
        use proofs_host::openings::plain;
        let packs = [
            asking("beacon", "beacon.item", BodyForm::Compiled),
            asking("compass", "compass.item", BodyForm::Compiled),
            asking("harbor", "harbor.item", BodyForm::Compiled),
            asking("anchor", "anchor.item", BodyForm::Compiled),
        ];
        let (mut b, owner) = installed(&packs);
        let [ok, mut wide, absent, fail] = packs.each_ref().map(next);
        wide.grant_asked.powers.insert(powers::WORK);
        let bodies = [ok.pin(), wide.pin(), fail.pin()];
        let ghost = Pin {
            name: Name::new("ghost"),
            version: ok.version,
            hash: core_pack_api::ContentHash([0xAB; 32]),
        };
        let mixed = [
            ok.pin(),
            wide.pin(),
            absent.pin(),
            fail.pin(),
            packs[0].pin(),
            ghost.clone(),
        ];
        let candidates = [ok, wide, absent, fail];
        let read = b.read_state();
        let plan = |pins: &[Pin]| {
            VerifiedBatchUpgradePins::plan(
                &read.snapshot,
                &b.folded,
                &b.tables,
                b.machine,
                b.copy,
                b.now(),
                world(),
                pins,
                &candidates,
                &bodies,
                |_| ProvedCatalogueRecord::Absent,
                reject(&candidates[3]),
            )
        };
        assert!(plan(&mixed[1..]).is_none());
        let planned = plan(&mixed).unwrap();
        assert_eq!(planned.pins(), &bodies[..1]);

        let frame = |upgrades| plain(&AcceptNonWideningUpgradesArgs { upgrades }).encode();
        let verb = pv::ACCEPT_NON_WIDENING_UPGRADES;
        let mixed = frame(mixed.into());
        let digest = |frame: &[u8]| {
            once_target_digest_with(&read, &read.snapshot, &verb, world(), frame, Some(&planned))
        };
        assert_eq!(
            once_target_digest(&read, &read.snapshot, &verb, world(), &mixed)
                .unwrap_err()
                .word,
            OTHER_EFFECT
        );
        assert_eq!(digest(&mixed).unwrap(), planned.target_digest());
        assert_eq!(digest(&frame(vec![ghost])).unwrap_err().word, OTHER_EFFECT);

        let (answer, _) = accept(&mut b, owner, &candidates, &bodies, reject(&candidates[3]));
        assert_eq!(answer.landed.len(), 1);
        assert_eq!(answer.landed[0].pin, planned.pins()[0]);
        assert_eq!(answer.skipped.len(), 3);
        assert!(
            answer
                .skipped
                .iter()
                .any(|s| matches!(s.reason, UpgradeSkipReason::Widening { .. }))
        );
        assert!(
            answer
                .skipped
                .iter()
                .any(|s| s.reason == UpgradeSkipReason::BodyNotHere)
        );
        assert!(
            answer
                .skipped
                .iter()
                .any(|s| s.reason == UpgradeSkipReason::CheckFailed)
        );
    }

    #[test]
    fn an_unreadable_value_of_the_hold_reads_on_and_code_lands_as_a_candidate() {
        let (mut b, owner) = Bench::new().with_owner();
        let slot = core_setting::value_row_key(
            &HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            &core_setting::SettingPlace::Vault,
        );
        b.apply(
            owner.id,
            Batch::new().put(core_rows::store::Draft::new(
                slot,
                core_setting::KIND_VALUE,
                world(),
                vec![0xff, 0x00, 0xfe],
            )),
        )
        .unwrap();
        candidate(&mut b, owner, "tasks", "tasks.task");
    }

    #[test]
    fn a_nested_install_reads_the_owners_value_of_the_hold() {
        let (mut b, owner) = Bench::new().with_owner();
        hold_on(&mut b, owner);
        b.called_by = Some(Name::new("scouts"));
        let tasks = asking("tasks", "tasks.task", BodyForm::Compiled);
        let basis = core_decls::grant::GrantBasis::None;
        let reply = b
            .call_raw_as(&pv::INSTALL, owner, world(), tasks.encode(), basis)
            .unwrap();
        let answer: CatalogueAnswer = output(&reply);
        assert_eq!(answer.row.unwrap().state, PackState::Candidate);
        assert!(answer.warnings.is_empty());
    }

    #[test]
    fn batch_accept_computes_install_presets_against_final_batch_tables() {
        use core_gate_read::opening::decode_pack_install_payload_full;
        use core_pack_api::{EffectDecl, RolePreset, Undo};
        let effect = Name::new("beta.fx");
        let write = |name: Name, verb: Name, minor, guarded| {
            let mut d = Declaration::new(name.clone(), Version::new(1, minor, 0));
            d.body = BodyForm::Compiled;
            if let Some(guarded) = guarded {
                d.effects.push(EffectDecl {
                    name: effect.clone(),
                    guarded,
                });
            }
            d.verbs.push(VerbDecl::write(
                verb.clone(),
                name.clone(),
                name,
                core_decls::checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                std::slice::from_ref(&effect),
            ));
            d.words.role_presets.push(RolePreset {
                role: core_decls::grant::roles::MEMBER,
                powers: vec![verb],
            });
            d
        };
        let alpha = |minor| write(Name::new("alpha"), Name::new("alpha.write"), minor, None);
        let beta = |minor, guarded| {
            write(
                Name::new("beta"),
                Name::new("beta.write"),
                minor,
                Some(guarded),
            )
        };
        let installed_packs = [beta(0, false), alpha(0)];
        let (mut b, owner) = installed(&installed_packs);
        b.folded.rooted = true;
        let pin = |b: &mut Bench, d: &Declaration| {
            b.folded
                .pins
                .entry(d.name.clone())
                .or_default()
                .insert(d.content_hash().0);
        };
        for d in &installed_packs {
            pin(&mut b, d);
        }
        let guarded = [alpha(1), beta(1, true)];
        let bodies = guarded.each_ref().map(Declaration::pin);
        let (answer, acts) = accept(&mut b, owner, &guarded, &bodies, rebuild);
        assert_eq!(answer.landed.len(), 2);
        assert_eq!(acts.len(), 2);
        for act in acts {
            let installed = decode_pack_install_payload_full(&act.payload).unwrap();
            assert!(installed.role_presets.is_empty());
        }
        b.tables = rebuild(&b.view()).unwrap();
        pin(&mut b, &guarded[1]);
        let released = beta(2, false);
        let bodies = [released.pin()];
        let before = b.tables.clone();
        let (_, acts) = accept(&mut b, owner, &[released], &bodies, |_| Ok(before.clone()));
        assert_eq!(acts.len(), 1);
        let installed = decode_pack_install_payload_full(&acts[0].payload).unwrap();
        let powers = &installed.role_presets[&core_decls::grant::roles::MEMBER];
        assert!(powers.contains(&Name::new("beta.write")));
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Nothing>(F_NOTHING);
    // A declaration's canonical bytes (`Declaration::decode`), taken as they come: the door's `linked` gives them.
    w.bytes(Name::new("pack.declaration"));
    w.form::<CatalogueAnswer>(Name::new("pack.catalogue_row"));
    w.form::<AcceptNonWideningUpgradesArgs>(Name::new("pack.accept_non_widening_upgrades_args"));
    w.form::<AcceptNonWideningUpgradesAnswer>(Name::new(
        "pack.accept_non_widening_upgrades_answer",
    ));
    w.form::<Name>(Name::new("pack.name"));
    w.form::<CatalogueListing>(F_CATALOGUE);
    w.form::<Vec<VerbListed>>(F_VERBS);
    w.form::<VerdictArgs>(Name::new("pack.verdict_args"));
    w.form::<PackGrantArgs>(Name::new("pack.grant_args"));
}
