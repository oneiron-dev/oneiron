//! Notion 18: **Pack (the contract)** (DESIGN.md 3.9, 3.17 and part 4; step 2, 4.2, 4.5, 5.1 row 18
//! and 5.2; step 3, 1.16).
//!
//! The one decision it hides: what a pack must declare for the core to carry it without knowing
//! it: the declaration and its versions. How a body is found and fenced on a machine is the host's
//! part; that a pack is installed in a vault is a record the vault keeps (the catalogue).
//!
//! Under step 2 Pack sits below the Gate. Each notion defines the declaration of its own handle
//! (Store: `KindDecl`; Setting: `KeyDecl`; Schedule: `JobDecl`; Secret: the request table of D10).
//! Pack defines the form of a verb's declaration, the bundle of all of them ([`Declaration`]), the
//! putting together of a build ([`put_together`], giving ONE value, [`Tables`], with a part for each
//! notion), and the catalogue of installed bundles ([`CatalogueRow`], [`PACK_LIFE`]). The Gate reads
//! the catalogue when the vault opens and hands each notion its part; nobody below the Gate reads it.
//!
//! What is here:
//! - [`declaration`]: the declaration, its canonical encoding ([`Declaration::encode`]) and its
//!   content hash, pinned by name, version and hash ([`Pin`]);
//! - [`validate`]: the checks of one declaration alone;
//! - [`build`]: one closed `Register` per sort; a name declared twice is refused, naming both packs;
//! - [`catalogue`]: step 3's table 1.16 and its moves as functions that give a `Batch`; the
//!   comparison an upgrade asks by ([`widening`]); the rule for two installs that did not see each
//!   other ([`meet`]); whether a pack is active on THIS machine ([`here`]);
//! - [`body`]: the context a body is called with, the trait a compiled body implements, the narrow
//!   trait the Gate implements for it, the frame the core reads an input by, and hook outcomes.
//!
//! FIXED SURFACE: none yet; this crate's builder proposes [`Declaration`], [`VerbDecl`],
//! [`Tables`], [`put_together`], [`CatalogueRow`], [`PACK_LIFE`], [`here`], [`CompiledBody`],
//! [`CoreCalls`], [`ActContext`]. The lead fixes at the merge what the Gate builds against.

pub mod build;
pub mod catalogue;
pub mod changes;
pub mod files;
pub mod hooks;
pub mod manifest;
pub mod members;
pub mod merge;
pub mod organ;
pub mod removal;
pub mod room_binding;
pub mod outside;
pub mod validate;

#[cfg(test)]
mod filler_tests;
#[cfg(test)]
mod work_tests;
#[cfg(test)]
mod key_join_tests;
#[cfg(test)]
mod sealed_format_tests;
#[cfg(test)]
mod hook_on_another_pack_tests;
#[cfg(test)]
mod agent_widening_tests;
#[cfg(test)]
mod absent_power_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod keeper_tests;

