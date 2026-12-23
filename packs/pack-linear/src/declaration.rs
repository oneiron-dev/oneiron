//! The declaration of the linear pack: everything the core carries it by. Data only.

mod account_source;

use crate::forms::names as form;
use crate::{JOB_PULL, PACK, effects, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, WorkDecl, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the numbers the old code held (old `crates/oneiron-server/src/config/linear.rs`,
/// `crates/oneiron-linear/src/source.rs`, the provenance door of `crates/oneiron/src/linear_sync/facade.rs`).
pub mod defaults {
    /// The pull's cadence: 30 seconds.
    pub const PULL_EVERY_MS: u64 = 30_000;
    /// Issues for each pulled page.
    pub const PAGE_SIZE: i64 = 50;
    /// Linear's own bound on `first` of a connection: a default with its reason, never a refusal of ours.
    pub const PAGE_SIZE_MOST: i64 = 250;
    /// Rows of one provenance page.
    pub const PROVENANCE_PAGE: i64 = 50;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::LINK_ROWS, effects::SEND].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // One push per owed revision, as work of the pack's own: its try calls `linear.push`, which asks as a send; a
    // try cannot wait, so it ends `gate.work_entry_guarded` and the next try finds the same held push (page 19 of
    // the core, point 3) and, after the yes, its kept answer.
    d.work = vec![WorkDecl::new(verbs::PUSH_OWED).may_be_taken_again(&[Name::new("gate.work_entry_guarded")])];
    d.jobs = vec![
        JobDecl::new(JOB_PULL, When::Setting(keys::PULL_EVERY)).on_the_home_machine().may_be_taken_again().under_power(JOB_PULL),
        JobDecl::hearing(verbs::TASKS_HEARD).under_power(verbs::TASKS_HEARD),
    ];
    // NAMES[tasks], section 4: the kinds whose rows hold what this pack mirrors (the task's row, its facts, its
    // results). The fallback of a missed fill: a change heard marks the push owed.
    d.hears = ["tasks.task", "tasks.fact", "tasks.result"].map(Name::new).to_vec();
    d.ports_offered = vec![api_port()];
    d.ports_filled = vec![ports::TASKS_TRACKER];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // NAMES[tasks]: the verbs of `tasks` this pack calls: the read, and the revise of a task's line from an inbound
    // title. No move: an inbound assignee sets no holder and an inbound status ends no task (old
    // `task_verb/linear_store.rs` 137, 219 to 222); `tasks` refuses the tracker's body every other verb.
    let tasks = ["tasks.get", "tasks.revise"].map(Name::new);
    // The core's read power: a nested `tasks.get` has this pack in its chain of readers, so the pack reads the task
    // itself (core-gate's call, the readers of a nested act; the guide's mistake 11: the job's power is not narrowed).
    let read = core_pack_api::decls::grant::powers::READ;
    d.grant_asked = GrantAsked { powers: [JOB_PULL, verbs::APPLY, verbs::PUSH, verbs::PUSH_OUTCOME, verbs::TASK_CHANGED, verbs::PUSH_OWED, verbs::TASKS_HEARD, read].into_iter().chain(tasks).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = crate::wire::requests();
    d
}

/// The kinds. The link and the event rows are written naming the task's row as their source: they are read only by
/// whoever reads the task, and an erase of the task takes them.
fn declared_kinds() -> Vec<KindDecl> {
    vec![
        KindDecl::new(kinds::LINK, kinds::LINK, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources)
            .both_stand(),
        KindDecl::new(kinds::EVENT, kinds::EVENT, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::ISSUE, kinds::ISSUE, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::PUSHED, kinds::PUSHED, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::CURSOR, kinds::CURSOR, Shape::Table).stays_on_one_machine("the pull runs on the home machine; its cursor is where that machine's pull stands"),
        KindDecl::new(kinds::ACCOUNT, kinds::ACCOUNT, Shape::Table).both_stand(),
    ]
}

/// The port a request to Linear leaves through: a query is a read outside, a mutation an effect outside. The mutation
/// declares NO look-up: Linear's look-up is a GraphQL query with a body, a look-up frame carries none (need
/// LOOKUP-BODY), and the host's fallback (a GET that reads any 404 as "not there") is no proof of Linear's: an unknown
/// outcome stays unknown and the Owner is asked.
fn api_port() -> PortDecl {
    let query = PortOperation::new(ports::QUERY, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    let mutate = PortOperation::new(ports::MUTATE, Reach::EffectOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    PortDecl::new(ports::API, form::REQUEST_FRAME, form::FAR_ANSWER).with(query).with(mutate)
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::LINK_ROWS]);
    let mut push = VerbDecl::write(verbs::PUSH, form::PUSH_ARGS, form::PUSHED, OUTBOUND_SEND, Undo::OneWay, &[effects::SEND, effects::LINK_ROWS]).calling(ports::API, ports::MUTATE);
    push.on_outcome = Some(verbs::PUSH_OUTCOME);
    // The brief's loss: the task's text goes to an outside host. The send's class and the core's scan stay as they are.
    push.losses = vec![core_pack_api::decls::setting::Loss::SecretLeaving];
    // The entry that hears the push's outcome: only the core calls it. It settles the link once, on the issue's id
    // in Linear's answer; no verb takes a settlement back.
    // The entry of the owed push's work: only the core calls it, under the class of such an entry; it writes
    // nothing itself and reaches the send through `linear.push`.
    let owed = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::PUSH_OWED, form::WORK_TRY, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::SEND]) };
    let outcome = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::PUSH_OUTCOME, form::OUTCOME_TOLD, form::NOTHING, STANDING_GRANT_WORK, Undo::OneWay, &[effects::LINK_ROWS]) };
    // The filler's entry of `tasks.tracker.changed` (NAMES[tasks], section 5): reversible work that keeps the link's
    // "a push is owed" mark; it sends nothing, so it is never held.
    let told = write(verbs::TASK_CHANGED, form::TRACKER_CHANGED, form::TRACKER_TOLD, Undo::Unstated).filling(ports::TASKS_TRACKER, ports::TASKS_TRACKER_CHANGED);
    // The entry that hears the kinds of `tasks`: the same mark as the filler's entry, for a change whose fill was
    // missed; only the core calls it.
    let heard = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::TASKS_HEARD, form::HEARD_CHANGES, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::LINK_ROWS]) };
    vec![
        // A new login handle replaces the old one; no verb restores the one before.
        write(verbs::CONNECT, form::CONNECT_ARGS, form::CONNECTED, Undo::Unstated),
        // An unbind takes the link with its watermarks and hashes; a bind after it starts a link with no common
        // base. So unbind undoes a bind, and nothing undoes an unbind.
        write(verbs::BIND, form::BIND_ARGS, form::LINK_STATE, Undo::ByVerb { verb: verbs::UNBIND }),
        write(verbs::UNBIND, form::TASK_REF, form::LINK_STATE, Undo::Unstated),
        push,
        owed,
        outcome,
        told,
        heard,
        // An inbound change applied to a task through the verbs of `tasks`: not taken back by this pack.
        write(verbs::APPLY, form::ISSUE_CHANGE, form::APPLIED, Undo::OneWay),
        VerbDecl::read(verbs::MAPPING, form::TASK_REF, form::MAPPING_SEEN),
        // An unlink drops the watermarks, as an unbind does: no edit restores them.
        write(verbs::MAPPING_EDIT, form::MAPPING_EDIT, form::LINK_STATE, Undo::Unstated),
        VerbDecl::read(verbs::PROVENANCE, form::PROVENANCE_ARGS, form::PROVENANCE_PAGE),
        write(JOB_PULL, form::NOTHING, form::PULLED, Undo::Unstated).calling(ports::API, ports::QUERY),
    ]
}

