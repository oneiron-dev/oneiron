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
    mod disclosure;
    mod policy;

    use crate::walk::bench::{done, done_as};
    use proofs_host::openings::plain as frame;
    use core_pack_api::{ActInput, Audience};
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
        use core_setting::SettingPlace;
        use policy::{Policy, text};
        let mut p = Policy::new();
        let current = |p: &Policy, revision| {
            group_commit_policy_in_force(&p.store.snapshot(), &p.tables.keys, None, revision)
        };
        assert_eq!(
            current(&p, 1),
            GroupCommitPolicy {
                commit_window_ms: 250,
                suite: ReceiptSuitePolicy::FastPq,
                eligibility: BatchEligibility::PageData,
                retention: ReceiptRetentionPolicy::RetainWithCompaction,
                opt_out: false,
                policy_revision: 1,
                valid: true
            }
        );
        for (key, seed, request, invalid) in [
            (
                keys::DATA_COMMIT_WINDOW_MS,
                Value::Int(250),
                Value::Int(0),
                Value::Int(-5),
            ),
            (
                keys::RECEIPT_SUITE,
                text("fast_pq"),
                text("dual_slh_dsa"),
                text("classical_only"),
            ),
            (
                keys::RECEIPT_BATCH_ELIGIBILITY,
                text("page_data"),
                text("declared"),
                text("everything"),
            ),
            (
                keys::RECEIPT_RETENTION,
                text("retain_with_compaction"),
                text("explicit_unavailable"),
                text("silently_fake"),
            ),
            (
                keys::RECEIPT_OPT_OUT,
                Value::Bool(false),
                Value::Bool(true),
                Value::Int(1),
            ),
        ] {
            p.check(&key, seed, &request, None, invalid);
            p.set(key, SettingPlace::Vault, request).unwrap();
        }
        assert_eq!(
            current(&p, 2),
            GroupCommitPolicy {
                commit_window_ms: 0,
                suite: ReceiptSuitePolicy::DualSlhDsa,
                eligibility: BatchEligibility::Declared,
                retention: ReceiptRetentionPolicy::ExplicitUnavailable,
                opt_out: true,
                policy_revision: 2,
                valid: true
            }
        );
    }

    #[test]
    fn p10_policy_choices_exercise_seed_authorized_override_and_unauthorized_attempt() {
        use PlaceKind::{Circle, Project, Vault};
        use core_decls::setting::ValueBound::{NoWiderThan, OneOf};
        use policy::{Policy, text};
        let p = Policy::new();
        let unreadable = crate::tick::words::SETTING_UNREADABLE;
        for (key, seed, requested, bounds, invalid, word, rule, places) in [
            (
                keys::DISCLOSURE_PROFILE,
                "meet_all_readers",
                disclosure::OPT_IN,
                (
                    NoWiderThan(text("meet_all_readers")),
                    NoWiderThan(text(disclosure::OPT_IN)),
                ),
                "open_all",
                core_scope::words::DISCLOSURE_PROFILE_INVALID,
                CompareRule::OrderedNeverMerged,
                vec![Vault],
            ),
            (
                keys::CONTRIBUTOR_BASIS,
                "contributors",
                "acting_only",
                (
                    NoWiderThan(text("contributors")),
                    OneOf(vec![text("contributors"), text("acting_only")]),
                ),
                "nobody",
                unreadable.clone(),
                CompareRule::OrderedNeverMerged,
                vec![Vault],
            ),
            (
                keys::WAKE_STRANGER_MODE,
                "hold",
                "route",
                (
                    OneOf(vec![text("hold")]),
                    OneOf(vec![text("hold"), text("route"), text("notify")]),
                ),
                "auto_admit",
                unreadable,
                CompareRule::NotComparable,
                vec![Vault, Project, Circle],
            ),
        ] {
            let decl = p.tables.keys.get(&key).unwrap();
            assert_eq!(decl.rule, rule, "{key}");
            for location in places {
                assert!(decl.admits(location), "{key} at {location:?}");
            }
            assert_eq!(
                p.check(
                    &key,
                    text(seed),
                    &text(requested),
                    Some(bounds),
                    text(invalid)
                ),
                word,
                "{key}"
            );
        }
    }

    #[test]
    fn p10_disclosure_profile_meets_all_present_readers_with_ordered_risky_bounds_and_tier_b_opt_in()
     {
        use core_decls::setting::ValueBound::NoWiderThan;
        use core_gate_read::judge::project_audience;
        use core_rows::scope::{Axis, ScopeValue, level};
        use core_scope::disclosure::{
            Clamp,
            DisclosureProfile::{MeetAllReaders, OwnerPresentTierB},
            DisclosureSurface::{DerivedResult, RowRead, StreamRevalidation, ViewerRead},
            Presence, PresentReader, ReaderClass, Tier,
        };
        use core_scope::words::{AUDIENCE_REVOKED, AUDIENCE_WIDER};
        use core_setting::SettingPlace::Vault;
        use disclosure::OPT_IN;
        use policy::*;

        let mut p = Policy::new();
        let key = keys::DISCLOSURE_PROFILE;
        let strict = text("meet_all_readers");
        let opt_in = text(OPT_IN);
        let bounds = (NoWiderThan(strict.clone()), NoWiderThan(opt_in.clone()));
        assert_eq!(
            p.check(
                &key,
                strict.clone(),
                &opt_in,
                Some(bounds),
                text("allow_everything")
            ),
            core_scope::words::DISCLOSURE_PROFILE_INVALID
        );

        let whole = place();
        let facet = |s| Place {
            facet: Axis::One(id(s)),
            ..whole
        };
        let family_at = facet("family");
        let work_at = facet("work");
        let shared = room_at("shared");
        let [owner, agent, family_reader, work_reader] =
            ["owner", "agent", "family-reader", "work-reader"].map(id);
        let caller = scope(agent, level::RESTRICTED, &[whole]);
        let readers = [
            present(scope(owner, level::RESTRICTED, &[whole]), true),
            present(
                scope(family_reader, level::PRIVATE, &[family_at, shared]),
                false,
            ),
            present(
                scope(work_reader, level::PRIVATE, &[work_at, shared]),
                false,
            ),
            PresentReader {
                scope: ScopeValue::nothing(id("passive"), Moment(50)),
                class: ReaderClass::FilteredOut,
                is_owner: false,
            },
        ];
        assert_eq!(p.profile(), MeetAllReaders);
        let default = Clamp::for_present_readers(&caller, &readers, p.profile());
        p.set(key.clone(), Vault, opt_in.clone()).unwrap();
        assert_eq!(p.profile(), OwnerPresentTierB);
        let widened = Clamp::for_present_readers(&caller, &readers, p.profile());
        let t = Moment(10);
        for (clamp, enabled) in [(&default, false), (&widened, true)] {
            assert_eq!(clamp.presence, Presence::OwnerWithOthers);
            assert_eq!(clamp.presence_notice(), enabled);
            for surface in [RowRead, DerivedResult, ViewerRead, StreamRevalidation] {
                let read = |tier, at: &Place| {
                    let verdict = clamp.admits_row(surface, tier, at, t, level::PRIVATE);
                    (verdict.admitted, verdict.presence_notice)
                };
                assert_eq!(read(Tier::B, &shared), (true, enabled), "{surface:?}");
                for location in [&family_at, &work_at] {
                    assert_eq!(
                        read(Tier::B, location),
                        (enabled, enabled),
                        "{surface:?} {location:?}"
                    );
                    assert_eq!(
                        read(Tier::A, location),
                        (false, false),
                        "{surface:?} {location:?}"
                    );
                }
            }
            for (tier, allowed) in [(Tier::B, enabled), (Tier::A, false)] {
                let v = crate::call::nested::view_read::enforce_viewer_read_disclosure(
                    clamp,
                    tier,
                    &family_at,
                    t,
                    level::PRIVATE,
                );
                assert_eq!((v.admitted, v.presence_notice), (allowed, allowed));
            }
            let sources = [
                (Tier::B, shared, t, level::PRIVATE),
                (Tier::B, family_at, t, level::PRIVATE),
            ];
            let result = clamp.admits_derived(DerivedResult, &sources);
            assert_eq!(
                (result.admitted, result.presence_notice),
                (enabled, enabled)
            );
        }

        p.readers(owner, &[family_reader, work_reader], &[agent]);
        let agent_grant = p.give_read(owner, agent, shared);
        p.give_read(owner, family_reader, family_at);
        p.give_read(owner, work_reader, work_at);
        let room = id("stream-room");
        p.room(room, shared, owner, &[family_reader, work_reader, agent]);
        p.put(core_grant::access::last_use_row(
            agent_grant,
            Moment(50),
            &whole,
        ));
        p.set(
            core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
            Vault,
            Value::Int(20),
        )
        .unwrap();
        let live = p.read(55, 55);
        let projected = project_audience(&live, &shared, &[], OwnerPresentTierB);
        let family_b = shown("family-b", family_at, level::PRIVATE);
        let family_a = shown("family-a", family_at, level::RESTRICTED);
        let common = shown("shared-b", shared, level::PRIVATE);
        let stream = |read: &core_gate_read::types::ReadState, at, row, tier| {
            deliver(read, &projected, at, &[row], Some(&widened), tier)
        };
        assert_eq!(stream(&live, shared, family_b, Tier::B), Ok((room, true)));
        assert_eq!(
            stream(&live, shared, family_a, Tier::A),
            Err(AUDIENCE_WIDER)
        );
        assert_eq!(
            stream(&live, room_at("wrong"), common, Tier::B),
            Err(AUDIENCE_REVOKED)
        );
        let paused = p.read(80, 55);
        assert_eq!(
            stream(&paused, shared, family_b, Tier::B),
            Err(AUDIENCE_REVOKED)
        );

        // A stale projection is revoked. Fresh projections retain shared rows but withhold private ones.
        p.set(key.clone(), Vault, strict).unwrap();
        let tight = p.read(56, 55);
        assert_eq!(
            stream(&tight, shared, family_b, Tier::B),
            Err(AUDIENCE_REVOKED)
        );
        let fresh = project_audience(&tight, &shared, &[], MeetAllReaders);
        let send = |row| deliver(&tight, &fresh, shared, &[row], Some(&default), Tier::B);
        assert_eq!(send(family_b), Err(AUDIENCE_WIDER));
        assert_eq!(send(common), Ok((room, false)));

        p.set(key, Vault, opt_in).unwrap();
        let absent = room_at("absent");
        p.room(id("absent"), absent, family_reader, &[work_reader]);
        let now = p.read(57, 55);
        let projection = project_audience(&now, &absent, &[], OwnerPresentTierB);
        let clamp = Clamp::for_present_readers(&caller, &readers[1..3], OwnerPresentTierB);
        assert_eq!(
            deliver(
                &now,
                &projection,
                absent,
                &[family_b],
                Some(&clamp),
                Tier::B
            ),
            Err(AUDIENCE_WIDER)
        );
        {
            use crate::types::CallAnswer;
            use disclosure::*;
            let (mut b, guest, room, _) = viewer();
            let shared = b.record(room.at, level::PRIVATE, "shared", None);
            let family_b = b.record(family(), level::PRIVATE, "family-b", None);
            let family_a = b.record(family(), level::RESTRICTED, "family-a", None);
            let mixed = [
                Audience::Person(b.gate.folded.owners()[0].0),
                Audience::Person(guest.0),
            ];
            let input = |key: &RowKey, audience: &[Audience]| ActInput {
                audience: audience.to_vec(),
                ..frame(&Program::Relay((GET, frame(key).encode())))
            };
            done(b.issue(OUTER, room.at, input(&shared, &mixed)));
            assert!(matches!(
                b.issue(OUTER, room.at, input(&family_b, &mixed)),
                CallAnswer::Refused { .. }
            ));
            b.profile(OPT_IN);
            done(b.issue(OUTER, room.at, input(&family_b, &mixed)));
            assert_eq!(
                denied(b.issue(OUTER, room.at, input(&family_a, &mixed))).word,
                HIDDEN
            );
            b.leave(room);
            b.roster(room, guest, false);
            assert!(matches!(
                b.issue(OUTER, room.at, input(&family_b, &mixed[1..])),
                CallAnswer::Refused { .. }
            ));
        }
    }

    #[test]
    fn p10_open_point_registry_area_filters_memberships_and_reads_stranger_mode_live() {
        use core_decls::grant::Holder;
        use core_gate_read::judge::{dispatch_open_point, wake_stranger_mode_in_force};
        use core_gate_read::types::ReadState;
        use core_people::PersonId;
        use core_rows::scope::Axis;
        use core_scope::{
            ALIAS_WAKE_STRANGER_MODE, AreaMembershipInput,
            CircleLabelVisibility::{MemberList, Private},
            OpenPoint, OpenPointDecision, OpenPointRegistry,
            WakeStrangerMode::{Hold, Notify, Route},
        };
        use core_setting::{
            SettingPlace,
            SlotStanding::{Conflict, Settled},
        };
        use policy::{Policy, id, text};
        let mut p = Policy::new();
        let area = |label| Place {
            project: Axis::One(id(label)),
            ..place()
        };
        let [owner, member, other, stranger] = ["owner", "member", "other", "stranger"].map(id);
        p.readers(owner, &[member, other, stranger], &[]);
        let secret = "PRIVATE_THERAPY_CIRCLE_NEVER_LEAK";
        let membership = |circle, project, label: &str, visibility| AreaMembershipInput {
            circle_id: id(circle),
            area: area(project),
            subject: member,
            label: label.into(),
            visibility,
            active: true,
        };
        let raw = [
            membership("private", "a", secret, Private),
            membership("list", "a", "ProjectA-Core", MemberList),
            membership("outside", "b", "OtherProjectSecret", MemberList),
        ];
        let registry = OpenPointRegistry::new();
        for point in OpenPoint::ALL {
            assert!(registry.supports(point));
        }
        let dispatch =
            |read: &ReadState, point, actor, viewer: Option<Id>, circle: Option<&SettingPlace>| {
                dispatch_open_point(
                    read,
                    &registry,
                    point,
                    area("a"),
                    Some(actor),
                    viewer.map(|v| Holder::person(PersonId(v))),
                    actor == stranger,
                    &raw,
                    circle,
                    &BTreeMap::new(),
                )
            };
        let initial = p.read(100, 100);
        let (context, checkin) = dispatch(&initial, OpenPoint::Checkin, member, Some(owner), None);
        assert_eq!(context.memberships.len(), 2);
        assert!(
            context
                .memberships
                .iter()
                .all(|m| m.area == area("a") && m.label.as_deref() != Some("OtherProjectSecret"))
        );
        assert!(
            context
                .memberships
                .iter()
                .any(|m| m.label.as_deref() == Some(secret))
        );
        assert_eq!(
            checkin,
            OpenPointDecision::Checkin {
                effective_memberships: 2,
                require_ask: false
            }
        );
        let (context, mention) = dispatch(
            &initial,
            OpenPoint::MentionIntent,
            member,
            Some(other),
            None,
        );
        assert!(context.memberships.iter().all(|m| m.label.is_none()));
        assert!(
            matches!(mention,OpenPointDecision::MentionIntent{admitted:true, matched_circles} if matched_circles.len()==2)
        );
        for (actor, viewer, expected) in [(member, other, true), (stranger, stranger, false)] {
            let (_, phone) = dispatch(&initial, OpenPoint::PhoneReach, actor, Some(viewer), None);
            assert!(
                matches!(phone,OpenPointDecision::PhoneReach{reachable,..} if reachable==expected)
            );
        }

        let key = keys::WAKE_STRANGER_MODE;
        let circle = SettingPlace::Circle(id("private"));
        let wake = |p: &Policy, viewer, slot: Option<&SettingPlace>, mode| {
            let read = p.read(100, 100);
            let (context, decision) = dispatch(&read, OpenPoint::WakeAdmit, stranger, viewer, slot);
            assert!(context.memberships.iter().all(|m| m.label.is_none()));
            assert_eq!(wake_stranger_mode_in_force(&read, &area("a"), slot), mode);
            assert_eq!(
                decision,
                OpenPointDecision::WakeAdmit {
                    mode,
                    admitted: false,
                    routed: mode == Route,
                    notified: mode == Notify
                }
            );
        };
        wake(&p, Some(owner), None, Hold);
        p.set(key.clone(), SettingPlace::Vault, text("route"))
            .unwrap();
        wake(&p, None, None, Route);
        p.set(key.clone(), circle.clone(), text("notify")).unwrap();
        wake(&p, None, Some(&circle), Notify);

        // Only a cleanly cleared slot may inherit a less restrictive Vault mode.
        let row_key = core_setting::value_row_key(&key, &circle);
        let row = |standing, value| {
            Draft::of(
                row_key.clone(),
                core_setting::KIND_VALUE,
                place(),
                &core_setting::ValueRow {
                    key: key.clone(),
                    place: circle.clone(),
                    value: core_setting::RowValue::Set(value),
                    standing,
                },
            )
        };
        for (vault, mode) in [("route", Route), ("notify", Notify)] {
            p.set(key.clone(), SettingPlace::Vault, text(vault))
                .unwrap();
            let corrupt = Draft::new(
                row_key.clone(),
                core_setting::KIND_VALUE,
                place(),
                vec![0xff, 0xfe, 0xfd, 0x01],
            );
            for (draft, expected) in [
                (row(Conflict, text("notify")), Hold),
                (corrupt, Hold),
                (row(Settled, text("auto_admit_bogus")), Hold),
                (row(Settled, Value::Absent), mode),
            ] {
                p.put(draft);
                wake(&p, None, Some(&circle), expected);
            }
        }
        let alias = BTreeMap::from([(ALIAS_WAKE_STRANGER_MODE, "route".to_string())]);
        assert_eq!(OpenPointRegistry::resolve_stranger_mode(&alias), Route);
    }

    #[test]
    fn p10_gate_call_scope_release_honors_explicit_act_power_and_refuses_role_and_sealed() {
        use crate::call::read_held;
        use crate::core_body::part_a::scope::{RELEASE, ReleaseInput, ReleaseOutput};
        use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, ModeChange, WRITE_MODE_ROW};
        use crate::core_body::part_b::grant::{GIVE, Give, TAKE_BACK, TakeBack};
        use crate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs};
        use crate::open::vault_place;
        use crate::tick::TickBudget;
        use crate::types::CallAnswer;
        use crate::walk::bench::at;
        use crate::walk::bench::{Bench, open_with};
        use crate::walk::verbs::verbs;
        use core_checkin::classes;
        use core_checkin::mode::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
        use core_decls::grant::{GrantKind, Holder, Reach, powers, roles};
        use core_decls::setting::Loss;
        use core_memory::shapes::{KIND_RECORD, TABLE_RECORD};
        use core_pack_api::{Answer, InnerCall};
        use core_people::acts::KeyClass;
        use core_rows::scope::level;
        use core_scope::placement::{DerivativeSpec, Placement, ReleaseRecord, SourceDependency};
        use core_scope::words::RELEASE_UNAUTHORIZED;
        use disclosure::{denied, family, record_bytes};
        use std::sync::Arc;

        let core = core_decl().unwrap();
        let release = core
            .act_powers
            .iter()
            .find(|ap| ap.verb == RELEASE)
            .unwrap();
        assert_eq!(release.power, powers::SCOPE_RELEASE);
        assert!(release.risky);
        assert_eq!(release.loss, Some(Loss::SecretLeaving));
        assert!(!powers::CORE_ACT_POWERS.contains(&powers::SCOPE_RELEASE));
        let roles = core_grant::RoleTable::read(&core_grant::default_role_table()).unwrap();
        for role in [roles::DEPUTY, roles::ADMIN, roles::MEMBER] {
            assert!(
                !roles
                    .powers_of(&role)
                    .unwrap()
                    .contains(&powers::SCOPE_RELEASE),
                "{role}"
            );
        }

        const PACK: Name = Name::new("p10rel");
        const RELAY: Name = Name::new("p10rel.relay");
        const FORM: Name = Name::new("p10rel.form");
        const EFFECT: Name = Name::new("p10rel.effect");
        let mut declaration = Declaration::new(PACK, Version::new(1, 0, 0));
        declaration.body = BodyForm::Compiled;
        declaration.effects.push(EffectDecl {
            name: EFFECT,
            guarded: false,
        });
        declaration.verbs.push(VerbDecl::write(
            RELAY,
            FORM,
            FORM,
            classes::OUTBOUND_SEND,
            Undo::Unstated,
            &[EFFECT],
        ));
        let relay = verbs(declaration.pin(), |call| {
            assert_eq!(*call.verb, RELAY);
            let mut input: ActInput = postcard::from_bytes(call.input).unwrap();
            input.place = Some(call.context.place);
            match call.core.call_verb(&RELEASE, &input.encode()) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Default::default()
                }),
                InnerCall::Refused(r) => Err(r),
                other => panic!("unexpected inner release {other:?}"),
            }
        });

        fn authorize(b: &mut Bench, verb: Name, args: &impl serde::Serialize) {
            match b.issue(verb, vault_place(), frame(args)) {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { held, .. } => {
                    let (row, _) = read_held(&b.gate.store.snapshot(), &held).unwrap();
                    let approve = AnswerArgs {
                        ask: row.ask,
                        reply: core_checkin::Reply::ApproveOnce,
                        proof: core_checkin::ProofKind::HolderKey,
                        effect: row.effect,
                    };
                    done(b.issue(ANSWER, row.place, frame(&approve)));
                    b.now += 10;
                    let report = b.gate.tick(at(b.now), TickBudget::default());
                    assert!(report.refused.is_empty(), "{:?}", report.refused);
                }
                other => panic!("owner authorization failed: {other:?}"),
            }
        }
        let mut b = open_with(vec![declaration.clone()], vec![Arc::new(relay)]);
        let author = Author::PolicyHolder(b.gate.folded.owners()[0]);
        let about = Subject::Class(classes::OUTBOUND_SEND);
        let mode = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        done(b.issue(WRITE_MODE_ROW, vault_place(), frame(&ModeChange::Put(mode))));

        let member = b.admit("member");
        let guest = b.admit("guest");
        let signer = b.gate.keystore.generate();
        let key = b.gate.keystore.public(&signer).unwrap();
        let class = KeyClass::Device;
        let message =
            core_people::acts::possession_message(b.gate.folded.vault.vault(), member, key, class);
        let proof = b
            .gate
            .keystore
            .sign(&signer, core_people::acts::PURPOSE_KEY_POSSESSION, &message)
            .unwrap();
        authorize(
            &mut b,
            ENROL_KEY,
            &EnrolKeyArgs {
                person: member,
                key,
                class,
                possession: Some(proof),
            },
        );

        let sink = b.room("mixed", &[member, guest]).at;
        let place = family();
        let holder = Holder::person(member);
        let grant = |b: &mut Bench, holder, reach, role, powers: &[Name]| {
            let grant = Give::new(
                holder,
                role,
                powers.iter().cloned().collect(),
                reach,
                GrantKind::Ordinary,
            );
            authorize(b, GIVE, &grant);
        };
        for at in [sink, place] {
            grant(&mut b, holder, Reach::At(at), Some(roles::MEMBER), &[]);
        }

        b.now += 10;
        let [private, restricted, sealed] = [
            ("personal-private", level::PRIVATE),
            ("personal-restricted", level::RESTRICTED),
            ("personal-sealed", level::SEALED),
        ]
        .map(|(tag, band)| {
            let key = RowKey::by_id(TABLE_RECORD, Id::of(P, &[tag.as_bytes()]));
            let body = record_bytes(member, tag, band);
            let content_hash = Id::of(P, &[b"hash", &body]);
            let record = Draft::new(key.clone(), KIND_RECORD, place, body);
            b.seed_as(member, tag, b.now, Batch::new().put(record));
            SourceDependency {
                source_key: key,
                source_id: Id::of(P, &[b"src-id", tag.as_bytes()]),
                content_hash,
                placement: Placement { place, band },
                written: Moment(b.now),
            }
        });
        let request = |tag: &str, source: &SourceDependency| {
            let sources = vec![source.clone()];
            let derivative = DerivativeSpec::bind(
                Id::of(P, &[b"deriv", tag.as_bytes()]),
                Id::of(P, &[b"deriv-hash", tag.as_bytes()]),
                sources.clone(),
                sink,
            );
            ReleaseInput {
                sources,
                derivative,
                sink,
                preview: false,
            }
        };
        let publish = |b: &mut Bench, request: &ReleaseInput| {
            let input = ActInput {
                place: Some(sink),
                ..frame(request)
            };
            b.issue_as(signer, RELEASE, sink, input)
        };
        let requests = [request("priv-1", &private), request("restr-1", &restricted)];

        // Neither membership alone nor an explicit SHARE_OWN authorizes release.
        for extra in [None, Some(powers::SHARE_OWN)] {
            if let Some(power) = extra {
                grant(&mut b, holder, Reach::At(sink), None, &[power]);
            }
            for req in &requests {
                assert_eq!(denied(publish(&mut b, req)).word, RELEASE_UNAUTHORIZED);
            }
            assert!(
                b.gate
                    .store
                    .snapshot()
                    .scan(&core_scope::TABLE_RELEASE, &[])
                    .is_empty()
            );
        }
        grant(
            &mut b,
            holder,
            Reach::At(sink),
            None,
            &[powers::SCOPE_RELEASE],
        );
        let grant_id = b
            .gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .find(|g| g.role.is_none() && g.powers.contains(&powers::SCOPE_RELEASE))
            .unwrap()
            .id;
        for req in &requests {
            let out: ReleaseOutput = done_as(publish(&mut b, req));
            assert!(out.permitted && out.published);
            assert_eq!(out.sink, sink);
            assert_eq!(out.derivative_id, req.derivative.derivative_id);
            let row = RowKey::by_id(core_scope::TABLE_RELEASE, out.derivative_id);
            let rec: ReleaseRecord = b.gate.store.snapshot().get(&row).unwrap().read().unwrap();
            assert_eq!(rec.derivative_id, req.derivative.derivative_id);
            assert_eq!(rec.bound_digest, req.derivative.binding_digest);
            assert_eq!(rec.sink, sink);
        }
        assert_eq!(
            denied(publish(&mut b, &request("sealed", &sealed))).word,
            RELEASE_UNAUTHORIZED
        );
        authorize(&mut b, TAKE_BACK, &TakeBack { grant: grant_id });
        assert!(
            b.gate
                .folded
                .grant
                .standing_of(&holder)
                .into_iter()
                .any(|g| g.role == Some(roles::MEMBER))
        );
        assert_eq!(
            denied(publish(&mut b, &request("revoked", &private))).word,
            RELEASE_UNAUTHORIZED
        );

        b.install(&declaration);
        grant(
            &mut b,
            crate::judge::pack_holder(&PACK),
            Reach::Vault,
            None,
            &[powers::SHARE_OWN],
        );
        let nested = request("nested", &private);
        assert_eq!(
            denied(b.issue(RELAY, sink, frame(&nested))).word,
            RELEASE_UNAUTHORIZED
        );
        let key = RowKey::by_id(core_scope::TABLE_RELEASE, nested.derivative.derivative_id);
        assert!(b.gate.store.snapshot().get(&key).is_none());
        assert_eq!(
            b.gate
                .store
                .snapshot()
                .scan(&core_scope::TABLE_RELEASE, &[])
                .len(),
            2
        );
    }

    #[test]
    fn p10_viewer_read_owner_present_tier_b_blocks_refusal_exfil_row_readers_and_preserves_scan() {
        use core_gate_read::judge::words::SOURCE_UNPROVED;
        use core_memory::{SourceMark, shapes::TABLE_RECORD};
        use core_scope::words::AUDIENCE_WIDER;
        use disclosure::*;

        let (mut b, guest, room, _) = viewer();
        let owner = b.gate.folded.owners()[0];
        b.give_read(guest, room);
        let rows = records(&mut b, room);
        let unknown = b.plain(room.at, "plain-unproved");
        let absent = RowKey::by_id(TABLE_RECORD, Id::of(P, &[b"absent"]));
        b.lineage(room.at, &unknown, lineage(&absent, SourceMark::Unknown));
        let derived = b.plain(room.at, "plain-tier-a-derived");
        b.lineage(room.at, &derived, rows.tier_a_source);
        let family_row = b.plain(family(), "plain-fam");
        b.profile(OPT_IN);
        let audience = [Audience::Person(owner.0), Audience::Person(guest.0)];

        for (label, key) in rows.protected {
            let seen = b.caught(room.at, &audience, (REFUSE, frame(&key)), None);
            assert_eq!(seen.first, Err(Refusal::new(HIDDEN, "none")), "{label}");
        }
        let scan = b.scan_records(room, &audience, (SCAN, ActInput::default()));
        assert_eq!(scan, ["family-tier-b", "shared-tier-b"]);

        let follow = Some((GET, frame(&rows.shared)));
        for (key, word) in [(unknown, SOURCE_UNPROVED), (derived, AUDIENCE_WIDER)] {
            let seen = b.caught(room.at, &audience, (GET, frame(&key)), follow.clone());
            assert_eq!(seen.first.unwrap_err().word, word);
            assert!(seen.follow.unwrap().is_ok());
        }
        b.profile("meet_all_readers");
        let wider = ActInput {
            audience: vec![Audience::Person(guest.0)],
            ..frame(&family_row)
        };
        let seen = b.caught(room.at, &audience[..1], (GET_AUD, wider), follow);
        assert_eq!(seen.first.unwrap_err().word, AUDIENCE_WIDER);
        assert!(seen.follow.unwrap().is_ok());
    }

    #[test]
    fn p10_viewer_read_untrusted_audience_cannot_manufacture_owner_presence() {
        use disclosure::*;
        let (mut b, guest, room, _) = viewer();
        b.give_read(guest, room);
        let rows = records(&mut b, room);
        let plain = b.plain(family(), "SECRET_PLAIN_FAM_PAYLOAD");
        b.profile(OPT_IN);

        let scan = b.scan_records(room, &[], (SCAN_AUD, ActInput::default()));
        assert_eq!(scan, ["family-tier-b", "shared-tier-b"]);
        let family_read = (REFUSE_AUD, frame(&rows.private));
        let visible = b.caught(room.at, &[], family_read.clone(), None);
        assert_eq!(
            visible.first,
            Err(Refusal::new(EXFIL, "EXFIL:family-tier-b"))
        );
        for (label, key) in rows.protected {
            let hidden = b.caught(room.at, &[], (REFUSE_AUD, frame(&key)), None);
            assert_eq!(hidden.first, Err(Refusal::new(HIDDEN, "none")), "{label}");
        }

        b.leave(room);
        b.roster(room, guest, false);
        let owner = Audience::Person(b.gate.folded.owners()[0].0);
        let spoof = |input: ActInput| ActInput {
            audience: vec![owner.clone()],
            ..input
        };
        let mixed = vec![owner.clone(), Audience::Person(guest.0)];
        for (place, outer, request) in [
            (room.at, vec![], (REFUSE_AUD, spoof(frame(&rows.private)))),
            (room.at, vec![owner.clone()], family_read.clone()),
            (crate::open::vault_place(), mixed, family_read),
        ] {
            let result = b.caught(place, &outer, request, None);
            assert_eq!(result.first, Err(Refusal::new(HIDDEN, "none")));
        }
        let scan = b.scan_records(room, &[], (SCAN_AUD, spoof(ActInput::default())));
        assert_eq!(scan, ["shared-tier-b"]);

        for verb in [GET_AUD, REFUSE_AUD] {
            let read = (verb, spoof(frame(&plain)));
            let seen = b.caught(room.at, &[], read, Some((GET, frame(&rows.shared))));
            assert_clamped(&seen.first.unwrap_err(), "SECRET_PLAIN_FAM_PAYLOAD");
            assert!(seen.follow.unwrap().is_ok());
        }
        let refusal = denied(b.issue(GET_AUD, room.at, spoof(frame(&plain))));
        assert_clamped(&refusal, "SECRET_PLAIN_FAM_PAYLOAD");
    }

    #[test]
    fn p10_stream_revalidation_clamps_restricted_and_sealed_rows_to_tier_a_even_when_tier_b_passed()
    {
        use core_gate_read::judge::project_audience;
        use core_rows::scope::{Axis, level};
        use core_scope::disclosure::{
            Clamp,
            DisclosureProfile::OwnerPresentTierB,
            DisclosureSurface::{RowRead, StreamRevalidation},
            Tier, effective_tier,
        };
        use core_scope::words::AUDIENCE_WIDER;
        use core_setting::SettingPlace::Vault;
        use policy::*;

        for band in [level::PUBLIC, level::PRIVATE, level::SENSITIVE] {
            assert_eq!(effective_tier(Tier::B, band), Tier::B);
            assert_eq!(effective_tier(Tier::A, band), Tier::A);
        }
        let mut p = Policy::new();
        p.set(keys::DISCLOSURE_PROFILE, Vault, text(disclosure::OPT_IN))
            .unwrap();
        let [owner, guest, room] = ["owner", "guest", "room"].map(id);
        let at = room_at("destination");
        let family = Place {
            facet: Axis::One(id("family")),
            ..place()
        };
        p.readers(owner, &[guest], &[]);
        p.room(room, at, owner, &[guest]);
        p.give_read(owner, guest, at);
        let live = p.read(50, 50);
        let projection = project_audience(&live, &at, &[], OwnerPresentTierB);
        let owner_scope = scope(owner, level::SEALED, &[place()]);
        let readers = [
            present(owner_scope.clone(), true),
            present(scope(guest, level::RESTRICTED, &[at]), false),
        ];
        let clamp = Clamp::for_present_readers(&owner_scope, &readers, OwnerPresentTierB);
        let send = |rows: &[_], caller: Option<&Clamp>| {
            deliver(&live, &projection, at, rows, caller, Tier::B)
        };
        let private = shown("private", family, level::PRIVATE);
        let direct = clamp.admits_row(RowRead, Tier::B, &family, Moment(10), level::PRIVATE);
        assert!(direct.admitted && direct.presence_notice);
        assert_eq!(send(&[private], Some(&clamp)), Ok((room, true)));
        for (label, band) in [("restricted", level::RESTRICTED), ("sealed", level::SEALED)] {
            assert_eq!(effective_tier(Tier::B, band), Tier::A);
            let row = shown(label, family, band);
            let direct = clamp.admits_row(StreamRevalidation, Tier::B, &family, Moment(10), band);
            assert!(!direct.admitted && !direct.presence_notice);
            for caller in [Some(&clamp), None] {
                for batch in [&[row][..], &[private, row], &[row, private]] {
                    assert_eq!(
                        send(batch, caller),
                        Err(AUDIENCE_WIDER),
                        "{label}: {batch:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn p10_view_read_place_from_input_checks_inner_destination_roster() {
        use disclosure::*;
        let (mut b, guest, outer, _) = viewer();
        let inner = b.room("inner", &[guest]);
        b.leave(inner);
        b.give_read(guest, outer);
        b.give_read(guest, inner);
        let secret = b.plain(family(), "SECRET_PFI_TIER_B_TEXT");
        let shared = b.plain(inner.at, "INNER_SHARED_OK");
        b.profile(OPT_IN);
        b.roster(outer, guest, true);
        b.roster(inner, guest, false);

        let at = |room: Room, key: &RowKey| ActInput {
            place: Some(room.at),
            ..frame(key)
        };
        let follow = Some((GET_AT, at(inner, &shared)));
        let control = b.caught(outer.at, &[], (GET_AT, at(outer, &secret)), follow.clone());
        assert_eq!(control.first.unwrap(), b"SECRET_PFI_TIER_B_TEXT");
        assert_eq!(control.follow.unwrap().unwrap(), b"INNER_SHARED_OK");

        for caller in [OUTER, CALLER] {
            for verb in [GET_AT, REFUSE_AT] {
                let read = (verb, at(inner, &secret));
                let input = frame(&Program::catch(read, follow.clone()));
                let seen: Observed = done_as(b.issue(caller.clone(), outer.at, input));
                assert_clamped(&seen.first.unwrap_err(), "SECRET_PFI_TIER_B_TEXT");
                assert_eq!(seen.follow.unwrap().unwrap(), b"INNER_SHARED_OK");
            }
        }
    }

    #[test]
    fn p10_view_read_post_body_write_refusal_enforces_viewer_disclosure() {
        use disclosure::*;
        let (mut b, guest, room, _) = viewer();
        b.leave(room);
        b.give_read(guest, room);
        let secret = b.plain(family(), "secret_ends_in_payload");
        let shared = b.plain(room.at, "shared_ends_in_ok");
        b.profile(OPT_IN);
        for key in [&secret, &shared] {
            let seen = b.caught(
                room.at,
                &[],
                (ENDS_IN, frame(key)),
                Some((GET, frame(&shared))),
            );
            let refusal = seen.first.unwrap_err();
            if key == &secret {
                assert_clamped(&refusal, "secret_ends_in_payload");
            } else {
                assert_eq!(refusal.word, crate::words::RECEIPT_WORD_NOT_DECLARED);
            }
            assert_eq!(seen.follow.unwrap().unwrap(), b"shared_ends_in_ok");
        }
        for verb in [ENDS_IN_AUD, REFUSE_AUD] {
            let refusal = denied(b.issue(verb, room.at, frame(&secret)));
            assert_clamped(&refusal, "secret_ends_in_payload");
        }
    }

    #[test]
    fn p10_view_read_clamped_login_refusal_does_not_poison_calls_stopped() {
        use crate::effect::words::REQUEST_CARRIES_LOGIN;
        use disclosure::*;
        let (mut b, guest, room, body) = viewer();
        b.leave(room);
        b.give_read(guest, room);
        let secret = b.plain(family(), "SECRET_LOGIN_EXFIL_PAYLOAD");
        let shared = b.plain(room.at, "ALLOWED_SHARED_PAYLOAD");
        b.profile(OPT_IN);

        let follow = Some((GET, frame(&shared)));
        let clamped = b.caught(room.at, &[], (LOGIN, frame(&secret)), follow.clone());
        assert_clamped(&clamped.first.unwrap_err(), "SECRET_LOGIN_EXFIL_PAYLOAD");
        assert_eq!(clamped.follow.unwrap().unwrap(), b"ALLOWED_SHARED_PAYLOAD");

        // The same refusal from readable data must stop the next read and the outer call.
        body.logins.lock().unwrap().clear();
        let input = frame(&Program::catch((LOGIN, frame(&shared)), follow));
        assert_eq!(
            denied(b.issue(OUTER, room.at, input)).word,
            REQUEST_CARRIES_LOGIN
        );
        let logins = body.logins.lock().unwrap();
        assert_eq!(logins.len(), 1);
        let seen = &logins[0];
        assert_eq!(seen.first.as_ref().unwrap_err().word, REQUEST_CARRIES_LOGIN);
        assert_eq!(
            seen.follow.as_ref().unwrap().as_ref().unwrap_err().word,
            REQUEST_CARRIES_LOGIN
        );
    }
}

/// The joins of the bodies and of the read side with Setting and Scope, through the real Gate.
#[cfg(test)]
mod joins_bodies;