// The pack's declaration and the body's contract live in `core-pack-api` (the only crate of the core a pack names).
pub use core_pack_api::{body, declaration};
pub use body::{
    ActContext, ActInput, Amount, Answer, Audience, CompiledBody, CoreCalls, HookEnd, HookOutcome, HookPoint, InputRead,
    LineRead, MoneyRead, SettingsInForce, check_outcomes, read_input,
};
pub use build::{HookEntry, RoleCheck, SuppliedRules, Tables, VerbEntry, check_install, hooks_that_waited_ask_the_power, check_operation, check_role_rows, open_tables, open_tables_with, put_together, put_together_with};
pub use catalogue::{
    ACT_BATCH_ONCE_CLOSE,
    ACT_INSTALL, AutoLanded, BodyHere, CarriedGive, CatalogueMerge, CatalogueRow, Here,
    InstallAct, KIND_AUTO_LANDED, KIND_CATALOGUE,
    KIND_VERSION_HASH, PACK_LIFE, PackMove, PackState, PinChoice, PinsMeet, TABLE_AUTO_LANDED, TABLE_CATALOGUE,
    TABLE_VERSION_HASH, UpgradeAsks, UpgradeCandidate, Verdict, WORK_REBUILD_VERB_TABLE,
    WORK_TEST_RUN, Widening, accept_declared, accept_declared_judged, accept_non_widening,
    accept_non_widening_judged, accept_upgrade, accept_upgrade_given, agent_tapped_in,
    apply_proved_to_auto_landed, auto_land_upgrade, auto_landed_key, can_auto_land, carry_give,
    check_proof, drop_upgrade, drop_upgrade_given, drop_upgrade_judged, first_commit, forget,
    grant_came_with, grant_counts, here, install, install_given, is_non_widening_over_proved,
    kept_kinds, kind_readers_widened, lift_hold, live_held, live_held_for, meet,
    merge_catalogue_rows, owner_only_texts_changed, pick, pins_owed_a_test_run,
    project_auto_landed_commit, project_auto_landed_to_proved, proved_by_installs,
    read_auto_landed, read_body, read_catalogue, read_row, record_verdict, remove, remove_given,
    replace, replace_given, replace_judged, row_key, row_written, rows_remain,
    signed_give_came_with, surface_widened, switch_off, switch_on, upgrade, upgrade_asks,
    upgrade_given, upgrade_judged, widening,
};
pub use declaration::{
    Access, ActorClass, BodyForm, Callers, ContentHash, DECLARATION_FORMAT, Declaration, EffectDecl,
    FencePolicyDecl, FileDecl, GrantAsked, HookAt, HookDecl, HostMoment, KeyValue, MoneyOut,
    NameTable, NameTables, NameUsed, OutcomeKind, PayerLine, Phase, Pin, PlaceFrom, PortCall,
    PortDecl, PortOperation, Quote, Reach, RiskyAsked, RolePreset, SettlementDecl, ShownTo,
    TrustAsked, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words,
};
pub use changes::{ChangeLine, Comparison, compare, pack_list};
pub use files::{PackFile, file_in_force, serve, serve_pinned};
pub use manifest::Manifest;
pub use members::{
    ShippedMember, ShippedMemberFile, member_digest, shipped_members, shipped_members_under,
};
pub use organ::{OrganBuild, OrganRecipe, OrganRunner, OrganStart, build_to_start};
pub use outside::IntentOutcome;
pub use removal::{Removal, removal, route_open};
pub use room_binding::{RoomBindingEntry, RoomSeatVerb};
pub use validate::{check_format, is_reserved, own_prefixes, validate};

use core_base::register::{Invariant, Name};
use core_rows::store::{KindDecl, OverLive, Shape};

/// The notion's own name: the prefix of its tables, kinds, verbs and words.
pub const NOTION: Name = Name::new("pack");

/// The name of the core's own declaration (step 2, 4.5: "the catalogue row of the core's own
/// declaration"). Its names sit under the notions' names, not under `core`.
pub const CORE: Name = Name::new("core");

/// The names of the nineteen notions: the prefixes the core's own declaration declares under, and
/// that no pack may take. One list, kept where a notion below Pack can ask it too.
pub use core_rows::store::CORE_PREFIXES;