/// The Setting keys. Every one NORMAL (the brief's ruling a): no key guards a loss; the send is guarded by the class of
/// `linear.push` and the core's scan.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    let empty = |name: Name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable);
    let every = Trigger::Every { period_ms: PULL_EVERY_MS, first: None }.to_value();
    vec![
        empty(keys::TEAM, Value::Text(String::new())),
        KeyDecl::new(keys::PULL_EVERY, every.clone(), every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![JOB_PULL], waits_cleared: Vec::new() }),
        int(keys::PAGE_SIZE, PAGE_SIZE),
        empty(keys::STATUS_MAP, Value::Map(BTreeMap::new())),
        empty(keys::ASSIGNEE_MAP, Value::Map(BTreeMap::new())),
        int(keys::PROVENANCE_PAGE, PROVENANCE_PAGE),
        account_source::key(),
    ]
}

/// Who may do what by default (the brief's presets): the Owner and an admin bind, unbind and edit the mapping; a
/// member reads a link and its events at what they read. The send and the apply are asked for by the pack itself.
/// `linear.connect` is in no preset: the vault's one account is connected by the Owner, who holds every power.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    use verbs::*;
    let member = vec![MAPPING, PROVENANCE];
    let admin: Vec<Name> = member.iter().cloned().chain([BIND, UNBIND, MAPPING_EDIT]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}
