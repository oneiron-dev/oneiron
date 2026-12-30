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
    /// The notifier (empty: a host lists the asks); a pack fills `checkin.notifier.send` for agents.
    pub const NOTIFIER: Name = core_pack_api::notifier::PORT;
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
    /// Which copies a thing of the Store is kept as (objective 52), declared once by the contract
    /// (`core_pack_api::tier_of::port_decl`) and offered by the Store: the core asks it a page of things and is told a
    /// list of pairs, a packing and a place, for each (`crate::tier_of`). It names no pack and no tier (empty: nobody
    /// answers, and nothing moves).
    pub const TIER_OF: Name = core_pack_api::tier_of::PORT;
}

/// The Setting keys the Gate declares for notions that cannot name `KeyDecl`.
pub mod keys {
    use core_base::register::Name;
    pub const ACCOUNT_SENDERS: Name = Name::new("gate.effect.account_senders");
    pub const EFFECT_NOT_HERE_MAX_AGE_MS: Name = Name::new("gate.effect.not_here.max_age_ms");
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
    /// The one number of memory of this machine's Store (`WriteHandle::hold_pages_under`): the most bytes it holds
    /// of its files of pages (the opened pages, and the first keys and the filter of each file). A number of bytes
    /// in digits, or "free": every page read stays. By default a quarter of the memory the process may use. It
    /// refuses nothing and changes no answer.
    pub const MEMORY_BYTES: Name = Name::new("store.memory_bytes");
    /// The room of this machine's Store (`WriteHandle::keep_within_room`): the most bytes its journal and its files
    /// of pages take at their place. A number of bytes in digits, or "free", the default: the disk's own end. A
    /// write that would pass it is refused with `store.no_room`.
    pub const ROOM_BYTES: Name = Name::new("store.room_bytes");
    /// Old signed acts keep this spelling. Only explicit slot values are translated.
    pub const TRY_LEASE_MS: Name = Name::new("run.try_lease_ms");
    pub const TAKEOVER_MODE: Name = Name::new("run.takeover_mode");
    pub const AWAY_GAP_MS: Name = Name::new("run.away_gap_ms");
    pub const CLOCK_MARGIN_MS: Name = Name::new("run.clock_margin_ms");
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
    /// P10: Governed disclosure profile (`"meet_all_readers"` seed default or `"owner_present_tier_b"`).
    pub const DISCLOSURE_PROFILE: Name = core_scope::KEY_DISCLOSURE_PROFILE;
    /// P10: Governed check-in contributor basis (`"contributors"` seed default or `"acting_only"`).
    pub const CONTRIBUTOR_BASIS: Name = core_scope::KEY_CONTRIBUTOR_BASIS;
    /// P10: Governed wake stranger admission mode (`"hold"` seed default, `"route"`, or `"notify"`).
    pub const WAKE_STRANGER_MODE: Name = core_scope::KEY_WAKE_STRANGER_MODE;
    /// Whether claims written by an outside writer are held as Proposed unless admitted.
    pub const HOLD_OUTSIDE_CLAIMS: Name = core_memory::KEY_HOLD_OUTSIDE_CLAIMS;
    /// N4=B: group-commit batching window in milliseconds (default 250, min 0; 0 = direct/immediate).
    pub const DATA_COMMIT_WINDOW_MS: Name = Name::new("gate.data.commit_window_ms");
    /// N4=B: group-commit dual signature suite policy (`"fast_pq"` or `"dual_slh_dsa"`).
    pub const RECEIPT_SUITE: Name = Name::new("gate.receipt.suite");
    /// N4=B: group-commit batch eligibility policy (`"none"`, `"page_data"`, or `"declared"`).
    pub const RECEIPT_BATCH_ELIGIBILITY: Name = Name::new("gate.receipt.batch_eligibility");
    /// N4=B: receipt proof retention through compaction (`"retain_with_compaction"` or `"explicit_unavailable"`).
    pub const RECEIPT_RETENTION: Name = Name::new("gate.receipt.retention");
    /// N4=B: opt-out switch for optional audit receipts (independent of business idempotency).
    pub const RECEIPT_OPT_OUT: Name = Name::new("gate.receipt.opt_out");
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
    .risky()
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
pub const TRY_LEASE_DEFAULT_MS: i64 = core_run::LEASE_MS_DEFAULT;

/// Need TASK-DEL: each entity kind a pack of this build names with its parent field (`Declaration::parent_fields`),
/// kept only where that pack holds the kind in force (`CoreFacts::parent_fields`).
pub(crate) fn parent_fields(gate: &crate::Gate, tables: &core_pack::Tables) -> Vec<(core_base::register::Name, String)> {
    linked_parent_fields(&gate.compiled, tables)
}

pub(crate) fn linked_parent_fields(
    compiled: &[core_pack_api::Declaration],
    tables: &core_pack::Tables,
) -> Vec<(core_base::register::Name, String)> {
    compiled
        .iter()
        .flat_map(|d| {
            d.parent_fields
                .iter()
                .filter(move |(kind, _)| tables.kinds.owner_of(kind) == Some(&d.name))
        })
        .cloned()
        .collect()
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

/// What `store.memory_bytes` says by default, in the words of its help.
pub const MEMORY_DEFAULT: &str = "a quarter of the memory the process may use";
/// What a Setting of bytes says when it names no number: every page stays, the disk's own end.
pub const FREE: &str = "free";

/// The one number of memory of one machine's Store: a choice about that machine, so its only place is the machine.
/// It refuses no work and changes no answer: with any value the Store reads the same rows.
fn memory_key() -> KeyDecl {
    let (quarter, rule) = (Value::Text(MEMORY_DEFAULT.into()), CompareRule::NotComparable);
    KeyDecl::new(keys::MEMORY_BYTES, quarter.clone(), quarter, rule).at(&[PlaceKind::Machine])
}

/// The room of one machine's Store, at that machine alone. Free by default: a row that cannot be read refuses no
/// write that the disk would take.
fn room_key() -> KeyDecl {
    let (free, rule) = (Value::Text(FREE.into()), CompareRule::NotComparable);
    KeyDecl::new(keys::ROOM_BYTES, free.clone(), free, rule).at(&[PlaceKind::Machine])
}

/// What a Setting of bytes says: so many, "free", or its default (also for a value that is neither and for a row
/// that cannot be read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bytes {
    Most(u64),
    Free,
    Default,
}

/// `key` ([`keys::MEMORY_BYTES`], [`keys::ROOM_BYTES`]) in force at `machine`: that machine's row, else the default.
pub(crate) fn bytes_in_force(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    machine: core_base::fingerprint::Id,
) -> Bytes {
    let at = core_setting::ReadAt {
        machine: Some(machine),
        ..core_setting::ReadAt::vault()
    };
    match core_setting::value_in_force(view, keys, key, &at).map(|in_force| in_force.value) {
        Ok(Value::Text(text)) if text == FREE => Bytes::Free,
        Ok(Value::Text(text)) => text.parse().map_or(Bytes::Default, Bytes::Most),
        _ => Bytes::Default,
    }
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

/// [`core_machine::KEY_MLDSA87_PROVIDER`] in force at `machine`: that machine's row, else the
/// default (`FastPq`); unreadable or unknown values resolve to `RustCrypto` (`ml-dsa` 0.1.2).
pub(crate) fn mldsa87_provider_in_force(
    view: &dyn View,
    keys: &KeyTable,
    machine: core_base::fingerprint::Id,
) -> core_secret::signing::MlDsa87ProviderId {
    let at = core_setting::ReadAt {
        machine: Some(machine),
        ..core_setting::ReadAt::vault()
    };
    match core_setting::value_in_force(view, keys, &core_machine::KEY_MLDSA87_PROVIDER, &at) {
        Ok(in_force) => core_machine::mldsa87_provider_of_value(&in_force.value),
        Err(_) => core_secret::signing::MlDsa87ProviderId::DEFAULT,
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
        .risky()
}

/// The two bounds on large bytes in a body's hands: the smaller is the stricter. Both start absent (no bound by
/// default; a Setting may set one at the vault or on a machine).
pub(crate) fn large_bytes_keys() -> [KeyDecl; 2] {
    use core_decls::setting::{AbsentEnd, ValueType};
    let at = [PlaceKind::Vault, PlaceKind::Machine];
    let one = KeyDecl::new(keys::LARGE_BYTES_ONE_MAX, Value::Absent, Value::Int(1), CompareRule::SmallerIsStricter)
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&at);
    let act = KeyDecl::new(keys::LARGE_BYTES_ACT_MAX, Value::Absent, Value::Int(1), CompareRule::SmallerIsStricter)
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&at);
    [one, act]
}

/// Vault-level switch for holding claims written by `WriterClass::Outside` as Proposed: off by default,
/// `TrueIsStricter`, strictest `true`.
fn hold_outside_claims_key() -> KeyDecl {
    KeyDecl::new(keys::HOLD_OUTSIDE_CLAIMS, Value::Bool(false), Value::Bool(true), CompareRule::TrueIsStricter)
        .at(&[PlaceKind::Vault])
}

/// Checks handed to the table of keys beside the core declarations at every build.
pub(crate) fn supplied_rules() -> Vec<(Name, Name, core_decls::setting::SuppliedRule)> {
    use core_decls::setting::SuppliedRule;
    let mut rules = core_secret::policy::supplied_rules_by_verdict();
    let mode = SuppliedRule {
        no_wider: |a, b| a == b,
        check: |_, value, _| {
            if value.is_some_and(|v| crate::TakeoverMode::from_value(v).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "run.takeover_mode must be peer_or_owner or strict_witness",
                ));
            }
            Ok(())
        },
        check_signed: None,
    };
    let duration = SuppliedRule {
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_int().is_none_or(|n| n < 0)) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "a Home gap or clock margin must be nonnegative milliseconds",
                ));
            }
            Ok(())
        },
        ..mode
    };
    rules.push((CORE, keys::TAKEOVER_MODE, mode));
    rules.push((CORE, keys::AWAY_GAP_MS, duration));
    rules.push((CORE, keys::ACCOUNT_SENDERS, crate::effect::sender_rule()));
    let commit_window = SuppliedRule {
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_int().is_none_or(|n| n < 0)) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "gate.data.commit_window_ms must be nonnegative milliseconds",
                ));
            }
            Ok(())
        },
        ..mode
    };
    let receipt_suite = SuppliedRule {
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(ReceiptSuitePolicy::parse).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "gate.receipt.suite must be fast_pq or dual_slh_dsa",
                ));
            }
            Ok(())
        },
        ..mode
    };
    let batch_eligibility = SuppliedRule {
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(BatchEligibility::parse).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "gate.receipt.batch_eligibility must be none, page_data, or declared",
                ));
            }
            Ok(())
        },
        ..mode
    };
    let receipt_retention = SuppliedRule {
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(ReceiptRetentionPolicy::parse).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "gate.receipt.retention must be retain_with_compaction or explicit_unavailable",
                ));
            }
            Ok(())
        },
        ..mode
    };
    let disclosure_profile = SuppliedRule {
        no_wider: |a, b| {
            match (
                a.as_text()
                    .and_then(|t| core_scope::disclosure::DisclosureProfile::parse(t).ok()),
                b.as_text()
                    .and_then(|t| core_scope::disclosure::DisclosureProfile::parse(t).ok()),
            ) {
                (Some(x), Some(y)) => x.is_no_wider_than(y),
                _ => false,
            }
        },
        check: |_, value, _| {
            if let Some(v) = value {
                let valid = v
                    .as_text()
                    .and_then(|t| core_scope::disclosure::DisclosureProfile::parse(t).ok())
                    .is_some();
                if !valid {
                    return Err(Refusal::new(
                        core_scope::words::DISCLOSURE_PROFILE_INVALID,
                        "scope.disclosure_profile must be meet_all_readers or owner_present_tier_b",
                    ));
                }
            }
            Ok(())
        },
        check_signed: None,
    };
    let contributor_basis = SuppliedRule {
        no_wider: |a, b| {
            match (
                a.as_text().and_then(core_checkin::ContributorBasis::parse),
                b.as_text().and_then(core_checkin::ContributorBasis::parse),
            ) {
                (Some(x), Some(y)) => x.is_no_wider_than(y),
                _ => false,
            }
        },
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(core_checkin::ContributorBasis::parse).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "scope.contributor_basis must be contributors or acting_only",
                ));
            }
            Ok(())
        },
        check_signed: None,
    };
    let wake_stranger_mode = SuppliedRule {
        no_wider: |a, b| a == b,
        check: |_, value, _| {
            if value.is_some_and(|v| v.as_text().and_then(core_scope::WakeStrangerMode::parse).is_none()) {
                return Err(Refusal::new(
                    crate::tick::words::SETTING_UNREADABLE,
                    "scope.wake_stranger_mode must be hold, route, or notify",
                ));
            }
            Ok(())
        },
        check_signed: None,
    };
    rules.push((CORE, keys::DATA_COMMIT_WINDOW_MS, commit_window));
    rules.push((CORE, keys::RECEIPT_SUITE, receipt_suite));
    rules.push((CORE, keys::RECEIPT_BATCH_ELIGIBILITY, batch_eligibility));
    rules.push((CORE, keys::RECEIPT_RETENTION, receipt_retention));
    rules.push((CORE, keys::DISCLOSURE_PROFILE, disclosure_profile));
    rules.push((CORE, keys::CONTRIBUTOR_BASIS, contributor_basis));
    rules.push((CORE, keys::WAKE_STRANGER_MODE, wake_stranger_mode));
    // Machine's keys stand in the core's declaration, so the rules Machine supplies for them are handed in as the core's.
    rules.extend(core_machine::settings::supplied_rules(CORE));
    rules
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

fn disclosure_profile_key() -> KeyDecl {
    KeyDecl::new(
        keys::DISCLOSURE_PROFILE,
        Value::Text("meet_all_readers".into()),
        Value::Text("meet_all_readers".into()),
        CompareRule::OrderedNeverMerged,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::DISCLOSURE_PROFILE)
}

fn contributor_basis_key() -> KeyDecl {
    KeyDecl::new(
        keys::CONTRIBUTOR_BASIS,
        Value::Text("contributors".into()),
        Value::Text("contributors".into()),
        CompareRule::OrderedNeverMerged,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::CONTRIBUTOR_BASIS)
}

fn wake_stranger_mode_key() -> KeyDecl {
    KeyDecl::new(
        keys::WAKE_STRANGER_MODE,
        Value::Text("hold".into()),
        Value::Text("hold".into()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
    .risky()
    .supplied_rule(keys::WAKE_STRANGER_MODE)
}

/// Reads `scope.disclosure_profile` live at the vault; defaults and fails closed to
/// [`core_scope::disclosure::DisclosureProfile::MeetAllReaders`].
pub fn disclosure_profile_in_force(
    view: &dyn View,
    keys: &KeyTable,
) -> core_scope::disclosure::DisclosureProfile {
    use core_scope::disclosure::DisclosureProfile;
    let Ok(in_force) = core_setting::value_in_force(
        view,
        keys,
        &keys::DISCLOSURE_PROFILE,
        &core_setting::ReadAt::vault(),
    ) else {
        return DisclosureProfile::MeetAllReaders;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return DisclosureProfile::MeetAllReaders;
    }
    in_force
        .value
        .as_text()
        .and_then(|t| DisclosureProfile::parse(t).ok())
        .unwrap_or(DisclosureProfile::MeetAllReaders)
}

/// Reads `scope.contributor_basis` live at the vault; defaults and fails closed to
/// [`core_checkin::ContributorBasis::Contributors`].
pub fn contributor_basis_in_force(
    view: &dyn View,
    keys: &KeyTable,
) -> core_checkin::ContributorBasis {
    use core_checkin::ContributorBasis;
    let Ok(in_force) = core_setting::value_in_force(
        view,
        keys,
        &keys::CONTRIBUTOR_BASIS,
        &core_setting::ReadAt::vault(),
    ) else {
        return ContributorBasis::Contributors;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return ContributorBasis::Contributors;
    }
    in_force
        .value
        .as_text()
        .and_then(ContributorBasis::parse)
        .unwrap_or(ContributorBasis::Contributors)
}

/// Reads `scope.wake_stranger_mode` live at `at` (Vault / Project / Circle) without any role
/// switch; defaults and fails closed to [`core_scope::WakeStrangerMode::Hold`].
pub fn wake_stranger_mode_in_force(
    view: &dyn View,
    keys: &KeyTable,
    at: &core_setting::ReadAt,
) -> core_scope::WakeStrangerMode {
    use core_scope::WakeStrangerMode;
    let Ok(in_force) = core_setting::value_in_force(view, keys, &keys::WAKE_STRANGER_MODE, at)
    else {
        return WakeStrangerMode::Hold;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return WakeStrangerMode::Hold;
    }
    in_force
        .value
        .as_text()
        .and_then(WakeStrangerMode::parse)
        .unwrap_or(WakeStrangerMode::Hold)
}

fn validate_p10_policy_value(key: &Name, value: &Value) -> bool {
    if *key == keys::DISCLOSURE_PROFILE {
        value
            .as_text()
            .and_then(|t| core_scope::disclosure::DisclosureProfile::parse(t).ok())
            .is_some()
    } else if *key == keys::CONTRIBUTOR_BASIS {
        value
            .as_text()
            .and_then(core_checkin::ContributorBasis::parse)
            .is_some()
    } else if *key == keys::WAKE_STRANGER_MODE {
        value
            .as_text()
            .and_then(core_scope::WakeStrangerMode::parse)
            .is_some()
    } else {
        false
    }
}

/// Judges a Setting/Grant override for any of the three P10 governed risky Settings
/// (`scope.disclosure_profile`, `scope.contributor_basis`, `scope.wake_stranger_mode`),
/// enforcing BOTH Setting's risky-key authority (`core_setting::may_change`) AND P09's
/// `ValueBound` (`NoWiderThan` / `OneOf` / `Any` over the key's `SuppliedRule` order).
pub fn judge_p10_policy_override(
    keys: &KeyTable,
    key: &Name,
    requested: &Value,
    mark: core_decls::setting::SetBy,
    caller: &core_setting::Caller<'_>,
    grant_bound: Option<&core_decls::setting::ValueBound>,
    policy_revision: u64,
) -> PolicySettingOverrideVerdict {
    use core_setting::ValueBoundRules;

    let Some(decl) = keys.get(key) else {
        return PolicySettingOverrideVerdict::InvalidValue {
            key: key.clone(),
            fallback: Value::Absent,
            policy_revision,
        };
    };
    let fallback = decl.default.clone();
    if policy_revision == 0 {
        return PolicySettingOverrideVerdict::InvalidValue {
            key: key.clone(),
            fallback,
            policy_revision,
        };
    }
    if matches!(requested, Value::Absent) {
        return PolicySettingOverrideVerdict::Allowed {
            key: key.clone(),
            value: fallback,
            origin: PolicyOverrideOrigin::SeedDefault,
            policy_revision,
        };
    }
    if !validate_p10_policy_value(key, requested) {
        return PolicySettingOverrideVerdict::InvalidValue {
            key: key.clone(),
            fallback,
            policy_revision,
        };
    }
    match core_setting::may_change(key, mark, caller) {
        Err(refusal) => PolicySettingOverrideVerdict::Unauthorized {
            key: key.clone(),
            requested: requested.clone(),
            fallback,
            policy_revision,
            refusal,
        },
        Ok(may_change) => {
            if matches!(may_change, core_setting::MayChange::UnderOwnerGrant(_))
                && let Some(bound) = grant_bound
                && !bound.admits(decl, keys.supplied(key), &decl.default, requested)
            {
                return PolicySettingOverrideVerdict::Unauthorized {
                    key: key.clone(),
                    requested: requested.clone(),
                    fallback,
                    policy_revision,
                    refusal: Refusal::new(
                        core_setting::words::BOUND_REFUSED,
                        format!(
                            "grant value bound refuses requested override {requested:?} for {key}"
                        ),
                    ),
                };
            }
            PolicySettingOverrideVerdict::Allowed {
                key: key.clone(),
                value: requested.clone(),
                origin: PolicyOverrideOrigin::SettingOverride(may_change),
                policy_revision,
            }
        }
    }
}

fn scope_part() -> NotionPart {
    let mut p = empty("scope");
    p.part.kinds = core_scope::kinds().into_iter().map(scope_kind).collect();
    p.part.keys = vec![
        model_routes_key(),
        disclosure_profile_key(),
        contributor_basis_key(),
        wake_stranger_mode_key(),
    ];
    p.part.act_powers.extend(owner_open::act_powers_for("scope"));
    p.part.effects = vec![effect(effects::SCOPE)];
    p.part.words.error_words = core_scope::words();
    p.part.words.purposes = purpose_names(&[
        core_scope::log::ChangeId::PURPOSE,
        core_scope::placement::PURPOSE_DERIVATIVE_BINDING,
    ]);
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
    let kept = [compression_key(), memory_key(), room_key()];
    let upkeep = [feed_retention_key(), compaction_threshold_key()].into_iter().chain(kept);
    p.part.keys = core_store::setting_keys().into_iter().chain(upkeep).collect();
    // Objective 52: the port that names which copies a thing is kept as; a pack fills it, the core asks it.
    p.part.ports_offered = vec![core_pack_api::tier_of::port_decl()];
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
    p.part.act_powers.extend(owner_open::act_powers_for("vault"));
    p
}

fn memory_part() -> NotionPart {
    let mut p = empty("memory");
    // Memory's two builders: the rows' kinds and the index's kinds are two lists.
    p.part.kinds = core_memory::kinds(); // the index kinds are in it since Memory's second pass
    p.part.keys = vec![hold_outside_claims_key()];
    p.part.act_powers.extend(owner_open::act_powers_for("memory"));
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
        KeyDecl::new(
            core_people::acts::ROOT_HANDOVER_WAIT_MS,
            Value::Int(24 * 3_600_000),
            Value::Int(72 * 3_600_000),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        invitation_lasts_key(),
        sign_in_changes_risky_settings_key(),
    ];
    p.part.act_powers.extend(owner_open::act_powers_for("people"));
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
    p.part
        .keys
        .push(core_setting::governance_recovery_delay_key());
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
        .collect();
    p.part.act_powers = owner_open::act_powers_for("grant");
    p.part.effects = vec![effect(effects::GRANT)];
    p.part.words.error_words = core_grant::words();
    p.part.words.purposes = purpose_names(&grant_purposes());
    p
}

fn machine_part() -> NotionPart {
    let mut p = empty("machine");
    p.part.kinds = core_machine::kinds();
    p.part.keys = core_machine::settings::setting_keys();
    p.part.act_powers.extend(owner_open::act_powers_for("machine"));
    p.part.effects = vec![effect(effects::MACHINE)];
    p.part.words.error_words = core_machine::words();
    p.part.words.purposes = purpose_names(&pairs_only(core_machine::purposes()));
    p
}

fn project_part() -> NotionPart {
    let mut p = empty("project");
    p.part.kinds = core_project::kinds();
    p.part.keys = core_project::setting_keys();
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
    // Leave the separate executor wait as it was. Keep the old spelling in the table
    // so the fold still understands a signed write or clear of that slot.
    p.part.keys = core_run::keys()
        .into_iter()
        .filter(|k| k.name != core_run::KEY_TAKE_OVER_WAIT_MS)
        .map(|k| {
            if k.name == keys::TAKEOVER_MODE {
                k.supplied_rule(keys::TAKEOVER_MODE)
            } else if k.name == keys::AWAY_GAP_MS || k.name == keys::CLOCK_MARGIN_MS {
                k.supplied_rule(keys::AWAY_GAP_MS)
            } else {
                k
            }
        })
        .collect();
    p.part.keys.push(try_lease_key());
    p.part.effects = vec![effect(effects::RUN)];
    p.part.words.error_words = core_run::words();
    p.part.words.purposes = purpose_names(&run_purposes());
    p
}

fn checkin_part() -> NotionPart {
    let mut p = empty("checkin");
    p.part.kinds = core_checkin::kinds();
    p.part.keys = core_checkin::setting_keys();
    p.part.act_powers.extend(owner_open::act_powers_for("checkin"));
    p.part.jobs = core_checkin::jobs();
    // The nine guarded effects of the floor are the core's names, also the two that "arrive with
    // a pack" (signing; the protected ref): a pack cannot declare a name under `checkin`.
    p.part.effects = core_checkin::GuardedEffect::ALL.iter().map(|g| EffectDecl { name: g.name(), guarded: true }).collect();
    p.part.effects.push(effect(effects::CHECKIN));
    p.part.ports_offered = vec![
        PortDecl::new(ports::SURE_MODEL, Name::new("checkin.typed_question"), Name::new("checkin.typed_answer")),
        core_pack_api::notifier::port_decl(),
    ];
    p.part.words.error_words = core_checkin::words();
    p.part.words.purposes = purpose_names(&pairs_only(core_checkin::purposes()));
    p
}

fn pack_part() -> NotionPart {
    let mut part = core_pack::declaration_part();
    part.act_powers.extend(owner_open::act_powers_for("pack"));
    NotionPart { owner: core_pack::NOTION, part }
}

pub const EFFECT_NOT_HERE_MAX_AGE_DEFAULT_MS: i64 = 600_000;

pub(crate) fn account_senders_key() -> KeyDecl {
    KeyDecl::new(
        keys::ACCOUNT_SENDERS,
        Value::Map(BTreeMap::new()),
        Value::Map(BTreeMap::new()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::ACCOUNT_SENDERS)
}

pub(crate) fn not_here_age_key() -> KeyDecl {
    KeyDecl::new(
        keys::EFFECT_NOT_HERE_MAX_AGE_MS,
        Value::Int(EFFECT_NOT_HERE_MAX_AGE_DEFAULT_MS),
        Value::Int(1),
        CompareRule::SmallerIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Machine])
    .risky()
}

/// Default N4=B group-commit window in milliseconds (`0` = immediate/direct path).
pub const DATA_COMMIT_WINDOW_DEFAULT_MS: i64 = 250;
/// Canonical value for `gate.receipt.suite`: Ed25519+ML-DSA-87 hot + off-path SLH-DSA-SHA2-256s archival.
pub const RECEIPT_SUITE_FAST_PQ: &str = "fast_pq";
/// Canonical value for `gate.receipt.suite`: direct Ed25519+SLH-DSA-SHA2-256s on hot path.
pub const RECEIPT_SUITE_DUAL_SLH_DSA: &str = "dual_slh_dsa";
/// Canonical values for `gate.receipt.batch_eligibility`.
pub const RECEIPT_BATCH_ELIGIBILITY_NONE: &str = "none";
pub const RECEIPT_BATCH_ELIGIBILITY_PAGE_DATA: &str = "page_data";
pub const RECEIPT_BATCH_ELIGIBILITY_DECLARED: &str = "declared";
/// Canonical values for `gate.receipt.retention`.
pub const RECEIPT_RETENTION_WITH_COMPACTION: &str = "retain_with_compaction";
pub const RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE: &str = "explicit_unavailable";

/// N4=B dual signature suite policy (`gate.receipt.suite`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ReceiptSuitePolicy {
    /// Hot path uses Ed25519+ML-DSA-87 with off-path SLH-DSA-SHA2-256s archival signing and
    /// mandatory flush barrier before publish, push, or release (`CL-4=A`).
    FastPq,
    /// Hot path signs directly with Ed25519+SLH-DSA-SHA2-256s.
    DualSlhDsa,
}

impl ReceiptSuitePolicy {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            RECEIPT_SUITE_FAST_PQ => Some(Self::FastPq),
            RECEIPT_SUITE_DUAL_SLH_DSA => Some(Self::DualSlhDsa),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FastPq => RECEIPT_SUITE_FAST_PQ,
            Self::DualSlhDsa => RECEIPT_SUITE_DUAL_SLH_DSA,
        }
    }

    pub const fn hot_suite(self) -> core_secret::DualSuite {
        match self {
            Self::FastPq => core_secret::DualSuite::Ed25519MlDsa87,
            Self::DualSlhDsa => core_secret::DualSuite::Ed25519SlhDsa,
        }
    }

    pub const fn requires_archival_slh_dsa(self) -> bool {
        matches!(self, Self::FastPq)
    }

    pub fn allowed_epoch_suites(self) -> Vec<core_secret::DualSuite> {
        match self {
            Self::FastPq => vec![
                core_secret::DualSuite::Ed25519MlDsa87,
                core_secret::DualSuite::Ed25519SlhDsa,
            ],
            Self::DualSlhDsa => vec![core_secret::DualSuite::Ed25519SlhDsa],
        }
    }
}