/// The words a refusal of Pack can end in.
pub mod words {
    pub use core_pack_api::words::{DECLARATION_UNREADABLE, HOOK_OUTCOME_NOT_ALLOWED, INPUT_FRAME, NO_SETTLE_ENTRY};
    use core_base::register::Name;
    /// A pack declares a name that does not sit under its own name.
    pub const NOT_UNDER_OWN_NAME: Name = Name::new("pack.not_under_own_name");
    /// A name is declared twice: inside one declaration, or by two packs of one build.
    pub const DECLARED_TWICE: Name = Name::new("pack.declared_twice");
    /// A verb that can make money leave does not say how the amount is quoted and which line pays.
    pub const MONEY_WITHOUT_QUOTE: Name = Name::new("pack.money_without_quote");
    /// A write names no effect it can reach, so it would meet no guarded act (DESIGN.md 4.4, A34).
    pub const WRITE_WITHOUT_EFFECT: Name = Name::new("pack.write_without_effect");
    /// A pack takes the core's own name or a notion's.
    pub const RESERVED_NAME: Name = Name::new("pack.reserved_name");
    /// A declaration names something nobody in the build declares.
    pub const UNKNOWN_REFERENCE: Name = Name::new("pack.unknown_reference");
    /// A pack with no body declares verbs, jobs or hooks.
    pub const NOTHING_RUNS_IT: Name = Name::new("pack.nothing_runs_it");
    /// A file's path is not a plain relative path.
    pub const FILE_PATH: Name = Name::new("pack.file_path");
    pub const NOT_INSTALLED: Name = Name::new("pack.not_installed");
    /// A route through a pack that is removed, off, or has another pin in force than the call was built from.
    pub const ROUTE_HALTED: Name = Name::new("pack.route_halted");
    /// An install of a pack that is installed already; a newer version is an upgrade.
    pub const ALREADY_INSTALLED: Name = Name::new("pack.already_installed");
    pub const VERSION_NOT_NEWER: Name = Name::new("pack.version_not_newer");
    /// A verdict judged another hash than the candidate's (PK-2).
    pub const VERDICT_FOR_OTHER_HASH: Name = Name::new("pack.verdict_for_other_hash");
    /// An upgrade cannot move the pin yet: its test has not passed, or its ask is not answered (PK-6).
    pub const UPGRADE_WAITS: Name = Name::new("pack.upgrade_waits");
    /// A removed pack's declaration stays while rows of its kinds remain (PK-1).
    pub const ROWS_REMAIN: Name = Name::new("pack.rows_remain");
    pub const ROW_UNREADABLE: Name = Name::new("pack.row_unreadable");
    /// A catalogue row is not proved by the install act it is checked against (PK-7).
    pub const NOT_PROVED: Name = Name::new("pack.not_proved");

    /// The entry that hears the outcome of a verb's effects outside is not a verb of the same pack that only the core
    /// calls, or the entry of an effect that left the Store is also a verb (card T12).
    pub const OUTCOME_ENTRY: Name = Name::new("pack.outcome_entry");
    /// A verb calls, or says it fills, a port operation the port does not declare (card T12, need G1).
    pub const NO_SUCH_OPERATION: Name = Name::new("pack.no_such_operation");
    /// A verb that fills a port operation is not an entry only the core calls, fills a port its pack does not list,
    /// also hears an outcome, or a line of the declaration names a filler (need G1).
    pub const FILLER_ENTRY: Name = Name::new("pack.filler_entry");
    /// A read that is recorded names no plain table of its own pack, or the verb is a write.
    pub const LOGGED_READ: Name = Name::new("pack.logged_read");
    /// A declared kind of work has no entry, or its entry is not an entry only the core calls of the class of such
    /// an entry, or is also a job, a filler or the entry that hears an outcome (need G4).
    pub const WORK_ENTRY: Name = Name::new("pack.work_entry");
    /// The job that hears is declared twice, its pack hears no kind, or the verb of its name is not an entry only
    /// the core calls; or a verb of the class for such entries may be called by others (need G2).
    pub const HEARING_ENTRY: Name = Name::new("pack.hearing_entry");
    /// A kind declares a reader rule that does not fit its shape (`KindDecl::reader_rule_fits`): only a plain
    /// table declares one, and the rule "the subject and the Owner" fits no kind yet.
    pub const READER_RULE_UNFIT: Name = Name::new("pack.reader_rule_unfit");
    /// Need G48: a kind declares a document layout that does not fit its shape (`KindDecl::document_layout_fits`):
    /// only an entity whose document is text declares one.
    pub const DOCUMENT_LAYOUT_UNFIT: Name = Name::new("pack.document_layout_unfit");
    /// A kind declares `WrittenApart::BothStand` without fitting (`KindDecl::written_apart_fits`):
    /// only a travelling Table, Entity or Claim declares it.
    pub const WRITTEN_APART_UNFIT: Name = Name::new("pack.written_apart_unfit");
    /// A Setting key that takes a value at a row (`KeyDecl::rows_of`) is not declared `sync: install`, or is the
    /// core's own: a value at a row is kept on the machine it was set on and is never signed (need G80).
    pub const KEY_AT_ROW_UNFIT: Name = Name::new("pack.key_at_row_unfit");
    /// Two request shapes of one pack can match one request and give it two classes.
    pub const REQUEST_AMBIGUOUS: Name = Name::new("pack.request_ambiguous");
    /// A pack's declaration in force lists no file at that path.
    pub const FILE_NOT_DECLARED: Name = Name::new("pack.file_not_declared");
    /// The bytes of a declared file are not on this machine.
    pub const FILE_BYTES_MISSING: Name = Name::new("pack.file_bytes_missing");
    /// The bytes found under a file's hash are not the ones its pin declares.
    pub const FILE_BYTES_NOT_PINNED: Name = Name::new("pack.file_bytes_not_pinned");
    /// The vault keeps a branch of the text in force and this act is not shown it: the shipped file is not answered in its place.
    pub const TEXT_NOT_SHOWN: Name = Name::new("pack.text_not_shown");
    /// A shipped text, or what the vault keeps of its branches, does not read.
    pub const TEXT_UNREADABLE: Name = Name::new("pack.text_unreadable");
    /// The line named holds the words a pack shipped, which nobody writes: a change is made on a fork of them.
    pub const TEXT_BASE_PINNED: Name = Name::new("pack.text_base_pinned");
    /// The text is kept for the Owners, and the act that would change which of its words are in force is no Owner's own.
    pub const TEXT_OWNER_ONLY: Name = Name::new("pack.text_owner_only");
    /// An organ's recipe does not hold together.
    pub const ORGAN_RECIPE: Name = Name::new("pack.organ_recipe");
    /// An organ was not started: no runner here, no build for this platform, or not the pinned recipe.
    pub const ORGAN_NOT_STARTED: Name = Name::new("pack.organ_not_started");
    /// A message between the host and an organ does not read as frames.
    pub const ORGAN_FRAME: Name = Name::new("pack.organ_frame");

