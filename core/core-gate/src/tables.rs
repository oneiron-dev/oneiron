//! G2: the core's own declaration and the tables of declarations (DESIGN.md 3.17 and 4.5; step 2,
//! 4.2 "How each cycle is broken", last row; 4.4 `open`; 4.5 "Before any vault: the build"; step 3,
//! 1.16 PK-5).
//!
//! The core is declared like a pack: ONE `core_pack_api::Declaration` named `core`, put together from
//! every notion's part. Each notion defines the declaration of its own handle (Store: `KindDecl`;
//! Setting: `KeyDecl`; Schedule: `JobDecl`); where a notion gives its list in another form, the
//! adapter is here and `NOTES-G2.md` lists it. The Gate reads the catalogue when the vault opens
//! and hands each notion the table of its own declarations; nobody below the Gate reads it.
//!
//! For the builders of `open`, `call`, `tick` and `receive`:
//! - [`core_decl`]: the core's own declaration of this build, complete and checked, with the
//!   verbs of `crate::core_body::all()` (G6-open's join);
//! - [`gate_words`], [`gate_word_lists`]: the words of every module of the Gate;
//! - [`core_declaration`]: the core's own declaration (the brief's form, it cannot fail);
//!   [`check_core`]: the same, refused when a name is declared twice inside the core, naming both
//!   owners, or when a compiled purpose is declared twice (Fingerprint's check), or an act kind;
//! - [`notion_parts`], [`join_parts`]: the parts the core's declaration is put together from;
//! - [`act_kinds`]: the kinds of signed act, each with the notion whose rule folds it;
//! - [`core_purposes`], [`check_core_purposes`];
//! - [`build_tables`] and [`open_tables_from`] (with what was left out, PK-5);
//! - the hand-down: [`kinds_for_store`] (`WriteHandle::set_kinds`), [`keys_for_setting`],
//!   [`jobs_for_schedule`], [`requests_for_broker`].

mod model_subjects;
pub mod owner_open;

use crate::verbs::VerbTable;
use core_base::fingerprint::Purpose;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Pin, PortDecl, VerbDecl, Version};
use core_pack::{CORE, PackState, Tables};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_decls::schedule::JobDecl;
use core_decls::secret::RequestTable;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_setting::KeyTable;
use core_rows::store::{KindDecl, OverLive, RowKey, Shape, View};
use std::collections::{BTreeMap, BTreeSet};

/// The version of the core's own declaration (the version Pack's own part carries).
pub const CORE_VERSION: Version = Version::new(0, 0, 1);

/// The owner a refusal names for the core's own verbs (`crate::core_body`), apart from the notions.
pub const CORE_BODY: Name = Name::new("gate.core_body");

/// The effect of a notion's own writes on its own rows. No notion below the Gate declares an effect
/// of its own except Pack (`pack.catalogue`) and Check-in (the nine guarded ones), and
/// `core_pack::validate` refuses a write that names no effect: the core's own writes need these.
// TRIAL[gate-g2-1]: the design names no ordinary effect of a core notion; one unguarded effect per notion that keeps rows is declared here, for the verbs of `core_body` to name.
pub mod effects {
    use core_base::register::Name;
    pub const SCOPE: Name = Name::new("scope.rows");
    pub const SECRET: Name = Name::new("secret.rows");
    pub const VAULT: Name = Name::new("vault.rows");
    pub const MEMORY: Name = Name::new("memory.rows");
    pub const PEOPLE: Name = Name::new("people.rows");
    pub const SETTING: Name = Name::new("setting.rows");
    pub const GRANT: Name = Name::new("grant.rows");
    pub const MACHINE: Name = Name::new("machine.rows");
    pub const PROJECT: Name = Name::new("project.rows");
    pub const LINE: Name = Name::new("line.rows");
    pub const SCHEDULE: Name = Name::new("schedule.rows");
    pub const REPLICA: Name = Name::new("replica.rows");
    pub const RUN: Name = Name::new("run.rows");
    pub const CHECKIN: Name = Name::new("checkin.rows");
    pub const GATE: Name = Name::new("gate.rows");
}

/// The ports the core declares and works without (DESIGN.md 4.3 item 14; step 2, R14: the
/// embedder added, the predictor dropped). No notion names its port, so the names are here, each
/// under the notion that reads what the port answers.
// TRIAL[gate-g2-2]: no lower crate names its port and `Ports` (types.rs) has no path; the names and their forms are this module's, but the runner's (need G23), which the contract declares.
pub mod ports {
    use core_base::register::Name;
    /// The model that says sure or unsure (empty: unsure, so it asks).
    pub const SURE_MODEL: Name = Name::new("checkin.sure_model");
    /// The notifier (empty: a host lists the asks).
    pub const NOTIFIER: Name = Name::new("checkin.notifier");
    /// The embedder (empty: no vectors are made).
    pub const EMBEDDER: Name = Name::new("memory.index.embedder");
    /// Further paths between machines (empty: the driver in memory of `core_replica::path`).
    pub const PATH: Name = Name::new("replica.path");
    /// The slot a model is asked through, offered by the pack that routes models (need N4). Only a verb of that
    /// pack, or an entry that fills an operation of the slot when that pack called it, names the model that made an
    /// act's words (`call::made_with`); with no such pack in the build, no receipt names a model.
    pub const MODEL_SLOT: Name = Name::new("model.slot");
    /// The runner of guests (need G23), declared once by the contract (`core_pack_api::runner::port_decl`); the Gate
    /// fills it with the host's local runner (empty: every call of it is refused).
    pub const SANDBOX_RUNNER: Name = core_pack_api::runner::PORT;
}

/// The Setting keys the Gate declares for notions that cannot name `KeyDecl`.
pub mod keys {
    use core_base::register::Name;
    /// How long an idle reader's cursor holds the feed, in milliseconds of the recording clock
    /// (`WriteHandle::prune_feed(now, retention)`; today `feeds.retention.idle_secs`).
    // TRIAL[gate-g2-3]: the Store's notes name the key `feeds.retention`, which is under no notion's name and `validate` refuses; declared as `store.feed_retention_ms`.
    pub const FEED_RETENTION_MS: Name = Name::new("store.feed_retention_ms");
    /// The size of the Store's log above which `tick` compacts it, in bytes (`tick` used 64 MiB,
    /// `tick/upkeep.rs` `COMPACT_ABOVE_BYTES`).
    pub const COMPACTION_THRESHOLD_BYTES: Name = Name::new("store.compaction_threshold_bytes");
    /// Whether this machine's Store compresses each record and each image before it seals them
    /// (`WriteHandle::keep_compressed`). Off, it writes them as it did before there was compression.
    pub const COMPRESSION: Name = Name::new("store.compression");
    /// How long a worker holds a try before another may take it over, in milliseconds of the
    /// recording clock (`tick` and `effect` used 60 s: `tick/due.rs` `LEASE_MS`, `effect/step.rs`
    /// `SEND_LEASE_MS`).
    pub const TRY_LEASE_MS: Name = Name::new("run.try_lease_ms");
    /// The recovery wait after a way back through sign-in: "an owner Setting key: 0, 1 h, 24 h (the
    /// default) or 72 h" (identity `#way-back-recovery-wait`). The name part B's verb reads
    /// (`core_body/people.rs`, verbs-b-4).
    pub const RECOVERY_WAIT_MS: Name = core_people::acts::RECOVERY_WAIT;
    /// Card T23: on, a sign-in alone changes a risky Setting and a Setting's mark on a hosted vault. People's name.
    pub const SIGN_IN_CHANGES_RISKY_SETTINGS: Name = core_people::whom::SIGN_IN_CHANGES_RISKY_SETTINGS;
    /// How long an invitation waits for its answer (verbs-b-5: the caller named it).
    pub const INVITATION_LASTS_MS: Name = Name::new("people.invitation_lasts_ms");
    /// "Keep what was sent" (card T12, card T21): on, an intent keeps its request and the far side's answer after
    /// the outcome's mark has ended, and so does the act's kept answer. Off (the default): both are dropped then.
    pub const KEEP_WHAT_WAS_SENT: Name = Name::new("gate.keep_what_was_sent");
    /// The most bytes a body may stage in ONE call of `CoreCalls::stage_blob` (need G3).
    pub const LARGE_BYTES_ONE_MAX: Name = Name::new("gate.large_bytes_one_max_bytes");
    /// The most bytes the body of ONE act may have staged in all (need G3): they wait in working memory until the act's commit.
    /// The bound is per act: an inner act has a sum of its own, and the outer body's bytes wait while the inner one
    /// runs, so a chain of acts inside acts may hold this many bytes once per act of the chain.
    pub const LARGE_BYTES_ACT_MAX: Name = Name::new("gate.large_bytes_act_max_bytes");
    /// MW-1: how long an awaited send may wait, from the commit that journals it, before it leaves and while it
    /// is in flight: no send starts at or past it, and the port gives a request in flight up at it.
    pub const AWAITED_SEND_WAIT_MS: Name = Name::new("gate.awaited_send_wait_ms");
    /// Vault-level map of per-scope model routes.
    pub const MODEL_ROUTES: Name = Name::new("scope.model_routes");
}

/// The jobs the Gate declares for notions that sit below Schedule and cannot name `JobDecl`
/// (NOTES-G7-TICK, "Every marker and due job": declared by NOBODY). Each is a one-time deadline
/// that its notion's move names (`When::Deadline`).
pub use core_gate_read::jobs;

/// Today's feed retention: seven days (`oneiron-records/src/feeds/mod.rs`, `FEED_RETENTION_SECS`).
pub const FEED_RETENTION_DEFAULT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// One notion's part of the core's own declaration: a declaration named `core`, and the owner a
/// refusal names when two parts declare one name.
#[derive(Clone, Debug)]
pub struct NotionPart {
    pub owner: Name,
    pub part: Declaration,
}

fn empty(owner: &'static str) -> NotionPart {
    let mut part = Declaration::new(CORE, CORE_VERSION);
    part.body = BodyForm::Compiled;
    NotionPart { owner: Name::new(owner), part }
}

fn effect(name: Name) -> EffectDecl {
    EffectDecl { name, guarded: false }
}

/// The purposes as names, for the declaration. A purpose that is not a name is left out here and
/// refused by [`check_core_purposes`] (TRIAL[pack-4]: a declaration names purposes as `Name`s).
fn purpose_names(purposes: &[Purpose]) -> Vec<Name> {
    purposes.iter().filter_map(|p| Name::parse(p.as_str()).ok()).collect()
}