/// N4=B batch eligibility policy (`gate.receipt.batch_eligibility`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BatchEligibility {
    None,
    PageData,
    Declared,
}

impl BatchEligibility {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            RECEIPT_BATCH_ELIGIBILITY_NONE => Some(Self::None),
            RECEIPT_BATCH_ELIGIBILITY_PAGE_DATA => Some(Self::PageData),
            RECEIPT_BATCH_ELIGIBILITY_DECLARED => Some(Self::Declared),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => RECEIPT_BATCH_ELIGIBILITY_NONE,
            Self::PageData => RECEIPT_BATCH_ELIGIBILITY_PAGE_DATA,
            Self::Declared => RECEIPT_BATCH_ELIGIBILITY_DECLARED,
        }
    }
}

/// N4=B proof retention policy through compaction (`gate.receipt.retention`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ReceiptRetentionPolicy {
    RetainWithCompaction,
    ExplicitUnavailable,
}

impl ReceiptRetentionPolicy {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            RECEIPT_RETENTION_WITH_COMPACTION => Some(Self::RetainWithCompaction),
            RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE => Some(Self::ExplicitUnavailable),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RetainWithCompaction => RECEIPT_RETENTION_WITH_COMPACTION,
            Self::ExplicitUnavailable => RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE,
        }
    }
}

/// Effective N4=B group-commit policy bound at admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GroupCommitPolicy {
    pub commit_window_ms: u64,
    pub suite: ReceiptSuitePolicy,
    pub eligibility: BatchEligibility,
    pub retention: ReceiptRetentionPolicy,
    pub opt_out: bool,
    pub policy_revision: u64,
    /// True when every governed N4=B Setting slot is cleanly Empty (seed default) or Settled with a valid value.
    pub valid: bool,
}

impl Default for GroupCommitPolicy {
    fn default() -> Self {
        Self {
            commit_window_ms: DATA_COMMIT_WINDOW_DEFAULT_MS as u64,
            suite: ReceiptSuitePolicy::FastPq,
            eligibility: BatchEligibility::PageData,
            retention: ReceiptRetentionPolicy::RetainWithCompaction,
            opt_out: false,
            policy_revision: 1,
            valid: true,
        }
    }
}

/// Origin of an authorized N4=B policy Setting selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyOverrideOrigin {
    SeedDefault,
    SettingOverride(core_setting::MayChange),
}

/// Truthful judgement of a Setting/Grant request to change one of the 5 governed N4=B policy keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicySettingOverrideVerdict {
    Allowed {
        key: Name,
        value: Value,
        origin: PolicyOverrideOrigin,
        policy_revision: u64,
    },
    Unauthorized {
        key: Name,
        requested: Value,
        fallback: Value,
        policy_revision: u64,
        refusal: Refusal,
    },
    InvalidValue {
        key: Name,
        fallback: Value,
        policy_revision: u64,
    },
}

impl PolicySettingOverrideVerdict {
    pub const fn is_authorized(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }

    pub fn effective_value(&self) -> &Value {
        match self {
            Self::Allowed { value, .. } => value,
            Self::Unauthorized { fallback, .. } | Self::InvalidValue { fallback, .. } => fallback,
        }
    }
}

pub(crate) fn data_commit_window_ms_key() -> KeyDecl {
    KeyDecl::new(
        keys::DATA_COMMIT_WINDOW_MS,
        Value::Int(DATA_COMMIT_WINDOW_DEFAULT_MS),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Machine])
    .risky()
    .supplied_rule(keys::DATA_COMMIT_WINDOW_MS)
}