    /// A hook that may stop an act (it declares `Skip` or `Ask`) binds to a verb of another pack or of the core
    /// whose power its pack does not ask for in `grant_asked.powers`: it would be passed over on every such act.
    pub const BLOCKING_HOOK_ASKS_NO_POWER: Name = Name::new("pack.blocking_hook_asks_no_power");
    /// The pack tap: the agent a body would admit is not one the declaration in force brings with that digest, or
    /// the call does not come from the body of the pack that brings it.
    pub const AGENT_NOT_TAPPED: Name = Name::new("pack.agent_not_tapped");
    /// The pack tap: the agent was admitted already; one act that named it admits it once.
    pub const AGENT_ADMITTED_ALREADY: Name = Name::new("pack.agent_admitted_already");
    /// Need G22: a job's declared call, switch or source is not one the pack may name: a verb only the core calls, a
    /// file, key or agent the pack does not declare itself, a risky key, or a key of a type a call cannot take.
    pub const JOB_CALL: Name = Name::new("pack.job_call");
    /// Need G50: a second pack fills a keeper port another pack fills.
    pub const KEEPER_PORT_FILLED_TWICE: Name = Name::new("pack.keeper_port_filled_twice");
    /// Need G50: a pack's declaration sets a keeper port on a kind: only the core's own declaration does.
    pub const KEEPER_PORT_CORE_ONLY: Name = Name::new("pack.keeper_port_core_only");

    /// Need G34: a carry the declaration names is not admitted (its why says which rule: the entry, its life, a
    /// target missing, direct-only, another bridge's entry, or a write under `reads_only`).
    pub const CARRY_NOT_ADMITTED: Name = Name::new("pack.carry_not_admitted");
    /// A declared room binding or bound verb does not fit its shape (not a plain table, not a write/read verb, or
    /// mismatched event shape).
    pub const ROOM_BINDING: Name = Name::new("pack.room_binding");
    /// A split or merge names invalid parents or does not pin the declarations being audited.
    pub const LINEAGE_UNFIT: Name = Name::new("pack.lineage_unfit");
    /// The proposed declaration exceeds its parents' capabilities and needs Owner approval.
    pub const MERGE_WIDENED: Name = Name::new("pack.merge_widened");

