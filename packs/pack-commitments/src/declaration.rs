//! The declaration of the commitments pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, jobs, keys, kinds, receipts, tasks, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::grant::{owner_open_key, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl,
    Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// Today's numbers, read from the old code (`commitment_schedule.rs`, `commitment/types.rs`).
pub mod defaults {
    /// `DEFAULT_LEAD`: 86,400 seconds before due.
    pub const LEAD_SECONDS: i64 = 86_400;
    /// `MAX_COMMITMENT_TEXT_BYTES`: 8 KiB.
    pub const TEXT_MAX: i64 = 8 * 1024;
    /// `MAX_COMMITMENT_PAYLOAD_REF_BYTES` and `MAX_COMMITMENT_BIRTH_REFERENCE_BYTES`: 1,024 bytes each.
    pub const REFERENCE_MAX: i64 = 1_024;
    /// `COMMITMENT_SCHEDULE_STRING_MAX_BYTES`: 1,024 bytes.
    pub const SCHEDULE_TEXT_MAX: i64 = 1_024;
    /// `COMMITMENT_QUOTA_SLOTS_PER_PASS`: 100.
    pub const SLOTS_PER_PASS: i64 = 100;
}

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = declared_jobs();
    // It hears a task's result and facts (a redo sets a result aside), and its own evidence: when one goes, or no
    // longer stands for the result that closes its task, the occurrence it had closed is armed again.
    d.hears = vec![tasks::RESULT, tasks::FACT, kinds::EVIDENCE];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: the writes of its jobs and of the entry that hears, the read that shows them
    // the rows, Memory's write of a claim and a record, and the one verb of `tasks` it calls.
    d.grant_asked = GrantAsked {
        powers: [
            jobs::PROJECT,
            jobs::PHASE,
            jobs::HEARD,
            powers::READ,
            powers::WORK,
            tasks::GET,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. Every derived row is keyed under its promise's stored id, so an erase of the promise (or of the
/// row it was born from) takes it.
fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[promise-record]: the brief says a claim; a claim's value cannot be read back through the contract (the
    // stored claim form is Memory's own type), a record's can (`RecordBody`). A promise's words never change: a
    // replace writes a new record that names the old as its source; its moves are rows of `commitments.state`.
    let mut promise = KindDecl::new(kinds::PROMISE, TABLE_RECORD, Shape::Record);
    promise.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    promise.erased_with = vec![
        kinds::OCCURRENCE,
        kinds::STATE,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    // CHOICE[occurrence-row]: an occurrence and a state hold ids, a window, a state and the phases passed, no word:
    // tables of the pack's own keyed under the promise, so a firing finds its occurrence by its key and an erase
    // of the promise takes them. They are read by this pack alone (no reader rule: they are put in the commit of
    // the promise, whose record is not yet a source a view gives); every read of them goes through the promise,
    // which the view narrows.
    let own = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    // The due row is the one other packs hear, and the evidence is what a close rests on: derived records of
    // Memory's (the brief's shape), read by the readers of their sources and erased with them.
    let derived = |kind: Name| {
        let mut record = KindDecl::new(kind, TABLE_RECORD, Shape::Record);
        record.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        record
    };
    vec![
        promise,
        own(kinds::OCCURRENCE),
        derived(kinds::DUE),
        own(kinds::STATE),
        derived(kinds::EVIDENCE),
    ]
}

/// The verbs. Every write is reversible work at the call's place and reaches only the pack's own rows.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx)
    };
    vec![
        // No verb undoes a make for its caller: `commitments.release` takes back a promise made not yet open, and
        // an OPEN one only on the word of the one it is owed to.
        write(verbs::MAKE, form::MAKE_ARGS, form::MADE, Undo::Unstated),
        // A newer state over the promise; the earlier one is not restored by a verb of this pack.
        write(verbs::OPEN, form::PROMISE_REF, form::MOVED, Undo::Unstated),
        write(
            verbs::REPLACE,
            form::REPLACE_ARGS,
            form::REPLACED,
            Undo::Unstated,
        ),
        write(verbs::KEEP, form::KEEP_ARGS, form::SETTLED, Undo::Unstated),
        write(
            verbs::RELEASE,
            form::RELEASE_ARGS,
            form::SETTLED,
            Undo::Unstated,
        ),
        // A link is undone by a link to the task it named before (or to none).
        write(
            verbs::LINK,
            form::LINK_ARGS,
            form::MOVED,
            Undo::ByVerb { verb: verbs::LINK },
        ),
        VerbDecl::read(verbs::GET, form::PROMISE_REF, form::PROMISE_SEEN),
        VerbDecl::read(verbs::OCCURRENCES, form::PROMISE_REF, form::OCCURRENCES),
        VerbDecl::read(verbs::LEDGER, form::LEDGER_ARGS, form::LEDGER),
        VerbDecl::read(verbs::GET_DUE, form::DUE_REF, form::DUE_ROW),
        // The two armed jobs: also callable by hand. A key a caller hands in is read through the act's view and
        // cut to the call's place like any other; only the pack's own firing (`is_own_act_of`) ends quietly on a
        // promise it is not given.
        write(jobs::PROJECT, form::CORE_FRAME, form::COUNT, Undo::Unstated),
        write(jobs::PHASE, form::CORE_FRAME, form::COUNT, Undo::Unstated),
        // The entry that hears: only the core calls it.
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                jobs::HEARD,
                form::CORE_FRAME,
                form::COUNT,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &fx,
            )
        },
    ]
}