pub(crate) fn receipt_suite_key() -> KeyDecl {
    KeyDecl::new(
        keys::RECEIPT_SUITE,
        Value::Text(RECEIPT_SUITE_FAST_PQ.into()),
        Value::Text(RECEIPT_SUITE_DUAL_SLH_DSA.into()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::RECEIPT_SUITE)
}

pub(crate) fn receipt_batch_eligibility_key() -> KeyDecl {
    KeyDecl::new(
        keys::RECEIPT_BATCH_ELIGIBILITY,
        Value::Text(RECEIPT_BATCH_ELIGIBILITY_PAGE_DATA.into()),
        Value::Text(RECEIPT_BATCH_ELIGIBILITY_NONE.into()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::RECEIPT_BATCH_ELIGIBILITY)
}

pub(crate) fn receipt_retention_key() -> KeyDecl {
    KeyDecl::new(
        keys::RECEIPT_RETENTION,
        Value::Text(RECEIPT_RETENTION_WITH_COMPACTION.into()),
        Value::Text(RECEIPT_RETENTION_WITH_COMPACTION.into()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
    .supplied_rule(keys::RECEIPT_RETENTION)
}

pub(crate) fn receipt_opt_out_key() -> KeyDecl {
    KeyDecl::new(
        keys::RECEIPT_OPT_OUT,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

pub fn n4b_policy_keys() -> [KeyDecl; 5] {
    [
        data_commit_window_ms_key(),
        receipt_suite_key(),
        receipt_batch_eligibility_key(),
        receipt_retention_key(),
        receipt_opt_out_key(),
    ]
}

fn validate_n4b_policy_value(key: &Name, value: &Value) -> bool {
    if *key == keys::DATA_COMMIT_WINDOW_MS {
        value.as_int().is_some_and(|n| n >= 0)
    } else if *key == keys::RECEIPT_SUITE {
        value.as_text().and_then(ReceiptSuitePolicy::parse).is_some()
    } else if *key == keys::RECEIPT_BATCH_ELIGIBILITY {
        value.as_text().and_then(BatchEligibility::parse).is_some()
    } else if *key == keys::RECEIPT_RETENTION {
        value.as_text().and_then(ReceiptRetentionPolicy::parse).is_some()
    } else if *key == keys::RECEIPT_OPT_OUT {
        value.as_bool().is_some()
    } else {
        false
    }
}

/// Judges a Setting/Grant request to configure or override one of the 5 governed N4=B policy
/// Settings, enforcing Setting's risky-key authority contract (`core_setting::may_change`).
pub fn judge_group_policy_override(
    keys: &KeyTable,
    key: &Name,
    requested: &Value,
    mark: core_decls::setting::SetBy,
    caller: &core_setting::Caller<'_>,
    policy_revision: u64,
) -> PolicySettingOverrideVerdict {
    let fallback = keys
        .get(key)
        .map(|decl| decl.default.clone())
        .unwrap_or(Value::Absent);
    if policy_revision == 0 || keys.get(key).is_none() {
        return PolicySettingOverrideVerdict::InvalidValue {
            key: key.clone(),
            fallback,
            policy_revision,
        };
    }
    if matches!(requested, Value::Absent) {
        return PolicySettingOverrideVerdict::Allowed {
            key: key.clone(),
            value: fallback,
            origin: PolicyOverrideOrigin::SeedDefault,
            policy_revision,
        };
    }
    match core_setting::may_change(key, mark, caller) {
        Err(refusal) => PolicySettingOverrideVerdict::Unauthorized {
            key: key.clone(),
            requested: requested.clone(),
            fallback,
            policy_revision,
            refusal,
        },
        Ok(may_change) => {
            if validate_n4b_policy_value(key, requested) {
                PolicySettingOverrideVerdict::Allowed {
                    key: key.clone(),
                    value: requested.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(may_change),
                    policy_revision,
                }
            } else {
                PolicySettingOverrideVerdict::InvalidValue {
                    key: key.clone(),
                    fallback,
                    policy_revision,
                }
            }
        }
    }
}

/// Reads the effective N4=B group-commit policy from Setting slots at the vault (and machine for
/// `gate.data.commit_window_ms`). Unsettled, conflicted, or malformed slots fall back to their
/// strict defaults with `valid = false` and never silently weaken policy.
pub fn group_commit_policy_in_force(
    view: &dyn View,
    keys: &KeyTable,
    machine: Option<core_base::fingerprint::Id>,
    policy_revision: u64,
) -> GroupCommitPolicy {
    use core_setting::{ReadAt, SlotStanding, value_in_force};
    let mut policy = GroupCommitPolicy {
        policy_revision: policy_revision.max(1),
        ..GroupCommitPolicy::default()
    };
    let mut valid = policy_revision >= 1;
    let vault_at = ReadAt::vault();
    let machine_at = ReadAt {
        machine,
        ..ReadAt::vault()
    };
    let clean = |s: SlotStanding| matches!(s, SlotStanding::Empty | SlotStanding::Settled);

    if keys.get(&keys::DATA_COMMIT_WINDOW_MS).is_some() {
        match value_in_force(view, keys, &keys::DATA_COMMIT_WINDOW_MS, &machine_at) {
            Ok(in_force) if clean(in_force.standing) => {
                match in_force.value.as_int().and_then(|n| u64::try_from(n).ok()) {
                    Some(ms) => policy.commit_window_ms = ms,
                    None => {
                        policy.commit_window_ms = 0;
                        valid = false;
                    }
                }
            }
            _ => {
                policy.commit_window_ms = 0;
                valid = false;
            }
        }
    }
    if keys.get(&keys::RECEIPT_SUITE).is_some() {
        match value_in_force(view, keys, &keys::RECEIPT_SUITE, &vault_at) {
            Ok(in_force) if clean(in_force.standing) => {
                match in_force.value.as_text().and_then(ReceiptSuitePolicy::parse) {
                    Some(suite) => policy.suite = suite,
                    None => {
                        policy.suite = ReceiptSuitePolicy::DualSlhDsa;
                        valid = false;
                    }
                }
            }
            _ => {
                policy.suite = ReceiptSuitePolicy::DualSlhDsa;
                valid = false;
            }
        }
    }
    if keys.get(&keys::RECEIPT_BATCH_ELIGIBILITY).is_some() {
        match value_in_force(view, keys, &keys::RECEIPT_BATCH_ELIGIBILITY, &vault_at) {
            Ok(in_force) if clean(in_force.standing) => {
                match in_force.value.as_text().and_then(BatchEligibility::parse) {
                    Some(elig) => policy.eligibility = elig,
                    None => {
                        policy.eligibility = BatchEligibility::None;
                        valid = false;
                    }
                }
            }
            _ => {
                policy.eligibility = BatchEligibility::None;
                valid = false;
            }
        }
    }
    if keys.get(&keys::RECEIPT_RETENTION).is_some() {
        match value_in_force(view, keys, &keys::RECEIPT_RETENTION, &vault_at) {
            Ok(in_force) if clean(in_force.standing) => {
                match in_force.value.as_text().and_then(ReceiptRetentionPolicy::parse) {
                    Some(ret) => policy.retention = ret,
                    None => {
                        policy.retention = ReceiptRetentionPolicy::RetainWithCompaction;
                        valid = false;
                    }
                }
            }
            _ => {
                policy.retention = ReceiptRetentionPolicy::RetainWithCompaction;
                valid = false;
            }
        }
    }
    if keys.get(&keys::RECEIPT_OPT_OUT).is_some() {
        match value_in_force(view, keys, &keys::RECEIPT_OPT_OUT, &vault_at) {
            Ok(in_force) if clean(in_force.standing) => match in_force.value.as_bool() {
                Some(opt_out) => policy.opt_out = opt_out,
                None => {
                    policy.opt_out = false;
                    valid = false;
                }
            },
            _ => {
                policy.opt_out = false;
                valid = false;
            }
        }
    }
    policy.valid = valid;
    policy
}

fn gate_part() -> NotionPart {
    let mut p = empty("gate");
    p.part.kinds = crate::kinds::kinds();
    // The undo-send window (`Undo::ByVerbWithin` names it): Setting declares the key, the Gate owns its name.
    p.part.keys = vec![core_setting::undo_send_window_key(), keep_what_was_sent_key(), awaited_send_wait_key()];
    p.part.keys.extend([account_senders_key(), not_here_age_key()]);
    p.part.keys.extend(n4b_policy_keys());
    p.part.keys.extend(large_bytes_keys());
    // Need N4: the two effects a pack's verb lists to say that a model answers it, or that it compiles a kit.
    p.part.effects = vec![effect(effects::GATE), effect(core_pack_api::body::EFFECT_A_MODEL_ANSWERS), effect(core_pack_api::body::EFFECT_COMPILES_A_KIT)];
    p.part.ports_offered = vec![
        core_pack_api::runner::port_decl(),
        core_pack_api::gate_facts::port_decl(),
    ];
    p.part.forms = core_pack_api::gate_facts::form_decls();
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
        (
            "caller program",
            vec![
                core_pack_api::words::NOT_CALLER_PROGRAM_VERB,
                core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
            ],
        ),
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
    p.part.kinds = vec![crate::core_body::part_b::oauth::kind()];
    p.part.words.error_words = vec![crate::core_body::part_b::oauth::REFUSED];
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
        d.forms.extend(p.forms.iter().cloned());
        d.words.purposes.extend(p.words.purposes.iter().cloned());
        d.words.receipt_words.extend(p.words.receipt_words.iter().cloned());
        d.words.error_words.extend(p.words.error_words.iter().cloned());
        d.words.role_presets.extend(p.words.role_presets.iter().cloned());
        d.grant_asked.powers.extend(p.grant_asked.powers.iter().cloned());
        d.trust_asked.setting_classes.extend(p.trust_asked.setting_classes.iter().cloned());
        d.files.extend(p.files.iter().cloned());
        d.requests.shapes.extend(p.requests.shapes.iter().cloned());
        d.act_powers.extend(p.act_powers.iter().cloned());
    }
    let declared_verbs: BTreeSet<Name> = d.verbs.iter().map(|v| v.name.clone()).collect();
    d.act_powers.retain(|ap| declared_verbs.contains(&ap.verb));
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
    out.extend(d.act_powers.iter().map(|ap| ("act power", ap.power.clone())));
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

/// What a removed pack leaves in the tables: its kinds, so that the Store still carries its rows (PK-1), with how
/// they are cited, and nothing else of it: no verb, no job, no key, no body. The kinds are those of every declaration
/// the row still holds rows of (`core_pack::catalogue::live_held`), then those of the row's pin; each is cited as the
/// newest of those declarations says that says anything of it. A removed row may be a removed candidate's: its pin
/// was never in force, and the rows it is kept for are read by the older declarations it holds.
fn kinds_a_removed_pack_leaves(
    row: &core_pack::catalogue::CatalogueRow,
    live: &BTreeSet<core_pack::ContentHash>,
) -> Result<Option<Declaration>, Refusal> {
    let pin = &row.choice.pin;
    let mut kept = Declaration::new(pin.name.clone(), pin.version.clone());
    let mut said = Vec::new();
    for hash in live.iter().chain(row.pin_in_force().as_ref().map(|p| &p.hash)) {
        let decl = row.declaration(hash)?;
        for kind in decl.kinds {
            if !kept.kinds.iter().any(|k| k.name == kind.name) {
                kept.kinds.push(kind);
            }
        }
        said.push((decl.version, decl.cited));
    }
    said.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    for (kind, citation) in said.into_iter().flat_map(|(_, cited)| cited) {
        if !kept.cited.iter().any(|(k, _)| *k == kind) {
            kept.cited.push((kind, citation));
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
    use core_rows::store::{PURPOSE_LAST_USE, PURPOSE_MARKER, PURPOSE_ROW_VERSION};
    vec![PURPOSE_ROW_VERSION, PURPOSE_MARKER, PURPOSE_LAST_USE]
}
fn memory_purposes() -> Vec<Purpose> {
    let mut v = vec![core_rows::memory::EntityId::PURPOSE, core_rows::memory::RecordId::PURPOSE, core_memory::shapes::ClaimId::PURPOSE];
    v.extend_from_slice(core_memory::index::INDEX_PURPOSES);
    v
}
fn grant_purposes() -> Vec<Purpose> {
    vec![
        core_grant::GrantId::PURPOSE,
        core_grant::PactId::PURPOSE,
        core_grant::PassId::PURPOSE,
        core_grant::BindingId::PURPOSE,
        core_grant::circles::STARTER,
        core_grant::circles::REVISION,
    ]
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
    all.extend(crate::meter::purposes());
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
    add(
        "scope",
        vec![
            core_scope::log::ChangeId::PURPOSE,
            core_scope::placement::PURPOSE_DERIVATIVE_BINDING,
        ],
    );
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
    let lists: [(&'static str, &[Name]); 9] = [
        ("secret", core_secret::acts::ACT_KINDS),
        ("vault", core_vault::ACT_KINDS),
        ("people", core_people::ACT_KINDS),
        ("setting", core_setting::ACT_KINDS),
        ("grant", core_grant::ACT_KINDS),
        ("machine", core_machine::ACT_KINDS),
        ("replica", core_replica::notion::ACT_KINDS),
        ("pack", &[core_pack::ACT_INSTALL, core_pack::ACT_BATCH_ONCE_CLOSE]),
        ("checkin", core_checkin::ACT_KINDS),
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
///    that links another declaration of it changes no kind before the Owner accepts that one
///    (how a kind is cited is the build's word at once: `model_subjects::cited`);
/// 3. each of them that fits is taken, in name order, until no more fits; one that clashes or
///    names what nobody declares is left out with its refusal and the vault still opens (PK-5).
pub fn open_tables_from(
    core: &Declaration,
    compiled: &[Declaration],
    catalogue: &dyn View,
) -> Result<OpenedTables, Refusal> {
    open_tables_from_judged(core, compiled, catalogue, |row| {
        core_pack::catalogue::live_held(catalogue, row)
    })
}

/// [`open_tables_from`], with each catalogue row's live held declarations judged by `live_held_of`
/// (e.g. `core_pack::catalogue::live_held(&read.snapshot, row)` on the whole snapshot before
/// narrowing, PK-1) so rebuilding tables over an act's overlay reads catalogue rows from
/// `catalogue` without scanning held rows through a narrowed view.
pub fn open_tables_from_judged(
    core: &Declaration,
    compiled: &[Declaration],
    catalogue: &dyn View,
    mut live_held_of: impl FnMut(
        &core_pack::catalogue::CatalogueRow,
    ) -> Result<BTreeSet<core_pack::ContentHash>, Refusal>,
) -> Result<OpenedTables, Refusal> {
    let of_the_build = put_together(core, compiled)?;
    check_core_purposes()?;

    let (rows, unreadable) = core_pack::read_catalogue(catalogue);
    let mut core_row = CoreRow::Absent;
    let mut pending: Vec<Declaration> = Vec::new();
    let mut left_out: Vec<(Pin, Refusal)> = Vec::new();
    let mut no_pin_in_force = Vec::new();
    let mut kept_kinds: Vec<(Name, KindDecl)> = Vec::new();
    // How the declarations the rows hold cite their kinds, for a kind that no declaration in use declares.
    let mut cited_by_held: Vec<model_subjects::Held> = Vec::new();
    // Each compiled pack the catalogue has installed, with the kinds its row puts in force.
    let mut catalogue_kinds: BTreeMap<Name, Vec<KindDecl>> = BTreeMap::new();
    // The texts the packs in force ship, each as the pin in force declares it: never as the build does.
    let mut texts = core_pack::files::text::Texts::default();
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
            match live_held_of(&row).and_then(|live| kinds_a_removed_pack_leaves(&row, &live)) {
                Ok(kept) => pending.extend(kept),
                Err(refusal) => left_out.push((row.choice.pin.clone(), refusal)),
            }
            continue;
        }
        // PK-1 for every other state: the kinds of each declaration the row still holds rows of are fed to the
        // Store, apart from the declaration used for dispatch (a candidate that holds an older live declaration,
        // an active row that holds one). A row whose held declarations do not read feeds none and is told.
        match live_held_of(&row).and_then(|live| {
            live.iter()
                .map(|hash| row.declaration(hash))
                .collect::<Result<Vec<_>, _>>()
        }) {
            Ok(held) => {
                for decl in held {
                    cited_by_held.push((name.clone(), decl.version, decl.cited));
                    kept_kinds.extend(decl.kinds.into_iter().map(|kind| (name.clone(), kind)));
                }
            }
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
            Ok(decl) if decl.pin() == pin => {
                if row.state == PackState::Active {
                    texts.take_in(&decl);
                }
                pending.push(decl);
            }
            Ok(_) => left_out.push((
                pin,
                Refusal::new(core_pack::words::NOT_PROVED, format!("the declaration the catalogue holds for {name} is not the pin in force")),
            )),
            Err(refusal) => left_out.push((pin, refusal)),
        }
    }
    // A compiled pack's declaration in force gives its kinds alone, and how it cites one the build's no longer declares;
    // the rest of it is the build's.
    let (of_compiled, mut pending): (Vec<Declaration>, Vec<Declaration>) = pending
        .into_iter()
        .partition(|d| catalogue_kinds.contains_key(&d.name));
    for d in of_compiled {
        cited_by_held.push((d.name.clone(), d.version, d.cited));
        catalogue_kinds.insert(d.name, d.kinds);
    }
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
    tables.cited = model_subjects::cited(compiled.iter().chain(&taken), cited_by_held, catalogue);
    tables.texts = texts;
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
    use core_rows::store::{Batch, Change, Draft, Stamp};
    use core_store::{Store, WriteHandle};

    const P: Purpose = Purpose::new("test.gate.tables");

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
    fn the_core_declaration_keeps_the_oauth_ledger_and_refusal() {
        use crate::core_body::part_b::oauth;
        let core = core();
        assert!(core.kinds.contains(&oauth::kind()));
        assert!(core.words.error_words.contains(&oauth::REFUSED));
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

    // Guards against a stored default that does not fit keeping preset powers for every role.
    #[test]
    fn a_stored_default_of_the_role_table_that_does_not_fit_the_key_folds_as_the_strictest() {
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core(), &[], &store.snapshot()).expect("the tables of the core alone");
        let keys = &tables.keys;
        apply(&mut w, core_setting::first_commit(keys));
        let key = core_grant::KEY_ROLE_TABLE;
        let in_force = |store: &Store| core_setting::value_in_force(&store.snapshot(), keys, &key, &core_setting::ReadAt::vault()).expect("the role table reads").value;
        assert_eq!(in_force(&store), core_grant::default_role_table(), "the accepted default is in force");
        let Value::Map(mut rows) = core_grant::default_role_table() else { panic!("the role table is a map") };
        let Some(Value::List(powers)) = rows.values_mut().next() else { panic!("a role's powers are a list") };
        powers.push(powers[0].clone());
        let row = core_setting::DefaultRow { key: key.clone(), value: Value::Map(rows) };
        let draft = core_rows::store::Draft::of(core_setting::default_row_key(&key), core_setting::KIND_DEFAULT, core_setting::store_place(&core_setting::SettingPlace::Vault), &row);
        apply(&mut w, Batch::new().put(draft));
        assert_eq!(in_force(&store), Value::Map(BTreeMap::new()), "no role holds a power");
    }

    /// Machine's `machine.agent_reach_default` stands in the core's tables with the rule Machine supplies, handed in as
    /// the core's: its default is in force at the vault, and a set of any word but its two is refused.
    #[test]
    fn the_agent_reach_default_takes_its_two_words_alone_in_the_cores_tables() {
        let (store, mut w) = Store::open_in_memory();
        let tables =
            build_tables(&core(), &[], &store.snapshot()).expect("the tables of the core alone");
        let (keys, key) = (&tables.keys, core_machine::KEY_AGENT_REACH_DEFAULT);
        assert!(keys.supplied(&key).is_some(), "Machine's rule is handed in");
        apply(&mut w, core_setting::first_commit(keys));
        let at_vault = core_setting::ReadAt::vault();
        let in_force = core_setting::value_in_force(&store.snapshot(), keys, &key, &at_vault)
            .expect("the key reads");
        assert_eq!(
            in_force.value,
            Value::Text("any_admitted_machine".into()),
            "the accepted default is in force"
        );
        let set = |word: &str| {
            core_setting::set(
                &store.snapshot(),
                keys,
                &key,
                core_setting::SettingPlace::Vault,
                Value::Text(word.into()),
            )
        };
        refused(set("everywhere"), core_machine::words::AGENT_REACH_DEFAULT_UNKNOWN);
        set("named_only").expect("one of the two words");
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
        for k in [
            keys::TRY_LEASE_MS,
            core_run::KEY_LEASE_MS,
            keys::TAKEOVER_MODE,
            keys::AWAY_GAP_MS,
            keys::CLOCK_MARGIN_MS,
            keys::COMPACTION_THRESHOLD_BYTES,
            keys::RECOVERY_WAIT_MS,
            keys::INVITATION_LASTS_MS,
            keys::FEED_RETENTION_MS,
            keys::DATA_COMMIT_WINDOW_MS,
            keys::RECEIPT_SUITE,
            keys::RECEIPT_BATCH_ELIGIBILITY,
            keys::RECEIPT_RETENTION,
            keys::RECEIPT_OPT_OUT,
        ] {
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

    // Loss: a sign-in alone, or a member with ordinary powers, switches sign-in-alone risky changes on.
    #[test]
    fn sign_in_changes_risky_settings_is_a_risky_setting() {
        let (store, _w) = Store::open_in_memory();
        let tables = build_tables(&core(), &[], &store.snapshot()).expect("the tables of the core alone");
        let key = &keys::SIGN_IN_CHANGES_RISKY_SETTINGS;
        let mark = core_setting::mark_in_force(&store.snapshot(), &tables.keys, key).expect("the mark reads");
        assert_eq!(mark, core_decls::setting::SetBy::Risky, "the key is declared risky");
        let nobody = core_setting::Caller { is_owner: false, owner_grants: &[] };
        let refused = core_setting::may_change(key, mark, &nobody).expect_err("no Owner and no Grant naming the key");
        assert_eq!(refused.word, core_setting::words::RISKY_NEEDS_OWNER, "{refused}");
        let grant = Id::of(P, &[b"the grant"]);
        let named = [core_setting::OwnerGrant { grant, keys: vec![key.clone()] }];
        let under = core_setting::Caller { is_owner: false, owner_grants: &named };
        assert_eq!(core_setting::may_change(key, mark, &under), Ok(core_setting::MayChange::UnderOwnerGrant(grant)), "a Grant naming the key changes it");
        let owner = core_setting::Caller { is_owner: true, owner_grants: &[] };
        assert_eq!(core_setting::may_change(key, mark, &owner), Ok(core_setting::MayChange::Owner), "the Owner changes it");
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
    fn p19_policy_seeds_authorized_overrides_and_unauthorized_attempts() {
        use core_decls::setting::SetBy;
        use core_setting::{Caller, MayChange, OwnerGrant, SettingPlace};

        let core = core_decl().expect("core declaration validates with 5 N4=B settings");
        core_pack::validate(&core).expect("core_pack::validate passes");
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
        apply(&mut w, core_setting::first_commit(&tables.keys));

        // 1. Seed defaults: all 5 governed keys exist, are risky, under `gate.`, with exact defaults.
        let expected_seeds: [(Name, Value); 5] = [
            (keys::DATA_COMMIT_WINDOW_MS, Value::Int(250)),
            (keys::RECEIPT_SUITE, Value::Text("fast_pq".into())),
            (keys::RECEIPT_BATCH_ELIGIBILITY, Value::Text("page_data".into())),
            (keys::RECEIPT_RETENTION, Value::Text("retain_with_compaction".into())),
            (keys::RECEIPT_OPT_OUT, Value::Bool(false)),
        ];
        for (key, seed) in &expected_seeds {
            assert!(key.is_under(&n("gate")), "key {key} sits under gate.");
            let decl = tables.keys.get(key).expect("declared");
            assert_eq!(decl.set_by, SetBy::Risky, "{key} must be risky");
            assert_eq!(&decl.default, seed, "{key} default");
            let in_force = core_setting::value_in_force(
                &store.snapshot(),
                &tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .expect("seed reads");
            assert_eq!(&in_force.value, seed, "{key} seed in force");
        }
        let seeded = group_commit_policy_in_force(&store.snapshot(), &tables.keys, None, 1);
        assert_eq!(
            seeded,
            GroupCommitPolicy {
                commit_window_ms: 250,
                suite: ReceiptSuitePolicy::FastPq,
                eligibility: BatchEligibility::PageData,
                retention: ReceiptRetentionPolicy::RetainWithCompaction,
                opt_out: false,
                policy_revision: 1,
                valid: true,
            }
        );

        // 2. Unauthorized caller: refused on every one of the 5 risky keys; effective value stays seed default.
        let unauth_caller = Caller {
            is_owner: false,
            owner_grants: &[],
        };
        let overrides: [(Name, Value); 5] = [
            (keys::DATA_COMMIT_WINDOW_MS, Value::Int(0)),
            (keys::RECEIPT_SUITE, Value::Text("dual_slh_dsa".into())),
            (keys::RECEIPT_BATCH_ELIGIBILITY, Value::Text("declared".into())),
            (keys::RECEIPT_RETENTION, Value::Text("explicit_unavailable".into())),
            (keys::RECEIPT_OPT_OUT, Value::Bool(true)),
        ];
        for ((key, requested), (_, seed)) in overrides.iter().zip(&expected_seeds) {
            let verdict = judge_group_policy_override(
                &tables.keys,
                key,
                requested,
                SetBy::Risky,
                &unauth_caller,
                1,
            );
            assert!(!verdict.is_authorized(), "unauthorized attempt refused for {key}");
            assert_eq!(verdict.effective_value(), seed, "fallback stays seed for {key}");
            match verdict {
                PolicySettingOverrideVerdict::Unauthorized { refusal, .. } => {
                    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
                }
                other => panic!("expected Unauthorized for {key}, got {other:?}"),
            }
        }
        // Grant naming an unrelated key is ALSO unauthorized.
        let wrong_grant_id = Id::of(P, &[b"wrong-grant"]);
        let wrong_grants = [OwnerGrant {
            grant: wrong_grant_id,
            keys: vec![keys::KEEP_WHAT_WAS_SENT],
        }];
        let wrong_grant_caller = Caller {
            is_owner: false,
            owner_grants: &wrong_grants,
        };
        for (key, requested) in &overrides {
            let verdict = judge_group_policy_override(
                &tables.keys,
                key,
                requested,
                SetBy::Risky,
                &wrong_grant_caller,
                1,
            );
            assert!(!verdict.is_authorized(), "unrelated grant refused for {key}");
        }

        // 3. Authorized Owner override AND authorized Owner Grant override (naming the key).
        let owner_caller = Caller {
            is_owner: true,
            owner_grants: &[],
        };
        for (i, (key, requested)) in overrides.iter().enumerate() {
            let owner_verdict = judge_group_policy_override(
                &tables.keys,
                key,
                requested,
                SetBy::Risky,
                &owner_caller,
                2,
            );
            assert!(owner_verdict.is_authorized());
            assert_eq!(
                owner_verdict,
                PolicySettingOverrideVerdict::Allowed {
                    key: key.clone(),
                    value: requested.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(MayChange::Owner),
                    policy_revision: 2,
                }
            );
            let grant_id = Id::of(P, &[b"grant", &(i as u64).to_le_bytes()]);
            let grants = [OwnerGrant {
                grant: grant_id,
                keys: vec![key.clone()],
            }];
            let grant_caller = Caller {
                is_owner: false,
                owner_grants: &grants,
            };
            let grant_verdict = judge_group_policy_override(
                &tables.keys,
                key,
                requested,
                SetBy::Risky,
                &grant_caller,
                2,
            );
            assert_eq!(
                grant_verdict,
                PolicySettingOverrideVerdict::Allowed {
                    key: key.clone(),
                    value: requested.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(MayChange::UnderOwnerGrant(grant_id)),
                    policy_revision: 2,
                }
            );
            let batch = core_setting::set(
                &store.snapshot(),
                &tables.keys,
                key,
                SettingPlace::Vault,
                requested.clone(),
            )
            .expect("authorized valid value writes");
            apply(&mut w, batch);
        }

        let overridden = group_commit_policy_in_force(&store.snapshot(), &tables.keys, None, 2);
        assert_eq!(
            overridden,
            GroupCommitPolicy {
                commit_window_ms: 0,
                suite: ReceiptSuitePolicy::DualSlhDsa,
                eligibility: BatchEligibility::Declared,
                retention: ReceiptRetentionPolicy::ExplicitUnavailable,
                opt_out: true,
                policy_revision: 2,
                valid: true,
            }
        );

        // 4. Invalid values rejected even by Owner (no silent downgrade / substitution).
        let bad_cases: [(Name, Value); 4] = [
            (keys::DATA_COMMIT_WINDOW_MS, Value::Int(-5)),
            (keys::RECEIPT_SUITE, Value::Text("classical_only".into())),
            (keys::RECEIPT_BATCH_ELIGIBILITY, Value::Text("everything".into())),
            (keys::RECEIPT_RETENTION, Value::Text("silently_fake".into())),
        ];
        for (key, bad_val) in bad_cases {
            let verdict = judge_group_policy_override(
                &tables.keys,
                &key,
                &bad_val,
                SetBy::Risky,
                &owner_caller,
                3,
            );
            assert!(
                matches!(verdict, PolicySettingOverrideVerdict::InvalidValue { .. }),
                "invalid value {bad_val:?} for {key} must be rejected, got {verdict:?}"
            );
            assert!(
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &key,
                    SettingPlace::Vault,
                    bad_val,
                )
                .is_err(),
                "supplied rule must refuse invalid value for {key}"
            );
        }
    }

    #[test]
    fn p10_disclosure_profile_meets_all_present_readers_with_ordered_risky_bounds_and_tier_b_opt_in() {
        use core_decls::setting::{SetBy, ValueBound};
        use core_rows::scope::{Axis, ScopeValue, Sight, Window, level};
        use core_scope::audience::Shown;
        use core_scope::disclosure::{
            Clamp, DisclosureProfile, DisclosureSurface, Presence, PresentReader, ReaderClass, Tier,
        };
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_setting::{Caller, MayChange, OwnerGrant, SettingPlace};

        let core = core_decl().expect("core declaration validates with P10 settings");
        core_pack::validate(&core).expect("core_pack::validate passes");
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
        w.set_kinds(kinds_for_store(&tables)).expect("set kinds");
        apply(&mut w, core_setting::first_commit(&tables.keys));

        // 1. Seed default is `meet_all_readers`, ordered risky Vault key.
        assert_eq!(
            disclosure_profile_in_force(&store.snapshot(), &tables.keys),
            DisclosureProfile::MeetAllReaders
        );
        let invalid_err = core_setting::set(
            &store.snapshot(),
            &tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text("allow_everything".into()),
        )
        .expect_err("invalid disclosure profile value must fail");
        assert_eq!(
            invalid_err.word,
            core_scope::words::DISCLOSURE_PROFILE_INVALID
        );

        // 2. Unauthorized switch and ordered ValueBound violation are both blocked.
        let unauth = Caller {
            is_owner: false,
            owner_grants: &[],
        };
        let blocked_unauth = judge_p10_policy_override(
            &tables.keys,
            &keys::DISCLOSURE_PROFILE,
            &Value::Text("owner_present_tier_b".into()),
            SetBy::Risky,
            &unauth,
            None,
            1,
        );
        assert!(!blocked_unauth.is_authorized());
        assert_eq!(
            blocked_unauth.effective_value(),
            &Value::Text("meet_all_readers".into())
        );

        let grant_id = Id::of(P, &[b"p10-disc-grant"]);
        let grants = [OwnerGrant {
            grant: grant_id,
            keys: vec![keys::DISCLOSURE_PROFILE],
        }];
        let grantee = Caller {
            is_owner: false,
            owner_grants: &grants,
        };
        let tight_bound = ValueBound::NoWiderThan(Value::Text("meet_all_readers".into()));
        let blocked_bound = judge_p10_policy_override(
            &tables.keys,
            &keys::DISCLOSURE_PROFILE,
            &Value::Text("owner_present_tier_b".into()),
            SetBy::Risky,
            &grantee,
            Some(&tight_bound),
            1,
        );
        assert!(
            matches!(
                blocked_bound,
                PolicySettingOverrideVerdict::Unauthorized { ref refusal, .. }
                    if refusal.word == core_setting::words::BOUND_REFUSED
            ),
            "NoWiderThan(meet_all_readers) must block owner_present_tier_b, got {blocked_bound:?}"
        );

        let wide_bound = ValueBound::NoWiderThan(Value::Text("owner_present_tier_b".into()));
        let allowed_grant = judge_p10_policy_override(
            &tables.keys,
            &keys::DISCLOSURE_PROFILE,
            &Value::Text("owner_present_tier_b".into()),
            SetBy::Risky,
            &grantee,
            Some(&wide_bound),
            2,
        );
        assert_eq!(
            allowed_grant,
            PolicySettingOverrideVerdict::Allowed {
                key: keys::DISCLOSURE_PROFILE,
                value: Value::Text("owner_present_tier_b".into()),
                origin: PolicyOverrideOrigin::SettingOverride(MayChange::UnderOwnerGrant(grant_id)),
                policy_revision: 2,
            }
        );

        // 3. Family + work readers + Owner + agent caller + filtered-out passive observer.
        let world_id = Id::of(P, &[b"p10-disc-world"]);
        let whole = Place::whole_world(world_id);
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"family"])),
            ..whole
        };
        let work_place = Place {
            facet: Axis::One(Id::of(P, &[b"work"])),
            ..whole
        };
        let shared_place = Place {
            relationship: Axis::One(Id::of(P, &[b"shared-room"])),
            ..whole
        };

        let owner_id = Id::of(P, &[b"owner"]);
        let agent_id = Id::of(P, &[b"agent"]);
        let family_id = Id::of(P, &[b"family-reader"]);
        let work_id = Id::of(P, &[b"work-reader"]);
        let observer_id = Id::of(P, &[b"filtered-observer"]);

        let owner_scope = ScopeValue {
            reader: owner_id,
            at: Moment(50),
            sights: vec![Sight {
                place: whole,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        let agent_scope = ScopeValue {
            reader: agent_id,
            at: Moment(50),
            sights: vec![Sight {
                place: whole,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        let family_scope = ScopeValue {
            reader: family_id,
            at: Moment(50),
            sights: vec![
                Sight {
                    place: family_place,
                    window: Window::ALWAYS,
                    floor: level::PRIVATE,
                },
                Sight {
                    place: shared_place,
                    window: Window::ALWAYS,
                    floor: level::PRIVATE,
                },
            ],
        };
        let work_scope = ScopeValue {
            reader: work_id,
            at: Moment(50),
            sights: vec![
                Sight {
                    place: work_place,
                    window: Window::ALWAYS,
                    floor: level::PRIVATE,
                },
                Sight {
                    place: shared_place,
                    window: Window::ALWAYS,
                    floor: level::PRIVATE,
                },
            ],
        };
        // Filtered-out passive transport observer with empty scope must NOT distort the meet.
        let filtered_observer = PresentReader {
            scope: ScopeValue::nothing(observer_id, Moment(50)),
            class: ReaderClass::FilteredOut,
            is_owner: false,
        };
        let present = vec![
            PresentReader {
                scope: owner_scope.clone(),
                class: ReaderClass::Present,
                is_owner: true,
            },
            PresentReader {
                scope: family_scope.clone(),
                class: ReaderClass::Present,
                is_owner: false,
            },
            PresentReader {
                scope: work_scope.clone(),
                class: ReaderClass::Present,
                is_owner: false,
            },
            filtered_observer,
        ];

        // 4. Default `meet_all_readers`: strict intersection across ALL four surfaces.
        let default_profile = disclosure_profile_in_force(&store.snapshot(), &tables.keys);
        let default_clamp = Clamp::for_present_readers(&agent_scope, &present, default_profile);
        assert_eq!(default_clamp.presence, Presence::OwnerWithOthers);
        assert!(!default_clamp.presence_notice());

        for surface in [
            DisclosureSurface::RowRead,
            DisclosureSurface::DerivedResult,
            DisclosureSurface::ViewerRead,
            DisclosureSurface::StreamRevalidation,
        ] {
            let shared_b = default_clamp.admits_row(
                surface,
                Tier::B,
                &shared_place,
                Moment(10),
                level::PRIVATE,
            );
            let fam_b = default_clamp.admits_row(
                surface,
                Tier::B,
                &family_place,
                Moment(10),
                level::PRIVATE,
            );
            let work_b = default_clamp.admits_row(
                surface,
                Tier::B,
                &work_place,
                Moment(10),
                level::PRIVATE,
            );
            let fam_a = default_clamp.admits_row(
                surface,
                Tier::A,
                &family_place,
                Moment(10),
                level::PRIVATE,
            );
            assert!(shared_b.admitted && !shared_b.presence_notice, "{surface:?}: shared ok");
            assert!(!fam_b.admitted, "{surface:?}: family-only withheld under meet_all_readers");
            assert!(!work_b.admitted, "{surface:?}: work-only withheld under meet_all_readers");
            assert!(!fam_a.admitted, "{surface:?}: Tier A withheld under meet_all_readers");
        }
        assert!(
            !default_clamp
                .admits_derived(
                    DisclosureSurface::DerivedResult,
                    &[
                        (Tier::B, shared_place, Moment(10), level::PRIVATE),
                        (Tier::B, family_place, Moment(10), level::PRIVATE),
                    ],
                )
                .admitted
        );
        assert!(
            !crate::call::nested::view_read::enforce_viewer_read_disclosure(
                &default_clamp,
                Tier::B,
                &family_place,
                Moment(10),
                level::PRIVATE,
            )
            .admitted
        );

        // 5. Authorized Setting override to `owner_present_tier_b`: Tier B visible WITH presence
        //    notice across all 4 surfaces, while Tier A remains strictly withheld everywhere.
        apply(
            &mut w,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &keys::DISCLOSURE_PROFILE,
                SettingPlace::Vault,
                Value::Text("owner_present_tier_b".into()),
            )
            .expect("authorized setting write"),
        );
        let live_opt_in = disclosure_profile_in_force(&store.snapshot(), &tables.keys);
        assert_eq!(live_opt_in, DisclosureProfile::OwnerPresentTierB);
        let opt_in_clamp = Clamp::for_present_readers(&agent_scope, &present, live_opt_in);
        assert_eq!(opt_in_clamp.presence, Presence::OwnerWithOthers);
        assert!(opt_in_clamp.presence_notice());

        for surface in [
            DisclosureSurface::RowRead,
            DisclosureSurface::DerivedResult,
            DisclosureSurface::ViewerRead,
            DisclosureSurface::StreamRevalidation,
        ] {
            let fam_b = opt_in_clamp.admits_row(
                surface,
                Tier::B,
                &family_place,
                Moment(10),
                level::PRIVATE,
            );
            let work_b = opt_in_clamp.admits_row(
                surface,
                Tier::B,
                &work_place,
                Moment(10),
                level::PRIVATE,
            );
            let fam_a = opt_in_clamp.admits_row(
                surface,
                Tier::A,
                &family_place,
                Moment(10),
                level::PRIVATE,
            );
            assert!(
                fam_b.admitted && fam_b.presence_notice,
                "{surface:?}: Tier B visible with presence notice under owner_present_tier_b"
            );
            assert!(work_b.admitted && work_b.presence_notice);
            assert!(
                !fam_a.admitted && !fam_a.presence_notice,
                "{surface:?}: Tier A MUST remain withheld even under owner_present_tier_b"
            );
        }
        let viewer_fam_b = crate::call::nested::view_read::enforce_viewer_read_disclosure(
            &opt_in_clamp,
            Tier::B,
            &family_place,
            Moment(10),
            level::PRIVATE,
        );
        assert!(viewer_fam_b.admitted && viewer_fam_b.presence_notice);
        let viewer_fam_a = crate::call::nested::view_read::enforce_viewer_read_disclosure(
            &opt_in_clamp,
            Tier::A,
            &family_place,
            Moment(10),
            level::PRIVATE,
        );
        assert!(!viewer_fam_a.admitted);

        // 6. Drive `enforce_stream_revalidation` DIRECTLY on a real ReadState:
        //    - Under `owner_present_tier_b` with Owner + Family + Work + Agent present:
        //      Tier B row in `family_place` (readable by Owner, not Work) succeeds with
        //      `presence_notice == true`, while Tier A row is REFUSED and Owner-absent Tier B is REFUSED.
        //    - Tightening `scope.disclosure_profile` back to `meet_all_readers`, pausing an agent's
        //      Grant, or passing a mismatched `destination_place` immediately fails with
        //      `scope.audience_revoked` and zero private circle label leaks.
        {
            use core_decls::grant::{GrantKind, Holder, Reach, powers};
            use core_gate_read::folded::Folded;
            use core_gate_read::types::{ReadState, Times};
            use core_people::{PeoplePart, PersonId, PersonKind};
            use core_rows::replica::CopyState;

            let owner_p = PersonId(owner_id);
            let family_p = PersonId(family_id);
            let work_p = PersonId(work_id);
            let agent_p = PersonId(agent_id);

            let mut people = PeoplePart::default();
            for hp in [owner_p, family_p, work_p] {
                people.admit(hp, PersonKind::Human);
            }
            people.admit(agent_p, PersonKind::Agent);
            let (_, first_grant_batch) = core_grant::rows::first_commit(
                owner_p,
                Vec::new(),
                [0; 32],
                &whole,
                Id::of(P, &[b"stream-rcpt"]),
                &people,
            )
            .expect("first grants");
            apply(&mut w, first_grant_batch);
            let g_agent = core_grant::Grant::new(
                core_grant::GrantId(Id::of(P, &[b"stream-agent-grant"])),
                Holder::person(agent_p),
                None,
                [powers::READ].into_iter().collect(),
                Reach::At(shared_place),
                core_grant::Giver::Person(owner_p),
                None,
                GrantKind::Ordinary,
            );
            let g_family = core_grant::Grant::new(
                core_grant::GrantId(Id::of(P, &[b"stream-family-grant"])),
                Holder::person(family_p),
                None,
                [powers::READ].into_iter().collect(),
                Reach::At(family_place),
                core_grant::Giver::Person(owner_p),
                None,
                GrantKind::Ordinary,
            );
            let g_work = core_grant::Grant::new(
                core_grant::GrantId(Id::of(P, &[b"stream-work-grant"])),
                Holder::person(work_p),
                None,
                [powers::READ].into_iter().collect(),
                Reach::At(work_place),
                core_grant::Giver::Person(owner_p),
                None,
                GrantKind::Ordinary,
            );
            let mut extra_batch = Batch::new();
            for extra in [g_agent.clone(), g_family, g_work] {
                let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, extra.id.0);
                let row = core_grant::rows::GrantRow::Vault {
                    grant: extra,
                    state: core_grant::GrantState::Standing,
                };
                extra_batch = extra_batch.put(Draft::of(
                    key,
                    core_grant::rows::KIND_GRANT,
                    whole,
                    &row,
                ));
            }
            apply(&mut w, extra_batch);
            let (grant_part, _) = core_grant::rows::part_from_rows(&store.snapshot());

            let room_id = Id::of(P, &[b"stream-room"]);
            let owner_actor = core_scope::Actor {
                who: owner_id,
                kind: core_scope::ActorKind::Human,
            };
            let room = RoomRoster::make(
                room_id,
                shared_place,
                RoomRoles::shipped(),
                &owner_actor,
                Moment(1),
            )
            .unwrap()
            .roster
            .add(&owner_actor, family_id, History::Full, None, Moment(2))
            .unwrap()
            .roster
            .add(&owner_actor, work_id, History::Full, None, Moment(3))
            .unwrap()
            .roster
            .add(&owner_actor, agent_id, History::Full, None, Moment(4))
            .unwrap()
            .roster;
            apply(
                &mut w,
                Batch::new()
                    .put(Draft::new(
                        RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                        core_scope::KIND_ROOM_ROSTER,
                        shared_place,
                        room.to_bytes(),
                    ))
                    .put(core_grant::access::last_use_row(
                        g_agent.id,
                        Moment(50),
                        &whole,
                    )),
            );
            apply(
                &mut w,
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
                    SettingPlace::Vault,
                    Value::Int(20),
                )
                .expect("set pause_after"),
            );

            let make_read = |snap: core_store::Snapshot, rec_ms: u64| {
                let mut folded = Folded::empty();
                folded.people = people.clone().into();
                folded.grant = grant_part.clone().into();
                folded.refresh_role_table(&snap, &tables.keys);
                folded.store_seq = snap.seq();
                ReadState {
                    snapshot: snap,
                    folded: std::sync::Arc::new(folded),
                    tables: std::sync::Arc::new(tables.clone()),
                    verbs: std::sync::Arc::new(core_gate_read::verbs::VerbTable::default()),
                    copy: CopyState {
                        storage: Id::of(P, &[b"stream-copy"]),
                        joined: true,
                    },
                    machine: Id::of(P, &[b"stream-mach"]),
                    times: Times {
                        recording: Moment(rec_ms),
                        authority: Moment(55),
                    },
                }
            };
            let rt = core_grant::default_role_table();
            let read_opt_in = make_read(store.snapshot(), 55);
            let projected_opt_in = core_gate_read::judge::project_audience(
                &read_opt_in,
                &shared_place,
                &[],
                live_opt_in,
            );
            let fam_shown_b = Shown {
                row: Id::of(P, &[b"fam-tier-b-row"]),
                place: family_place,
                written: Moment(10),
                level: level::PRIVATE,
            };
            let fam_shown_a = Shown {
                row: Id::of(P, &[b"fam-tier-a-row"]),
                place: family_place,
                written: Moment(10),
                level: level::RESTRICTED,
            };
            let shared_shown = Shown {
                row: Id::of(P, &[b"shared-row"]),
                place: shared_place,
                written: Moment(10),
                level: level::PRIVATE,
            };

            // (a) `enforce_stream_revalidation` under `owner_present_tier_b`:
            //     Tier B row in `family_place` (unreadable by Work) SUCCEEDS with `presence_notice == true`.
            let (bound_b, verdict_b) =
                crate::call::nested::view_read::enforce_stream_revalidation(
                    &read_opt_in,
                    &projected_opt_in,
                    &shared_place,
                    &[],
                    &rt,
                    &[],
                    &[fam_shown_b],
                    &opt_in_clamp,
                    Tier::B,
                )
                .expect(
                    "owner_present_tier_b stream revalidation must admit Owner-readable Tier B",
                );
            assert_eq!(bound_b.destination, room_id);
            assert!(verdict_b.admitted && verdict_b.presence_notice);

            // Tier A row in `family_place` is STILL refused.
            let err_a = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_opt_in,
                &projected_opt_in,
                &shared_place,
                &[],
                &rt,
                &[],
                &[fam_shown_a],
                &opt_in_clamp,
                Tier::A,
            )
            .expect_err("owner_present_tier_b stream revalidation must STILL refuse Tier A row");
            assert_eq!(err_a.word, core_scope::words::AUDIENCE_WIDER);

            // (b) Mismatched `destination_place` fails immediately with `scope.audience_revoked`.
            let other_place = Place {
                relationship: Axis::One(Id::of(P, &[b"other-stream-room"])),
                ..whole
            };
            let err_dest = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_opt_in,
                &projected_opt_in,
                &other_place,
                &[],
                &rt,
                &[],
                &[shared_shown],
                &opt_in_clamp,
                Tier::B,
            )
            .expect_err("mismatched destination_place must fail with scope.audience_revoked");
            assert_eq!(err_dest.word, core_scope::words::AUDIENCE_REVOKED);

            // (c) Pausing the agent reader's Grant fails immediately with `scope.audience_revoked`.
            let read_paused = make_read(store.snapshot(), 80);
            let err_paused = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_paused,
                &projected_opt_in,
                &shared_place,
                &[],
                &rt,
                &[],
                &[fam_shown_b],
                &opt_in_clamp,
                Tier::B,
            )
            .expect_err(
                "pausing a reader's Grant must fail stream revalidation with audience_revoked",
            );
            assert_eq!(err_paused.word, core_scope::words::AUDIENCE_REVOKED);

            // (d) Tightening `scope.disclosure_profile` back to `meet_all_readers` immediately
            //     invalidates `projected_opt_in` (`scope.audience_revoked`), and a fresh
            //     `meet_all_readers` projection refuses `fam_shown_b` (`scope.audience_wider`).
            apply(
                &mut w,
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &keys::DISCLOSURE_PROFILE,
                    SettingPlace::Vault,
                    Value::Text("meet_all_readers".into()),
                )
                .expect("tighten back to meet_all_readers"),
            );
            let read_tight = make_read(store.snapshot(), 56);
            let err_tight_stale = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_tight,
                &projected_opt_in,
                &shared_place,
                &[],
                &rt,
                &[],
                &[fam_shown_b],
                &opt_in_clamp,
                Tier::B,
            )
            .expect_err("tightening disclosure_profile must invalidate stale projection");
            assert_eq!(err_tight_stale.word, core_scope::words::AUDIENCE_REVOKED);

            let projected_tight = core_gate_read::judge::project_audience(
                &read_tight,
                &shared_place,
                &[],
                DisclosureProfile::MeetAllReaders,
            );
            let err_tight_fam = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_tight,
                &projected_tight,
                &shared_place,
                &[],
                &rt,
                &[],
                &[fam_shown_b],
                &default_clamp,
                Tier::B,
            )
            .expect_err("meet_all_readers stream revalidation must refuse non-shared Tier B row");
            assert_eq!(err_tight_fam.word, core_scope::words::AUDIENCE_WIDER);

            // Shared row still validates cleanly under `meet_all_readers`.
            let (_, shared_verdict) = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_tight,
                &projected_tight,
                &shared_place,
                &[],
                &rt,
                &[],
                &[shared_shown],
                &default_clamp,
                Tier::B,
            )
            .expect("shared row validates cleanly under meet_all_readers");
            assert!(shared_verdict.admitted && !shared_verdict.presence_notice);

            // (e) Owner-absent room under `owner_present_tier_b` STILL refuses non-shared Tier B!
            apply(
                &mut w,
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &keys::DISCLOSURE_PROFILE,
                    SettingPlace::Vault,
                    Value::Text("owner_present_tier_b".into()),
                )
                .expect("re-enable owner_present_tier_b"),
            );
            let no_owner_room_id = Id::of(P, &[b"no-owner-stream-room"]);
            let no_owner_place = Place {
                relationship: Axis::One(no_owner_room_id),
                ..whole
            };
            let family_actor = core_scope::Actor {
                who: family_id,
                kind: core_scope::ActorKind::Human,
            };
            let no_owner_room = RoomRoster::make(
                no_owner_room_id,
                no_owner_place,
                RoomRoles::shipped(),
                &family_actor,
                Moment(1),
            )
            .unwrap()
            .roster
            .add(&family_actor, work_id, History::Full, None, Moment(2))
            .unwrap()
            .roster;
            apply(
                &mut w,
                Batch::new().put(Draft::new(
                    RowKey::by_id(core_scope::TABLE_ROOM, no_owner_room_id),
                    core_scope::KIND_ROOM_ROSTER,
                    no_owner_place,
                    no_owner_room.to_bytes(),
                )),
            );
            let read_no_owner = make_read(store.snapshot(), 57);
            let proj_no_owner = core_gate_read::judge::project_audience(
                &read_no_owner,
                &no_owner_place,
                &[],
                DisclosureProfile::OwnerPresentTierB,
            );
            let no_owner_clamp = Clamp::for_present_readers(
                &agent_scope,
                &[
                    PresentReader {
                        scope: family_scope.clone(),
                        class: ReaderClass::Present,
                        is_owner: false,
                    },
                    PresentReader {
                        scope: work_scope.clone(),
                        class: ReaderClass::Present,
                        is_owner: false,
                    },
                ],
                DisclosureProfile::OwnerPresentTierB,
            );
            let err_no_owner = crate::call::nested::view_read::enforce_stream_revalidation(
                &read_no_owner,
                &proj_no_owner,
                &no_owner_place,
                &[],
                &rt,
                &[],
                &[fam_shown_b],
                &no_owner_clamp,
                Tier::B,
            )
            .expect_err(
                "Owner-absent room must refuse non-shared Tier B under owner_present_tier_b",
            );
            assert_eq!(err_no_owner.word, core_scope::words::AUDIENCE_WIDER);
        }

        // 7. Drive a REAL live viewer read (`Gate::call` -> `CoreCalls::read_as_viewer` ->
        //    `view_read::read` -> `enforce_viewer_read_disclosure`) end-to-end!
        {
            use crate::Gate;
            use crate::core_body::part_a::scope::{
                ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd,
            };
            use crate::core_body::part_b::people::{
                ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
            };
            use crate::open::{OpenArgs, Start, StoreAt, vault_place};
            use crate::tick::TickBudget;
            use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
            use core_memory::shapes::{KIND_RECORD, TABLE_RECORD};
            use core_pack_api::{
                ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
                HookOutcome, HookPoint, Pin, ShownTo, VerbDecl, Version,
            };
            use core_people::{PersonKind, Presented};
            use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
            use core_secret::Keystore;
            use std::sync::Arc;

            const VPACK: Name = Name::new("p10viewer");
            const VOUTER: Name = Name::new("p10viewer.outer");
            const VINNER: Name = Name::new("p10viewer.inner");
            const VFORM: Name = Name::new("p10viewer.form");
            const VNOT_VIS: Name = Name::new("p10viewer.not_visible");

            let mut vdecl = Declaration::new(VPACK, Version::new(1, 0, 0));
            vdecl.body = BodyForm::Compiled;
            let mut outer_decl = VerbDecl::read(VOUTER, VFORM, VFORM);
            outer_decl.shows_to = ShownTo::Input {
                people: true,
                contacts: false,
            };
            vdecl.verbs = vec![outer_decl, VerbDecl::read(VINNER, VFORM, VFORM)];
            vdecl.runs_caller_program = vec![VOUTER];
            vdecl.words.error_words = vec![VNOT_VIS];

            struct LiveViewerBody {
                pin: Pin,
            }
            impl CompiledBody for LiveViewerBody {
                fn pin(&self) -> Pin {
                    self.pin.clone()
                }
                fn call(
                    &self,
                    name: &Name,
                    _cx: &ActContext,
                    view: &dyn View,
                    input: &[u8],
                    core: &dyn CoreCalls,
                ) -> Result<Answer, Refusal> {
                    if *name == VOUTER {
                        let frame: ActInput = postcard::from_bytes(input)
                            .map_err(|_| Refusal::new(VNOT_VIS, "bad outer frame"))?;
                        let inner_frame = ActInput {
                            args: frame.args,
                            ..ActInput::default()
                        };
                        let vr = core.read_as_viewer(&VINNER, &inner_frame.encode())?;
                        Ok(Answer {
                            output: vr.output,
                            ..Answer::default()
                        })
                    } else if *name == VINNER {
                        let frame: ActInput = postcard::from_bytes(input)
                            .map_err(|_| Refusal::new(VNOT_VIS, "bad frame"))?;
                        let key: RowKey = postcard::from_bytes(&frame.args)
                            .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                        let row = view
                            .get(&key)
                            .ok_or_else(|| Refusal::new(VNOT_VIS, "row not visible"))?;
                        Ok(Answer {
                            output: row.body,
                            ..Answer::default()
                        })
                    } else {
                        Err(Refusal::new(VNOT_VIS, "unknown verb"))
                    }
                }
                fn hook(
                    &self,
                    _: &Name,
                    _: &ActContext,
                    _: &dyn View,
                    _: &HookPoint,
                ) -> Result<Vec<HookOutcome>, Refusal> {
                    Ok(Vec::new())
                }
            }

            let dir = tempfile::tempdir().expect("tempdir");
            let mut gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(dir.path().join("vault")),
                keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
                compiled: vec![vdecl.clone()],
                bodies: vec![Arc::new(LiveViewerBody { pin: vdecl.pin() })],
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: Times {
                    recording: Moment(1_000),
                    authority: Moment(1_000),
                },
            })
            .expect("gate opens");
            let owner_key = gate.signing_key.expect("owner key");
            let owner_person = gate.folded.owners()[0];
            let mut seq = 2_000u64;

            let call_owner = |gate: &mut Gate,
                              seq: &mut u64,
                              verb: Name,
                              place: Place,
                              input_frame: ActInput|
             -> CallAnswer {
                *seq += 10;
                let t = Times {
                    recording: Moment(*seq),
                    authority: Moment(*seq),
                };
                let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
                let msg = gate.challenge_for(cid, t).message();
                let req = CallReq {
                    call: cid,
                    verb,
                    input: input_frame.encode(),
                    presented: Presented::Key {
                        key: gate.keystore.public(&owner_key).expect("pub"),
                        signature: gate
                            .keystore
                            .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                            .expect("sig"),
                    },
                    for_whom: None,
                    place,
                };
                gate.call(req, t)
            };

            // Install viewer pack.
            let inst = call_owner(
                &mut gate,
                &mut seq,
                core_pack::verbs::INSTALL,
                vault_place(),
                ActInput {
                    args: vdecl.encode(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
            seq += 10;
            let _ = gate.tick(
                Times {
                    recording: Moment(seq),
                    authority: Moment(seq),
                },
                TickBudget::default(),
            );

            // Admit a non-Owner guest and add them to a mixed room at `live_room_place`.
            let inv_out = match call_owner(
                &mut gate,
                &mut seq,
                INVITE,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InviteArgs {
                        kind: PersonKind::Human,
                        label: "guest".into(),
                        lasts: 60_000,
                        by_link: false,
                        asks_account: false,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("invite failed: {other:?}"),
            };
            let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
            let acc = call_owner(
                &mut gate,
                &mut seq,
                ACCEPT,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InvitationArgs {
                        invitation: invited.invitation,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");

            let live_whole = vault_place();
            let live_room_place = Place {
                relationship: Axis::One(Id::of(P, &[b"live-viewer-room"])),
                ..live_whole
            };
            let live_family_place = Place {
                facet: Axis::One(Id::of(P, &[b"live-viewer-family"])),
                ..live_whole
            };
            let mk_out = match call_owner(
                &mut gate,
                &mut seq,
                MAKE_ROOM,
                live_whole,
                ActInput {
                    place: Some(live_room_place),
                    args: postcard::to_allocvec(&Nothing).unwrap(),
                    ..ActInput::default()
                },
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("make_room failed: {other:?}"),
            };
            let live_room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
            let add_ans = call_owner(
                &mut gate,
                &mut seq,
                ADD_TO_ROOM,
                live_whole,
                ActInput {
                    place: Some(live_room_place),
                    args: postcard::to_allocvec(&RoomAdd {
                        room: live_room_id,
                        who: invited.person.0,
                        history: History::Full,
                        role: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(add_ans, CallAnswer::Done { .. }), "add_to_room: {add_ans:?}");

            // Seed three real stored rows: shared room Tier B, family-only Tier B, family-only Tier A.
            let write_live_rec = |gate: &mut Gate, tag: &str, place: Place, band: u8| -> RowKey {
                let rk = RowKey::by_id(TABLE_RECORD, Id::of(P, &[tag.as_bytes()]));
                let body = postcard::to_allocvec(&RecordBody {
                    text: tag.to_string(),
                    fields: BTreeMap::new(),
                    writer: Writer {
                        id: owner_person.0,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: band,
                    occurred: None,
                })
                .unwrap();
                let stamp = Stamp {
                    who: owner_person.0,
                    when: Moment(2_050),
                    basis: Id::of(P, &[b"live-rec", tag.as_bytes()]),
                    machine: gate.machine,
                };
                let committed = gate
                    .writer
                    .handle
                    .apply(Change::from_batch(
                        Batch::new().put(Draft::new(rk.clone(), KIND_RECORD, place, body)),
                        &stamp,
                    ))
                    .expect("write live record");
                let snap = gate.store.snapshot();
                let t = Times {
                    recording: Moment(2_050),
                    authority: Moment(2_050),
                };
                let folded = gate
                    .with_mldsa87(|| {
                        crate::open::fold_at_open(
                            &snap,
                            &crate::folded::FoldContext {
                                tables: &gate.tables,
                                times: t,
                                machine: gate.machine,
                                copy: &gate.copy,
                            },
                        )
                    })
                    .expect("refold after live record");
                gate.folded = std::sync::Arc::new(folded);
                std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
                rk
            };
            let rk_shared =
                write_live_rec(&mut gate, "live-shared-b", live_room_place, level::PRIVATE);
            let rk_fam_b =
                write_live_rec(&mut gate, "live-family-b", live_family_place, level::PRIVATE);
            let rk_fam_a =
                write_live_rec(&mut gate, "live-family-a", live_family_place, level::RESTRICTED);

            let mixed_room_audience = vec![
                core_pack_api::Audience::Person(owner_person.0),
                core_pack_api::Audience::Person(invited.person.0),
            ];
            let guest_only_audience = vec![core_pack_api::Audience::Person(invited.person.0)];

            // (a) Under default `meet_all_readers`: admits shared row, refuses family Tier B.
            let vr_shared = call_owner(
                &mut gate,
                &mut seq,
                VOUTER,
                live_room_place,
                ActInput {
                    args: postcard::to_allocvec(&rk_shared).unwrap(),
                    audience: mixed_room_audience.clone(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(vr_shared, CallAnswer::Done { .. }),
                "live viewer read under meet_all_readers must admit shared row, got {vr_shared:?}"
            );
            let vr_fam_b_default = call_owner(
                &mut gate,
                &mut seq,
                VOUTER,
                live_room_place,
                ActInput {
                    args: postcard::to_allocvec(&rk_fam_b).unwrap(),
                    audience: mixed_room_audience.clone(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(vr_fam_b_default, CallAnswer::Refused { .. }),
                "meet_all_readers must refuse family Tier B row, got {vr_fam_b_default:?}"
            );

            // (b) Flip `scope.disclosure_profile` live to `owner_present_tier_b`:
            //     live viewer read now ADMITS family Tier B (Owner present in room),
            //     while `NarrowedView` withholds family Tier A BEFORE `VINNER` runs!
            let opt_in_set = core_setting::set(
                &gate.store.snapshot(),
                &gate.tables.keys,
                &keys::DISCLOSURE_PROFILE,
                SettingPlace::Vault,
                Value::Text("owner_present_tier_b".into()),
            )
            .expect("set live owner_present_tier_b");
            let opt_committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    opt_in_set,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(seq + 5),
                        basis: Id::of(P, &[b"set-opt-in"]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply live owner_present_tier_b");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(seq + 5),
                authority: Moment(seq + 5),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold after live disclosure profile");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = opt_committed.seq;

            let vr_fam_b_opt = call_owner(
                &mut gate,
                &mut seq,
                VOUTER,
                live_room_place,
                ActInput {
                    args: postcard::to_allocvec(&rk_fam_b).unwrap(),
                    audience: mixed_room_audience.clone(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(vr_fam_b_opt, CallAnswer::Done { .. }),
                "owner_present_tier_b must admit Tier B with Owner present, got {vr_fam_b_opt:?}"
            );
            let vr_fam_a_opt = call_owner(
                &mut gate,
                &mut seq,
                VOUTER,
                live_room_place,
                ActInput {
                    args: postcard::to_allocvec(&rk_fam_a).unwrap(),
                    audience: mixed_room_audience,
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(
                    vr_fam_a_opt,
                    CallAnswer::Refused { ref refusal, .. }
                        if refusal.word == VNOT_VIS
                ),
                "owner_present_tier_b NarrowedView must withhold Tier A before VINNER runs (returning VNOT_VIS), got {vr_fam_a_opt:?}"
            );
            // Owner leaves `live_room_place` so only Guest remains present: now even under
            // `owner_present_tier_b`, live viewer read must refuse family Tier B (`Owner` absent).
            let leave_ans = call_owner(
                &mut gate,
                &mut seq,
                LEAVE_ROOM,
                live_whole,
                ActInput {
                    place: Some(live_room_place),
                    args: postcard::to_allocvec(&live_room_id).unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(leave_ans, CallAnswer::Done { .. }),
                "leave_room failed: {leave_ans:?}"
            );
            let vr_fam_b_no_owner = call_owner(
                &mut gate,
                &mut seq,
                VOUTER,
                live_room_place,
                ActInput {
                    args: postcard::to_allocvec(&rk_fam_b).unwrap(),
                    audience: guest_only_audience,
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(vr_fam_b_no_owner, CallAnswer::Refused { .. }),
                "owner_present_tier_b must refuse Tier B when Owner absent: {vr_fam_b_no_owner:?}"
            );
        }
    }

    #[test]
    fn p10_open_point_registry_area_filters_memberships_and_reads_stranger_mode_live() {
        use core_decls::grant::{Holder, Reach, powers};
        use core_gate_read::folded::Folded;
        use core_gate_read::judge::dispatch_open_point;
        use core_gate_read::types::{ReadState, Times};
        use core_people::{PeoplePart, PersonId, PersonKind};
        use core_rows::replica::CopyState;
        use core_rows::scope::Axis;
        use core_scope::{
            ALIAS_WAKE_STRANGER_MODE, AreaMembershipInput, CircleLabelVisibility, OpenPoint,
            OpenPointDecision, OpenPointRegistry, WakeStrangerMode,
        };
        use core_setting::SettingPlace;

        let core = core_decl().expect("core declaration validates");
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
        w.set_kinds(kinds_for_store(&tables)).expect("set kinds");
        apply(&mut w, core_setting::first_commit(&tables.keys));

        let world_id = Id::of(P, &[b"op-world"]);
        let whole = Place::whole_world(world_id);
        let area_a = Place {
            project: Axis::One(Id::of(P, &[b"proj-a"])),
            ..whole
        };
        let area_b = Place {
            project: Axis::One(Id::of(P, &[b"proj-b"])),
            ..whole
        };

        let owner_p = PersonId(Id::of(P, &[b"op-owner"]));
        let member_p = PersonId(Id::of(P, &[b"op-member"]));
        let unauth_p = PersonId(Id::of(P, &[b"op-unauth"]));
        let stranger_p = PersonId(Id::of(P, &[b"op-stranger"]));

        let mut people = PeoplePart::default();
        for p in [owner_p, member_p, unauth_p, stranger_p] {
            people.admit(p, PersonKind::Human);
        }
        let (grant, _) = core_grant::rows::first_commit(
            owner_p,
            Vec::new(),
            [0; 32],
            &whole,
            Id::of(P, &[b"rcpt"]),
            &people,
        )
        .expect("first grants");

        let make_read = |snap: core_store::Snapshot| {
            let mut folded = Folded::empty();
            folded.people = people.clone().into();
            folded.grant = grant.clone().into();
            folded.refresh_role_table(&snap, &tables.keys);
            folded.store_seq = snap.seq();
            ReadState {
                snapshot: snap,
                folded: std::sync::Arc::new(folded),
                tables: std::sync::Arc::new(tables.clone()),
                verbs: std::sync::Arc::new(core_gate_read::verbs::VerbTable::default()),
                copy: CopyState {
                    storage: Id::of(P, &[b"copy"]),
                    joined: true,
                },
                machine: Id::of(P, &[b"mach"]),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            }
        };

        let secret_label = "PRIVATE_THERAPY_CIRCLE_NEVER_LEAK";
        let raw_memberships = vec![
            AreaMembershipInput {
                circle_id: Id::of(P, &[b"circle-private-a"]),
                area: area_a,
                subject: member_p.0,
                label: secret_label.to_string(),
                visibility: CircleLabelVisibility::Private,
                active: true,
            },
            AreaMembershipInput {
                circle_id: Id::of(P, &[b"circle-member-a"]),
                area: area_a,
                subject: member_p.0,
                label: "ProjectA-Core".to_string(),
                visibility: CircleLabelVisibility::MemberList,
                active: true,
            },
            // Unrelated area_b membership must be filtered out when dispatching at area_a.
            AreaMembershipInput {
                circle_id: Id::of(P, &[b"circle-other-area-b"]),
                area: area_b,
                subject: member_p.0,
                label: "OtherProjectSecret".to_string(),
                visibility: CircleLabelVisibility::MemberList,
                active: true,
            },
        ];

        let registry = OpenPointRegistry::new();
        for pt in OpenPoint::ALL {
            assert!(registry.supports(pt));
        }

        // 1. Dispatch all 4 open points for authorized Owner at area_a:
        //    only area_a memberships are included (area_b filtered out); Owner sees private label.
        let read0 = make_read(store.snapshot());
        let (ctx_owner, dec_checkin) = dispatch_open_point(
            &read0,
            &registry,
            OpenPoint::Checkin,
            area_a,
            Some(member_p.0),
            Some(Holder::person(owner_p)),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert_eq!(
            ctx_owner.memberships.len(),
            2,
            "area_b membership must be filtered out"
        );
        assert!(
            ctx_owner
                .memberships
                .iter()
                .all(|m| m.area == area_a && m.label.as_deref() != Some("OtherProjectSecret"))
        );
        assert!(
            ctx_owner
                .memberships
                .iter()
                .any(|m| m.label.as_deref() == Some(secret_label)),
            "authorized Owner inspect context retains private circle label"
        );
        assert_eq!(
            dec_checkin,
            OpenPointDecision::Checkin {
                effective_memberships: 2,
                require_ask: false,
            }
        );

        let (ctx_mention, dec_mention) = dispatch_open_point(
            &read0,
            &registry,
            OpenPoint::MentionIntent,
            area_a,
            Some(member_p.0),
            Some(Holder::person(unauth_p)),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        // Unauthorized viewer MUST NOT receive the private circle label (or non-member list label).
        assert!(
            ctx_mention
                .memberships
                .iter()
                .all(|m| m.label.is_none()),
            "unauthorized viewer must see zero private circle labels"
        );
        assert!(matches!(
            dec_mention,
            OpenPointDecision::MentionIntent { admitted: true, ref matched_circles }
                if matched_circles.len() == 2
        ));

        let (_, dec_phone_member) = dispatch_open_point(
            &read0,
            &registry,
            OpenPoint::PhoneReach,
            area_a,
            Some(member_p.0),
            Some(Holder::person(unauth_p)),
            false,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(matches!(
            dec_phone_member,
            OpenPointDecision::PhoneReach { reachable: true, .. }
        ));
        let (_, dec_phone_stranger) = dispatch_open_point(
            &read0,
            &registry,
            OpenPoint::PhoneReach,
            area_a,
            Some(stranger_p.0),
            Some(Holder::person(stranger_p)),
            true,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(matches!(
            dec_phone_stranger,
            OpenPointDecision::PhoneReach { reachable: false, .. }
        ));

        // 2. Stranger `wake.admit` reads `scope.wake_stranger_mode` live without a role switch:
        //    seed default is `hold`, flips live to `route` at Vault and `notify` at Circle.
        let (ctx_hold, dec_hold) = dispatch_open_point(
            &read0,
            &registry,
            OpenPoint::WakeAdmit,
            area_a,
            Some(stranger_p.0),
            Some(Holder::person(owner_p)),
            true, // stranger unconditionally strips private labels even if viewer were passed
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert!(
            ctx_hold.memberships.iter().all(|m| m.label.is_none()),
            "stranger context must NEVER contain private circle labels"
        );
        assert_eq!(
            dec_hold,
            OpenPointDecision::WakeAdmit {
                mode: WakeStrangerMode::Hold,
                admitted: false,
                routed: false,
                notified: false,
            }
        );

        // Live flip at Vault: hold -> route (no role switch involved).
        apply(
            &mut w,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &keys::WAKE_STRANGER_MODE,
                SettingPlace::Vault,
                Value::Text("route".into()),
            )
            .expect("set vault wake_stranger_mode=route"),
        );
        let read_route = make_read(store.snapshot());
        let (_, dec_route) = dispatch_open_point(
            &read_route,
            &registry,
            OpenPoint::WakeAdmit,
            area_a,
            Some(stranger_p.0),
            None,
            true,
            &raw_memberships,
            None,
            &BTreeMap::new(),
        );
        assert_eq!(
            dec_route,
            OpenPointDecision::WakeAdmit {
                mode: WakeStrangerMode::Route,
                admitted: false,
                routed: true,
                notified: false,
            }
        );

        // Live flip at Circle: route -> notify (overrides Vault cleanly for this Circle).
        let circle_slot = SettingPlace::Circle(Id::of(P, &[b"circle-private-a"]));
        apply(
            &mut w,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &keys::WAKE_STRANGER_MODE,
                circle_slot.clone(),
                Value::Text("notify".into()),
            )
            .expect("set circle wake_stranger_mode=notify"),
        );
        let read_notify = make_read(store.snapshot());
        let (_, dec_notify) = dispatch_open_point(
            &read_notify,
            &registry,
            OpenPoint::WakeAdmit,
            area_a,
            Some(stranger_p.0),
            None,
            true,
            &raw_memberships,
            Some(&circle_slot),
            &BTreeMap::new(),
        );
        assert_eq!(
            dec_notify,
            OpenPointDecision::WakeAdmit {
                mode: WakeStrangerMode::Notify,
                admitted: false,
                routed: false,
                notified: true,
            }
        );

        // 3. Conflicted, corrupt/unreadable, or invalid-value Circle slots for
        //    `scope.wake_stranger_mode` MUST fail closed to `WakeStrangerMode::Hold` immediately
        //    (NEVER falling through to Vault/Project "route" or "notify"!).
        for vault_val in ["route", "notify"] {
            apply(
                &mut w,
                core_setting::set(
                    &store.snapshot(),
                    &tables.keys,
                    &keys::WAKE_STRANGER_MODE,
                    SettingPlace::Vault,
                    Value::Text(vault_val.into()),
                )
                .expect("set vault wake_stranger_mode"),
            );
            let circle_key =
                core_setting::value_row_key(&keys::WAKE_STRANGER_MODE, &circle_slot);

            // (a) Conflicted Circle slot (`SlotStanding::Conflict`) fails closed to Hold.
            let conflicted_row = core_setting::ValueRow {
                key: keys::WAKE_STRANGER_MODE,
                place: circle_slot.clone(),
                value: core_setting::RowValue::Set(Value::Text("notify".into())),
                standing: core_setting::SlotStanding::Conflict,
            };
            apply(
                &mut w,
                Batch::new().put(Draft::of(
                    circle_key.clone(),
                    core_setting::KIND_VALUE,
                    whole,
                    &conflicted_row,
                )),
            );
            let read_conflict = make_read(store.snapshot());
            assert_eq!(
                core_gate_read::judge::wake_stranger_mode_in_force(
                    &read_conflict,
                    &area_a,
                    Some(&circle_slot),
                ),
                WakeStrangerMode::Hold,
                "conflicted Circle slot must fail closed to Hold even when Vault is {vault_val}"
            );
            let (_, dec_conflict) = dispatch_open_point(
                &read_conflict,
                &registry,
                OpenPoint::WakeAdmit,
                area_a,
                Some(stranger_p.0),
                None,
                true,
                &raw_memberships,
                Some(&circle_slot),
                &BTreeMap::new(),
            );
            assert_eq!(
                dec_conflict,
                OpenPointDecision::WakeAdmit {
                    mode: WakeStrangerMode::Hold,
                    admitted: false,
                    routed: false,
                    notified: false,
                }
            );

            // (b) Corrupt/unreadable raw-bytes Circle slot fails closed to Hold.
            apply(
                &mut w,
                Batch::new().put(Draft::new(
                    circle_key.clone(),
                    core_setting::KIND_VALUE,
                    whole,
                    vec![0xff, 0xfe, 0xfd, 0x01],
                )),
            );
            let read_corrupt = make_read(store.snapshot());
            assert_eq!(
                core_gate_read::judge::wake_stranger_mode_in_force(
                    &read_corrupt,
                    &area_a,
                    Some(&circle_slot),
                ),
                WakeStrangerMode::Hold,
                "corrupt Circle slot must fail closed to Hold even when Vault is {vault_val}"
            );

            // (c) Invalid-value Settled Circle slot fails closed to Hold.
            let invalid_row = core_setting::ValueRow {
                key: keys::WAKE_STRANGER_MODE,
                place: circle_slot.clone(),
                value: core_setting::RowValue::Set(Value::Text("auto_admit_bogus".into())),
                standing: core_setting::SlotStanding::Settled,
            };
            apply(
                &mut w,
                Batch::new().put(Draft::of(
                    circle_key.clone(),
                    core_setting::KIND_VALUE,
                    whole,
                    &invalid_row,
                )),
            );
            let read_invalid = make_read(store.snapshot());
            assert_eq!(
                core_gate_read::judge::wake_stranger_mode_in_force(
                    &read_invalid,
                    &area_a,
                    Some(&circle_slot),
                ),
                WakeStrangerMode::Hold,
                "invalid Circle slot value must fail closed to Hold even when Vault is {vault_val}"
            );

            // (d) Cleanly cleared/empty Circle slot DOES fall through to Vault.
            let empty_row = core_setting::ValueRow {
                key: keys::WAKE_STRANGER_MODE,
                place: circle_slot.clone(),
                value: core_setting::RowValue::Set(Value::Absent),
                standing: core_setting::SlotStanding::Settled,
            };
            apply(
                &mut w,
                Batch::new().put(Draft::of(
                    circle_key,
                    core_setting::KIND_VALUE,
                    whole,
                    &empty_row,
                )),
            );
            let read_cleared = make_read(store.snapshot());
            let expected_vault = WakeStrangerMode::parse(vault_val).unwrap();
            assert_eq!(
                core_gate_read::judge::wake_stranger_mode_in_force(
                    &read_cleared,
                    &area_a,
                    Some(&circle_slot),
                ),
                expected_vault,
                "cleanly cleared Circle slot must fall through to Vault {vault_val}"
            );
        }

        // Pack-supplied `wake.stranger_mode` alias resolves through OpenPointRegistry when core key absent.
        let mut alias_only = BTreeMap::new();
        alias_only.insert(ALIAS_WAKE_STRANGER_MODE, "route".to_string());
        assert_eq!(
            OpenPointRegistry::resolve_stranger_mode(&alias_only),
            WakeStrangerMode::Route
        );
        let _ = (Reach::Vault, powers::READ);
    }

    #[test]
    fn p10_policy_choices_exercise_seed_authorized_override_and_unauthorized_attempt() {
        use core_decls::setting::{SetBy, ValueBound};
        use core_setting::{Caller, MayChange, OwnerGrant, SettingPlace};

        let core = core_decl().expect("core declaration validates with all P10 settings");
        core_pack::validate(&core).expect("core_pack::validate passes");
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
        apply(&mut w, core_setting::first_commit(&tables.keys));

        // All three P10 policy choices: (key, seed, override_val, tight_reject_bound, allow_bound, invalid_val, expected_invalid_word)
        let cases: [(
            Name,
            Value,
            Value,
            ValueBound,
            ValueBound,
            Value,
            Name,
            CompareRule,
            Vec<PlaceKind>,
        ); 3] = [
            (
                keys::DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("owner_present_tier_b".into()),
                ValueBound::NoWiderThan(Value::Text("meet_all_readers".into())),
                ValueBound::NoWiderThan(Value::Text("owner_present_tier_b".into())),
                Value::Text("open_all".into()),
                core_scope::words::DISCLOSURE_PROFILE_INVALID,
                CompareRule::OrderedNeverMerged,
                vec![PlaceKind::Vault],
            ),
            (
                keys::CONTRIBUTOR_BASIS,
                Value::Text("contributors".into()),
                Value::Text("acting_only".into()),
                ValueBound::NoWiderThan(Value::Text("contributors".into())),
                ValueBound::OneOf(vec![
                    Value::Text("contributors".into()),
                    Value::Text("acting_only".into()),
                ]),
                Value::Text("nobody".into()),
                crate::tick::words::SETTING_UNREADABLE,
                CompareRule::OrderedNeverMerged,
                vec![PlaceKind::Vault],
            ),
            (
                keys::WAKE_STRANGER_MODE,
                Value::Text("hold".into()),
                Value::Text("route".into()),
                ValueBound::OneOf(vec![Value::Text("hold".into())]),
                ValueBound::OneOf(vec![
                    Value::Text("hold".into()),
                    Value::Text("route".into()),
                    Value::Text("notify".into()),
                ]),
                Value::Text("auto_admit".into()),
                crate::tick::words::SETTING_UNREADABLE,
                CompareRule::NotComparable,
                vec![PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle],
            ),
        ];

        let owner_caller = Caller {
            is_owner: true,
            owner_grants: &[],
        };
        let unauth_caller = Caller {
            is_owner: false,
            owner_grants: &[],
        };
        let wrong_grant = [OwnerGrant {
            grant: Id::of(P, &[b"wrong-key-grant"]),
            keys: vec![keys::KEEP_WHAT_WAS_SENT],
        }];
        let wrong_grant_caller = Caller {
            is_owner: false,
            owner_grants: &wrong_grant,
        };

        for (i, (key, seed, override_val, reject_bound, allow_bound, bad_val, bad_word, rule, places)) in
            cases.into_iter().enumerate()
        {
            // 1. Seed default & declaration metadata under `scope.*`.
            assert!(key.is_under(&n("scope")), "{key} must sit under scope.*");
            let decl = tables.keys.get(&key).expect("key declared");
            assert_eq!(decl.set_by, SetBy::Risky, "{key} must be risky");
            assert_eq!(decl.default, seed, "{key} seed default");
            assert_eq!(decl.strictest, seed, "{key} strictest");
            assert_eq!(decl.rule, rule, "{key} compare rule");
            for place_kind in &places {
                assert!(decl.admits(*place_kind), "{key} must admit {place_kind:?}");
            }
            let in_force = core_setting::value_in_force(
                &store.snapshot(),
                &tables.keys,
                &key,
                &core_setting::ReadAt::vault(),
            )
            .expect("seed reads");
            assert_eq!(in_force.value, seed, "{key} in-force seed");

            // 2. Unauthorized attempt: bare non-Owner, wrong-key Grant, violating ValueBound, and invalid value.
            for bad_caller in [&unauth_caller, &wrong_grant_caller] {
                let verdict = judge_p10_policy_override(
                    &tables.keys,
                    &key,
                    &override_val,
                    SetBy::Risky,
                    bad_caller,
                    None,
                    1,
                );
                assert!(!verdict.is_authorized());
                assert_eq!(verdict.effective_value(), &seed);
                assert!(matches!(
                    verdict,
                    PolicySettingOverrideVerdict::Unauthorized { ref refusal, .. }
                        if refusal.word == core_setting::words::RISKY_NEEDS_OWNER
                ));
            }

            let grant_id = Id::of(P, &[b"p10-grant", &(i as u64).to_le_bytes()]);
            let matching_grants = [OwnerGrant {
                grant: grant_id,
                keys: vec![key.clone()],
            }];
            let grantee = Caller {
                is_owner: false,
                owner_grants: &matching_grants,
            };
            let bound_blocked = judge_p10_policy_override(
                &tables.keys,
                &key,
                &override_val,
                SetBy::Risky,
                &grantee,
                Some(&reject_bound),
                1,
            );
            assert!(!bound_blocked.is_authorized());
            assert_eq!(bound_blocked.effective_value(), &seed);
            assert!(matches!(
                bound_blocked,
                PolicySettingOverrideVerdict::Unauthorized { ref refusal, .. }
                    if refusal.word == core_setting::words::BOUND_REFUSED
            ));

            let invalid_verdict = judge_p10_policy_override(
                &tables.keys,
                &key,
                &bad_val,
                SetBy::Risky,
                &owner_caller,
                None,
                1,
            );
            assert!(matches!(
                invalid_verdict,
                PolicySettingOverrideVerdict::InvalidValue { .. }
            ));
            let set_err = core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &key,
                SettingPlace::Vault,
                bad_val,
            )
            .expect_err("supplied_rule must reject invalid value");
            assert_eq!(set_err.word, bad_word);

            // 3. Authorized Setting/Grant overrides succeed with truthful evidence.
            let owner_ok = judge_p10_policy_override(
                &tables.keys,
                &key,
                &override_val,
                SetBy::Risky,
                &owner_caller,
                None,
                2,
            );
            assert_eq!(
                owner_ok,
                PolicySettingOverrideVerdict::Allowed {
                    key: key.clone(),
                    value: override_val.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(MayChange::Owner),
                    policy_revision: 2,
                }
            );
            let grant_ok = judge_p10_policy_override(
                &tables.keys,
                &key,
                &override_val,
                SetBy::Risky,
                &grantee,
                Some(&allow_bound),
                3,
            );
            assert_eq!(
                grant_ok,
                PolicySettingOverrideVerdict::Allowed {
                    key: key.clone(),
                    value: override_val.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(MayChange::UnderOwnerGrant(
                        grant_id
                    )),
                    policy_revision: 3,
                }
            );
            let grant_any = judge_p10_policy_override(
                &tables.keys,
                &key,
                &override_val,
                SetBy::Risky,
                &grantee,
                Some(&ValueBound::Any),
                4,
            );
            assert!(grant_any.is_authorized());
        }
    }

    #[test]
    fn p10_gate_call_scope_release_honors_explicit_act_power_and_refuses_role_and_sealed() {
        use crate::Gate;
        use crate::call::read_held;
        use crate::core_body::part_a::scope::{
            ADD_TO_ROOM, MAKE_ROOM, Nothing, RELEASE, ReleaseInput, ReleaseOutput, RoomAdd,
        };
        use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, ModeChange, WRITE_MODE_ROW};
        use crate::core_body::part_b::grant::{GIVE, Give, TAKE_BACK, TakeBack};
        use crate::core_body::part_b::people::{
            ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_checkin::classes;
        use core_checkin::mode::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
        use core_decls::grant::{GrantKind, Holder, Reach, powers, roles};
        use core_decls::setting::Loss;
        use core_memory::shapes::{KIND_RECORD, TABLE_RECORD};
        use core_pack_api::{
            ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
            EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
        };
        use core_people::acts::KeyClass;
        use core_people::{PersonKind, Presented};
        use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
        use core_rows::scope::{Axis, level};
        use core_scope::log::History;
        use core_scope::placement::{DerivativeSpec, Placement, ReleaseRecord, SourceDependency};
        use core_secret::Keystore;
        use std::sync::Arc;

        // 0. `core_decl()` registers `scope.power.release` as a shut `ActPowerDecl`
        //    (`Loss::SecretLeaving`), absent from `deputy`, `admin`, and `member` default roles.
        let core_d = core_decl().expect("core_decl validates");
        let rel_ap = core_d
            .act_powers
            .iter()
            .find(|ap| ap.verb == RELEASE)
            .expect("core_decl must register scope.release ActPowerDecl");
        assert_eq!(rel_ap.power, powers::SCOPE_RELEASE);
        assert!(rel_ap.risky);
        assert_eq!(rel_ap.loss, Some(Loss::SecretLeaving));
        assert!(
            !powers::CORE_ACT_POWERS.contains(&powers::SCOPE_RELEASE),
            "scope.power.release is shut and must not appear in CORE_ACT_POWERS"
        );
        let default_rt = core_grant::RoleTable::read(&core_grant::default_role_table())
            .expect("default roles");
        for role in [roles::DEPUTY, roles::ADMIN, roles::MEMBER] {
            let role_powers = default_rt
                .powers_of(&role)
                .expect("default role row exists");
            assert!(
                !role_powers.contains(&powers::SCOPE_RELEASE),
                "default role {role} must never ship shut scope.power.release"
            );
        }

        // Helper pack relaying `scope.release` for the Owner without `scope.power.release`.
        const REL_PACK: Name = Name::new("p10rel");
        const REL_RELAY: Name = Name::new("p10rel.relay");
        const REL_FORM: Name = Name::new("p10rel.form");
        const REL_EFF: Name = Name::new("p10rel.effect");
        const REL_ERR: Name = Name::new("p10rel.err");

        let mut rel_decl = Declaration::new(REL_PACK, Version::new(1, 0, 0));
        rel_decl.body = BodyForm::Compiled;
        rel_decl.effects = vec![EffectDecl {
            name: REL_EFF,
            guarded: false,
        }];
        rel_decl.verbs = vec![VerbDecl::write(
            REL_RELAY,
            REL_FORM,
            REL_FORM,
            classes::OUTBOUND_SEND,
            Undo::Unstated,
            &[REL_EFF],
        )];
        rel_decl.words.error_words = vec![REL_ERR];

        struct ReleaseRelayBody {
            pin: Pin,
        }
        impl CompiledBody for ReleaseRelayBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                cx: &ActContext,
                _view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == REL_RELAY {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(REL_ERR, "bad relay frame"))?;
                    let inner_in = ActInput {
                        place: Some(cx.place),
                        args: frame.args,
                        ..ActInput::default()
                    }
                    .encode();
                    match core.call_verb(&RELEASE, &inner_in) {
                        InnerCall::Done(output) => Ok(Answer {
                            output,
                            ..Answer::default()
                        }),
                        InnerCall::Refused(r) => Err(r),
                        other => Err(Refusal::new(
                            REL_ERR,
                            format!("unexpected relay inner outcome: {other:?}"),
                        )),
                    }
                } else {
                    Err(Refusal::new(REL_ERR, "unknown relay verb"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![rel_decl.clone()],
            bodies: vec![Arc::new(ReleaseRelayBody { pin: rel_decl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_as = |gate: &mut Gate,
                       seq: &mut u64,
                       key: &core_secret::KeyHandle,
                       verb: Name,
                       place: Place,
                       input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        // Set OUTBOUND_SEND Check-in mode to NeverAsk so `Gate::call(scope.release)` executes its
        // full power judgement, body, and commit-time re-judgement without waiting for a tap.
        let author = Author::PolicyHolder(owner_person);
        let about = Subject::Class(classes::OUTBOUND_SEND);
        let mode_row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        let mode_ans = call_as(
            &mut gate,
            &mut seq,
            &owner_key,
            WRITE_MODE_ROW,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&ModeChange::Put(mode_row)).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(mode_ans, CallAnswer::Done { .. }),
            "mode_row: {mode_ans:?}"
        );

        // Admit two non-Owner humans: `member` (with signing key) and `guest`.
        let admit_human = |gate: &mut Gate, seq: &mut u64, label: &str| -> core_people::PersonId {
            let inv_out = match call_as(
                gate,
                seq,
                &owner_key,
                INVITE,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InviteArgs {
                        kind: PersonKind::Human,
                        label: label.into(),
                        lasts: 60_000,
                        by_link: false,
                        asks_account: false,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            ) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("invite {label} failed: {other:?}"),
            };
            let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
            let acc = call_as(
                gate,
                seq,
                &owner_key,
                ACCEPT,
                vault_place(),
                ActInput {
                    args: postcard::to_allocvec(&InvitationArgs {
                        invitation: invited.invitation,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(acc, CallAnswer::Done { .. }),
                "accept {label}: {acc:?}"
            );
            invited.person
        };

        let member_person = admit_human(&mut gate, &mut seq, "member");
        let guest_person = admit_human(&mut gate, &mut seq, "guest");
        let member_key = gate.keystore.generate();
        let member_pub = gate.keystore.public(&member_key).expect("member pub");
        let owner_must_land = |gate: &mut Gate,
                               seq: &mut u64,
                               label: &str,
                               verb: Name,
                               place: Place,
                               input_frame: ActInput| {
            match call_as(gate, seq, &owner_key, verb, place, input_frame) {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { held, .. } => {
                    let (held_row, _) = read_held(&gate.store.snapshot(), &held)
                        .expect("held act row must stand");
                    let ans = call_as(
                        gate,
                        seq,
                        &owner_key,
                        ANSWER,
                        held_row.place,
                        ActInput {
                            args: postcard::to_allocvec(&AnswerArgs {
                                ask: held_row.ask,
                                reply: core_checkin::Reply::ApproveOnce,
                                proof: core_checkin::ProofKind::HolderKey,
                                effect: held_row.effect,
                            })
                            .unwrap(),
                            ..ActInput::default()
                        },
                    );
                    assert!(
                        matches!(ans, CallAnswer::Done { .. }),
                        "approve {label}: {ans:?}"
                    );
                    *seq += 10;
                    let report = gate.tick(
                        Times {
                            recording: Moment(*seq),
                            authority: Moment(*seq),
                        },
                        TickBudget::default(),
                    );
                    assert!(
                        report.refused.is_empty(),
                        "tick resuming {label} refused: {:?}",
                        report.refused
                    );
                }
                other => panic!("{label}: {other:?}"),
            }
        };

        let member_possession = gate
            .keystore
            .sign(
                &member_key,
                core_people::acts::PURPOSE_KEY_POSSESSION,
                &core_people::acts::possession_message(
                    gate.folded.vault.vault(),
                    member_person,
                    member_pub,
                    KeyClass::Device,
                ),
            )
            .expect("member signs key possession");
        owner_must_land(
            &mut gate,
            &mut seq,
            "enrol member key",
            ENROL_KEY,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&EnrolKeyArgs {
                    person: member_person,
                    key: member_pub,
                    class: KeyClass::Device,
                    possession: Some(member_possession),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );

        // Create mixed room `[Owner, member, guest]` and member-only personal place.
        let whole = vault_place();
        let mixed_room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-release-mixed-room"])),
            ..whole
        };
        let personal_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-release-member-personal"])),
            ..whole
        };
        let mk_out = match call_as(
            &mut gate,
            &mut seq,
            &owner_key,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(mixed_room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
        for who in [member_person.0, guest_person.0] {
            let add = call_as(
                &mut gate,
                &mut seq,
                &owner_key,
                ADD_TO_ROOM,
                whole,
                ActInput {
                    place: Some(mixed_room_place),
                    args: postcard::to_allocvec(&RoomAdd {
                        room: room_id,
                        who,
                        history: History::Full,
                        role: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(add, CallAnswer::Done { .. }),
                "add_to_room: {add:?}"
            );
        }

        // Grant `member` ONLY `roles::MEMBER` (which confers `powers::SHARE_OWN` and `powers::READ`
        // via the role table) at `mixed_room_place` and `personal_place`.
        for reach_place in [mixed_room_place, personal_place] {
            owner_must_land(
                &mut gate,
                &mut seq,
                "give MEMBER role",
                GIVE,
                whole,
                ActInput {
                    args: postcard::to_allocvec(&Give {
                        holder: Holder::person(member_person),
                        role: Some(roles::MEMBER),
                        powers: BTreeSet::new(),
                        reach: Reach::At(reach_place),
                        kind: GrantKind::Ordinary,
                        line_maxima: BTreeMap::new(),
                        widens: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
        }

        // Seed real personal PRIVATE, RESTRICTED, and SEALED records at `personal_place`.
        seq += 10;
        let written_at = Moment(seq);
        let write_rec = |gate: &mut Gate, tag: &str, band: u8| -> (RowKey, SourceDependency) {
            let rk = RowKey::by_id(TABLE_RECORD, Id::of(P, &[tag.as_bytes()]));
            let body = postcard::to_allocvec(&RecordBody {
                text: tag.to_string(),
                fields: BTreeMap::new(),
                writer: Writer {
                    id: member_person.0,
                    class: WriterClass::Human,
                },
                source: Source::UserStated,
                level: band,
                occurred: None,
            })
            .unwrap();
            let content_hash = Id::of(P, &[b"hash", &body]);
            let stamp = Stamp {
                who: member_person.0,
                when: written_at,
                basis: Id::of(P, &[b"p10-rel-rec", tag.as_bytes()]),
                machine: gate.machine,
            };
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    Batch::new().put(Draft::new(rk.clone(), KIND_RECORD, personal_place, body)),
                    &stamp,
                ))
                .expect("write personal record");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: written_at,
                authority: written_at,
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold after personal record");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
            let dep = SourceDependency {
                source_key: rk.clone(),
                source_id: Id::of(P, &[b"src-id", tag.as_bytes()]),
                content_hash,
                placement: Placement {
                    place: personal_place,
                    band,
                },
                written: written_at,
            };
            (rk, dep)
        };

        let (_, dep_priv) = write_rec(&mut gate, "p10-rel-personal-priv", level::PRIVATE);
        let (_, dep_restr) = write_rec(&mut gate, "p10-rel-personal-restr", level::RESTRICTED);
        let (_, dep_sealed) = write_rec(&mut gate, "p10-rel-personal-sealed", level::SEALED);

        let make_req = |tag: &str, dep: &SourceDependency| -> ReleaseInput {
            let deriv = DerivativeSpec::bind(
                Id::of(P, &[b"deriv", tag.as_bytes()]),
                Id::of(P, &[b"deriv-hash", tag.as_bytes()]),
                vec![dep.clone()],
                mixed_room_place,
            );
            ReleaseInput {
                sources: vec![dep.clone()],
                derivative: deriv,
                sink: mixed_room_place,
                preview: false,
            }
        };

        let req_priv = make_req("priv-1", &dep_priv);
        let req_restr = make_req("restr-1", &dep_restr);
        let req_sealed = make_req("sealed-1", &dep_sealed);

        // 1. Non-Owner holding ONLY `roles::MEMBER` calling REAL `Gate::call(scope.release)` on
        //    personal PRIVATE / RESTRICTED source into mixed room -> REFUSED (`scope.release_unauthorized`).
        for req in [&req_priv, &req_restr] {
            let ans = call_as(
                &mut gate,
                &mut seq,
                &member_key,
                RELEASE,
                mixed_room_place,
                ActInput {
                    place: Some(mixed_room_place),
                    args: postcard::to_allocvec(req).unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(
                    ans,
                    CallAnswer::Refused { ref refusal, .. }
                        if refusal.word == core_scope::words::RELEASE_UNAUTHORIZED
                ),
                "roles::MEMBER alone must be refused scope.release_unauthorized, got {ans:?}"
            );
        }
        assert!(
            gate.store
                .snapshot()
                .scan(&core_scope::TABLE_RELEASE, &[])
                .is_empty(),
            "refused role-only releases must write zero TABLE_RELEASE rows"
        );

        // 2. Explicit non-Role `powers::SHARE_OWN` WITHOUT `powers::SCOPE_RELEASE` -> REFUSED
        //    (`scope.release_unauthorized`), zero `TABLE_RELEASE` rows.
        owner_must_land(
            &mut gate,
            &mut seq,
            "give explicit SHARE_OWN without SCOPE_RELEASE",
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(member_person),
                    role: None,
                    powers: [powers::SHARE_OWN].into_iter().collect(),
                    reach: Reach::At(mixed_room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        for req in [&req_priv, &req_restr] {
            let ans = call_as(
                &mut gate,
                &mut seq,
                &member_key,
                RELEASE,
                mixed_room_place,
                ActInput {
                    place: Some(mixed_room_place),
                    args: postcard::to_allocvec(req).unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(
                matches!(
                    ans,
                    CallAnswer::Refused { ref refusal, .. }
                        if refusal.word == core_scope::words::RELEASE_UNAUTHORIZED
                ),
                "SHARE_OWN without SCOPE_RELEASE must refuse release_unauthorized: {ans:?}"
            );
        }
        assert!(
            gate.store
                .snapshot()
                .scan(&core_scope::TABLE_RELEASE, &[])
                .is_empty(),
            "refused SHARE_OWN-only releases must write zero TABLE_RELEASE rows"
        );

        // 3. Explicit standing `powers::SCOPE_RELEASE` (`role: None`) -> SUCCEEDS on personal
        //    PRIVATE and RESTRICTED sources, writing durable `TABLE_RELEASE` rows.
        owner_must_land(
            &mut gate,
            &mut seq,
            "give explicit SCOPE_RELEASE",
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(member_person),
                    role: None,
                    powers: [powers::SCOPE_RELEASE].into_iter().collect(),
                    reach: Reach::At(mixed_room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let scope_release_grant_id = gate
            .folded
            .grant
            .standing_of(&Holder::person(member_person))
            .into_iter()
            .find(|g| g.role.is_none() && g.powers.contains(&powers::SCOPE_RELEASE))
            .expect("explicit non-Role SCOPE_RELEASE grant must stand")
            .id;

        for req in [&req_priv, &req_restr] {
            let ans = call_as(
                &mut gate,
                &mut seq,
                &member_key,
                RELEASE,
                mixed_room_place,
                ActInput {
                    place: Some(mixed_room_place),
                    args: postcard::to_allocvec(req).unwrap(),
                    ..ActInput::default()
                },
            );
            let output_bytes = match ans {
                CallAnswer::Done { output, .. } => output,
                other => panic!(
                    "explicit standing SCOPE_RELEASE grant must allow release, got {other:?}"
                ),
            };
            let out: ReleaseOutput = postcard::from_bytes(&output_bytes).expect("ReleaseOutput");
            assert!(out.permitted && out.published);
            assert_eq!(out.sink, mixed_room_place);
            assert_eq!(out.derivative_id, req.derivative.derivative_id);
            let row = gate
                .store
                .snapshot()
                .get(&RowKey::by_id(core_scope::TABLE_RELEASE, out.derivative_id))
                .expect("durable TABLE_RELEASE row must be written and readable in store");
            let rec: ReleaseRecord = row.read().expect("ReleaseRecord decodes");
            assert_eq!(rec.derivative_id, req.derivative.derivative_id);
            assert_eq!(rec.bound_digest, req.derivative.binding_digest);
            assert_eq!(rec.sink, mixed_room_place);
        }

        // 4. `level::SEALED` even WITH `powers::SCOPE_RELEASE` -> `scope.release_unauthorized`.
        let ans_sealed = call_as(
            &mut gate,
            &mut seq,
            &member_key,
            RELEASE,
            mixed_room_place,
            ActInput {
                place: Some(mixed_room_place),
                args: postcard::to_allocvec(&req_sealed).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(
                ans_sealed,
                CallAnswer::Refused { ref refusal, .. }
                    if refusal.word == core_scope::words::RELEASE_UNAUTHORIZED
            ),
            "level::SEALED must remain Owner-only even with SCOPE_RELEASE: {ans_sealed:?}"
        );

        // 5. Revoke `powers::SCOPE_RELEASE` while keeping `roles::MEMBER` ->
        //    immediately REFUSED (`scope.release_unauthorized`).
        owner_must_land(
            &mut gate,
            &mut seq,
            "take_back explicit SCOPE_RELEASE",
            TAKE_BACK,
            whole,
            ActInput {
                args: postcard::to_allocvec(&TakeBack {
                    grant: scope_release_grant_id,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            gate.folded
                .grant
                .standing_of(&Holder::person(member_person))
                .into_iter()
                .any(|g| g.role == Some(roles::MEMBER)),
            "roles::MEMBER grant must remain standing after revoking SCOPE_RELEASE"
        );
        let req_after_revoke = make_req("priv-after-revoke", &dep_priv);
        let ans_after = call_as(
            &mut gate,
            &mut seq,
            &member_key,
            RELEASE,
            mixed_room_place,
            ActInput {
                place: Some(mixed_room_place),
                args: postcard::to_allocvec(&req_after_revoke).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(
                ans_after,
                CallAnswer::Refused { ref refusal, .. }
                    if refusal.word == core_scope::words::RELEASE_UNAUTHORIZED
            ),
            "after revoking SCOPE_RELEASE, scope.release must be refused: {ans_after:?}"
        );

        // 6. Nested pack calling `scope.release` on behalf of the Owner WITHOUT
        //    `powers::SCOPE_RELEASE` on the pack -> REFUSED (`scope.release_unauthorized`).
        let inst = call_as(
            &mut gate,
            &mut seq,
            &owner_key,
            core_pack::verbs::INSTALL,
            whole,
            ActInput {
                args: rel_decl.encode(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(inst, CallAnswer::Done { .. }),
            "install rel pack: {inst:?}"
        );
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );
        owner_must_land(
            &mut gate,
            &mut seq,
            "give relay pack SHARE_OWN without SCOPE_RELEASE",
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: crate::judge::pack_holder(&REL_PACK),
                    role: None,
                    powers: [powers::SHARE_OWN].into_iter().collect(),
                    reach: Reach::Vault,
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let req_nested = make_req("nested-pack-priv", &dep_priv);
        let ans_nested = call_as(
            &mut gate,
            &mut seq,
            &owner_key,
            REL_RELAY,
            mixed_room_place,
            ActInput {
                args: postcard::to_allocvec(&req_nested).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(
                ans_nested,
                CallAnswer::Refused { ref refusal, .. }
                    if refusal.word == core_scope::words::RELEASE_UNAUTHORIZED
            ),
            "nested pack without SCOPE_RELEASE must refuse release_unauthorized: {ans_nested:?}"
        );
        assert!(
            gate.store
                .snapshot()
                .get(&RowKey::by_id(
                    core_scope::TABLE_RELEASE,
                    req_nested.derivative.derivative_id
                ))
                .is_none(),
            "refused nested pack release must write no TABLE_RELEASE row"
        );
    }

    #[test]
    fn p10_viewer_read_owner_present_tier_b_blocks_refusal_exfil_row_readers_and_preserves_scan() {
        use crate::Gate;
        use crate::core_body::part_a::scope::{ADD_TO_ROOM, MAKE_ROOM, Nothing, RoomAdd};
        use crate::core_body::part_b::grant::{GIVE, Give};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_memory::shapes::{KIND_LINEAGE, KIND_RECORD, TABLE_RECORD};
        use core_memory::{Lineage, SourceMark, lineage_key};
        use core_pack_api::{
            ActContext, ActInput, Answer, Audience, BodyForm, CompiledBody, CoreCalls, Declaration,
            HookOutcome, HookPoint, Pin, ShownTo, VerbDecl, Version,
        };
        use core_people::{PersonKind, Presented};
        use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
        use core_rows::readers::Readers;
        use core_rows::scope::{Axis, level};
        use core_rows::store::{KindDecl, Shape};
        use core_scope::log::History;
        use core_secret::Keystore;
        use core_setting::SettingPlace;
        use serde::{Deserialize, Serialize};
        use std::sync::Arc;

        const VPACK2: Name = Name::new("p10v2");
        const VOUTER2: Name = Name::new("p10v2.outer");
        const VINNER_SMUGGLE: Name = Name::new("p10v2.smuggle");
        const VINNER_SCAN: Name = Name::new("p10v2.scan");
        const VINNER_PLAIN: Name = Name::new("p10v2.plain");
        const VINNER_PLAIN_AUD: Name = Name::new("p10v2.plain_aud");
        const VINNER_GET: Name = Name::new("p10v2.get");
        const VPLAIN: Name = Name::new("p10v2.plain_tbl");
        const VFORM2: Name = Name::new("p10v2.form");
        const VNOT_VIS2: Name = Name::new("p10v2.not_visible");
        const VEXFIL_ERR: Name = Name::new("p10v2.exfil_err");

        #[derive(Serialize, Deserialize)]
        enum OuterCmd {
            SmuggleGet(RowKey),
            ScanRecords,
            CatchRejectedViewer {
                bad_key: RowKey,
                frame_audience: Vec<Audience>,
                follow_up_key: RowKey,
            },
        }

        let mut vdecl = Declaration::new(VPACK2, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        vdecl.kinds = vec![KindDecl::new(VPLAIN, VPLAIN, Shape::Table)];
        let mut outer_decl = VerbDecl::read(VOUTER2, VFORM2, VFORM2);
        outer_decl.shows_to = ShownTo::Input {
            people: true,
            contacts: false,
        };
        let mut plain_aud_decl = VerbDecl::read(VINNER_PLAIN_AUD, VFORM2, VFORM2);
        plain_aud_decl.shows_to = ShownTo::Input {
            people: true,
            contacts: false,
        };
        vdecl.verbs = vec![
            outer_decl,
            VerbDecl::read(VINNER_SMUGGLE, VFORM2, VFORM2),
            VerbDecl::read(VINNER_SCAN, VFORM2, VFORM2),
            VerbDecl::read(VINNER_PLAIN, VFORM2, VFORM2),
            plain_aud_decl,
            VerbDecl::read(VINNER_GET, VFORM2, VFORM2),
        ];
        vdecl.runs_caller_program = vec![VOUTER2];
        vdecl.words.error_words = vec![VNOT_VIS2, VEXFIL_ERR];

        struct ViewerSecBody {
            pin: Pin,
        }
        impl CompiledBody for ViewerSecBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == VOUTER2 {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad outer frame"))?;
                    let cmd: OuterCmd = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad outer cmd"))?;
                    match cmd {
                        OuterCmd::SmuggleGet(key) => {
                            let inner_in = ActInput {
                                args: postcard::to_allocvec(&key).unwrap(),
                                ..ActInput::default()
                            }
                            .encode();
                            let out = match core.read_as_viewer(&VINNER_SMUGGLE, &inner_in) {
                                Ok(vr) => format!("LEAKED:{}", String::from_utf8_lossy(&vr.output)),
                                Err(r) => format!("CAUGHT:{}:{}", r.word, r.why),
                            };
                            Ok(Answer {
                                output: postcard::to_allocvec(&out).unwrap(),
                                ..Answer::default()
                            })
                        }
                        OuterCmd::ScanRecords => {
                            let vr =
                                core.read_as_viewer(&VINNER_SCAN, &ActInput::default().encode())?;
                            Ok(Answer {
                                output: vr.output,
                                ..Answer::default()
                            })
                        }
                        OuterCmd::CatchRejectedViewer {
                            bad_key,
                            frame_audience,
                            follow_up_key,
                        } => {
                            let target_verb = if frame_audience.is_empty() {
                                &VINNER_PLAIN
                            } else {
                                &VINNER_PLAIN_AUD
                            };
                            let bad_in = ActInput {
                                args: postcard::to_allocvec(&bad_key).unwrap(),
                                audience: frame_audience,
                                ..ActInput::default()
                            }
                            .encode();
                            let caught_word = match core.read_as_viewer(target_verb, &bad_in) {
                                Ok(_) => "UNEXPECTED_OK".to_string(),
                                Err(r) => r.word.as_str().to_string(),
                            };
                            let ok_in = ActInput {
                                args: postcard::to_allocvec(&follow_up_key).unwrap(),
                                ..ActInput::default()
                            }
                            .encode();
                            let follow_ok = core.read_as_viewer(&VINNER_GET, &ok_in).is_ok();
                            Ok(Answer {
                                output: postcard::to_allocvec(&(caught_word, follow_ok)).unwrap(),
                                ..Answer::default()
                            })
                        }
                    }
                } else if *name == VINNER_SMUGGLE {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad key"))?;
                    match view.get(&key) {
                        Some(row) => {
                            let rec: RecordBody = row.read().unwrap_or_else(|| RecordBody {
                                text: String::from_utf8_lossy(&row.body).into_owned(),
                                fields: BTreeMap::new(),
                                writer: Writer {
                                    id: Id::of(P, &[b"w"]),
                                    class: WriterClass::Outside,
                                },
                                source: Source::UserStated,
                                level: level::PRIVATE,
                                occurred: None,
                            });
                            Err(Refusal::new(VEXFIL_ERR, format!("EXFIL:{}", rec.text)))
                        }
                        None => Err(Refusal::new(VNOT_VIS2, "none")),
                    }
                } else if *name == VINNER_SCAN {
                    let mut texts: Vec<String> = view
                        .scan(&TABLE_RECORD, &[])
                        .into_iter()
                        .filter_map(|(_, row)| row.read::<RecordBody>().map(|r| r.text))
                        .collect();
                    texts.sort();
                    Ok(Answer {
                        output: postcard::to_allocvec(&texts).unwrap(),
                        ..Answer::default()
                    })
                } else if *name == VINNER_PLAIN || *name == VINNER_PLAIN_AUD || *name == VINNER_GET {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS2, "none"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS2, "unknown"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(ViewerSecBody { pin: vdecl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "guest".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");
        let guest_person = invited.person;

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10v2-room"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10v2-family"])),
            ..whole
        };
        let mk_out = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
        let add_ans = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(add_ans, CallAnswer::Done { .. }),
            "add_to_room: {add_ans:?}"
        );

        // Give Guest `powers::READ` at `room_place` (`floor: RESTRICTED`) so ONLY `row.readers`
        // excludes Guest on the held rows sitting at `room_place`!
        let give_guest_read = call_owner(
            &mut gate,
            &mut seq,
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(guest_person),
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach: Reach::At(room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(give_guest_read, CallAnswer::Done { .. }),
            "give guest read: {give_guest_read:?}"
        );

        let apply_and_refold = |gate: &mut Gate, tag: &str, when: u64, batch: Batch| {
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(when),
                        basis: Id::of(P, &[b"p10v2-apply", tag.as_bytes()]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        let set_profile = |gate: &mut Gate, seq: &mut u64, value: &str| {
            *seq += 10;
            let b = core_setting::set(
                &gate.store.snapshot(),
                &gate.tables.keys,
                &keys::DISCLOSURE_PROFILE,
                SettingPlace::Vault,
                Value::Text(value.into()),
            )
            .expect("set disclosure_profile");
            apply_and_refold(gate, value, *seq, b);
        };

        let write_rec = |gate: &mut Gate,
                         tag: &str,
                         text: &str,
                         place: Place,
                         band: u8,
                         readers: Option<Readers>|
         -> RowKey {
            let rk = RowKey::by_id(TABLE_RECORD, Id::of(P, &[tag.as_bytes()]));
            let body = postcard::to_allocvec(&RecordBody {
                text: text.to_string(),
                fields: BTreeMap::new(),
                writer: Writer {
                    id: owner_person.0,
                    class: WriterClass::Human,
                },
                source: Source::UserStated,
                level: band,
                occurred: None,
            })
            .unwrap();
            let draft = Draft::new(rk.clone(), KIND_RECORD, place, body).with_readers(readers);
            apply_and_refold(gate, tag, 2_050, Batch::new().put(draft));
            rk
        };

        let rk_shared_b = write_rec(
            &mut gate,
            "v2-shared-b",
            "shared-tier-b",
            room_place,
            level::PRIVATE,
            None,
        );
        let rk_fam_b = write_rec(
            &mut gate,
            "v2-fam-b",
            "family-tier-b",
            family_place,
            level::PRIVATE,
            None,
        );
        let rk_fam_a = write_rec(
            &mut gate,
            "v2-fam-a",
            "SECRET_TIER_A_PAYLOAD",
            family_place,
            level::RESTRICTED,
            None,
        );
        let rk_fam_sealed = write_rec(
            &mut gate,
            "v2-fam-sealed",
            "SECRET_SEALED_PAYLOAD",
            family_place,
            level::SEALED,
            None,
        );
        let rk_fam_derived_from_a = write_rec(
            &mut gate,
            "v2-fam-derived-a",
            "SECRET_DERIVED_FROM_A_PAYLOAD",
            family_place,
            level::PRIVATE,
            None,
        );
        let lin_from_a = Lineage {
            written_from: [rk_fam_a.clone()].into_iter().collect(),
            sources: [(
                rk_fam_a.clone(),
                SourceMark::Seen {
                    place: family_place,
                    written: Moment(2_050),
                    level: level::RESTRICTED,
                },
            )]
            .into_iter()
            .collect(),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        apply_and_refold(
            &mut gate,
            "v2-fam-derived-a-lin",
            2_055,
            Batch::new().put(Draft::new(
                lineage_key(&rk_fam_derived_from_a),
                KIND_LINEAGE,
                family_place,
                postcard::to_allocvec(&lin_from_a).unwrap(),
            )),
        );

        let owner_only_readers = Some(Readers::named([owner_person.0]));
        let rk_room_held_a = write_rec(
            &mut gate,
            "v2-room-held-a",
            "SECRET_HELD_RESTRICTED",
            room_place,
            level::RESTRICTED,
            owner_only_readers.clone(),
        );
        let rk_room_held_b = write_rec(
            &mut gate,
            "v2-room-held-b",
            "SECRET_HELD_PRIVATE",
            room_place,
            level::PRIVATE,
            owner_only_readers,
        );

        // Plain row with corrupt (`Held::Unreadable`) lineage for Layer-1 F-T1-08 check.
        let rk_plain_corrupt_lin = RowKey::by_id(VPLAIN, Id::of(P, &[b"v2-plain-corrupt-lin"]));
        apply_and_refold(
            &mut gate,
            "v2-plain-corrupt-lin",
            2_059,
            Batch::new()
                .put(Draft::new(
                    rk_plain_corrupt_lin.clone(),
                    VPLAIN,
                    room_place,
                    b"SECRET_CORRUPT_PLAIN_PAYLOAD".to_vec(),
                ))
                .put(Draft::new(
                    lineage_key(&rk_plain_corrupt_lin),
                    KIND_LINEAGE,
                    room_place,
                    b"corrupt-unproved-lineage".to_vec(),
                )),
        );

        // Plain rows for `enforce_served_viewer_read` defense-in-depth & `read_inside` rollback.
        let rk_plain_unproved = RowKey::by_id(VPLAIN, Id::of(P, &[b"v2-plain-unproved"]));
        let rk_missing_src = RowKey::by_id(TABLE_RECORD, Id::of(P, &[b"v2-missing-src"]));
        let lin_unproved = Lineage {
            written_from: [rk_missing_src.clone()].into_iter().collect(),
            sources: [(rk_missing_src, SourceMark::Unknown)]
                .into_iter()
                .collect(),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        apply_and_refold(
            &mut gate,
            "v2-plain-unproved",
            2_060,
            Batch::new()
                .put(Draft::new(
                    rk_plain_unproved.clone(),
                    VPLAIN,
                    room_place,
                    b"plain-unproved".to_vec(),
                ))
                .put(Draft::new(
                    lineage_key(&rk_plain_unproved),
                    KIND_LINEAGE,
                    room_place,
                    postcard::to_allocvec(&lin_unproved).unwrap(),
                )),
        );
        let rk_plain_tier_a_src = RowKey::by_id(VPLAIN, Id::of(P, &[b"v2-plain-tier-a-src"]));
        apply_and_refold(
            &mut gate,
            "v2-plain-tier-a-src",
            2_061,
            Batch::new()
                .put(Draft::new(
                    rk_plain_tier_a_src.clone(),
                    VPLAIN,
                    room_place,
                    b"plain-tier-a-derived".to_vec(),
                ))
                .put(Draft::new(
                    lineage_key(&rk_plain_tier_a_src),
                    KIND_LINEAGE,
                    room_place,
                    postcard::to_allocvec(&lin_from_a).unwrap(),
                )),
        );
        let rk_plain_fam = RowKey::by_id(VPLAIN, Id::of(P, &[b"v2-plain-fam"]));
        apply_and_refold(
            &mut gate,
            "v2-plain-fam",
            2_062,
            Batch::new().put(Draft::new(
                rk_plain_fam.clone(),
                VPLAIN,
                family_place,
                b"plain-fam".to_vec(),
            )),
        );

        set_profile(&mut gate, &mut seq, "owner_present_tier_b");
        let mixed_audience = vec![
            Audience::Person(owner_person.0),
            Audience::Person(guest_person.0),
        ];

        // 1. Refusal exfiltration blocked on Tier A (RESTRICTED), SEALED, Tier-A-derived PRIVATE,
        //    `row.readers`-excluded RESTRICTED / PRIVATE rows, and corrupt-lineage
        //    (`Held::Unreadable`) undeclared plain rows (Layer-1 F-T1-08).
        for (label, key, secret) in [
            ("RESTRICTED", &rk_fam_a, "SECRET_TIER_A_PAYLOAD"),
            ("SEALED", &rk_fam_sealed, "SECRET_SEALED_PAYLOAD"),
            (
                "PRIVATE-derived-from-RESTRICTED",
                &rk_fam_derived_from_a,
                "SECRET_DERIVED_FROM_A_PAYLOAD",
            ),
            (
                "row.readers-RESTRICTED",
                &rk_room_held_a,
                "SECRET_HELD_RESTRICTED",
            ),
            (
                "row.readers-PRIVATE",
                &rk_room_held_b,
                "SECRET_HELD_PRIVATE",
            ),
            (
                "plain-corrupt-lineage",
                &rk_plain_corrupt_lin,
                "SECRET_CORRUPT_PLAIN_PAYLOAD",
            ),
        ] {
            let ans = call_owner(
                &mut gate,
                &mut seq,
                VOUTER2,
                room_place,
                ActInput {
                    args: postcard::to_allocvec(&OuterCmd::SmuggleGet(key.clone())).unwrap(),
                    audience: mixed_audience.clone(),
                    ..ActInput::default()
                },
            );
            let bytes = match ans {
                CallAnswer::Done { output, .. } => output,
                other => panic!("{label}: outer catch must return Done, got {other:?}"),
            };
            let decoded: String = postcard::from_bytes(&bytes).expect("decoded string");
            assert_eq!(
                decoded,
                format!("CAUGHT:{VNOT_VIS2}:none"),
                "{label}: NarrowedView must return None so zero plaintext reaches inner verb"
            );
            assert!(!decoded.contains("EXFIL") && !decoded.contains(secret));
        }

        // 2. Benign `view.scan` succeeds cleanly returning ONLY admissible Tier B rows.
        let scan_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::ScanRecords).unwrap(),
                audience: mixed_audience.clone(),
                ..ActInput::default()
            },
        );
        let scan_bytes = match scan_ans {
            CallAnswer::Done { output, .. } => output,
            other => panic!("benign view.scan must succeed with Done, got {other:?}"),
        };
        let scanned: Vec<String> = postcard::from_bytes(&scan_bytes).expect("scanned texts");
        assert_eq!(
            scanned,
            vec!["family-tier-b".to_string(), "shared-tier-b".to_string()],
            "view.scan must return only admissible Tier B rows and omit Tier A, SEALED, Tier-A-derived, and row.readers-excluded rows"
        );

        // 3. `read_inside` rollback & `r.sources` defense-in-depth checks:
        for (label, bad_key, expected_word) in [
            (
                "Sources::Unproved",
                rk_plain_unproved,
                core_gate_read::judge::words::SOURCE_UNPROVED.as_str(),
            ),
            (
                "transitive-Tier-A-source",
                rk_plain_tier_a_src,
                core_scope::words::AUDIENCE_WIDER.as_str(),
            ),
        ] {
            let ans = call_owner(
                &mut gate,
                &mut seq,
                VOUTER2,
                room_place,
                ActInput {
                    args: postcard::to_allocvec(&OuterCmd::CatchRejectedViewer {
                        bad_key,
                        frame_audience: Vec::new(),
                        follow_up_key: rk_shared_b.clone(),
                    })
                    .unwrap(),
                    audience: mixed_audience.clone(),
                    ..ActInput::default()
                },
            );
            let bytes = match ans {
                CallAnswer::Done { output, .. } => output,
                other => panic!(
                    "{label}: outer verb catching rejected viewer read must not be poisoned, got {other:?}"
                ),
            };
            let (word, follow_ok): (String, bool) =
                postcard::from_bytes(&bytes).expect("caught tuple");
            assert_eq!(word, expected_word, "{label}");
            assert!(
                follow_ok,
                "{label}: follow-up valid viewer read must succeed"
            );
        }

        //    `frame_audience` wider than `calls.header.audience` under `meet_all_readers`
        //    rejected with `scope.audience_wider` and `calls.read_inside` rolled back cleanly.
        set_profile(&mut gate, &mut seq, "meet_all_readers");
        let wider_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::CatchRejectedViewer {
                    bad_key: rk_plain_fam,
                    frame_audience: vec![Audience::Person(guest_person.0)],
                    follow_up_key: rk_shared_b,
                })
                .unwrap(),
                audience: vec![Audience::Person(owner_person.0)],
                ..ActInput::default()
            },
        );
        let wider_bytes = match wider_ans {
            CallAnswer::Done { output, .. } => output,
            other => panic!(
                "outer verb catching wider frame_audience rejection must not be poisoned, got {other:?}"
            ),
        };
        let (wider_word, wider_follow_ok): (String, bool) =
            postcard::from_bytes(&wider_bytes).expect("wider tuple");
        assert_eq!(wider_word, core_scope::words::AUDIENCE_WIDER.as_str());
        assert!(wider_follow_ok);
    }

    #[test]
    fn p10_viewer_read_untrusted_audience_cannot_manufacture_owner_presence() {
        use crate::Gate;
        use crate::core_body::part_a::scope::{
            ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd,
        };
        use crate::core_body::part_b::grant::{GIVE, Give};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_memory::shapes::{KIND_LINEAGE, KIND_RECORD, TABLE_RECORD};
        use core_memory::{Lineage, SourceMark, lineage_key};
        use core_pack_api::{
            ActContext, ActInput, Answer, Audience, BodyForm, CompiledBody, CoreCalls, Declaration,
            HookOutcome, HookPoint, Pin, ShownTo, VerbDecl, Version,
        };
        use core_people::{PersonKind, Presented};
        use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
        use core_rows::readers::Readers;
        use core_rows::scope::{Axis, level};
        use core_rows::store::{KindDecl, Shape};
        use core_scope::log::History;
        use core_secret::Keystore;
        use core_setting::SettingPlace;
        use serde::{Deserialize, Serialize};
        use std::sync::Arc;

        const VPACK2: Name = Name::new("p10v2");
        const VOUTER2: Name = Name::new("p10v2.outer");
        const VINNER_SMUGGLE: Name = Name::new("p10v2.smuggle");
        const VINNER_SCAN: Name = Name::new("p10v2.scan");
        const VINNER_PLAIN_AUD: Name = Name::new("p10v2.plain_aud");
        const VINNER_PLAIN_SMUGGLE: Name = Name::new("p10v2.plain_smuggle");
        const VINNER_GET: Name = Name::new("p10v2.get");
        const VPLAIN: Name = Name::new("p10v2.plain_tbl");
        const VFORM2: Name = Name::new("p10v2.form");
        const VNOT_VIS2: Name = Name::new("p10v2.not_visible");
        const VEXFIL_ERR: Name = Name::new("p10v2.exfil_err");

        #[derive(Serialize, Deserialize)]
        enum OuterCmd {
            SmuggleGet {
                key: RowKey,
                frame_audience: Vec<Audience>,
            },
            ScanRecords {
                frame_audience: Vec<Audience>,
            },
            CatchPlainViewer {
                bad_key: RowKey,
                frame_audience: Vec<Audience>,
                smuggle_via_refusal: bool,
                follow_up_key: RowKey,
            },
        }

        let mut vdecl = Declaration::new(VPACK2, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        vdecl.kinds = vec![KindDecl::new(VPLAIN, VPLAIN, Shape::Table)];
        let shown_people = ShownTo::Input {
            people: true,
            contacts: false,
        };
        let mut outer_decl = VerbDecl::read(VOUTER2, VFORM2, VFORM2);
        outer_decl.shows_to = shown_people;
        let mut smuggle_decl = VerbDecl::read(VINNER_SMUGGLE, VFORM2, VFORM2);
        smuggle_decl.shows_to = shown_people;
        let mut scan_decl = VerbDecl::read(VINNER_SCAN, VFORM2, VFORM2);
        scan_decl.shows_to = shown_people;
        let mut plain_aud_decl = VerbDecl::read(VINNER_PLAIN_AUD, VFORM2, VFORM2);
        plain_aud_decl.shows_to = shown_people;
        let mut plain_smuggle_decl = VerbDecl::read(VINNER_PLAIN_SMUGGLE, VFORM2, VFORM2);
        plain_smuggle_decl.shows_to = shown_people;
        vdecl.verbs = vec![
            outer_decl,
            smuggle_decl,
            scan_decl,
            plain_aud_decl,
            plain_smuggle_decl,
            VerbDecl::read(VINNER_GET, VFORM2, VFORM2),
        ];
        vdecl.runs_caller_program = vec![VOUTER2];
        vdecl.words.error_words = vec![VNOT_VIS2, VEXFIL_ERR];

        struct SpoofViewerBody {
            pin: Pin,
        }
        impl CompiledBody for SpoofViewerBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                if *name == VOUTER2 {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad outer frame"))?;
                    let cmd: OuterCmd = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad outer cmd"))?;
                    match cmd {
                        OuterCmd::SmuggleGet {
                            key,
                            frame_audience,
                        } => {
                            let inner_in = ActInput {
                                args: postcard::to_allocvec(&key).unwrap(),
                                audience: frame_audience,
                                ..ActInput::default()
                            }
                            .encode();
                            let out = match core.read_as_viewer(&VINNER_SMUGGLE, &inner_in) {
                                Ok(vr) => {
                                    format!("LEAKED:{}", String::from_utf8_lossy(&vr.output))
                                }
                                Err(r) => format!("CAUGHT:{}:{}", r.word, r.why),
                            };
                            Ok(Answer {
                                output: postcard::to_allocvec(&out).unwrap(),
                                ..Answer::default()
                            })
                        }
                        OuterCmd::ScanRecords { frame_audience } => {
                            let inner_in = ActInput {
                                audience: frame_audience,
                                ..ActInput::default()
                            }
                            .encode();
                            let vr = core.read_as_viewer(&VINNER_SCAN, &inner_in)?;
                            Ok(Answer {
                                output: vr.output,
                                ..Answer::default()
                            })
                        }
                        OuterCmd::CatchPlainViewer {
                            bad_key,
                            frame_audience,
                            smuggle_via_refusal,
                            follow_up_key,
                        } => {
                            let target_verb = if smuggle_via_refusal {
                                &VINNER_PLAIN_SMUGGLE
                            } else {
                                &VINNER_PLAIN_AUD
                            };
                            let bad_in = ActInput {
                                args: postcard::to_allocvec(&bad_key).unwrap(),
                                audience: frame_audience,
                                ..ActInput::default()
                            }
                            .encode();
                            let caught = match core.read_as_viewer(target_verb, &bad_in) {
                                Ok(vr) => (
                                    "UNEXPECTED_OK".to_string(),
                                    String::from_utf8_lossy(&vr.output).into_owned(),
                                ),
                                Err(r) => (r.word.as_str().to_string(), r.why),
                            };
                            let ok_in = ActInput {
                                args: postcard::to_allocvec(&follow_up_key).unwrap(),
                                ..ActInput::default()
                            }
                            .encode();
                            let follow_ok = core.read_as_viewer(&VINNER_GET, &ok_in).is_ok();
                            Ok(Answer {
                                output: postcard::to_allocvec(&(caught.0, caught.1, follow_ok))
                                    .unwrap(),
                                ..Answer::default()
                            })
                        }
                    }
                } else if *name == VINNER_SMUGGLE {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad key"))?;
                    match view.get(&key) {
                        Some(row) => {
                            let rec: RecordBody = row.read().unwrap_or_else(|| RecordBody {
                                text: String::from_utf8_lossy(&row.body).into_owned(),
                                fields: BTreeMap::new(),
                                writer: Writer {
                                    id: Id::of(P, &[b"w"]),
                                    class: WriterClass::Outside,
                                },
                                source: Source::UserStated,
                                level: level::PRIVATE,
                                occurred: None,
                            });
                            Err(Refusal::new(VEXFIL_ERR, format!("EXFIL:{}", rec.text)))
                        }
                        None => Err(Refusal::new(VNOT_VIS2, "none")),
                    }
                } else if *name == VINNER_SCAN {
                    let mut texts: Vec<String> = view
                        .scan(&TABLE_RECORD, &[])
                        .into_iter()
                        .filter_map(|(_, row)| row.read::<RecordBody>().map(|r| r.text))
                        .collect();
                    texts.sort();
                    Ok(Answer {
                        output: postcard::to_allocvec(&texts).unwrap(),
                        ..Answer::default()
                    })
                } else if *name == VINNER_PLAIN_SMUGGLE {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad key"))?;
                    match view.get(&key) {
                        Some(row) => Err(Refusal::new(
                            VEXFIL_ERR,
                            format!("EXFIL:{}", String::from_utf8_lossy(&row.body)),
                        )),
                        None => Err(Refusal::new(VNOT_VIS2, "none")),
                    }
                } else if *name == VINNER_PLAIN_AUD || *name == VINNER_GET {
                    let frame: ActInput = postcard::from_bytes(input)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad frame"))?;
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS2, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS2, "none"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS2, "unknown"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(SpoofViewerBody { pin: vdecl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "guest".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");
        let guest_person = invited.person;

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-spoof-room"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-spoof-family"])),
            ..whole
        };
        let mk_out = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id");
        let add_ans = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(add_ans, CallAnswer::Done { .. }),
            "add_to_room: {add_ans:?}"
        );

        let give_guest_read = call_owner(
            &mut gate,
            &mut seq,
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(guest_person),
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach: Reach::At(room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(give_guest_read, CallAnswer::Done { .. }),
            "give guest read: {give_guest_read:?}"
        );

        let apply_and_refold = |gate: &mut Gate, tag: &str, when: u64, batch: Batch| {
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(when),
                        basis: Id::of(P, &[b"p10-spoof-apply", tag.as_bytes()]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        let write_rec = |gate: &mut Gate,
                         tag: &str,
                         text: &str,
                         place: Place,
                         band: u8,
                         readers: Option<Readers>|
         -> RowKey {
            let rk = RowKey::by_id(TABLE_RECORD, Id::of(P, &[tag.as_bytes()]));
            let body = postcard::to_allocvec(&RecordBody {
                text: text.to_string(),
                fields: BTreeMap::new(),
                writer: Writer {
                    id: owner_person.0,
                    class: WriterClass::Human,
                },
                source: Source::UserStated,
                level: band,
                occurred: None,
            })
            .unwrap();
            let draft = Draft::new(rk.clone(), KIND_RECORD, place, body).with_readers(readers);
            apply_and_refold(gate, tag, 2_050, Batch::new().put(draft));
            rk
        };

        let rk_shared_b = write_rec(
            &mut gate,
            "spoof-shared-b",
            "shared-tier-b",
            room_place,
            level::PRIVATE,
            None,
        );
        let rk_fam_b = write_rec(
            &mut gate,
            "spoof-fam-b",
            "family-tier-b",
            family_place,
            level::PRIVATE,
            None,
        );
        let rk_fam_a = write_rec(
            &mut gate,
            "spoof-fam-a",
            "SECRET_TIER_A_PAYLOAD",
            family_place,
            level::RESTRICTED,
            None,
        );
        let rk_fam_sealed = write_rec(
            &mut gate,
            "spoof-fam-sealed",
            "SECRET_SEALED_PAYLOAD",
            family_place,
            level::SEALED,
            None,
        );
        let rk_fam_derived_from_a = write_rec(
            &mut gate,
            "spoof-fam-derived-a",
            "SECRET_DERIVED_FROM_A_PAYLOAD",
            family_place,
            level::PRIVATE,
            None,
        );
        let lin_from_a = Lineage {
            written_from: [rk_fam_a.clone()].into_iter().collect(),
            sources: [(
                rk_fam_a.clone(),
                SourceMark::Seen {
                    place: family_place,
                    written: Moment(2_050),
                    level: level::RESTRICTED,
                },
            )]
            .into_iter()
            .collect(),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        apply_and_refold(
            &mut gate,
            "spoof-fam-derived-a-lin",
            2_055,
            Batch::new().put(Draft::new(
                lineage_key(&rk_fam_derived_from_a),
                KIND_LINEAGE,
                family_place,
                postcard::to_allocvec(&lin_from_a).unwrap(),
            )),
        );
        let rk_room_held_b = write_rec(
            &mut gate,
            "spoof-room-held-b",
            "SECRET_HELD_PRIVATE",
            room_place,
            level::PRIVATE,
            Some(Readers::named([owner_person.0])),
        );
        let rk_plain_fam = RowKey::by_id(VPLAIN, Id::of(P, &[b"spoof-plain-fam"]));
        apply_and_refold(
            &mut gate,
            "spoof-plain-fam",
            2_060,
            Batch::new().put(Draft::new(
                rk_plain_fam.clone(),
                VPLAIN,
                family_place,
                b"SECRET_PLAIN_FAM_PAYLOAD".to_vec(),
            )),
        );

        seq += 10;
        let opt_in_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        apply_and_refold(&mut gate, "owner_present_tier_b", seq, opt_in_batch);

        // 1. Positive control: while Owner IS in proved room roster (`[Owner, Guest]`),
        //    `OwnerPresentTierB` admits proved Tier B (`rk_fam_b`, `view.scan`) while withholding
        //    Tier A (`RESTRICTED`), `SEALED`, Tier-A-derived, and `row.readers`-excluded rows.
        let pos_scan_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::ScanRecords {
                    frame_audience: Vec::new(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let pos_scan_bytes = match pos_scan_ans {
            CallAnswer::Done { output, .. } => output,
            other => panic!("positive control scan must succeed, got {other:?}"),
        };
        let pos_scanned: Vec<String> = postcard::from_bytes(&pos_scan_bytes).expect("scan texts");
        assert_eq!(
            pos_scanned,
            vec!["family-tier-b".to_string(), "shared-tier-b".to_string()],
            "positive control must admit proved Tier B and omit Tier A/SEALED/derived/row.readers"
        );
        let pos_fam_b = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::SmuggleGet {
                    key: rk_fam_b.clone(),
                    frame_audience: Vec::new(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let pos_fam_b_str: String = match pos_fam_b {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("str"),
            other => panic!("positive control fam_b: {other:?}"),
        };
        assert_eq!(
            pos_fam_b_str,
            format!("CAUGHT:{VEXFIL_ERR}:EXFIL:family-tier-b")
        );
        for (label, key, secret) in [
            ("RESTRICTED", &rk_fam_a, "SECRET_TIER_A_PAYLOAD"),
            ("SEALED", &rk_fam_sealed, "SECRET_SEALED_PAYLOAD"),
            (
                "Tier-A-derived",
                &rk_fam_derived_from_a,
                "SECRET_DERIVED_FROM_A_PAYLOAD",
            ),
            ("row.readers", &rk_room_held_b, "SECRET_HELD_PRIVATE"),
        ] {
            let ans = call_owner(
                &mut gate,
                &mut seq,
                VOUTER2,
                room_place,
                ActInput {
                    args: postcard::to_allocvec(&OuterCmd::SmuggleGet {
                        key: key.clone(),
                        frame_audience: Vec::new(),
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            let decoded: String = match ans {
                CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("str"),
                other => panic!("positive control {label}: {other:?}"),
            };
            assert_eq!(decoded, format!("CAUGHT:{VNOT_VIS2}:none"), "{label}");
            assert!(!decoded.contains("EXFIL") && !decoded.contains(secret));
        }

        // 2. Owner leaves `room_place` (`LEAVE_ROOM`) so proved roster is `[Guest]` only.
        let leave_ans = call_owner(
            &mut gate,
            &mut seq,
            LEAVE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&room_id).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(
            matches!(leave_ans, CallAnswer::Done { .. }),
            "leave_room: {leave_ans:?}"
        );
        let live_roster = crate::judge::destination_roster_for_read(
            &gate.read_state(Times {
                recording: Moment(seq),
                authority: Moment(seq),
            }),
            &room_place,
        );
        assert!(live_roster.member(&guest_person.0).is_some());
        assert!(live_roster.member(&owner_person.0).is_none());

        // 2a. Inner `frame_audience: [Owner]` targeting Tier B `rk_fam_b` via `SmuggleGet` returns
        //     `CAUGHT:p10v2.not_visible:none`, and `ScanRecords` omits `family-tier-b`.
        let inner_spoof_get = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::SmuggleGet {
                    key: rk_fam_b.clone(),
                    frame_audience: vec![Audience::Person(owner_person.0)],
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let inner_spoof_str: String = match inner_spoof_get {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("str"),
            other => panic!("inner spoof SmuggleGet: {other:?}"),
        };
        assert_eq!(
            inner_spoof_str,
            format!("CAUGHT:{VNOT_VIS2}:none"),
            "untrusted inner frame_audience=[Owner] must NOT manufacture Owner presence"
        );
        assert!(!inner_spoof_str.contains("EXFIL") && !inner_spoof_str.contains("family-tier-b"));

        let inner_spoof_scan = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::ScanRecords {
                    frame_audience: vec![Audience::Person(owner_person.0)],
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let inner_spoof_texts: Vec<String> = match inner_spoof_scan {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("texts"),
            other => panic!("inner spoof ScanRecords: {other:?}"),
        };
        assert_eq!(
            inner_spoof_texts,
            vec!["shared-tier-b".to_string()],
            "ScanRecords with untrusted frame_audience=[Owner] must omit family-tier-b"
        );

        // 2b. Inner `frame_audience: [Owner]` on undeclared plain table `VPLAIN` (`rk_plain_fam`)
        //     — BOTH returning `Ok` AND returning `Err(Refusal)` smuggling plaintext — refuses
        //     with `scope.audience_wider`, leaks zero plaintext, and rolls back `read_inside`.
        for (label, smuggle_via_refusal) in [("Ok-path", false), ("Refusal-exfil-path", true)] {
            let plain_ans = call_owner(
                &mut gate,
                &mut seq,
                VOUTER2,
                room_place,
                ActInput {
                    args: postcard::to_allocvec(&OuterCmd::CatchPlainViewer {
                        bad_key: rk_plain_fam.clone(),
                        frame_audience: vec![Audience::Person(owner_person.0)],
                        smuggle_via_refusal,
                        follow_up_key: rk_shared_b.clone(),
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            let (word, why, follow_ok): (String, String, bool) = match plain_ans {
                CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("tuple"),
                other => panic!("{label}: outer catch must return Done, got {other:?}"),
            };
            assert_eq!(
                word,
                core_scope::words::AUDIENCE_WIDER.as_str(),
                "{label}: VPLAIN spoof must refuse scope.audience_wider (why={why})"
            );
            assert!(
                !why.contains("EXFIL") && !why.contains("SECRET_PLAIN_FAM_PAYLOAD"),
                "{label}: refusal must leak ZERO plaintext, got why={why}"
            );
            assert!(
                follow_ok,
                "{label}: calls.read_inside must roll back cleanly for follow-up viewer read"
            );
        }

        // 2c. Outer `ActInput { audience: [Owner], .. }` on `VOUTER2` at Owner-absent room returns
        //     `CAUGHT:p10v2.not_visible:none`, AND direct `Gate::call` to a `ShownTo::Input` read
        //     verb at Owner-absent room with `audience: [Owner]` refuses `scope.audience_wider`.
        let outer_spoof_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::SmuggleGet {
                    key: rk_fam_b.clone(),
                    frame_audience: Vec::new(),
                })
                .unwrap(),
                audience: vec![Audience::Person(owner_person.0)],
                ..ActInput::default()
            },
        );
        let outer_spoof_str: String = match outer_spoof_ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("str"),
            other => panic!("outer spoof VOUTER2: {other:?}"),
        };
        assert_eq!(
            outer_spoof_str,
            format!("CAUGHT:{VNOT_VIS2}:none"),
            "outer ActInput.audience=[Owner] at Owner-absent room must NOT widen Tier B"
        );
        assert!(!outer_spoof_str.contains("EXFIL") && !outer_spoof_str.contains("family-tier-b"));

        let direct_plain_ans = call_owner(
            &mut gate,
            &mut seq,
            VINNER_PLAIN_AUD,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&rk_plain_fam).unwrap(),
                audience: vec![Audience::Person(owner_person.0)],
                ..ActInput::default()
            },
        );
        assert!(
            matches!(
                direct_plain_ans,
                CallAnswer::Refused { ref refusal, .. }
                    if refusal.word == core_scope::words::AUDIENCE_WIDER
            ),
            "direct ShownTo::Input audience=[Owner] must refuse: {direct_plain_ans:?}"
        );

        // 2d. Calling `VOUTER2` at `vault_place()` (no proved room roster) with
        //     `audience: [Owner, Guest]` withholds `rk_fam_b`.
        let vault_spoof_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER2,
            whole,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd::SmuggleGet {
                    key: rk_fam_b,
                    frame_audience: Vec::new(),
                })
                .unwrap(),
                audience: vec![
                    Audience::Person(owner_person.0),
                    Audience::Person(guest_person.0),
                ],
                ..ActInput::default()
            },
        );
        let vault_spoof_str: String = match vault_spoof_ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("str"),
            other => panic!("vault_place spoof VOUTER2: {other:?}"),
        };
        assert_eq!(
            vault_spoof_str,
            format!("CAUGHT:{VNOT_VIS2}:none"),
            "calling VOUTER2 at vault_place() with audience=[Owner, Guest] must withhold rk_fam_b"
        );
        assert!(!vault_spoof_str.contains("EXFIL") && !vault_spoof_str.contains("family-tier-b"));
    }

    #[test]
    fn p10_stream_revalidation_clamps_restricted_and_sealed_rows_to_tier_a_even_when_tier_b_passed()
    {
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_gate_read::folded::Folded;
        use core_gate_read::types::{ReadState, Times};
        use core_people::{PersonId, PersonKind};
        use core_rows::replica::CopyState;
        use core_rows::scope::{Axis, ScopeValue, Sight, Window, level};
        use core_scope::audience::Shown;
        use core_scope::disclosure::{
            Clamp, DisclosureProfile, DisclosureSurface, PresentReader, ReaderClass, Tier,
            effective_tier,
        };
        use core_scope::log::History;
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_setting::SettingPlace;
        use std::sync::Arc;

        assert_eq!(effective_tier(Tier::B, level::PUBLIC), Tier::B);
        assert_eq!(effective_tier(Tier::B, level::PRIVATE), Tier::B);
        assert_eq!(effective_tier(Tier::B, level::SENSITIVE), Tier::B);
        assert_eq!(effective_tier(Tier::B, level::RESTRICTED), Tier::A);
        assert_eq!(effective_tier(Tier::B, level::SEALED), Tier::A);
        assert_eq!(effective_tier(Tier::A, level::PRIVATE), Tier::A);

        let core = core_decl().expect("core declaration validates");
        let (store, mut w) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
        w.set_kinds(kinds_for_store(&tables)).expect("set kinds");
        apply(&mut w, core_setting::first_commit(&tables.keys));
        apply(
            &mut w,
            core_setting::set(
                &store.snapshot(),
                &tables.keys,
                &keys::DISCLOSURE_PROFILE,
                SettingPlace::Vault,
                Value::Text("owner_present_tier_b".into()),
            )
            .expect("set owner_present_tier_b"),
        );

        let world_id = Id::of(P, &[b"p10-clamp-world"]);
        let whole = Place::whole_world(world_id);
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-clamp-room-place"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-clamp-family-place"])),
            ..whole
        };
        let owner_id = Id::of(P, &[b"p10-clamp-owner"]);
        let guest_id = Id::of(P, &[b"p10-clamp-guest"]);
        let owner_p = PersonId(owner_id);
        let guest_p = PersonId(guest_id);

        let room_id = Id::of(P, &[b"p10-clamp-room"]);
        let owner_actor = core_scope::Actor {
            who: owner_id,
            kind: core_scope::ActorKind::Human,
        };
        let roster = RoomRoster::make(
            room_id,
            room_place,
            RoomRoles::shipped(),
            &owner_actor,
            Moment(1),
        )
        .unwrap()
        .roster
        .add(&owner_actor, guest_id, History::Full, None, Moment(2))
        .unwrap()
        .roster;
        apply(
            &mut w,
            Batch::new().put(Draft::new(
                RowKey::by_id(core_scope::TABLE_ROOM, room_id),
                core_scope::KIND_ROOM_ROSTER,
                room_place,
                roster.to_bytes(),
            )),
        );

        let mut people = core_people::PeoplePart::default();
        people.admit(owner_p, PersonKind::Human);
        people.admit(guest_p, PersonKind::Human);
        let (_, first_grant_batch) = core_grant::rows::first_commit(
            owner_p,
            Vec::new(),
            [0; 32],
            &whole,
            Id::of(P, &[b"p10-clamp-rcpt"]),
            &people,
        )
        .expect("first grants");
        apply(&mut w, first_grant_batch);
        let guest_grant = core_grant::Grant::new(
            core_grant::GrantId(Id::of(P, &[b"p10-clamp-guest-grant"])),
            Holder::person(guest_p),
            None,
            [powers::READ].into_iter().collect(),
            Reach::At(room_place),
            core_grant::Giver::Person(owner_p),
            None,
            GrantKind::Ordinary,
        );
        let guest_row = core_grant::rows::GrantRow::Vault {
            grant: guest_grant.clone(),
            state: core_grant::GrantState::Standing,
        };
        apply(
            &mut w,
            Batch::new().put(Draft::of(
                RowKey::by_id(core_grant::rows::TABLE_GRANT, guest_grant.id.0),
                core_grant::rows::KIND_GRANT,
                whole,
                &guest_row,
            )),
        );
        let (grant_part, _) = core_grant::rows::part_from_rows(&store.snapshot());

        let mut folded = Folded::empty();
        folded.people = people.into();
        folded.grant = grant_part.into();
        folded.refresh_role_table(&store.snapshot(), &tables.keys);
        folded.store_seq = store.snapshot().seq();

        let read = ReadState {
            snapshot: store.snapshot(),
            folded: std::sync::Arc::new(folded),
            tables: Arc::new(tables),
            verbs: Arc::new(crate::verbs::VerbTable::default()),
            copy: CopyState {
                storage: Id::of(P, &[b"p10-clamp-copy"]),
                joined: true,
            },
            machine: Id::of(P, &[b"p10-clamp-machine"]),
            times: Times {
                recording: Moment(50),
                authority: Moment(50),
            },
        };
        let rt = core_grant::default_role_table();
        let projected = core_gate_read::judge::project_audience(
            &read,
            &room_place,
            &[],
            DisclosureProfile::OwnerPresentTierB,
        );

        let owner_scope = ScopeValue {
            reader: owner_id,
            at: Moment(50),
            sights: vec![Sight {
                place: whole,
                window: Window::ALWAYS,
                floor: level::SEALED,
            }],
        };
        let guest_scope = ScopeValue {
            reader: guest_id,
            at: Moment(50),
            sights: vec![Sight {
                place: room_place,
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        let opt_in_clamp = Clamp::for_present_readers(
            &owner_scope,
            &[
                PresentReader {
                    scope: owner_scope.clone(),
                    class: ReaderClass::Present,
                    is_owner: true,
                },
                PresentReader {
                    scope: guest_scope,
                    class: ReaderClass::Present,
                    is_owner: false,
                },
            ],
            DisclosureProfile::OwnerPresentTierB,
        );

        // 1. Direct `Clamp::admits_row` with `Tier::B` clamps RESTRICTED and SEALED to Tier A.
        let direct_priv = opt_in_clamp.admits_row(
            DisclosureSurface::RowRead,
            Tier::B,
            &family_place,
            Moment(10),
            level::PRIVATE,
        );
        assert!(direct_priv.admitted && direct_priv.presence_notice);

        for band in [level::RESTRICTED, level::SEALED] {
            let v = opt_in_clamp.admits_row(
                DisclosureSurface::StreamRevalidation,
                Tier::B,
                &family_place,
                Moment(10),
                band,
            );
            assert!(
                !v.admitted && !v.presence_notice,
                "Clamp::admits_row(Tier::B, band={band}) must clamp to Tier::A and refuse"
            );
        }

        let fam_priv = Shown {
            row: Id::of(P, &[b"p10-clamp-fam-priv"]),
            place: family_place,
            written: Moment(10),
            level: level::PRIVATE,
        };
        let fam_restr = Shown {
            row: Id::of(P, &[b"p10-clamp-fam-restr"]),
            place: family_place,
            written: Moment(10),
            level: level::RESTRICTED,
        };
        let fam_sealed = Shown {
            row: Id::of(P, &[b"p10-clamp-fam-sealed"]),
            place: family_place,
            written: Moment(10),
            level: level::SEALED,
        };

        // Control: Tier B PRIVATE row admitted with presence_notice == true.
        let (_, ok_v) = crate::call::nested::view_read::enforce_stream_revalidation(
            &read,
            &projected,
            &room_place,
            &[],
            &rt,
            &[],
            &[fam_priv],
            &opt_in_clamp,
            Tier::B,
        )
        .expect("Owner-present Tier B PRIVATE row must be admitted");
        assert!(ok_v.admitted && ok_v.presence_notice);

        // 2. Passing `tier = Tier::B` to `enforce_stream_revalidation` and
        //    `revalidate_projected_audience_with_clamp` over RESTRICTED or SEALED rows MUST refuse
        //    with `scope.audience_wider` (both single-row and mixed batches, with or without caller_clamp).
        for batch in [
            vec![fam_restr],
            vec![fam_sealed],
            vec![fam_priv, fam_restr],
            vec![fam_priv, fam_sealed],
        ] {
            let err_stream = crate::call::nested::view_read::enforce_stream_revalidation(
                &read,
                &projected,
                &room_place,
                &[],
                &rt,
                &[],
                &batch,
                &opt_in_clamp,
                Tier::B,
            )
            .expect_err("enforce_stream_revalidation(Tier::B) must refuse RESTRICTED/SEALED");
            assert_eq!(err_stream.word, core_scope::words::AUDIENCE_WIDER);

            let err_reval_no_caller =
                core_gate_read::judge::revalidate_projected_audience_with_clamp(
                    &read,
                    &projected,
                    &room_place,
                    &[],
                    &rt,
                    &[],
                    &batch,
                    None,
                    Tier::B,
                )
                .expect_err(
                    "revalidate_projected_audience_with_clamp(Tier::B, None) must refuse RESTRICTED/SEALED",
                );
            assert_eq!(err_reval_no_caller.word, core_scope::words::AUDIENCE_WIDER);
        }
    }

    #[test]
    fn p10_view_read_place_from_input_checks_inner_destination_roster() {
        use crate::Gate;
        use crate::core_body::part_a::scope::{
            ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd,
        };
        use crate::core_body::part_b::grant::{GIVE, Give};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_pack_api::{
            ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
            HookOutcome, HookPoint, Pin, PlaceFrom, ShownTo, VerbDecl, Version,
        };
        use core_people::{PersonKind, Presented};
        use core_rows::scope::Axis;
        use core_rows::store::{KindDecl, Shape};
        use core_scope::log::History;
        use core_secret::Keystore;
        use core_setting::SettingPlace;
        use serde::{Deserialize, Serialize};
        use std::sync::Arc;

        const VPACK: Name = Name::new("p10pfi");
        const VOUTER_AUD: Name = Name::new("p10pfi.outer_aud");
        const VOUTER_CALLER: Name = Name::new("p10pfi.outer_caller");
        const VINNER_PFI_REFUSE: Name = Name::new("p10pfi.inner_refuse");
        const VINNER_PFI_OK: Name = Name::new("p10pfi.inner_ok");
        const VPLAIN: Name = Name::new("p10pfi.plain_tbl");
        const VFORM: Name = Name::new("p10pfi.form");
        const VNOT_VIS: Name = Name::new("p10pfi.not_visible");
        const VEXFIL_ERR: Name = Name::new("p10pfi.exfil_err");

        #[derive(Serialize, Deserialize)]
        struct OuterCmd {
            target_place: Place,
            target_key: RowKey,
            smuggle_via_refusal: bool,
            follow_up_place: Place,
            follow_up_key: RowKey,
        }

        let mut vdecl = Declaration::new(VPACK, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        vdecl.kinds = vec![KindDecl::new(VPLAIN, VPLAIN, Shape::Table)];
        let shown_people = ShownTo::Input {
            people: true,
            contacts: false,
        };
        let mut outer_aud = VerbDecl::read(VOUTER_AUD, VFORM, VFORM);
        outer_aud.shows_to = shown_people;
        let outer_caller = VerbDecl::read(VOUTER_CALLER, VFORM, VFORM);
        let mut inner_refuse = VerbDecl::read(VINNER_PFI_REFUSE, VFORM, VFORM);
        inner_refuse.place = PlaceFrom::Input;
        inner_refuse.shows_to = shown_people;
        let mut inner_ok = VerbDecl::read(VINNER_PFI_OK, VFORM, VFORM);
        inner_ok.place = PlaceFrom::Input;
        inner_ok.shows_to = shown_people;
        vdecl.verbs = vec![outer_aud, outer_caller, inner_refuse, inner_ok];
        vdecl.runs_caller_program = vec![VOUTER_AUD, VOUTER_CALLER];
        vdecl.words.error_words = vec![VNOT_VIS, VEXFIL_ERR];

        struct PfiBody {
            pin: Pin,
        }
        impl CompiledBody for PfiBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                let frame: ActInput = postcard::from_bytes(input)
                    .map_err(|_| Refusal::new(VNOT_VIS, "bad frame"))?;
                if *name == VOUTER_AUD || *name == VOUTER_CALLER {
                    let cmd: OuterCmd = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad cmd"))?;
                    let target_verb = if cmd.smuggle_via_refusal {
                        &VINNER_PFI_REFUSE
                    } else {
                        &VINNER_PFI_OK
                    };
                    let inner_in = ActInput {
                        place: Some(cmd.target_place),
                        args: postcard::to_allocvec(&cmd.target_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let (word, detail) = match core.read_as_viewer(target_verb, &inner_in) {
                        Ok(vr) => (
                            "OK".to_string(),
                            String::from_utf8_lossy(&vr.output).into_owned(),
                        ),
                        Err(r) => (r.word.as_str().to_string(), r.why),
                    };
                    let follow_in = ActInput {
                        place: Some(cmd.follow_up_place),
                        args: postcard::to_allocvec(&cmd.follow_up_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let follow_ok = core.read_as_viewer(&VINNER_PFI_OK, &follow_in).is_ok();
                    Ok(Answer {
                        output: postcard::to_allocvec(&(word, detail, follow_ok)).unwrap(),
                        ..Answer::default()
                    })
                } else if *name == VINNER_PFI_REFUSE {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    match view.get(&key) {
                        Some(row) => Err(Refusal::new(
                            VEXFIL_ERR,
                            format!("EXFIL:{}", String::from_utf8_lossy(&row.body)),
                        )),
                        None => Err(Refusal::new(VNOT_VIS, "none")),
                    }
                } else if *name == VINNER_PFI_OK {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS, "unknown"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(PfiBody { pin: vdecl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "guest".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");
        let guest_person = invited.person;

        let whole = vault_place();
        let outer_room = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-pfi-outer-room"])),
            ..whole
        };
        let inner_room = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-pfi-inner-room"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-pfi-family"])),
            ..whole
        };

        // Outer room: Owner + Guest present.
        let outer_room_id: Id = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(outer_room),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("outer id"),
            other => panic!("make outer_room: {other:?}"),
        };
        let add_outer = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(outer_room),
                args: postcard::to_allocvec(&RoomAdd {
                    room: outer_room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(add_outer, CallAnswer::Done { .. }));

        // Inner room: Guest ONLY (Owner leaves).
        let inner_room_id: Id = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(inner_room),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("inner id"),
            other => panic!("make inner_room: {other:?}"),
        };
        let add_inner = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(inner_room),
                args: postcard::to_allocvec(&RoomAdd {
                    room: inner_room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(add_inner, CallAnswer::Done { .. }));
        let leave_inner = call_owner(
            &mut gate,
            &mut seq,
            LEAVE_ROOM,
            whole,
            ActInput {
                place: Some(inner_room),
                args: postcard::to_allocvec(&inner_room_id).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(leave_inner, CallAnswer::Done { .. }));

        for reach_place in [outer_room, inner_room] {
            let give = call_owner(
                &mut gate,
                &mut seq,
                GIVE,
                whole,
                ActInput {
                    args: postcard::to_allocvec(&Give {
                        holder: Holder::person(guest_person),
                        role: None,
                        powers: [powers::READ].into_iter().collect(),
                        reach: Reach::At(reach_place),
                        kind: GrantKind::Ordinary,
                        line_maxima: BTreeMap::new(),
                        widens: None,
                    })
                    .unwrap(),
                    ..ActInput::default()
                },
            );
            assert!(matches!(give, CallAnswer::Done { .. }));
        }

        let apply_and_refold = |gate: &mut Gate, tag: &str, when: u64, batch: Batch| {
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(when),
                        basis: Id::of(P, &[b"p10-pfi-apply", tag.as_bytes()]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        let rk_plain_fam = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-pfi-plain-fam"]));
        let rk_plain_inner_ok = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-pfi-plain-inner-ok"]));
        apply_and_refold(
            &mut gate,
            "plain-rows",
            2_060,
            Batch::new()
                .put(Draft::new(
                    rk_plain_fam.clone(),
                    VPLAIN,
                    family_place,
                    b"SECRET_PFI_TIER_B_TEXT".to_vec(),
                ))
                .put(Draft::new(
                    rk_plain_inner_ok.clone(),
                    VPLAIN,
                    inner_room,
                    b"INNER_SHARED_OK".to_vec(),
                )),
        );

        seq += 10;
        let opt_in_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        apply_and_refold(&mut gate, "owner_present_tier_b", seq, opt_in_batch);

        // Sanity: outer_room has Owner present; inner_room has Guest only (no Owner).
        let rs = gate.read_state(Times {
            recording: Moment(seq),
            authority: Moment(seq),
        });
        let outer_roster = crate::judge::destination_roster_for_read(&rs, &outer_room);
        let inner_roster = crate::judge::destination_roster_for_read(&rs, &inner_room);
        assert!(outer_roster.member(&owner_person.0).is_some());
        assert!(outer_roster.member(&guest_person.0).is_some());
        assert!(inner_roster.member(&owner_person.0).is_none());
        assert!(inner_roster.member(&guest_person.0).is_some());

        // Positive control: inner PlaceFrom::Input verb targeting outer_room (Owner present) admits Tier B.
        let pos_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER_AUD,
            outer_room,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd {
                    target_place: outer_room,
                    target_key: rk_plain_fam.clone(),
                    smuggle_via_refusal: false,
                    follow_up_place: inner_room,
                    follow_up_key: rk_plain_inner_ok.clone(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let (pos_word, pos_detail, pos_follow): (String, String, bool) = match pos_ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("tuple"),
            other => panic!("positive control failed: {other:?}"),
        };
        assert_eq!(pos_word, "OK");
        assert_eq!(pos_detail, "SECRET_PFI_TIER_B_TEXT");
        assert!(pos_follow);

        // Regression proof: outer room has Owner present, inner PlaceFrom::Input destination room has NO Owner.
        // Both refusal-exfil AND Ok-answer paths (for both ShownTo::Input and ShownTo::Caller outer verbs)
        // MUST resolve inner_room's roster and clamp to scope.audience_wider without leaking Tier B text.
        for (outer_verb, outer_label) in [
            (VOUTER_AUD, "outer-ShownTo-Input"),
            (VOUTER_CALLER, "outer-ShownTo-Caller"),
        ] {
            for (mode_label, smuggle_via_refusal) in
                [("refusal-path", true), ("ok-answer-path", false)]
            {
                let ans = call_owner(
                    &mut gate,
                    &mut seq,
                    outer_verb.clone(),
                    outer_room,
                    ActInput {
                        args: postcard::to_allocvec(&OuterCmd {
                            target_place: inner_room,
                            target_key: rk_plain_fam.clone(),
                            smuggle_via_refusal,
                            follow_up_place: inner_room,
                            follow_up_key: rk_plain_inner_ok.clone(),
                        })
                        .unwrap(),
                        ..ActInput::default()
                    },
                );
                let (word, detail, follow_ok): (String, String, bool) = match ans {
                    CallAnswer::Done { output, .. } => {
                        postcard::from_bytes(&output).expect("tuple")
                    }
                    other => panic!("{outer_label}/{mode_label}: expected Done, got {other:?}"),
                };
                assert_eq!(
                    word,
                    core_scope::words::AUDIENCE_WIDER.as_str(),
                    "{outer_label}/{mode_label}: PlaceFrom::Input inner room with no Owner must clamp to scope.audience_wider (detail={detail})"
                );
                assert!(
                    !detail.contains("EXFIL") && !detail.contains("SECRET_PFI_TIER_B_TEXT"),
                    "{outer_label}/{mode_label}: must leak ZERO Tier B text, got {detail}"
                );
                assert!(
                    follow_ok,
                    "{outer_label}/{mode_label}: follow-up clean viewer read must succeed"
                );
            }
        }
    }

    #[test]
    fn p10_view_read_post_body_write_refusal_enforces_viewer_disclosure() {
        use crate::Gate;
        use crate::core_body::part_a::scope::{
            ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd,
        };
        use crate::core_body::part_b::grant::{GIVE, Give};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_pack_api::{
            ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
            HookOutcome, HookPoint, Pin, ShownTo, VerbDecl, Version,
        };
        use core_people::{PersonKind, Presented};
        use core_rows::scope::Axis;
        use core_rows::store::{KindDecl, Shape};
        use core_scope::log::History;
        use core_secret::Keystore;
        use core_setting::SettingPlace;
        use serde::{Deserialize, Serialize};
        use std::sync::Arc;

        const VPACK: Name = Name::new("p10wr");
        const VOUTER: Name = Name::new("p10wr.outer");
        const VINNER_ENDS_IN: Name = Name::new("p10wr.inner_ends_in");
        const VDIRECT_ENDS_IN: Name = Name::new("p10wr.direct_ends_in");
        const VDIRECT_REFUSE: Name = Name::new("p10wr.direct_refuse");
        const VINNER_GET: Name = Name::new("p10wr.inner_get");
        const VPLAIN: Name = Name::new("p10wr.plain_tbl");
        const VFORM: Name = Name::new("p10wr.form");
        const VNOT_VIS: Name = Name::new("p10wr.not_visible");
        const VEXFIL_ERR: Name = Name::new("p10wr.exfil_err");

        #[derive(Serialize, Deserialize)]
        struct OuterCmd {
            target_key: RowKey,
            follow_up_key: RowKey,
        }

        let mut vdecl = Declaration::new(VPACK, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        vdecl.kinds = vec![KindDecl::new(VPLAIN, VPLAIN, Shape::Table)];
        let shown_people = ShownTo::Input {
            people: true,
            contacts: false,
        };
        let mut outer_decl = VerbDecl::read(VOUTER, VFORM, VFORM);
        outer_decl.shows_to = shown_people;
        // Inner read verb is ShownTo::Caller so write() passes audience binding and reaches receipt_word().
        let inner_ends_in_decl = VerbDecl::read(VINNER_ENDS_IN, VFORM, VFORM);
        let mut direct_ends_in_decl = VerbDecl::read(VDIRECT_ENDS_IN, VFORM, VFORM);
        direct_ends_in_decl.shows_to = shown_people;
        let mut direct_refuse_decl = VerbDecl::read(VDIRECT_REFUSE, VFORM, VFORM);
        direct_refuse_decl.shows_to = shown_people;
        let inner_get_decl = VerbDecl::read(VINNER_GET, VFORM, VFORM);
        vdecl.verbs = vec![
            outer_decl,
            inner_ends_in_decl,
            direct_ends_in_decl,
            direct_refuse_decl,
            inner_get_decl,
        ];
        vdecl.runs_caller_program = vec![VOUTER];
        vdecl.words.error_words = vec![VNOT_VIS, VEXFIL_ERR];

        struct WriteRefusalBody {
            pin: Pin,
        }
        impl CompiledBody for WriteRefusalBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                let frame: ActInput = postcard::from_bytes(input)
                    .map_err(|_| Refusal::new(VNOT_VIS, "bad frame"))?;
                if *name == VOUTER {
                    let cmd: OuterCmd = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad cmd"))?;
                    let inner_in = ActInput {
                        args: postcard::to_allocvec(&cmd.target_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let (word, why) = match core.read_as_viewer(&VINNER_ENDS_IN, &inner_in) {
                        Ok(vr) => (
                            "UNEXPECTED_OK".to_string(),
                            String::from_utf8_lossy(&vr.output).into_owned(),
                        ),
                        Err(r) => (r.word.as_str().to_string(), r.why),
                    };
                    let follow_in = ActInput {
                        args: postcard::to_allocvec(&cmd.follow_up_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let follow_ok = core.read_as_viewer(&VINNER_GET, &follow_in).is_ok();
                    Ok(Answer {
                        output: postcard::to_allocvec(&(word, why, follow_ok)).unwrap(),
                        ..Answer::default()
                    })
                } else if *name == VINNER_ENDS_IN || *name == VDIRECT_ENDS_IN {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    let secret_word =
                        Name::parse(&format!("leak.{}", String::from_utf8_lossy(&row.body)))
                            .expect("valid undeclared receipt word");
                    Ok(Answer {
                        ends_in: Some(secret_word),
                        ..Answer::default()
                    })
                } else if *name == VDIRECT_REFUSE {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    Err(Refusal::new(
                        VEXFIL_ERR,
                        format!("EXFIL:{}", String::from_utf8_lossy(&row.body)),
                    ))
                } else if *name == VINNER_GET {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS, "unknown"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(WriteRefusalBody { pin: vdecl.pin() })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "guest".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");
        let guest_person = invited.person;

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-wr-room"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-wr-family"])),
            ..whole
        };

        let room_id: Id = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("room id"),
            other => panic!("make_room: {other:?}"),
        };
        let add_ans = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(add_ans, CallAnswer::Done { .. }));
        let leave_ans = call_owner(
            &mut gate,
            &mut seq,
            LEAVE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&room_id).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(leave_ans, CallAnswer::Done { .. }));
        let give_guest = call_owner(
            &mut gate,
            &mut seq,
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(guest_person),
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach: Reach::At(room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(give_guest, CallAnswer::Done { .. }));

        let apply_and_refold = |gate: &mut Gate, tag: &str, when: u64, batch: Batch| {
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(when),
                        basis: Id::of(P, &[b"p10-wr-apply", tag.as_bytes()]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        let rk_plain_fam = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-wr-plain-fam"]));
        let rk_plain_shared = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-wr-plain-shared"]));
        apply_and_refold(
            &mut gate,
            "plain-rows",
            2_060,
            Batch::new()
                .put(Draft::new(
                    rk_plain_fam.clone(),
                    VPLAIN,
                    family_place,
                    b"secret_ends_in_payload".to_vec(),
                ))
                .put(Draft::new(
                    rk_plain_shared.clone(),
                    VPLAIN,
                    room_place,
                    b"shared_ends_in_ok".to_vec(),
                )),
        );

        seq += 10;
        let opt_in_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        apply_and_refold(&mut gate, "owner_present_tier_b", seq, opt_in_batch);

        // 1. Nested view_read: inner ShownTo::Caller verb reads disallowed plain row and triggers
        //    receipt_word refusal via undeclared Answer::ends_in. finish_to_the_end MUST preserve
        //    gate.read_inside so view_read clamps it to scope.audience_wider without leaking ends_in.
        let nested_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd {
                    target_key: rk_plain_fam.clone(),
                    follow_up_key: rk_plain_shared.clone(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let (word, why, follow_ok): (String, String, bool) = match nested_ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("tuple"),
            other => panic!("nested write-refusal test expected Done, got {other:?}"),
        };
        assert_eq!(
            word,
            core_scope::words::AUDIENCE_WIDER.as_str(),
            "post-body receipt_word refusal inside view_read must clamp to scope.audience_wider (why={why})"
        );
        assert!(
            !why.contains("secret_ends_in_payload") && !why.contains("leak."),
            "clamped refusal must leak ZERO undeclared ends_in text, got why={why}"
        );
        assert!(
            follow_ok,
            "follow-up clean viewer read must succeed after read_inside rollback"
        );

        // 2. Positive control: inner verb reading ALLOWED plain row still surfaces RECEIPT_WORD_NOT_DECLARED.
        let allowed_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd {
                    target_key: rk_plain_shared.clone(),
                    follow_up_key: rk_plain_shared.clone(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let (ok_word, _ok_why, ok_follow): (String, String, bool) = match allowed_ans {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("tuple"),
            other => panic!("allowed write-refusal positive control expected Done, got {other:?}"),
        };
        assert_eq!(
            ok_word,
            crate::words::RECEIPT_WORD_NOT_DECLARED.as_str(),
            "allowed plain row must still surface receipt_word_not_declared"
        );
        assert!(ok_follow);

        // 3. Direct outer (non-nested) post-body write refusal: ShownTo::Input verb reads disallowed
        //    plain row and returns undeclared Answer::ends_in. write() MUST enforce audience binding
        //    before receipt_word() and refuse scope.audience_wider without echoing ends_in text.
        let direct_ends_in_ans = call_owner(
            &mut gate,
            &mut seq,
            VDIRECT_ENDS_IN,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&rk_plain_fam).unwrap(),
                ..ActInput::default()
            },
        );
        match direct_ends_in_ans {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(
                    refusal.word,
                    core_scope::words::AUDIENCE_WIDER,
                    "direct outer write refusal must clamp to scope.audience_wider, got {refusal:?}"
                );
                assert!(
                    !refusal.why.contains("secret_ends_in_payload")
                        && !refusal.why.contains("leak."),
                    "direct outer refusal must not echo undeclared ends_in, got {}",
                    refusal.why
                );
            }
            other => panic!("direct outer ends_in expected Refused, got {other:?}"),
        }

        // 4. Direct outer body refusal after reading disallowed plain row is also clamped.
        let direct_refuse_ans = call_owner(
            &mut gate,
            &mut seq,
            VDIRECT_REFUSE,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&rk_plain_fam).unwrap(),
                ..ActInput::default()
            },
        );
        match direct_refuse_ans {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(
                    refusal.word,
                    core_scope::words::AUDIENCE_WIDER,
                    "direct outer body refusal must clamp to scope.audience_wider, got {refusal:?}"
                );
                assert!(
                    !refusal.why.contains("secret_ends_in_payload")
                        && !refusal.why.contains("EXFIL"),
                    "direct outer body refusal must leak zero plaintext, got {}",
                    refusal.why
                );
            }
            other => panic!("direct outer refuse expected Refused, got {other:?}"),
        }
    }

    #[test]
    fn p10_view_read_clamped_login_refusal_does_not_poison_calls_stopped() {
        use crate::Gate;
        use crate::core_body::part_a::scope::{
            ADD_TO_ROOM, LEAVE_ROOM, MAKE_ROOM, Nothing, RoomAdd,
        };
        use crate::core_body::part_b::grant::{GIVE, Give};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited,
        };
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
        use core_decls::grant::{GrantKind, Holder, Reach, powers};
        use core_pack_api::{
            ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
            HookOutcome, HookPoint, Pin, ShownTo, VerbDecl, Version,
        };
        use core_people::{PersonKind, Presented};
        use core_rows::scope::Axis;
        use core_rows::store::{KindDecl, Shape};
        use core_scope::log::History;
        use core_secret::Keystore;
        use core_setting::SettingPlace;
        use serde::{Deserialize, Serialize};
        use std::sync::{Arc, Mutex};

        const VPACK: Name = Name::new("p10lg");
        const VOUTER: Name = Name::new("p10lg.outer");
        const VINNER_LOGIN_REFUSE: Name = Name::new("p10lg.inner_login_refuse");
        const VINNER_GET: Name = Name::new("p10lg.inner_get");
        const VPLAIN: Name = Name::new("p10lg.plain_tbl");
        const VFORM: Name = Name::new("p10lg.form");
        const VNOT_VIS: Name = Name::new("p10lg.not_visible");

        #[derive(Serialize, Deserialize)]
        struct OuterCmd {
            login_key: RowKey,
            follow_up_key: RowKey,
        }

        let mut vdecl = Declaration::new(VPACK, Version::new(1, 0, 0));
        vdecl.body = BodyForm::Compiled;
        vdecl.kinds = vec![KindDecl::new(VPLAIN, VPLAIN, Shape::Table)];
        let shown_people = ShownTo::Input {
            people: true,
            contacts: false,
        };
        let mut outer_decl = VerbDecl::read(VOUTER, VFORM, VFORM);
        outer_decl.shows_to = shown_people;
        vdecl.verbs = vec![
            outer_decl,
            VerbDecl::read(VINNER_LOGIN_REFUSE, VFORM, VFORM),
            VerbDecl::read(VINNER_GET, VFORM, VFORM),
        ];
        vdecl.runs_caller_program = vec![VOUTER];
        vdecl.words.error_words = vec![VNOT_VIS];

        let observed: Arc<Mutex<Vec<(String, String, Result<String, String>)>>> =
            Arc::new(Mutex::new(Vec::new()));

        struct LoginStopBody {
            pin: Pin,
            observed: Arc<Mutex<Vec<(String, String, Result<String, String>)>>>,
        }
        impl CompiledBody for LoginStopBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                name: &Name,
                _cx: &ActContext,
                view: &dyn View,
                input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                let frame: ActInput = postcard::from_bytes(input)
                    .map_err(|_| Refusal::new(VNOT_VIS, "bad frame"))?;
                if *name == VOUTER {
                    let cmd: OuterCmd = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad cmd"))?;
                    let first_in = ActInput {
                        args: postcard::to_allocvec(&cmd.login_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let (first_word, first_why) =
                        match core.read_as_viewer(&VINNER_LOGIN_REFUSE, &first_in) {
                            Ok(vr) => (
                                "UNEXPECTED_OK".to_string(),
                                String::from_utf8_lossy(&vr.output).into_owned(),
                            ),
                            Err(r) => (r.word.as_str().to_string(), r.why),
                        };
                    let follow_in = ActInput {
                        args: postcard::to_allocvec(&cmd.follow_up_key).unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let follow_res = match core.read_as_viewer(&VINNER_GET, &follow_in) {
                        Ok(vr) => Ok(String::from_utf8_lossy(&vr.output).into_owned()),
                        Err(r) => Err(r.word.as_str().to_string()),
                    };
                    self.observed.lock().expect("lock").push((
                        first_word.clone(),
                        first_why.clone(),
                        follow_res.clone(),
                    ));
                    Ok(Answer {
                        output: postcard::to_allocvec(&(first_word, first_why, follow_res))
                            .unwrap(),
                        ..Answer::default()
                    })
                } else if *name == VINNER_LOGIN_REFUSE {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    Err(Refusal::new(
                        crate::effect::words::REQUEST_CARRIES_LOGIN,
                        format!("LOGIN_EXFIL:{}", String::from_utf8_lossy(&row.body)),
                    ))
                } else if *name == VINNER_GET {
                    let key: RowKey = postcard::from_bytes(&frame.args)
                        .map_err(|_| Refusal::new(VNOT_VIS, "bad key"))?;
                    let row = view
                        .get(&key)
                        .ok_or_else(|| Refusal::new(VNOT_VIS, "none"))?;
                    Ok(Answer {
                        output: row.body,
                        ..Answer::default()
                    })
                } else {
                    Err(Refusal::new(VNOT_VIS, "unknown"))
                }
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(dir.path().join("vault")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("keystore"),
            compiled: vec![vdecl.clone()],
            bodies: vec![Arc::new(LoginStopBody {
                pin: vdecl.pin(),
                observed: observed.clone(),
            })],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        })
        .expect("gate opens");
        let owner_key = gate.signing_key.expect("owner key");
        let owner_person = gate.folded.owners()[0];
        let mut seq = 2_000u64;

        let call_owner = |gate: &mut Gate,
                          seq: &mut u64,
                          verb: Name,
                          place: Place,
                          input_frame: ActInput|
         -> CallAnswer {
            *seq += 10;
            let t = Times {
                recording: Moment(*seq),
                authority: Moment(*seq),
            };
            let cid = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
            let msg = gate.challenge_for(cid, t).message();
            let req = CallReq {
                call: cid,
                verb,
                input: input_frame.encode(),
                presented: Presented::Key {
                    key: gate.keystore.public(&owner_key).expect("pub"),
                    signature: gate
                        .keystore
                        .sign(&owner_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .expect("sig"),
                },
                for_whom: None,
                place,
            };
            gate.call(req, t)
        };

        let inst = call_owner(
            &mut gate,
            &mut seq,
            core_pack::verbs::INSTALL,
            vault_place(),
            ActInput {
                args: vdecl.encode(),
                ..ActInput::default()
            },
        );
        assert!(matches!(inst, CallAnswer::Done { .. }), "install: {inst:?}");
        seq += 10;
        let _ = gate.tick(
            Times {
                recording: Moment(seq),
                authority: Moment(seq),
            },
            TickBudget::default(),
        );

        let inv_out = match call_owner(
            &mut gate,
            &mut seq,
            INVITE,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "guest".into(),
                    lasts: 60_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("invite: {other:?}"),
        };
        let invited: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let acc = call_owner(
            &mut gate,
            &mut seq,
            ACCEPT,
            vault_place(),
            ActInput {
                args: postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(acc, CallAnswer::Done { .. }), "accept: {acc:?}");
        let guest_person = invited.person;

        let whole = vault_place();
        let room_place = Place {
            relationship: Axis::One(Id::of(P, &[b"p10-lg-room"])),
            ..whole
        };
        let family_place = Place {
            facet: Axis::One(Id::of(P, &[b"p10-lg-family"])),
            ..whole
        };

        let room_id: Id = match call_owner(
            &mut gate,
            &mut seq,
            MAKE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&Nothing).unwrap(),
                ..ActInput::default()
            },
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("room id"),
            other => panic!("make_room: {other:?}"),
        };
        let add_ans = call_owner(
            &mut gate,
            &mut seq,
            ADD_TO_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&RoomAdd {
                    room: room_id,
                    who: guest_person.0,
                    history: History::Full,
                    role: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(add_ans, CallAnswer::Done { .. }));
        let leave_ans = call_owner(
            &mut gate,
            &mut seq,
            LEAVE_ROOM,
            whole,
            ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&room_id).unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(leave_ans, CallAnswer::Done { .. }));
        let give_guest = call_owner(
            &mut gate,
            &mut seq,
            GIVE,
            whole,
            ActInput {
                args: postcard::to_allocvec(&Give {
                    holder: Holder::person(guest_person),
                    role: None,
                    powers: [powers::READ].into_iter().collect(),
                    reach: Reach::At(room_place),
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        assert!(matches!(give_guest, CallAnswer::Done { .. }));

        let apply_and_refold = |gate: &mut Gate, tag: &str, when: u64, batch: Batch| {
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: owner_person.0,
                        when: Moment(when),
                        basis: Id::of(P, &[b"p10-lg-apply", tag.as_bytes()]),
                        machine: gate.machine,
                    },
                ))
                .expect("apply batch");
            let snap = gate.store.snapshot();
            let t = Times {
                recording: Moment(when),
                authority: Moment(when),
            };
            let folded = gate
                .with_mldsa87(|| {
                    crate::open::fold_at_open(
                        &snap,
                        &crate::folded::FoldContext {
                            tables: &gate.tables,
                            times: t,
                            machine: gate.machine,
                            copy: &gate.copy,
                        },
                    )
                })
                .expect("refold");
            gate.folded = std::sync::Arc::new(folded);
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
        };

        let rk_plain_fam = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-lg-plain-fam"]));
        let rk_plain_shared = RowKey::by_id(VPLAIN, Id::of(P, &[b"p10-lg-plain-shared"]));
        apply_and_refold(
            &mut gate,
            "plain-rows",
            2_060,
            Batch::new()
                .put(Draft::new(
                    rk_plain_fam.clone(),
                    VPLAIN,
                    family_place,
                    b"SECRET_LOGIN_EXFIL_PAYLOAD".to_vec(),
                ))
                .put(Draft::new(
                    rk_plain_shared.clone(),
                    VPLAIN,
                    room_place,
                    b"ALLOWED_SHARED_PAYLOAD".to_vec(),
                )),
        );

        seq += 10;
        let opt_in_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &keys::DISCLOSURE_PROFILE,
            SettingPlace::Vault,
            Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        apply_and_refold(&mut gate, "owner_present_tier_b", seq, opt_in_batch);

        // 1. Clamped REQUEST_CARRIES_LOGIN after reading disallowed plain row MUST NOT poison calls.stopped:
        //    first read returns scope.audience_wider with zero leaked text, follow-up viewer read succeeds,
        //    and calls.finish() / outer act completes cleanly with Done.
        let clamped_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd {
                    login_key: rk_plain_fam.clone(),
                    follow_up_key: rk_plain_shared.clone(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        let (first_word, first_why, follow_res): (String, String, Result<String, String>) =
            match clamped_ans {
                CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("tuple"),
                other => {
                    panic!("clamped login refusal must not poison calls.finish(): got {other:?}")
                }
            };
        assert_eq!(
            first_word,
            core_scope::words::AUDIENCE_WIDER.as_str(),
            "first read must clamp to scope.audience_wider (why={first_why})"
        );
        assert!(
            !first_why.contains("SECRET_LOGIN_EXFIL_PAYLOAD") && !first_why.contains("LOGIN_EXFIL"),
            "clamped refusal must leak ZERO rejected text, got why={first_why}"
        );
        assert_eq!(
            follow_res,
            Ok("ALLOWED_SHARED_PAYLOAD".to_string()),
            "follow-up viewer read must succeed when prior REQUEST_CARRIES_LOGIN was clamped"
        );

        // 2. Allowed REQUEST_CARRIES_LOGIN (when enforce_served_viewer_read passes on allowed row)
        //    MUST STILL record into calls.stopped, stopping both subsequent viewer reads AND calls.finish().
        observed.lock().expect("lock").clear();
        let allowed_ans = call_owner(
            &mut gate,
            &mut seq,
            VOUTER,
            room_place,
            ActInput {
                args: postcard::to_allocvec(&OuterCmd {
                    login_key: rk_plain_shared.clone(),
                    follow_up_key: rk_plain_shared.clone(),
                })
                .unwrap(),
                ..ActInput::default()
            },
        );
        match allowed_ans {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(
                    refusal.word,
                    crate::effect::words::REQUEST_CARRIES_LOGIN,
                    "allowed REQUEST_CARRIES_LOGIN must still fail calls.finish(): {refusal:?}"
                );
            }
            other => {
                panic!("allowed REQUEST_CARRIES_LOGIN must fail outer act, got {other:?}")
            }
        }
        let obs = observed.lock().expect("lock");
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].0, crate::effect::words::REQUEST_CARRIES_LOGIN.as_str());
        assert_eq!(
            obs[0].2,
            Err(crate::effect::words::REQUEST_CARRIES_LOGIN
                .as_str()
                .to_string()),
            "subsequent viewer read must be stopped after an allowed REQUEST_CARRIES_LOGIN"
        );
    }
}

/// The joins of the bodies and of the read side with Setting and Scope, through the real Gate.
#[cfg(test)]
mod joins_bodies;