fn pairs_only(pairs: Vec<(&'static str, Purpose)>) -> Vec<Purpose> {
    pairs.into_iter().map(|(_, p)| p).collect()
}

/// Scope cannot name `KindDecl` (it stands above the Store): each of its kinds is a plain table.
// TRIAL[gate-g2-4]: `ScopeKind` and Secret's `KindOfRow` say nothing of a restore over a live vault; built `OverLive::Live`, as Grant's authority rows (VA-8, OP-2) and SE-4 ("stays masked also after a restore") lean.
fn scope_kind(k: core_scope::ScopeKind) -> KindDecl {
    let mut decl = KindDecl::new(k.kind, k.table, Shape::Table);
    if let Some(reason) = k.stays_on_one_machine {
        decl = decl.stays_on_one_machine(reason);
    }
    decl.over_live = OverLive::Live;
    decl
}

/// Secret cannot name `KindDecl` (TRIAL[secret-1]): the custody's kinds stay on one machine (SE-2) and a capsule's
/// registration travels (Secret's `kinds()` says which, by the reason it gives or leaves empty). At a restore over a
/// live vault the LIVE vault's rows stand for every kind of Secret's: for the inventory too, since an image's rows
/// would bring back the registration of a capsule that ended since and drop the one of a capsule sealed since.
fn secret_kind(k: core_secret::KindOfRow) -> KindDecl {
    let mut decl = KindDecl::new(k.name, k.table, Shape::Table);
    if !k.stays_on_one_machine.is_empty() {
        decl = decl.stays_on_one_machine(k.stays_on_one_machine);
    }
    decl.over_live = OverLive::Live;
    decl
}

/// The role table is a Setting whose key Grant names and does not declare (`KEY_ROLE_TABLE`,
/// `default_role_table`). Declared as Setting's notes ask: entry by entry the subset is stricter,
/// the presets are the default, and the empty map (no role holds a power) is the strictest.
// TRIAL[gate-g2-5]: Grant gives the key's name and default but no `KeyDecl`; built here from Setting's notes.
fn role_table_key() -> KeyDecl {
    KeyDecl::new(
        core_grant::KEY_ROLE_TABLE,
        core_grant::default_role_table(),
        Value::Map(BTreeMap::new()),
        CompareRule::SubsetPerEntryIsStricter,
    )
}

/// The Store's feed retention (the Store stands below Setting and cannot name `KeyDecl`). A longer
/// retention loses no reader's place, so an unreadable row reads as "keep the feed".
fn feed_retention_key() -> KeyDecl {
    KeyDecl::new(keys::FEED_RETENTION_MS, Value::Int(FEED_RETENTION_DEFAULT_MS), Value::Int(i64::MAX), CompareRule::LargerIsStricter)
        .at(&[PlaceKind::Vault, PlaceKind::Machine])
}

/// The default threshold of compaction: 64 MiB, what `tick` used.
pub const COMPACTION_THRESHOLD_DEFAULT_BYTES: i64 = 64 * 1024 * 1024;
/// The Store compresses unless this machine's row says otherwise.
pub const COMPRESSION_DEFAULT: bool = true;
/// The default lease of a try: 60 s, what `tick` and `effect` used.
pub const TRY_LEASE_DEFAULT_MS: i64 = 60_000;

/// Need TASK-DEL: each entity kind a pack of this build names with its parent field (`Declaration::parent_fields`),
/// kept only where that pack holds the kind in force (`CoreFacts::parent_fields`).
pub(crate) fn parent_fields(gate: &crate::Gate, tables: &core_pack::Tables) -> Vec<(core_base::register::Name, String)> {
    gate.compiled.iter().flat_map(|d| d.parent_fields.iter().filter(move |(kind, _)| tables.kinds.owner_of(kind) == Some(&d.name))).cloned().collect()
}
/// The default recovery wait: 24 h (identity `#way-back-recovery-wait`).
pub const RECOVERY_WAIT_DEFAULT_MS: i64 = 24 * 3_600_000;
/// The longest recovery wait the page offers: 72 h.
pub const RECOVERY_WAIT_LONGEST_MS: i64 = 72 * 3_600_000;
/// The default length of an invitation: 14 days, today's engine (`federation.invitation.ttl_secs`,
/// `crates/oneiron/src/federation/shared_act/membership/invitation.rs:35`).
pub const INVITATION_LASTS_DEFAULT_MS: i64 = 14 * 24 * 3_600_000;

/// When the Store compacts its log. It refuses no work: a compaction loses no row.
fn compaction_threshold_key() -> KeyDecl {
    let default = Value::Int(COMPACTION_THRESHOLD_DEFAULT_BYTES);
    KeyDecl::new(keys::COMPACTION_THRESHOLD_BYTES, default.clone(), default, CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Machine])
}

/// Whether the Store of one machine compresses what it keeps: a choice about that machine's own files, so its only
/// place is the machine. It refuses no work and loses no row: a store reads both forms, whatever the value.
fn compression_key() -> KeyDecl {
    let (on, rule) = (Value::Bool(COMPRESSION_DEFAULT), CompareRule::NotComparable);
    KeyDecl::new(keys::COMPRESSION, on.clone(), on, rule).at(&[PlaceKind::Machine])
}

/// [`keys::COMPRESSION`] in force at `machine`: that machine's row, else the default.
pub(crate) fn compression_in_force(
    view: &dyn View,
    keys: &KeyTable,
    machine: core_base::fingerprint::Id,
) -> bool {
    let at = core_setting::ReadAt {
        machine: Some(machine),
        ..core_setting::ReadAt::vault()
    };
    match core_setting::value_in_force(view, keys, &keys::COMPRESSION, &at) {
        Ok(in_force) => in_force.value != Value::Bool(false),
        Err(_) => COMPRESSION_DEFAULT,
    }
}

/// A try's lease. It refuses no work: a lease that runs out lets another worker take the try over.
fn try_lease_key() -> KeyDecl {
    let default = Value::Int(TRY_LEASE_DEFAULT_MS);
    KeyDecl::new(keys::TRY_LEASE_MS, default.clone(), default, CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Machine])
}

/// The recovery wait: the longer wait is the stricter; an unreadable row reads as the longest the
/// page offers. Its carrier is the accepted page and the loss it stands before (the owner locked
/// out by whoever took his sign-in).
// TRIAL[gate-j3-9]: the recovery wait holds owner-grade changes back, and Setting's `WorkBound` knows a cap, a count and an expiry, not a wait: no `refuses_work` is declared; the carrier is identity `#way-back-recovery-wait` and the loss of the owner locked out.
fn recovery_wait_key() -> KeyDecl {
    // Risky (card T24): the wait stands before the Owner being locked out, so only the Owner, or a Grant of the
    // Owner's that names the key, changes it.
    KeyDecl::new(keys::RECOVERY_WAIT_MS, Value::Int(RECOVERY_WAIT_DEFAULT_MS), Value::Int(RECOVERY_WAIT_LONGEST_MS), CompareRule::LargerIsStricter).risky()
}

/// Card T23, the owner's addition: RISKY, and off. Off, a change of a risky Setting or of a mark on a hosted vault
/// asks for the Owner's key (a passkey is one); on, the sign-in alone changes it. Switching it on is itself a risky
/// change, so it takes the key once. On a vault the Owner's own key roots, it changes nothing.
fn sign_in_changes_risky_settings_key() -> KeyDecl {
    KeyDecl::new(keys::SIGN_IN_CHANGES_RISKY_SETTINGS, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).at(&[PlaceKind::Vault]).risky()
}

/// An invitation's length: the shorter is the stricter. Past it the invitation lets nobody in, so
/// the default refuses work and names its carrier: a one-time way in, held by whoever has its link.
fn invitation_lasts_key() -> KeyDecl {
    use core_decls::setting::{Carrier, WorkBound};
    let carrier = Carrier::ProofOrFact {
        what: "an invitation is a one-time way into the vault, held by whoever has its link; its end bounds how long a lost link opens it".into(),
    };
    KeyDecl::new(keys::INVITATION_LASTS_MS, Value::Int(INVITATION_LASTS_DEFAULT_MS), Value::Int(0), CompareRule::SmallerIsStricter)
        .refuses_work(WorkBound::Expiry, Some(carrier))
}

/// The default bound on one staging of large bytes: 64 MiB.
// TRIAL[cw2-g3-bounds]: neither the design nor today's engine gives a bound on large bytes in a body's hands (the design's 8 MiB is where a body moves to the file tier, not a limit), and the Store has none; built: 64 MiB for one staging, as the working memory it takes; an act's sum has none unless a Setting sets one.
pub const LARGE_BYTES_ONE_DEFAULT: i64 = 64 * 1024 * 1024;

/// The two bounds on large bytes in a body's hands: the smaller is the stricter. One staging is held in this
/// machine's working memory while it is sealed to the disk, so its bound refuses work by default and names that. What
/// one act stages in all waits on the disk, part by part: its key's default is the absent value, no bound, and a
/// Setting may set one (disk space is the only limit until then).
pub(crate) fn large_bytes_keys() -> [KeyDecl; 2] {
    use core_decls::setting::{AbsentEnd, Carrier, ValueType, WorkBound};
    let carrier = Carrier::ProofOrFact { what: "one staging of large bytes is held in this machine's working memory while it is sealed to the disk; the bound is what one staging may hold there".into() };
    let at = [PlaceKind::Vault, PlaceKind::Machine];
    let one = KeyDecl::new(keys::LARGE_BYTES_ONE_MAX, Value::Int(LARGE_BYTES_ONE_DEFAULT), Value::Int(1), CompareRule::SmallerIsStricter).at(&at).refuses_work(WorkBound::Cap, Some(carrier));
    let act = KeyDecl::new(keys::LARGE_BYTES_ACT_MAX, Value::Absent, Value::Int(1), CompareRule::SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int).at(&at);
    [one, act]
}

/// The rules the core's notions supply for keys they own (Setting's seam 2), handed to the table of keys beside the
/// declarations at every build of the Gate's tables. Today one: Secret's order and check of the encryption policy
/// (`vault.crypto_policy`, the encryption switch's join line C1). A key of a pack cannot name one.
pub(crate) fn supplied_rules() -> Vec<(Name, Name, core_decls::setting::SuppliedRule)> {
    // The switch's piece 11: the policy's line is judged by each act's own signature in the fold (`fold.rs`).
    // Secret's one call for it, in the same build as the fold's check and the policy act's signing (`call/sign.rs`).
    core_secret::policy::supplied_rules_by_verdict()
}

/// Pack's build of the tables with the supplied rules of the core's notions: the Gate's one way to put tables
/// together, since the core's own declaration names a supplied rule.
pub(crate) fn put_together(core: &Declaration, compiled: &[Declaration]) -> Result<Tables, Refusal> {
    core_pack::put_together_with(core, compiled, &supplied_rules())
}

/// A Setting's value in force at the vault; none when the tables declare no such key or its rows do not read.
pub(crate) fn value_at_vault(view: &dyn View, keys: &KeyTable, key: &Name) -> Option<Value> {
    core_setting::value_in_force(view, keys, key, &core_setting::ReadAt::vault()).ok().map(|in_force| in_force.value)
}

/// "Keep what was sent": a normal Setting, off by default. It refuses no work and stands before no loss: off, the
/// Gate keeps of a send only what proves it; on, it keeps the request and the answer until the row the send was
/// bound to is erased.
/// The wait of an awaited send by default: ten minutes, as long as a model on a small machine may take.
pub const AWAITED_SEND_WAIT_DEFAULT_MS: i64 = 600_000;

/// MW-1: the one key of an awaited send, its wait (`keys::AWAITED_SEND_WAIT_MS`), the smaller the stricter.
pub(crate) fn awaited_send_wait_key() -> KeyDecl {
    KeyDecl::new(keys::AWAITED_SEND_WAIT_MS, Value::Int(AWAITED_SEND_WAIT_DEFAULT_MS), Value::Int(1), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault])
}

/// The wait of an awaited send in force at the vault, in ms.
pub(crate) fn awaited_send_wait_ms(view: &dyn View, keys: &KeyTable) -> u64 {
    value_at_vault(view, keys, &keys::AWAITED_SEND_WAIT_MS).and_then(|v| v.as_int()).and_then(|ms| u64::try_from(ms).ok()).unwrap_or(AWAITED_SEND_WAIT_DEFAULT_MS as u64)
}

pub(crate) fn keep_what_was_sent_key() -> KeyDecl {
    KeyDecl::new(keys::KEEP_WHAT_WAS_SENT, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Vault])
}

/// The jobs the Gate declares for a notion below Schedule: one-time deadlines, run late once (SC-3),
/// each "may be taken again" (its move does nothing outside the vault, step 3, 1.14), as the tick's
/// table of core jobs runs them (`tick/due.rs` `CORE_JOBS`, NOTES-J2: "the `JobDecl`s the core's
/// declaration must gain"). Join B: before, the declaration said "not taken again" and only the
/// tick's overlay said otherwise.
fn deadline_job(name: Name) -> JobDecl {
    JobDecl::new(name, core_decls::schedule::When::Deadline).may_be_taken_again()
}