/// The normal limits and the two independent risky openings for linking a task.
fn declared_keys() -> Vec<KeyDecl> {
    let owner_open = |verb: Name| {
        let key =
            owner_open_key(verb.as_str()).expect("a commitments verb has an Owner opening key");
        KeyDecl::new(
            key,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky()
    };
    let bound = |name, n: i64| {
        KeyDecl::new(
            name,
            Value::Int(n),
            Value::Int(n),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault])
    };
    // The lead is read when an occurrence's phases are armed: in a write at the caller's place and in the jobs,
    // which read the vault's values alone; so it is offered at the vault only (the guide: a key the job reads
    // sits at the vault alone). One promise's own lead is a field of the promise (`Promise::lead_seconds`).
    let lead = KeyDecl::new(
        keys::LEAD,
        Value::Int(defaults::LEAD_SECONDS),
        Value::Int(defaults::LEAD_SECONDS),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault]);
    vec![
        lead,
        bound(keys::TEXT_MAX, defaults::TEXT_MAX),
        bound(keys::REFERENCE_MAX, defaults::REFERENCE_MAX),
        bound(keys::SCHEDULE_TEXT_MAX, defaults::SCHEDULE_TEXT_MAX),
        bound(keys::SLOTS_PER_PASS, defaults::SLOTS_PER_PASS),
        owner_open(verbs::MAKE),
        owner_open(verbs::LINK),
    ]
}

/// The jobs: two armed for one row each, at the row's place, on the home machine; and the entry that hears.
fn declared_jobs() -> Vec<JobDecl> {
    // CHOICE[deadlines]: one deadline for each promise and each occurrence, armed in the commit of its row; no
    // scan and no list of due times of the pack's own.
    let armed = |name: Name| {
        JobDecl::new(name.clone(), When::PerArming)
            .at_its_subject()
            .under_power(name)
            .on_the_home_machine()
            .may_be_taken_again()
    };
    vec![
        armed(jobs::PROJECT),
        armed(jobs::PHASE),
        JobDecl::hearing(jobs::HEARD).under_power(jobs::HEARD),
    ]
}

/// Who may make, move and read promises: an admin, a member, and an agent's Grant (`delegate`), which holds every
/// power but `commitments.keep`: the body refuses a keep by hand to every caller who is not a person.
fn role_presets() -> Vec<RolePreset> {
    let all: Vec<Name> = [
        verbs::MAKE,
        verbs::OPEN,
        verbs::REPLACE,
        verbs::KEEP,
        verbs::RELEASE,
        verbs::LINK,
        verbs::GET,
        verbs::OCCURRENCES,
        verbs::LEDGER,
        verbs::GET_DUE,
    ]
    .to_vec();
    let powers = |role: &Name| {
        all.iter()
            .filter(|verb| *role != DELEGATE || **verb != verbs::KEEP)
            .cloned()
            .collect()
    };
    [ADMIN, MEMBER, DELEGATE]
        .into_iter()
        .map(|role| RolePreset {
            powers: powers(&role),
            role,
        })
        .collect()
}