    /// The runtime's own words. The contract's are `core_pack_api::words::ALL`; [`crate::words`] gives both.
    pub const ALL: &[Name] = &[
        AGENT_NOT_TAPPED, AGENT_ADMITTED_ALREADY, NOT_UNDER_OWN_NAME, DECLARED_TWICE, MONEY_WITHOUT_QUOTE, WRITE_WITHOUT_EFFECT, RESERVED_NAME, UNKNOWN_REFERENCE,
        NOTHING_RUNS_IT, FILE_PATH, NOT_INSTALLED, ALREADY_INSTALLED, VERSION_NOT_NEWER, VERDICT_FOR_OTHER_HASH,
        UPGRADE_WAITS, ROWS_REMAIN, ROW_UNREADABLE, NOT_PROVED, OUTCOME_ENTRY, NO_SUCH_OPERATION, ORGAN_RECIPE,
        ORGAN_NOT_STARTED, ORGAN_FRAME, FILE_NOT_DECLARED, FILE_BYTES_MISSING, FILE_BYTES_NOT_PINNED,
        TEXT_NOT_SHOWN, TEXT_UNREADABLE, TEXT_BASE_PINNED, TEXT_OWNER_ONLY,
        REQUEST_AMBIGUOUS, ROUTE_HALTED, FILLER_ENTRY, HEARING_ENTRY, WORK_ENTRY, LOGGED_READ, READER_RULE_UNFIT, KEY_AT_ROW_UNFIT,
        BLOCKING_HOOK_ASKS_NO_POWER, JOB_CALL, DOCUMENT_LAYOUT_UNFIT, WRITTEN_APART_UNFIT,
        KEEPER_PORT_FILLED_TWICE, KEEPER_PORT_CORE_ONLY, CARRY_NOT_ADMITTED, ROOM_BINDING,
        LINEAGE_UNFIT, MERGE_WIDENED,
    ];
}

/// Every word a refusal of Pack can end in: the contract's own list, then the runtime's.
pub fn words() -> Vec<Name> {
    core_pack_api::words::ALL.iter().chain(words::ALL).cloned().collect()
}

/// The invariants of step 3, 1.16.
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "PK-1", says: "A pack's rows outlive the pack: off, removed, or absent on this machine, they are still carried, exported and erased" },
    Invariant { id: "PK-2", says: "A verdict belongs to one content hash. For a pack that carries code, a new hash starts again with no verdict, as a candidate while the Owner's hold of code is on" },
    Invariant { id: "PK-3", says: "Installing asks nothing; the powers a pack wants go through the Check-in" },
    Invariant { id: "PK-4", says: "A pack's verbs and jobs run on a machine only when the pack is installed, on, and the body there matches the pinned hash" },
    Invariant { id: "PK-5", says: "Two names that clash are refused, and the vault still opens" },
    Invariant { id: "PK-6", says: "An upgrade that asks for more powers changes nothing until the ask is answered" },
    Invariant { id: "PK-7", says: "A catalogue row is proved by the owner's install act, which names its hash; never by the machine that sent it" },
];

/// Pack's kinds of row: the catalogue. Its rows travel: every machine holds the declarations
/// installed in the vault (DESIGN.md 4.1). A restore over a live vault keeps the live catalogue,
/// so a restored image never puts back a version or a pack the vault has moved past.
pub fn kinds() -> Vec<KindDecl> {
    vec![
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_CATALOGUE, TABLE_CATALOGUE, Shape::Table) },
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_VERSION_HASH, TABLE_VERSION_HASH, Shape::Table) },
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_AUTO_LANDED, TABLE_AUTO_LANDED, Shape::Table) },
    ]
}

/// The effect every verb of the catalogue reaches.
pub const EFFECT_CATALOGUE: Name = Name::new("pack.catalogue");