fn register_part() -> NotionPart {
    let mut p = empty("register");
    // A move that is not a row of a notion's table ends in Register's word.
    p.part.words.error_words = vec![core_base::register::WORD_NO_SUCH_MOVE];
    p
}

/// Vault-level map of per-scope model routes: empty map default and strictest, unordered, risky.
fn model_routes_key() -> KeyDecl {
    KeyDecl::new(
        keys::MODEL_ROUTES,
        Value::Map(BTreeMap::new()),
        Value::Map(BTreeMap::new()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

fn scope_part() -> NotionPart {
    let mut p = empty("scope");
    p.part.kinds = core_scope::kinds().into_iter().map(scope_kind).collect();
    p.part.keys = vec![model_routes_key()];
    p.part.keys.extend(owner_open::keys_for("scope"));
    p.part.effects = vec![effect(effects::SCOPE)];
    p.part.words.error_words = core_scope::words();
    p.part.words.purposes = purpose_names(&[core_scope::log::ChangeId::PURPOSE]);
    p
}

fn secret_part() -> NotionPart {
    let mut p = empty("secret");
    p.part.kinds = core_secret::kinds().into_iter().map(secret_kind).collect();
    p.part.keys = core_secret::settings::setting_keys().into_iter().chain([core_secret::renewal::renew_ahead_key(), core_secret::scan::scan_allows_pattern_key()]).collect();
    p.part.effects = vec![effect(effects::SECRET)];
    p.part.words.error_words = core_secret::words();
    p.part.words.purposes = purpose_names(&core_secret::purposes());
    p
}

fn store_part() -> NotionPart {
    let mut p = empty("store");
    p.part.kinds = core_rows::store::kinds();
    // The Store's own keys (its three constraints, each a risky Setting), then the two of its upkeep that the tick
    // reads, then the form its files are written in.
    let upkeep = [feed_retention_key(), compaction_threshold_key(), compression_key()];
    p.part.keys = core_store::setting_keys().into_iter().chain(upkeep).collect();
    p.part.words.error_words = core_rows::store::words();
    p.part.words.purposes = purpose_names(&store_purposes());
    p
}

fn vault_part() -> NotionPart {
    let mut p = empty("vault");
    p.part.kinds = core_vault::kinds();
    p.part.effects = vec![effect(effects::VAULT)];
    p.part.words.error_words = core_vault::words();
    p.part.words.purposes = purpose_names(&core_vault::purposes());
    // The encryption policy registered in a vault (the encryption switch's join line C1): the key is the vault's by
    // its name, `vault.crypto_policy`; its declaration, its order and its check are Secret's ([`supplied_rules`]).
    p.part.keys = vec![core_secret::policy::key()];
    p.part.keys.extend(owner_open::keys_for("vault"));
    p
}

fn memory_part() -> NotionPart {
    let mut p = empty("memory");
    // Memory's two builders: the rows' kinds and the index's kinds are two lists.
    p.part.kinds = core_memory::kinds(); // the index kinds are in it since Memory's second pass
    p.part.keys = owner_open::keys_for("memory");
    p.part.jobs = vec![deadline_job(jobs::ERASE_SWEEP)];
    p.part.effects = vec![effect(effects::MEMORY)];
    // Need G50: the keeper port; the one pack that fills it writes the four kinds of a conversation.
    use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};
    p.part.ports_offered = vec![
        PortDecl::new(ports::EMBEDDER, Name::new("memory.index.text"), Name::new("memory.index.vector")),
        PortDecl::new(PORT_CONVERSATION_KEEPER, TABLE_TURN, TABLE_TURN),
    ];
    p.part.words.error_words = core_memory::words();
    p.part.words.purposes = purpose_names(&memory_purposes());
    p
}

fn people_part() -> NotionPart {
    let mut p = empty("people");
    p.part.kinds = core_people::kinds();
    p.part.keys = vec![
        recovery_wait_key(),
        invitation_lasts_key(),
        sign_in_changes_risky_settings_key(),
    ];
    p.part.keys.extend(owner_open::keys_for("people"));
    // The way back wakes a stopped vault: a person locked out waits for it (NOTES-J2).
    p.part.jobs = vec![deadline_job(jobs::WAY_BACK_LANDING).waking_a_stopped_vault(), deadline_job(jobs::INVITATION_END)];
    p.part.effects = vec![effect(effects::PEOPLE)];
    p.part.words.error_words = core_people::words();
    p.part.words.purposes = purpose_names(&pairs_only(core_people::purposes()));
    p
}

fn setting_part() -> NotionPart {
    let mut p = empty("setting");
    p.part.kinds = core_setting::kinds();
    p.part.effects = vec![effect(effects::SETTING)];
    p.part.words.error_words = core_setting::words();
    p.part.words.purposes = purpose_names(&core_setting::purposes());
    p
}

fn grant_part() -> NotionPart {
    let mut p = empty("grant");
    p.part.kinds = core_grant::kinds();
    p.part.keys = [role_table_key()]
        .into_iter()
        .chain(core_grant::access::setting_keys())
        .chain(owner_open::keys_for("grant"))
        .collect();
    p.part.effects = vec![effect(effects::GRANT)];
    p.part.words.error_words = core_grant::words();
    p.part.words.purposes = purpose_names(&grant_purposes());
    p
}

fn machine_part() -> NotionPart {
    let mut p = empty("machine");
    p.part.kinds = core_machine::kinds();
    p.part.keys = core_machine::settings::setting_keys();
    p.part.keys.extend(owner_open::keys_for("machine"));
    p.part.effects = vec![effect(effects::MACHINE)];
    p.part.words.error_words = core_machine::words();
    p.part.words.purposes = purpose_names(&pairs_only(core_machine::purposes()));
    p
}

fn project_part() -> NotionPart {
    let mut p = empty("project");
    p.part.kinds = core_project::kinds();
    p.part.effects = vec![effect(effects::PROJECT)];
    p.part.words.error_words = core_project::words();
    p.part.words.purposes = purpose_names(&core_project::purposes());
    p
}

fn line_part() -> NotionPart {
    let mut p = empty("line");
    p.part.kinds = core_line::kinds();
    p.part.kinds.extend(core_line::cut_kinds());
    p.part.keys = vec![core_line::cap_key()];
    p.part.effects = vec![effect(effects::LINE)];
    p.part.words.error_words = core_line::words();
    p.part.words.purposes = purpose_names(&line_purposes());
    p
}

fn schedule_part() -> NotionPart {
    let mut p = empty("schedule");
    p.part.kinds = core_schedule::kinds();
    p.part.effects = vec![effect(effects::SCHEDULE)];
    p.part.words.error_words = core_schedule::words();
    p
}

fn replica_part() -> NotionPart {
    let mut p = empty("replica");
    // Replica's second pass joined its two halves' lists: `core_replica::notion::*`.
    p.part.kinds = core_replica::notion::kinds();
    p.part.jobs = core_replica::notion::jobs();
    p.part.effects = vec![effect(effects::REPLICA)];
    p.part.ports_offered = vec![PortDecl::new(ports::PATH, Name::new("replica.unit"), Name::new("replica.unit"))];
    p.part.words.error_words = core_replica::notion::words();
    p.part.words.purposes = purpose_names(&replica_purposes());
    p
}

fn run_part() -> NotionPart {
    let mut p = empty("run");
    p.part.kinds = core_run::kinds();
    p.part.keys = vec![try_lease_key()];
    p.part.effects = vec![effect(effects::RUN)];
    p.part.words.error_words = core_run::words();
    p.part.words.purposes = purpose_names(&run_purposes());
    p
}

fn checkin_part() -> NotionPart {
    let mut p = empty("checkin");
    p.part.kinds = core_checkin::kinds();
    p.part.keys = core_checkin::setting_keys();
    p.part.keys.extend(owner_open::keys_for("checkin"));
    p.part.jobs = core_checkin::jobs();
    // The nine guarded effects of the floor are the core's names, also the two that "arrive with
    // a pack" (signing; the protected ref): a pack cannot declare a name under `checkin`.
    p.part.effects = core_checkin::GuardedEffect::ALL.iter().map(|g| EffectDecl { name: g.name(), guarded: true }).collect();
    p.part.effects.push(effect(effects::CHECKIN));
    p.part.ports_offered = vec![
        PortDecl::new(ports::SURE_MODEL, Name::new("checkin.typed_question"), Name::new("checkin.typed_answer")),
        PortDecl::new(ports::NOTIFIER, Name::new("checkin.notice"), Name::new("checkin.delivery")),
    ];
    p.part.words.error_words = core_checkin::words();
    p.part.words.purposes = purpose_names(&pairs_only(core_checkin::purposes()));
    p
}

fn pack_part() -> NotionPart {
    let mut part = core_pack::declaration_part();
    part.keys.extend(owner_open::keys_for("pack"));
    NotionPart { owner: core_pack::NOTION, part }
}

fn gate_part() -> NotionPart {
    let mut p = empty("gate");
    p.part.kinds = crate::kinds::kinds();
    // The undo-send window (`Undo::ByVerbWithin` names it): Setting declares the key, the Gate owns its name.
    p.part.keys = vec![core_setting::undo_send_window_key(), keep_what_was_sent_key(), awaited_send_wait_key()];
    p.part.keys.extend(large_bytes_keys());
    // Need N4: the two effects a pack's verb lists to say that a model answers it, or that it compiles a kit.
    p.part.effects = vec![effect(effects::GATE), effect(core_pack_api::body::EFFECT_A_MODEL_ANSWERS), effect(core_pack_api::body::EFFECT_COMPILES_A_KIT)];
    p.part.ports_offered = vec![core_pack_api::runner::port_decl()];
    p.part.words.error_words = gate_words();
    p.part.words.receipt_words = crate::open::receipt_words();
    let switched = crate::switch::receipt_words();
    p.part.words.receipt_words.extend(switched);
    p.part.words.purposes = purpose_names(&gate_purposes());
    p
}

/// The lists of words the Gate's modules keep, each with its module (G6-open's join of what
/// NOTES-G3, NOTES-G4, NOTES-G5 and the two verb builders' notes ask `tables.rs` to join).
/// `call.rs`, `tick.rs`, `effect.rs` and `receive.rs` (written beside this) join theirs at the merge.
pub fn gate_word_lists() -> Vec<(&'static str, Vec<Name>)> {
    vec![
        ("gate (lead)", crate::words::words()),
        ("commit (G5)", crate::commit::words::words()),
        ("fold (G4)", crate::fold::words()),
        ("judge (G3)", crate::judge::words::words()),
        ("carry (G34)", core_gate_read::carry::words::words()),
        ("caller program", vec![core_pack_api::words::NOT_CALLER_PROGRAM_VERB]),
        ("core verbs, part A", crate::core_body::part_a::words()),
        ("core verbs, part B", crate::core_body::part_b::words()),
        ("open (G6)", crate::open::words()),
        ("call (G6)", call_words()),
        ("tick (G7)", tick_words()),
        ("effect (G7)", effect_words()),
        ("receive (G7)", receive_words()),
        ("switch", crate::switch::words::words()),
    ]
}

// The words and purposes of the four entries' modules, one small function each, so that the merge
// switches each to the module's own list where this copy has none (NOTES-J3, "For the owners").
fn call_words() -> Vec<Name> {
    crate::call::words::words()
}
fn tick_words() -> Vec<Name> {
    crate::tick::words::words()
}
fn effect_words() -> Vec<Name> {
    crate::effect::words::words()
}
fn receive_words() -> Vec<Name> {
    crate::receive::words()
}
/// The purposes `call.rs` makes ids under of its own (an act's random bytes).
fn call_purposes() -> Vec<Purpose> {
    crate::call::purposes()
}
/// `tick.rs` has no `purposes()` in this copy: its one constant, switched to
/// `crate::tick::purposes()` at the merge.
fn tick_purposes() -> Vec<Purpose> {
    crate::tick::purposes()
}
fn effect_purposes() -> Vec<Purpose> {
    crate::effect::purposes()
}
fn receive_purposes() -> Vec<Purpose> {
    crate::receive::purposes()
}

/// Every word a refusal of the Gate can end in, from [`gate_word_lists`]. A word that two modules
/// declare with one meaning (part A's and part B's `gate.actor_not_a_person`) is one word.
pub fn gate_words() -> Vec<Name> {
    let mut seen = BTreeSet::new();
    gate_word_lists().into_iter().flat_map(|(_, words)| words).filter(|w| seen.insert(w.clone())).collect()
}

/// The core's own verbs (`crate::core_body`). A verb that Pack's own part already declares in the
/// same form is taken once: its body is the core's, its declaration Pack's. The effects the verbs
/// reach that no notion declares (part A's and part B's own) are declared with them; the nine
/// guarded effects are Check-in's part. Part A's `kinds()` are Scope's three kinds, which Scope's
/// part already declares: they are not declared again.
fn core_verbs_part(core_verbs: &[VerbDecl], pack: &NotionPart) -> NotionPart {
    let mut p = empty("gate.core_body");
    p.part.verbs = core_verbs.iter().filter(|v| !pack.part.verbs.contains(v)).cloned().collect();
    p.part.effects = [crate::core_body::part_a::effects(), crate::core_body::part_b::effect_decls()].concat();
    p
}

/// Every part of the core's own declaration, in the order of the notions (step 2, 4.2), and last
/// the core's own verbs. Fingerprint declares nothing of its own (it keeps no list of purposes).
pub fn notion_parts(core_verbs: &[VerbDecl]) -> Vec<NotionPart> {
    let pack = pack_part();
    let verbs = core_verbs_part(core_verbs, &pack);
    vec![
        register_part(),
        scope_part(),
        secret_part(),
        store_part(),
        vault_part(),
        memory_part(),
        people_part(),
        setting_part(),
        grant_part(),
        machine_part(),
        project_part(),
        line_part(),
        schedule_part(),
        replica_part(),
        run_part(),
        checkin_part(),
        pack,
        gate_part(),
        verbs,
    ]
}

/// The parts laid end to end, each list in part order. Nothing is checked here: a name declared
/// twice stays twice, so that `core_pack::validate` refuses it.
fn concat(parts: &[NotionPart]) -> Declaration {
    let mut d = Declaration::new(CORE, CORE_VERSION);
    d.body = BodyForm::Compiled;
    for NotionPart { part: p, .. } in parts {
        d.kinds.extend(p.kinds.iter().cloned());
        d.verbs.extend(p.verbs.iter().cloned());
        d.effects.extend(p.effects.iter().cloned());
        d.keys.extend(p.keys.iter().cloned());
        d.values.extend(p.values.iter().cloned());
        d.jobs.extend(p.jobs.iter().cloned());
        d.hooks.extend(p.hooks.iter().cloned());
        d.hears.extend(p.hears.iter().cloned());
        d.ports_offered.extend(p.ports_offered.iter().cloned());
        d.ports_filled.extend(p.ports_filled.iter().cloned());
        d.words.purposes.extend(p.words.purposes.iter().cloned());
        d.words.receipt_words.extend(p.words.receipt_words.iter().cloned());
        d.words.error_words.extend(p.words.error_words.iter().cloned());
        d.words.role_presets.extend(p.words.role_presets.iter().cloned());
        d.grant_asked.powers.extend(p.grant_asked.powers.iter().cloned());
        d.trust_asked.setting_classes.extend(p.trust_asked.setting_classes.iter().cloned());
        d.files.extend(p.files.iter().cloned());
        d.requests.shapes.extend(p.requests.shapes.iter().cloned());
    }
    d
}

/// The core's OWN declaration, named `core`, put together from every notion's part and the core's
/// verbs (step 2, 4.5: "The core's own declaration is compiled in: its kinds of row, its verbs, its
/// Setting keys, its jobs, its words"). `core_verbs` are the declarations of `crate::core_body`.
/// It cannot fail: a name declared twice stays in and the build refuses it ([`check_core`] names
/// both owners).
pub fn core_declaration(core_verbs: &[VerbDecl]) -> Declaration {
    concat(&notion_parts(core_verbs))
}

/// The names of one part, by sort. The sorts are `core_pack::validate`'s; receipt and error words
/// are one sort.
fn names_by_sort(d: &Declaration) -> Vec<(&'static str, Name)> {
    let mut out = Vec::new();
    out.extend(d.kinds.iter().map(|k| ("kind", k.name.clone())));
    out.extend(d.verbs.iter().map(|v| ("verb", v.name.clone())));
    out.extend(d.effects.iter().map(|e| ("effect", e.name.clone())));
    out.extend(d.keys.iter().map(|k| ("setting key", k.name.clone())));
    out.extend(d.jobs.iter().map(|j| ("job", j.name.clone())));
    out.extend(d.hooks.iter().map(|h| ("hook", h.name.clone())));
    out.extend(d.ports_offered.iter().map(|p| ("port", p.name.clone())));
    out.extend(d.words.purposes.iter().map(|p| ("purpose", p.clone())));
    out.extend(d.words.receipt_words.iter().chain(&d.words.error_words).map(|w| ("word", w.clone())));
    out
}

/// Joins the parts, refusing a name of one sort declared by two parts, naming both owners (DESIGN.md
/// 3.17: "the build refuses a name declared twice"). Inside one part a name declared twice is
/// refused too, naming that owner twice.
pub fn join_parts(parts: &[NotionPart]) -> Result<Declaration, Refusal> {
    let mut sorts: BTreeMap<&'static str, RegisterBuilder<()>> = BTreeMap::new();
    for p in parts {
        for (sort, name) in names_by_sort(&p.part) {
            sorts
                .entry(sort)
                .or_insert_with(|| RegisterBuilder::new(sort))
                .declare(&p.owner, name, ())
                .map_err(|twice| Refusal::new(core_pack::words::DECLARED_TWICE, twice.to_string()))?;
        }
    }
    Ok(concat(parts))
}

/// The core's own declaration, checked as the build checks it (step 2, 4.5): no name declared
/// twice inside the core (both owners named), no purpose declared twice (Fingerprint), no kind of
/// signed act declared twice, and the declaration passes `core_pack::validate`.
pub fn check_core(core_verbs: &[VerbDecl]) -> Result<Declaration, Refusal> {
    let decl = join_parts(&notion_parts(core_verbs))?;
    check_core_purposes()?;
    act_kinds()?;
    core_pack::validate(&decl)?;
    Ok(decl)
}

/// The core's own declaration of this build, complete and checked ([`check_core`]): every notion's
/// part, the verbs of `crate::core_body::all()` with the effects they reach, the Gate's words and
/// purposes of every module. `open` starts here (step 2, 4.5 "Before any vault: the build").
pub fn core_decl() -> Result<Declaration, Refusal> {
    let decls: Vec<VerbDecl> = crate::core_body::all().into_iter().map(|v| v.decl).collect();
    check_core(&decls)
}

/// What a removed pack leaves in the tables: its kinds, so that the Store still carries its rows (PK-1), and
/// nothing else of it: no verb, no job, no key, no body. The kinds are those of every declaration the row still
/// holds rows of (`core_pack::catalogue::live_held`), then those of the row's pin. A removed row may be a removed
/// candidate's: its pin was never in force, and the rows it is kept for are read by the older declarations it holds.
fn kinds_a_removed_pack_leaves(catalogue: &dyn View, row: &core_pack::catalogue::CatalogueRow) -> Result<Option<Declaration>, Refusal> {
    let pin = &row.choice.pin;
    let live = core_pack::catalogue::live_held(catalogue, row)?;
    let mut kept = Declaration::new(pin.name.clone(), pin.version.clone());
    for hash in live.iter().chain(row.pin_in_force().as_ref().map(|p| &p.hash)) {
        for kind in row.declaration(hash)?.kinds {
            if !kept.kinds.iter().any(|k| k.name == kind.name) {
                kept.kinds.push(kind);
            }
        }
    }
    Ok((!kept.kinds.is_empty()).then_some(kept))
}

/// The table of kinds with the kinds that only an older held declaration declares and that still have rows
/// (PK-1). A kind in force already stays as it is declared; nothing but the table of kinds changes, so no verb,
/// job, key or word of an older declaration comes into force with its kind.
fn with_kept_kinds(in_force: &Register<KindDecl>, kept: Vec<(Name, KindDecl)>) -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    for d in in_force.iter() {
        let _ = b.declare(&d.owner, d.name.clone(), d.what.clone());
    }
    for (pack, kind) in kept {
        // A name declared already (in force, or kept by another declaration of the same pack) is left as it is.
        let _ = b.declare(&pack, kind.name.clone(), kind);
    }
    b.close()
}

/// True for a compiled pack the catalogue has installed (active, switched off or removed): its
/// kinds in force are those its row puts in force. A candidate's are the build's until then.
fn installed_compiled(compiled: &[Declaration], row: &core_pack::catalogue::CatalogueRow) -> bool {
    let installed = matches!(
        row.state,
        PackState::Active | PackState::Off | PackState::Removed
    );
    installed && compiled.iter().any(|c| &c.name == row.name())
}

/// The table of kinds with the kinds of each compiled pack of `by_pack` taken from its catalogue
/// row instead of the build: those of its pin in force, or those a removed pack leaves (PK-1);
/// none when the row puts none in force (pins that stand apart, C76; a declaration that does not
/// read or is not the pin, told in `left_out`). The build may link another declaration than the
/// one in force (an upgrade the Owner has not accepted, or the older one after his
/// `pack.accept_upgrade` on a running Gate): its kinds would refile the rows' words without his
/// act. A compiled pack the build leaves out (`compiled` holds those in use) gets no kind here.
fn with_catalogue_kinds(
    kinds: &Register<KindDecl>,
    compiled: &[Declaration],
    mut by_pack: BTreeMap<Name, Vec<KindDecl>>,
) -> Register<KindDecl> {
    by_pack.retain(|pack, _| compiled.iter().any(|c| &c.name == pack));
    let mut b = RegisterBuilder::new("kind");
    for d in kinds.iter().filter(|d| !by_pack.contains_key(&d.owner)) {
        let _ = b.declare(&d.owner, d.name.clone(), d.what.clone());
    }
    for (pack, in_force) in by_pack {
        for kind in in_force {
            let _ = b.declare(&pack, kind.name.clone(), kind);
        }
    }
    b.close()
}

// ---------------------------------------------------------------------------------------------
// Purposes and kinds of signed act
// ---------------------------------------------------------------------------------------------

fn store_purposes() -> Vec<Purpose> {
    vec![core_rows::store::PURPOSE_ROW_VERSION, core_rows::store::PURPOSE_MARKER]
}
fn memory_purposes() -> Vec<Purpose> {
    let mut v = vec![core_rows::memory::EntityId::PURPOSE, core_rows::memory::RecordId::PURPOSE, core_memory::shapes::ClaimId::PURPOSE];
    v.extend_from_slice(core_memory::index::INDEX_PURPOSES);
    v
}
fn grant_purposes() -> Vec<Purpose> {
    vec![core_grant::GrantId::PURPOSE, core_grant::PactId::PURPOSE, core_grant::PassId::PURPOSE]
}
fn line_purposes() -> Vec<Purpose> {
    use core_line::{EventId, HoldId, LineId};
    vec![LineId::PURPOSE, HoldId::PURPOSE, EventId::PURPOSE]
}
fn replica_purposes() -> Vec<Purpose> {
    core_replica::notion::purposes()
}
fn run_purposes() -> Vec<Purpose> {
    vec![core_run::WorkId::PURPOSE, core_run::TryId::PURPOSE]
}
/// The Gate's purposes: its ids, and the purposes each module makes ids under (the lead's
/// `PURPOSE_BOOT`; G3's four; G5's; part A's two; G6-open's). One constant listed by two modules
/// is one purpose. `gate.fold_overlay` (fold.rs) is private and is not checked (as gate-g2-6).
fn gate_purposes() -> Vec<Purpose> {
    let mut all = vec![
        crate::types::CallId::PURPOSE,
        crate::types::HeldId::PURPOSE,
        crate::types::ReceiptId::PURPOSE,
        crate::PURPOSE_BOOT,
        crate::switch::PURPOSE,
        crate::view::PURPOSE_SHOWN_ROW,
        crate::judge::PURPOSE_PACK_HOLDER,
        crate::judge::PURPOSE_EFFECT,
        crate::judge::PURPOSE_DESTINATION,
    ];
    all.extend(crate::commit::purposes());
    all.extend(crate::open::purposes());
    all.extend(call_purposes());
    all.extend(tick_purposes());
    all.extend(effect_purposes());
    all.extend(receive_purposes());
    let mut seen = BTreeSet::new();
    all.retain(|p| seen.insert(p.as_str()));
    all
}

/// Every purpose the core's notions declare and the Gate can name, with its owner, for
/// `core_base::fingerprint::check_purposes_distinct`. Where a notion has a `purposes()` it is taken;
/// where it has none, its public `Purpose` constants and the purposes of its `typed_id!`s.
// TRIAL[gate-g2-6]: `purposes()` comes in two forms (a list, or pairs with their owner); seven notions that declare purposes have no `purposes()`; two purposes are private (`vault.overlay`, `setting.vault_place`) and are not checked.
pub fn core_purposes() -> Vec<(&'static str, Purpose)> {
    let mut out: Vec<(&'static str, Purpose)> = Vec::new();
    let mut add = |owner: &'static str, list: Vec<Purpose>| out.extend(list.into_iter().map(|p| (owner, p)));
    add("scope", vec![core_scope::log::ChangeId::PURPOSE]);
    add("secret", core_secret::purposes());
    add("store", store_purposes());
    add("vault", core_vault::purposes());
    add("memory", memory_purposes());
    add("people", pairs_only(core_people::purposes()));
    add("grant", grant_purposes());
    add("machine", pairs_only(core_machine::purposes()));
    add("project", core_project::purposes());
    add("line", line_purposes());
    add("setting", core_setting::purposes());
    add("replica", replica_purposes());
    add("run", run_purposes());
    add("checkin", pairs_only(core_checkin::purposes()));
    add("gate", gate_purposes());
    out
}

/// Fingerprint's check when a build is put together: no purpose of the core is declared twice,
/// and every one is a name, so the core's declaration can hold it. A pack's purposes are names in
/// its declaration and are checked by the build's register of purposes (TRIAL[pack-4]).
pub fn check_core_purposes() -> Result<(), Refusal> {
    let declared = core_purposes();
    core_base::fingerprint::check_purposes_distinct(&declared).map_err(|t| {
        Refusal::new(
            core_pack::words::DECLARED_TWICE,
            format!("the purpose {} is declared twice: by {} and by {}", t.purpose, t.first_owner, t.second_owner),
        )
    })?;
    for (owner, p) in &declared {
        Name::parse(p.as_str()).map_err(|_| {
            Refusal::new(core_pack::words::NOT_UNDER_OWN_NAME, format!("the purpose {} of {owner} is not a name", p.as_str()))
        })?;
    }
    Ok(())
}

/// The kinds of signed act, each with the notion whose rule folds it (the `ACT_KINDS` of each
/// notion). The pack contract has no item for them: a pack can never ask for a signed act, so
/// this list is the core's alone and lives beside the tables, not in them.
// TRIAL[gate-g2-7]: `Declaration` and `Tables` have no place for kinds of signed act; kept as a register of their own, outside the core's content hash. Pack gives `ACT_INSTALL`, not `ACT_KINDS`; Check-in and Project declare none.
pub fn act_kinds() -> Result<Register<Name>, Refusal> {
    let lists: [(&'static str, &[Name]); 8] = [
        ("secret", core_secret::acts::ACT_KINDS),
        ("vault", core_vault::ACT_KINDS),
        ("people", core_people::ACT_KINDS),
        ("setting", core_setting::ACT_KINDS),
        ("grant", core_grant::ACT_KINDS),
        ("machine", core_machine::ACT_KINDS),
        ("replica", core_replica::notion::ACT_KINDS),
        ("pack", &[core_pack::ACT_INSTALL]),
    ];
    let mut b = RegisterBuilder::new("kind of signed act");
    for (owner, kinds) in lists {
        let owner = Name::new(owner);
        for kind in kinds {
            b.declare(&owner, kind.clone(), owner.clone())
                .map_err(|twice| Refusal::new(core_pack::words::DECLARED_TWICE, twice.to_string()))?;
        }
    }
    Ok(b.close())
}

// ---------------------------------------------------------------------------------------------
// The tables at open
// ---------------------------------------------------------------------------------------------

/// What the catalogue holds for the core's own declaration (written by the first commit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoreRow {
    /// No row yet: the store is empty, or this copy joins later.
    Absent,
    /// The row pins the core's declaration this build was handed.
    Same,
    /// The row pins another declaration of the core: an older build wrote it.
    Other(Pin),
}

/// The tables in force at `open`, and what `open` learns while it puts them together.
#[derive(Clone, Debug)]
pub struct OpenedTables {
    pub tables: Tables,
    /// Installed declarations left out, each with its refusal: the vault opens without them (PK-5).
    pub left_out: Vec<(Pin, Refusal)>,
    /// Catalogue rows that could not be read; nothing of them is in the tables.
    pub unreadable: Vec<RowKey>,
    /// Installed packs whose two machines' pins stand apart with no pin both saw (C76): nothing of
    /// them is in the tables until a pick.
    pub no_pin_in_force: Vec<Name>,
    pub core_row: CoreRow,
}

/// The tables of declarations at `open` (step 2, 4.4: "Pack's catalogue rows → the tables of
/// declarations, handed to each notion"). See [`open_tables_from`].
pub fn build_tables(core: &Declaration, compiled: &[Declaration], catalogue: &dyn View) -> Result<Tables, Refusal> {
    open_tables_from(core, compiled, catalogue).map(|o| o.tables)
}

/// The tables of declarations from the core's own declaration, the compiled packs and the
/// catalogue:
/// 1. the build: a name declared twice in the core or between compiled packs refuses, naming
///    both owners (`core_pack::put_together`); then Fingerprint's check of the core's purposes;
/// 2. the catalogue's declarations in force: the pin in force of each pack that is active,
///    switched off or removed (its rows outlive it, PK-1, so its kinds stay in the table of
///    kinds); a candidate is not in force; a compiled pack's row stands for the build's
///    declaration, which is taken instead, but for its kinds: once the catalogue has installed
///    the pack, its kinds are those its row puts in force (`with_catalogue_kinds`), so a build
///    that links another declaration of it changes no kind before the Owner accepts that one;
/// 3. each of them that fits is taken, in name order, until no more fits; one that clashes or
///    names what nobody declares is left out with its refusal and the vault still opens (PK-5).
pub fn open_tables_from(core: &Declaration, compiled: &[Declaration], catalogue: &dyn View) -> Result<OpenedTables, Refusal> {
    let of_the_build = put_together(core, compiled)?;
    check_core_purposes()?;

    let (rows, unreadable) = core_pack::read_catalogue(catalogue);
    let mut core_row = CoreRow::Absent;
    let mut pending: Vec<Declaration> = Vec::new();
    let mut left_out: Vec<(Pin, Refusal)> = Vec::new();
    let mut no_pin_in_force = Vec::new();
    let mut kept_kinds: Vec<(Name, KindDecl)> = Vec::new();
    // Each compiled pack the catalogue has installed, with the kinds its row puts in force.
    let mut catalogue_kinds: BTreeMap<Name, Vec<KindDecl>> = BTreeMap::new();
    for row in rows {
        let name = row.name().clone();
        if name == CORE {
            core_row = if row.choice.pin == core.pin() { CoreRow::Same } else { CoreRow::Other(row.choice.pin.clone()) };
            continue;
        }
        if installed_compiled(compiled, &row) {
            // Its kinds: none but those its row puts in force below, never the build's.
            catalogue_kinds.insert(name.clone(), Vec::new());
        }
        // CHOICE[C61]: a pack switched off or removed keeps its declaration in the tables while its rows may remain.
        if row.state == PackState::Removed {
            match kinds_a_removed_pack_leaves(catalogue, &row) {
                Ok(kept) => pending.extend(kept),
                Err(refusal) => left_out.push((row.choice.pin.clone(), refusal)),
            }
            continue;
        }
        // PK-1 for every other state: the kinds of each declaration the row still holds rows of are fed to the
        // Store, apart from the declaration used for dispatch (a candidate that holds an older live declaration,
        // an active row that holds one). A row whose held declarations do not read feeds none and is told.
        match core_pack::catalogue::live_held(catalogue, &row).and_then(|live| live.iter().map(|hash| row.declaration(hash)).collect::<Result<Vec<_>, _>>()) {
            Ok(held) => kept_kinds.extend(held.into_iter().flat_map(|d| d.kinds).map(|kind| (name.clone(), kind))),
            Err(refusal) => left_out.push((row.choice.pin.clone(), refusal)),
        }
        if !matches!(row.state, PackState::Active | PackState::Off) {
            continue;
        }
        // CHOICE[C76]: two machines' pins that stand apart with none both saw: nothing of the pack is in force until a pick.
        let Some(pin) = row.pin_in_force() else {
            no_pin_in_force.push(name);
            continue;
        };
        match row.declaration(&pin.hash) {
            Ok(decl) if decl.pin() == pin => pending.push(decl),
            Ok(_) => left_out.push((
                pin,
                Refusal::new(core_pack::words::NOT_PROVED, format!("the declaration the catalogue holds for {name} is not the pin in force")),
            )),
            Err(refusal) => left_out.push((pin, refusal)),
        }
    }
    // A compiled pack's declaration in force gives its kinds alone; the rest of it is the build's.
    let (of_compiled, mut pending): (Vec<Declaration>, Vec<Declaration>) = pending
        .into_iter()
        .partition(|d| catalogue_kinds.contains_key(&d.name));
    catalogue_kinds.extend(of_compiled.into_iter().map(|d| (d.name, d.kinds)));
    pending.sort_by(|a, b| a.name.cmp(&b.name));
    let keeper_ports: Vec<&Name> = core.kinds.iter().filter_map(|k| k.keeper_port.as_ref().map(|p| &p.port)).collect();
    for port in &keeper_ports {
        for later in later_fillers(catalogue, &pending, port) {
            let Some(at) = pending.iter().position(|d| d.name == later) else { continue };
            let d = pending.remove(at);
            let why = format!("{} fills the keeper port {port}, which a pack whose catalogue row came into force first keeps: it writes no more until the Owner removes that pack", d.name);
            left_out.push((d.pin(), Refusal::new(core_pack::words::KEEPER_PORT_FILLED_TWICE, why)));
        }
    }
    // Need G50: an installed keeper in force keeps its keeper port at the open; a compiled pack that fills the same port
    // is left out whole, with a line the Owner is shown, never chosen by the build's order. An installed keeper left out
    // after all (a clash, a reference that does not resolve) leaves the port EMPTY, and the line says so: no compiled
    // filler and no later installed one takes it without an act of the Owner's.
    let installed_keeps = |port: &Name| pending.iter().find(|d| d.ports_filled.contains(port)).map(|d| d.name.clone());
    let (mut compiled_in_use, mut displaced) = (Vec::new(), Vec::new());
    for c in compiled {
        match keeper_ports.iter().filter(|port| c.ports_filled.contains(port)).find_map(|port| installed_keeps(port).map(|keeper| (*port, keeper))) {
            Some((port, keeper)) => displaced.push((c, port, keeper)),
            None => compiled_in_use.push(c.clone()),
        }
    }
    // With no pack in force beside the build's and none of those displaced, the tables are the build's as they stand.
    let build_alone = pending.is_empty() && displaced.is_empty();
    let (taken, rest) = take_what_fits(core, &compiled_in_use, pending.clone());
    for (c, port, keeper) in displaced {
        let why = if taken.iter().any(|d| d.name == keeper) {
            format!("the compiled pack {} fills the keeper port {port}, which the installed pack {keeper} keeps", c.name)
        } else {
            format!("the compiled pack {} fills the keeper port {port}, which the installed pack {keeper} keeps; {keeper} is left out of this open, so the port stays empty until an act of the Owner's", c.name)
        };
        left_out.push((c.pin(), Refusal::new(core_pack::words::KEEPER_PORT_FILLED_TWICE, why)));
    }
    left_out.extend(rest);
    let compiled = &compiled_in_use[..];

    let (mut tables, more) = if build_alone {
        (of_the_build, Vec::new())
    } else {
        core_pack::open_tables_with(core, compiled, &taken, &supplied_rules())?
    };
    left_out.extend(more);
    let in_force = with_catalogue_kinds(&tables.kinds, compiled, catalogue_kinds);
    tables.kinds = with_kept_kinds(&in_force, kept_kinds);
    left_out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(OpenedTables { tables, left_out, unreadable, no_pin_in_force, core_row })
}

/// Each installed declaration of `pending` that fits with the build and those taken before it, tried again until no
/// more fits; the rest with their refusals (PK-5: the vault opens without them).
// TRIAL[gate-g2-8]: `core_pack::open_tables` refuses the whole open for an installed pack's reference that does not resolve (PK-5); each is tried here first with the build and those taken.
fn take_what_fits(core: &Declaration, compiled: &[Declaration], mut pending: Vec<Declaration>) -> (Vec<Declaration>, Vec<(Pin, Refusal)>) {
    let mut taken: Vec<Declaration> = Vec::new();
    loop {
        let before = taken.len();
        let mut rest = Vec::new();
        for decl in pending {
            let mut trial: Vec<Declaration> = compiled.iter().chain(taken.iter()).cloned().collect();
            trial.push(decl.clone());
            match put_together(core, &trial) {
                Ok(_) => taken.push(decl),
                Err(refusal) => rest.push((decl, refusal)),
            }
        }
        if taken.len() == before {
            return (taken, rest.into_iter().map(|(d, r)| (d.pin(), r)).collect());
        }
        pending = rest.into_iter().map(|(d, _)| d).collect();
    }
}

/// Need G50, two keepers through two machines: of the installed packs in force (`pending`) that fill the keeper port
/// `port`, every one but the FIRST, the filler whose present stay in force first held a version that fills the port
/// ([`came_into_force`]; a tie by the machine's id, then by name): the same answer on every machine that holds the
/// same catalogue rows, whatever order they arrived in, never the name order. A filler that holds no such moment is
/// left out too (fail closed): no stamp that moves stands in for it. Each later filler is left out of the tables
/// whole at the open and at the rebuild after a catalogue merge (Replica's `Then::RebuildTables`), with
/// `pack.keeper_port_filled_twice` in the open report: its verbs write nothing, and the four kinds it kept while apart
/// stay readable as written (they are the core's kinds). The port moves only by an act of the Owner's that takes the
/// first filler out of force (`pack.remove`); a switch off, a verdict or an upgrade of the first keeps the port where
/// it is, and an upgrade of another pack that adds the port gives that pack a moment of its own, later.
fn later_fillers(catalogue: &dyn View, pending: &[Declaration], port: &Name) -> Vec<Name> {
    let mut fillers: Vec<_> = pending.iter().filter(|d| d.ports_filled.contains(port)).map(|d| (came_into_force(catalogue, &d.name, port), d.name.clone())).collect();
    if fillers.len() < 2 {
        return Vec::new();
    }
    fillers.sort();
    let first = fillers.iter().position(|(since, _)| since.is_some());
    fillers.into_iter().enumerate().filter(|(n, _)| Some(*n) != first).map(|(_, (_, name))| name).collect()
}

/// When the pack `name` began to fill `port` in its present stay in force, as every machine that holds its catalogue
/// row reads it (`core_pack::catalogue::fills_since`, written once on that row and travelling with it); `None` when
/// the row is not here or holds no such moment.
fn came_into_force(catalogue: &dyn View, name: &Name, port: &Name) -> Option<(core_rows::scope::Moment, core_base::fingerprint::Id)> {
    let (row, body) = core_pack::catalogue::read_row(catalogue, name).ok().flatten()?;
    core_pack::catalogue::fills_since(&row, &body, port)
}

// ---------------------------------------------------------------------------------------------
// The hand-down: each notion gets the table of its own declarations as a value
// ---------------------------------------------------------------------------------------------

/// For the Store (`WriteHandle::set_kinds`) and Memory: the table of kinds. Every kind in force,
/// also those of packs switched off or removed whose rows remain (PK-1).
pub fn kinds_for_store(tables: &Tables) -> &Register<KindDecl> {
    &tables.kinds
}

/// For Setting: the table of keys.
pub fn keys_for_setting(tables: &Tables) -> &KeyTable {
    &tables.keys
}

/// For Schedule (`arm_jobs_in_force`, `due`): the jobs that may run on this machine: the core's,
/// and those of the packs that are active here (PK-4: "A pack's verbs and jobs run on a machine
/// only when the pack is installed, on, and the body there matches the pinned hash").
pub fn jobs_for_schedule(tables: &Tables, verbs: &VerbTable) -> Register<JobDecl> {
    let mut b = RegisterBuilder::new("job");
    for d in tables.jobs.iter().filter(|d| d.owner == CORE || verbs.runs_here(&d.owner)) {
        b.declare(&d.owner, d.name.clone(), d.what.clone())
            .expect("the jobs come from one closed register, so no name is declared twice");
    }
    b.close()
}

/// For Secret's broker: the table of outside requests a pack's verbs make (D10).
pub fn requests_for_broker<'a>(tables: &'a Tables, pack: &Name) -> Option<&'a RequestTable> {
    tables.requests.get(pack)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
    use core_base::fingerprint::Id;
    use core_pack_api::{ActContext, EffectDecl, Undo};
    use core_pack::{Verdict, words as pack_words};
    use core_decls::schedule::When;
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, Change, Stamp};
    use core_store::{Store, WriteHandle};

    const P: Purpose = Purpose::new("test.gate.tables");

    /// The promise (need G23): the Gate offers the runner port exactly as the contract declares it, under the
    /// contract's name, so the two can never drift apart.
    #[test]
    fn the_gate_offers_the_runner_port_the_contract_declares() {
        assert_eq!(gate_part().part.ports_offered, vec![core_pack_api::runner::port_decl()]);
        assert_eq!(ports::SANDBOX_RUNNER, core_pack_api::runner::PORT);
    }

    pub(crate) fn n(s: &'static str) -> Name {
        Name::new(s)
    }
    pub(crate) fn place() -> Place {
        Place::whole_world(Id::of(P, &[]))
    }
    pub(crate) fn apply(w: &mut WriteHandle, b: Batch) {
        let x = Id::of(P, &[b"x"]);
        w.apply(Change::from_batch(b, &Stamp { who: x, when: Moment(1), basis: x, machine: x })).expect("the batch applies");
    }

    fn answer_nothing(_: &ActContext, _: &dyn View, _: &[u8], _: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
        Ok(CoreAnswer::default())
    }

    /// The core's verbs for the tests: a body for each of Pack's verbs, in Pack's form, and one read
    /// of the Gate's. `crate::core_body::all()` is written by two other builders.
    pub(crate) fn core_verbs() -> Vec<CoreVerb> {
        let mut v: Vec<CoreVerb> =
            core_pack::declaration_part().verbs.into_iter().map(|decl| CoreVerb { decl, run: answer_nothing }).collect();
        v.push(CoreVerb { decl: VerbDecl::read(n("gate.test_read"), n("gate.test_input"), n("gate.test_output")), run: answer_nothing });
        v
    }
    pub(crate) fn core_decls() -> Vec<VerbDecl> {
        core_verbs().into_iter().map(|v| v.decl).collect()
    }
    pub(crate) fn core() -> Declaration {
        core_declaration(&core_decls())
    }

    /// A pack of words and one kind, no code: active as soon as it is installed.
    pub(crate) fn words_pack(name: &'static str) -> Declaration {
        let mut d = Declaration::new(n(name), Version::new(1, 0, 0));
        let kind = Name::parse(&format!("{name}.note")).expect("a test name");
        d.kinds = vec![KindDecl::new(kind.clone(), kind, Shape::Table)];
        d.words.error_words = vec![Name::parse(&format!("{name}.missing")).expect("a test name")];
        d
    }

    /// A compiled pack with a write, a read and a job.
    pub(crate) fn mail(version: Version) -> Declaration {
        let mut d = Declaration::new(n("mail"), version);
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(n("mail.message"), n("mail.message"), Shape::Table)];
        d.effects = vec![EffectDecl { name: n("mail.send"), guarded: false }];
        d.verbs = vec![
            VerbDecl::write(n("mail.message.send"), n("mail.draft"), n("mail.receipt"), core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[n("mail.send")]),
            VerbDecl::read(n("mail.message.list"), n("mail.query"), n("mail.list")),
        ];
        d.jobs = vec![JobDecl::new(n("mail.sweep"), When::Every { period_ms: 60_000 })];
        d.words.error_words = vec![n("mail.bounced")];
        d
    }

    /// A store whose first commit holds the core's own catalogue row.
    pub(crate) fn store_with_core() -> (Store, WriteHandle) {
        let (store, mut w) = Store::open_in_memory();
        apply(&mut w, core_pack::first_commit(&core(), place()).expect("the core's row"));
        (store, w)
    }
    /// Installs a declaration; one that carries code passes its test, so it is active.
    pub(crate) fn install_active(store: &Store, w: &mut WriteHandle, decl: &Declaration) {
        let (row, b) = core_pack::install(&store.snapshot(), decl, place()).expect("installs");
        apply(w, b);
        if row.state == PackState::Candidate {
            let verdict = Verdict { hash: decl.content_hash(), passed: true };
            apply(w, core_pack::record_verdict(&store.snapshot(), &decl.name, verdict, place()).expect("a verdict"));
        }
    }

    fn refused<T: std::fmt::Debug>(r: Result<T, Refusal>, word: Name) -> Refusal {
        let refusal = r.expect_err("refused");
        assert_eq!(refusal.word, word, "{refusal}");
        refusal
    }

    /// G6-open: the declaration `open` starts from, with every core verb and every module's
    /// words and purposes, validates, builds the tables alone, and every core verb has its body.
    #[test]
    fn the_cores_own_declaration_is_complete_and_every_core_verb_has_its_body() {
        let core = core_decl().unwrap_or_else(|r| panic!("the core's own declaration checks: {r}"));
        let (store, _w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).unwrap_or_else(|r| panic!("the core alone is a build: {r}"));
        let bodies = crate::core_body::all();
        let verbs = crate::verbs::build_verb_table(&tables, &bodies, &[], &store.snapshot())
            .unwrap_or_else(|r| panic!("every core verb has its body: {r}"));
        assert_eq!(verbs.of_pack(&CORE).count(), bodies.len());
        assert_eq!(tables.verbs_of(&CORE).count(), bodies.len());
        assert!(tables.keys.get(&core_grant::KEY_ROLE_TABLE).is_some(), "the role table's key");
        let guarded = core.effects.iter().filter(|e| e.guarded).count();
        assert_eq!(guarded, core_checkin::GuardedEffect::ALL.len(), "the nine guarded effects, declared once");
        for p in [crate::PURPOSE_BOOT, crate::view::PURPOSE_SHOWN_ROW, crate::judge::PURPOSE_EFFECT] {
            assert!(tables.purposes.contains(&Name::parse(p.as_str()).expect("a name")), "{}", p.as_str());
        }
        for w in [crate::fold::NOT_THE_ROOT, crate::commit::words::NO_CLOCK, crate::judge::words::NOT_PROVED_HERE, crate::open::words::ALREADY_ROOTED] {
            assert!(tables.words.contains(&w), "{w}");
        }
        let writes = core.verbs.iter().filter(|v| v.is_write()).count();
        println!(
            "CORE-DECL kinds={} verbs={} (writes {writes}) keys={} jobs={} words={} purposes={} effects={} (guarded {guarded}) ports={} act_kinds={} bytes={} hash={}",
            core.kinds.len(),
            core.verbs.len(),
            core.keys.len(),
            core.jobs.len(),
            core.words.error_words.len() + core.words.receipt_words.len(),
            core.words.purposes.len(),
            core.effects.len(),
            core.ports_offered.len(),
            act_kinds().expect("act kinds").len(),
            core.encode().len(),
            core.content_hash().short(),
        );
        println!("CORE-DECL bodies={} verb_table={}", bodies.len(), verbs.len());
        // Words two modules of the Gate both declare (one word now).
        let mut first_owner: BTreeMap<Name, &str> = BTreeMap::new();
        for (owner, words) in gate_word_lists() {
            for w in words {
                if let Some(other) = first_owner.insert(w.clone(), owner) {
                    println!("GATE-WORD-TWICE {w}: {other} and {owner}");
                }
            }
        }
    }

    #[test]
    fn the_cores_declaration_validates_and_puts_a_build_together() {
        let core = core();
        if let Err(r) = core_pack::validate(&core) {
            panic!("validate refuses the core's own declaration: {r}");
        }
        check_core(&core_decls()).expect("the core checks: no name, purpose or act kind twice");
        put_together(&core, &[]).expect("the core alone is a build");
        assert_eq!(core.name, CORE);
        // The vocabulary that can read the first bytes (step 2, 4.5).
        assert!(core.kinds.iter().any(|k| k.name == core_vault::log::KIND_SIGNED_ACT), "the kind of a signed act");
        assert!(core.kinds.iter().any(|k| k.name == core_pack::KIND_CATALOGUE), "the kind of a catalogue row");
    }

    #[test]
    fn each_notions_part_validates_alone() {
        let failures: Vec<String> = notion_parts(&core_decls())
            .iter()
            .filter_map(|p| core_pack::validate(&p.part).err().map(|r| format!("{}: {r}", p.owner)))
            .collect();
        assert!(failures.is_empty(), "parts validate refuses: {failures:#?}");
    }

    #[test]
    fn build_tables_with_only_the_core_finds_every_notions_kind_key_word_and_more() {
        let (store, _w) = Store::open_in_memory();
        let tables = build_tables(&core(), &[], &store.snapshot()).expect("the tables of the core alone");
        for p in notion_parts(&core_decls()) {
            let d = &p.part;
            for k in &d.kinds {
                assert_eq!(tables.kinds.owner_of(&k.name), Some(&CORE), "kind {} of {}", k.name, p.owner);
                assert_eq!(kinds_for_store(&tables).get(&k.name), Some(k));
            }
            for k in &d.keys {
                assert_eq!(keys_for_setting(&tables).get(&k.name), Some(k), "key {} of {}", k.name, p.owner);
            }
            for w in d.words.error_words.iter().chain(&d.words.receipt_words) {
                assert!(tables.words.contains(w), "word {w} of {}", p.owner);
            }
            for x in &d.words.purposes {
                assert!(tables.purposes.contains(x), "purpose {x} of {}", p.owner);
            }
            for j in &d.jobs {
                assert!(tables.jobs.contains(&j.name), "job {} of {}", j.name, p.owner);
            }
            for e in &d.effects {
                assert_eq!(tables.effects.get(&e.name), Some(e), "effect {} of {}", e.name, p.owner);
            }
            for port in &d.ports_offered {
                assert!(tables.ports.contains(&port.name), "port {} of {}", port.name, p.owner);
            }
            for v in &d.verbs {
                assert_eq!(tables.verbs.owner_of(&v.name), Some(&CORE), "verb {} of {}", v.name, p.owner);
            }
        }
        assert_eq!(tables.pins, vec![core().pin()]);
    }

    #[test]
    fn the_counts_of_the_cores_declaration() {
        let without_body = core_declaration(&[]);
        let with_test_verbs = core();
        let acts = act_kinds().expect("act kinds");
        let d = &without_body;
        println!(
            "CORE-COUNTS kinds={} verbs={} (Pack's own; core_body not built) keys={} jobs={} words={} purposes={} effects={} (guarded {}) ports={} act_kinds={} parts={} hash={}",
            d.kinds.len(),
            d.verbs.len(),
            d.keys.len(),
            d.jobs.len(),
            d.words.error_words.len() + d.words.receipt_words.len(),
            d.words.purposes.len(),
            d.effects.len(),
            d.effects.iter().filter(|e| e.guarded).count(),
            d.ports_offered.len(),
            acts.len(),
            notion_parts(&[]).len(),
            d.content_hash().short(),
        );
        println!("CORE-BYTES encoded={} (with the test verbs: {})", d.encode().len(), with_test_verbs.encode().len());
        for p in notion_parts(&[]) {
            let x = &p.part;
            println!(
                "CORE-PART {} kinds={} keys={} jobs={} words={} purposes={} effects={} ports={} verbs={}",
                p.owner,
                x.kinds.len(),
                x.keys.len(),
                x.jobs.len(),
                x.words.error_words.len(),
                x.words.purposes.len(),
                x.effects.len(),
                x.ports_offered.len(),
                x.verbs.len()
            );
        }
        // A trial finding, printed and not asserted: write verbs whose class is not one of Check-in's.
        for v in &with_test_verbs.verbs {
            if let core_pack_api::Access::Write { class, .. } = &v.access {
                if !core_checkin::classes::ALL.contains(class) {
                    println!("CLASS-UNKNOWN-TO-CHECKIN verb={} class={class}", v.name);
                }
            }
        }
        assert!(d.kinds.len() > 50 && d.words.error_words.len() > 300);
    }

    /// J3: the core's declaration as `open` builds it holds every word and purpose of every Gate
    /// module (the four entries' included), Replica's joined lists, the jobs and the Settings the
    /// Gate declares for the notions that cannot; the counts printed again.
    #[test]
    fn the_cores_declaration_holds_every_gate_module_and_the_gates_jobs_and_keys_and_its_counts() {
        let core = core_decl().unwrap_or_else(|r| panic!("the core's own declaration checks: {r}"));
        let (store, _w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).unwrap_or_else(|r| panic!("the core alone is a build: {r}"));
        for (module, words) in [("call", call_words()), ("tick", tick_words()), ("effect", effect_words()), ("receive", receive_words())] {
            for w in words {
                assert!(tables.words.contains(&w), "the word {w} of {module}");
            }
        }
        for (module, list) in [("call", call_purposes()), ("tick", tick_purposes()), ("effect", effect_purposes()), ("receive", receive_purposes())] {
            for p in list {
                assert!(tables.purposes.contains(&Name::parse(p.as_str()).expect("a name")), "the purpose {} of {module}", p.as_str());
            }
        }
        for k in core_replica::notion::kinds() {
            assert!(tables.kinds.contains(&k.name), "Replica's kind {}", k.name);
        }
        for w in core_replica::notion::words() {
            assert!(tables.words.contains(&w), "Replica's word {w}");
        }
        for j in [jobs::WAY_BACK_LANDING, jobs::INVITATION_END, jobs::ERASE_SWEEP] {
            assert!(tables.jobs.contains(&j), "the job {j}");
        }
        for k in [keys::TRY_LEASE_MS, keys::COMPACTION_THRESHOLD_BYTES, keys::RECOVERY_WAIT_MS, keys::INVITATION_LASTS_MS, keys::FEED_RETENTION_MS] {
            assert!(tables.keys.get(&k).is_some(), "the key {k}");
        }
        let lasts = tables.keys.get(&keys::INVITATION_LASTS_MS).expect("declared");
        assert!(lasts.refuses_work.as_ref().is_some_and(|r| r.carrier.as_ref().is_some_and(|c| c.is_named())), "a default that refuses work names its carrier");
        let guarded = core.effects.iter().filter(|e| e.guarded).count();
        println!(
            "CORE-DECL-J3 kinds={} verbs={} keys={} jobs={} words={} purposes={} effects={} (guarded {guarded}) ports={} act_kinds={} hash={}",
            core.kinds.len(),
            core.verbs.len(),
            core.keys.len(),
            core.jobs.len(),
            core.words.error_words.len() + core.words.receipt_words.len(),
            core.words.purposes.len(),
            core.effects.len(),
            core.ports_offered.len(),
            act_kinds().expect("act kinds").len(),
            core.content_hash().short(),
        );
        for (module, words) in gate_word_lists() {
            println!("CORE-DECL-J3 gate module {module}: words={}", words.len());
        }
    }

    /// `validate` lets the core's names sit under any of the nineteen notions. This lists those that
    /// sit under ANOTHER notion's name than the part's own: only Memory's shape tables, which hold
    /// the rows of People's and Project's entities (TRIAL[pack-6], memory-2).
    #[test]
    fn a_parts_names_sit_under_its_own_notion_except_memorys_shape_tables() {
        let mut elsewhere = Vec::new();
        for p in notion_parts(&core_decls()) {
            if p.owner == CORE_BODY {
                continue;
            }
            let own = |x: &Name| x.is_under(&p.owner);
            let d = &p.part;
            for k in &d.kinds {
                if !own(&k.table) {
                    elsewhere.push(format!("{}: table {} of kind {}", p.owner, k.table, k.name));
                }
            }
            for (sort, name) in names_by_sort(d) {
                if !own(&name) {
                    elsewhere.push(format!("{}: {sort} {name}", p.owner));
                }
            }
        }
        println!("UNDER-ANOTHER-NOTION {elsewhere:#?}");
        assert!(elsewhere.iter().all(|e| e.contains(": table memory.")), "{elsewhere:#?}");
    }

    #[test]
    fn the_cores_declaration_hashes_stably() {
        let a = core();
        let b = core();
        assert_eq!(a.content_hash(), b.content_hash(), "two builds of the declaration, one hash");
        // The order the parts are joined in does not reach the hash: the canonical form sorts.
        let mut parts = notion_parts(&core_decls());
        parts.reverse();
        assert_eq!(concat(&parts).content_hash(), a.content_hash());
        // The canonical bytes read back to the same declaration.
        let read = Declaration::decode(&a.encode()).expect("the canonical bytes decode");
        assert_eq!(read.content_hash(), a.content_hash());
        assert_eq!(read, a.canonical());
        // But the reason a kind stays on one machine is text inside the hash: a changed sentence is
        // a new core pin in every vault (NOTES-G2, the hash).
        let mut c = a.clone();
        let k = c.kinds.iter_mut().find(|k| !k.travels()).expect("a kind that stays");
        k.travel = core_rows::store::Travel::StaysOnOneMachine { reason: "another sentence".into() };
        assert_ne!(c.content_hash(), a.content_hash());
    }

    /// Joins the core's parts after `edit` changed one part by copying a name of another into it.
    fn join_after(edit: impl FnOnce(&mut [NotionPart])) -> Refusal {
        let mut parts = notion_parts(&core_decls());
        edit(&mut parts);
        refused(join_parts(&parts), pack_words::DECLARED_TWICE)
    }
    fn part<'a>(parts: &'a mut [NotionPart], owner: &str) -> &'a mut Declaration {
        &mut parts.iter_mut().find(|p| p.owner.as_str() == owner).expect("a part of that owner").part
    }
    fn names_both(r: &Refusal, first: &str, second: &str) {
        assert!(r.why.contains(&format!("by {first} and by {second}")), "{r}");
    }

    #[test]
    fn a_kind_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| {
            let k = part(ps, "memory").kinds[0].clone();
            part(ps, "scope").kinds.push(k);
        });
        names_both(&r, "scope", "memory");
        assert!(r.why.starts_with("the kind "));
    }

    #[test]
    fn a_verb_declared_twice_in_the_core_refuses_naming_both_owners() {
        // A body's declaration of Pack's verb in another form than Pack's own part.
        let mut verbs = core_decls();
        let install = verbs.iter_mut().find(|v| v.name == core_pack::verbs::INSTALL).expect("pack.install");
        install.answer_not_kept = true;
        let r = refused(join_parts(&notion_parts(&verbs)), pack_words::DECLARED_TWICE);
        names_both(&r, "pack", "gate.core_body");
        // The build refuses the same core too, through `validate`, naming only `core`.
        let (store, _w) = Store::open_in_memory();
        refused(build_tables(&core_declaration(&verbs), &[], &store.snapshot()), pack_words::DECLARED_TWICE);
    }

    #[test]
    fn a_key_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| part(ps, "machine").keys.push(core_line::cap_key()));
        names_both(&r, "machine", "line");
    }

    #[test]
    fn a_job_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| {
            let j = part(ps, "checkin").jobs[0].clone();
            part(ps, "replica").jobs.push(j);
        });
        names_both(&r, "replica", "checkin");
    }

    #[test]
    fn a_word_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| part(ps, "vault").words.error_words.push(core_rows::store::words::STALE));
        names_both(&r, "store", "vault");
    }

    #[test]
    fn a_purpose_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| {
            let x = part(ps, "people").words.purposes[0].clone();
            part(ps, "grant").words.purposes.push(x);
        });
        names_both(&r, "people", "grant");
        // Fingerprint's own check names both owners too.
        let twice = core_base::fingerprint::check_purposes_distinct(&[("people", core_people::PersonId::PURPOSE), ("grant", core_people::PersonId::PURPOSE)])
            .expect_err("refused");
        assert_eq!((twice.first_owner.as_str(), twice.second_owner.as_str()), ("people", "grant"));
        check_core_purposes().expect("no purpose of the core is declared twice");
    }

    #[test]
    fn an_effect_declared_twice_in_the_core_refuses_naming_both_notions() {
        let r = join_after(|ps| {
            part(ps, "gate").effects.push(EffectDecl { name: core_checkin::effects::ERASE, guarded: true });
        });
        names_both(&r, "checkin", "gate");
    }

    #[test]
    fn between_compiled_packs_a_clash_is_a_clash_of_pack_names() {
        let (store, _w) = Store::open_in_memory();
        let core = core();
        let view = store.snapshot();
        let r = refused(build_tables(&core, &[words_pack("notes"), words_pack("notes")], &view), pack_words::DECLARED_TWICE);
        assert!(r.why.contains("notes"), "{r}");
        refused(build_tables(&core, &[words_pack("a"), words_pack("a.b")], &view), pack_words::DECLARED_TWICE);
        // No other sort can clash between two packs: each name sits under its own pack's name.
        let mut intruder = words_pack("other");
        intruder.kinds.push(KindDecl::new(n("notes.note"), n("other.note"), Shape::Table));
        refused(build_tables(&core, &[words_pack("notes"), intruder], &view), pack_words::NOT_UNDER_OWN_NAME);
        // Nor with the core: a pack may not take a notion's name.
        refused(build_tables(&core, &[words_pack("memory")], &view), pack_words::RESERVED_NAME);
        build_tables(&core, &[words_pack("notes"), mail(Version::new(1, 0, 0))], &view).expect("two packs that fit");
    }

    #[test]
    fn no_kind_of_signed_act_is_declared_twice_and_each_sits_under_its_notion() {
        let acts = act_kinds().expect("no act kind twice");
        for d in acts.iter() {
            assert!(d.name.is_under(&d.what), "{} under {}", d.name, d.what);
        }
        assert!(acts.contains(&core_vault::part::KIND_FIRST_ACT));
        assert_eq!(acts.owner_of(&core_pack::ACT_INSTALL), Some(&core_pack::NOTION));
    }

    #[test]
    fn pk_5_an_installed_declaration_that_clashes_is_left_out_and_the_vault_still_opens() {
        let (store, mut w) = store_with_core();
        // `notes.extra` sits under the compiled pack `notes`; installing it alone is not refused.
        install_active(&store, &mut w, &words_pack("notes.extra"));
        install_active(&store, &mut w, &words_pack("other"));
        let opened = open_tables_from(&core(), &[words_pack("notes")], &store.snapshot()).expect("the vault opens");
        assert_eq!(opened.left_out.len(), 1, "{:?}", opened.left_out);
        assert_eq!(opened.left_out[0].0.name, n("notes.extra"));
        assert_eq!(opened.left_out[0].1.word, pack_words::DECLARED_TWICE);
        assert!(opened.tables.kinds.contains(&n("other.note")), "the pack that fits is in");
        assert!(!opened.tables.kinds.contains(&n("notes.extra.note")));
        assert_eq!(opened.core_row, CoreRow::Same);
    }

    #[test]
    fn pk_5_an_installed_declaration_that_names_what_nobody_declares_is_left_out() {
        let (store, mut w) = store_with_core();
        let mut relay = words_pack("relay");
        // Card T15: a name under the pack's own name that nobody declares stops it; one under a pack not here waits.
        relay.ports_filled = vec![n("relay.port")];
        install_active(&store, &mut w, &relay);
        // A pack that fills a port a pack later in name order offers: taken on the second round.
        let mut alpha = words_pack("alpha");
        alpha.ports_filled = vec![n("zeta.port")];
        let mut zeta = words_pack("zeta");
        zeta.ports_offered = vec![PortDecl::new(n("zeta.port"), n("zeta.in"), n("zeta.out"))];
        install_active(&store, &mut w, &alpha);
        install_active(&store, &mut w, &zeta);
        let core = core();
        let installed = [alpha.clone(), relay.clone(), zeta.clone()];
        // Pack's own open refuses the whole vault for the one reference that does not resolve.
        refused(core_pack::open_tables_with(&core, &[], &installed, &supplied_rules()), pack_words::UNKNOWN_REFERENCE);
        let opened = open_tables_from(&core, &[], &store.snapshot()).expect("the vault opens");
        assert_eq!(opened.left_out.iter().map(|(p, _)| p.name.clone()).collect::<Vec<_>>(), vec![n("relay")]);
        assert_eq!(opened.left_out[0].1.word, pack_words::UNKNOWN_REFERENCE);
        assert!(opened.tables.ports.contains(&n("zeta.port")));
        assert!(opened.tables.pins.iter().any(|p| p.name == n("alpha")));
    }

    #[test]
    fn pk_1_a_switched_off_or_removed_pack_keeps_its_kinds_and_a_candidate_has_none_in_force() {
        let (store, mut w) = store_with_core();
        let notes = words_pack("notes");
        install_active(&store, &mut w, &notes);
        apply(&mut w, core_pack::switch_off(&store.snapshot(), &n("notes"), place()).expect("off"));
        let t = build_tables(&core(), &[], &store.snapshot()).expect("opens");
        assert!(t.kinds.contains(&n("notes.note")), "off: its rows are still carried");
        apply(&mut w, core_pack::remove(&store.snapshot(), &n("notes"), place()).expect("removed"));
        let t = build_tables(&core(), &[], &store.snapshot()).expect("opens");
        assert!(t.kinds.contains(&n("notes.note")), "removed: its declaration stays while rows may remain");
        // A candidate is not in force: an installed compiled-code pack before its test.
        let m = mail(Version::new(1, 0, 0));
        let (_, b) = core_pack::install(&store.snapshot(), &m, place()).expect("installs");
        apply(&mut w, b);
        let t = build_tables(&core(), &[], &store.snapshot()).expect("opens");
        assert!(!t.kinds.contains(&n("mail.message")));
    }

    /// A compiled pack the catalogue has installed has the kinds its row puts in force, whatever
    /// declaration the build links: those of the pin in force (not a newer build's before the
    /// Owner accepts it, not an older build's after he did), those of an older declaration it
    /// still holds rows of (PK-1), and once it is removed, what it leaves.
    #[test]
    fn a_compiled_pack_installed_has_the_kinds_its_catalogue_row_puts_in_force() {
        let (store, mut w) = store_with_core();
        let first = words_pack("notes");
        install_active(&store, &mut w, &first);
        let old_kind = n("notes.note");
        let row = RowKey::new(old_kind.clone(), b"one".to_vec());
        let note = core_rows::store::Draft::of(row, old_kind.clone(), place(), &"a note");
        apply(&mut w, Batch::new().put(note));
        let version = |major, kind: &'static str| {
            let mut d = first.clone();
            d.version = Version::new(major, 0, 0);
            d.kinds = vec![KindDecl::new(n(kind), n(kind), Shape::Table)];
            d
        };
        let (second, third) = (version(2, "notes.page"), version(3, "notes.sheet"));
        let upgrade = core_pack::catalogue::upgrade(&store.snapshot(), &second, place());
        apply(&mut w, upgrade.expect("an upgrade beside the pin").1);
        let accepted =
            core_pack::catalogue::accept_upgrade(&store.snapshot(), &n("notes"), true, place());
        apply(&mut w, accepted.expect("the upgrade is accepted"));
        let kinds_under = |build: &Declaration| {
            let opened = open_tables_from(&core(), std::slice::from_ref(build), &store.snapshot());
            let opened = opened.expect("the vault opens");
            assert!(opened.left_out.is_empty(), "{:?}", opened.left_out);
            opened.tables.kinds
        };
        for build in [&first, &second, &third] {
            let kinds = kinds_under(build);
            assert!(
                kinds.contains(&n("notes.page")),
                "the pin in force: {}",
                build.version
            );
            assert!(
                !kinds.contains(&n("notes.sheet")),
                "none the Owner has not accepted"
            );
            assert_eq!(
                kinds.owner_of(&old_kind),
                Some(&n("notes")),
                "PK-1: rows remain"
            );
        }
        let removed = core_pack::remove(&store.snapshot(), &n("notes"), place());
        apply(&mut w, removed.expect("removed"));
        let kinds = kinds_under(&second);
        assert!(
            kinds.contains(&n("notes.page")) && kinds.contains(&old_kind),
            "what it leaves"
        );
    }

    #[test]
    fn the_cores_catalogue_row_is_compared_with_the_compiled_core() {
        let (store, _w) = Store::open_in_memory();
        assert_eq!(open_tables_from(&core(), &[], &store.snapshot()).unwrap().core_row, CoreRow::Absent);
        let (store, _w) = store_with_core();
        let older = core_declaration(&[]);
        let opened = open_tables_from(&older, &[], &store.snapshot()).expect("opens");
        assert_eq!(opened.core_row, CoreRow::Other(core().pin()));
    }
}

/// The joins of the bodies and of the read side with Setting and Scope, through the real Gate.
#[cfg(test)]
mod joins_bodies;
#[cfg(test)]
mod tests_round3;