/// The verbs of the catalogue: the core's own, called through the Gate like any verb (DESIGN.md 4.5:
/// "Installing is one core verb"). The steps of the core's own (a test's verdict, an upgrade's
/// acceptance once its ask settles, forgetting a removed declaration) are not verbs.
pub mod verbs {
    use core_base::register::Name;
    pub const INSTALL: Name = Name::new("pack.install");
    pub const REPLACE: Name = Name::new("pack.replace");
    pub const UPGRADE: Name = Name::new("pack.upgrade");
    pub const LIFT_HOLD: Name = Name::new("pack.lift_hold");
    pub const SWITCH_OFF: Name = Name::new("pack.switch_off");
    pub const SWITCH_ON: Name = Name::new("pack.switch_on");
    pub const REMOVE: Name = Name::new("pack.remove");
    /// A holder of [`ACCEPT_UPGRADE_POWER`] (every Owner, and whoever an Owner gave it to) takes a pack's changed
    /// declaration in ONE act (PK-6, need CODEH-N4): the input is the new declaration, as `pack.install` takes one; the
    /// pin moves to it and the Grant that came with the old pin counts under it.
    pub const ACCEPT_UPGRADE: Name = Name::new("pack.accept_upgrade");
    /// The Grant power of [`ACCEPT_UPGRADE`] and [`ACCEPT_NON_WIDENING_UPGRADES`] (the act power `x.power.y` of
    /// `pack.accept_upgrade`). Every Owner holds it through the Owner Grant; an Owner gives it to a person or an agent
    /// with `grant.give`. It is also the power that decides which words of a text a pack keeps for the Owners are in
    /// force (an upgrade that changes such a text waits on it).
    pub const ACCEPT_UPGRADE_POWER: Name = Name::new("pack.power.accept_upgrade");
    /// A holder of [`ACCEPT_UPGRADE_POWER`] takes every named waiting non-widening compiled pack upgrade in ONE act (PK-6):
    /// each pack is named by exact `(pack, pin)` (version + hash), judged strictly by
    /// [`crate::can_auto_land`]; widening or pin-mismatched upgrades stay waiting and are named in
    /// the answer with why.
    pub const ACCEPT_NON_WIDENING_UPGRADES: Name = Name::new("pack.accept_non_widening_upgrades");
}

/// Pack's Setting: whether code an install or an upgrade brings waits as a candidate until its own tests pass. A
/// boolean, the Owner's (risky), off by default: off, code comes into force at once and the install answers with a
/// plain warning; an unreadable value reads on. The Gate reads it at the vault and hands it to [`install_given`] and
/// [`accept_upgrade_given`].
pub fn setting_keys() -> Vec<core_decls::setting::KeyDecl> {
    use core_decls::setting::{CompareRule, KeyDecl, Value};
    vec![
        KeyDecl::new(
            core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
    ]
}

/// Pack's part of the core's own declaration: its kinds, its effect, its verbs, its words, its Setting. The
/// Gate puts the core's declaration together from every notion's part.
pub fn declaration_part() -> Declaration {
    use verbs::*;
    // Check-in's class of reversible work (ARCH-0082 "The act table"), from Check-in's one list (card T15).
    let reversible = core_decls::checkin::classes::REVERSIBLE_WORK;
    let form_decl = Name::new("pack.declaration");
    let form_name = Name::new("pack.name");
    let form_row = Name::new("pack.catalogue_row");
    let form_batch_args = Name::new("pack.accept_non_widening_upgrades_args");
    let form_batch_answer = Name::new("pack.accept_non_widening_upgrades_answer");
    let fx = [EFFECT_CATALOGUE];
    let w = |name: Name, input: &Name, undo: Undo| VerbDecl::write(name, input.clone(), form_row.clone(), reversible.clone(), undo, &fx);
    let mut accept_batch = VerbDecl::write(
        ACCEPT_NON_WIDENING_UPGRADES,
        form_batch_args,
        form_batch_answer,
        reversible.clone(),
        Undo::Unstated,
        &fx,
    );
    accept_batch.power = ACCEPT_UPGRADE;
    let mut d = Declaration::new(CORE, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = kinds();
    d.effects = vec![EffectDecl { name: EFFECT_CATALOGUE, guarded: false }];
    d.verbs = vec![
        w(INSTALL, &form_decl, Undo::ByVerb { verb: REMOVE }),
        w(REPLACE, &form_decl, Undo::Unstated),
        w(UPGRADE, &form_decl, Undo::Unstated),
        w(ACCEPT_UPGRADE, &form_decl, Undo::Unstated),
        accept_batch,
        w(LIFT_HOLD, &form_name, Undo::Unstated),
        w(SWITCH_OFF, &form_name, Undo::ByVerb { verb: SWITCH_ON }),
        w(SWITCH_ON, &form_name, Undo::ByVerb { verb: SWITCH_OFF }),
        w(REMOVE, &form_name, Undo::ByVerb { verb: INSTALL }),
    ];
    d.words.error_words = words();
    d.keys = setting_keys();
    d
}
