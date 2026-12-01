//! The declaration of the notes pack: everything the core carries it by (DESIGN.md 4.2 items 1 to
//! 9; step 2, 5.2). Data only; the core works on it alone, on a machine without the body too.

use crate::forms::names as form;
use crate::{EFFECT_DIGEST_ROWS, EFFECT_NOTE_ROWS, HOOK_ANNOTATE_LENGTH, JOB_DIGEST_COUNT, PACK, keys, kinds, verbs, words};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The default cadence of the digest: once a day.
pub const DAY_MS: u64 = 86_400_000;

/// How many notes a list gives by default.
pub const DEFAULT_COUNT: i64 = 20;

/// "No cap" on a note's length, spelt as the largest number a Setting's `Int` holds.
// TRIAL[notes-6]: Setting's `Value` has no "unbounded"; "no cap" is `i64::MAX` under "the smaller is stricter".
pub const NO_CAP: i64 = i64::MAX;

/// The text for models that says what the pack is for (DESIGN.md 4.2 item 9; ARCH-0053's folder
/// contract names it `PACK.md`). The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Check-in's class of reversible work, by its name in Check-in's table (ARCH-0082 "The act table").
// The one spelling is `checkin.class.<class>` (the seam's `decls::checkin::classes`); Pack's build refuses an install that names any other.
pub const CLASS_REVERSIBLE_WORK: Name = Name::new("checkin.class.reversible_work");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // OPEN[S1-Q3]: answer A built (a compiled body); under B the same declaration takes an organ's body, nothing else changes.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_NOTE_ROWS, guarded: false }, EffectDecl { name: EFFECT_DIGEST_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![digest_job()];
    d.hooks = vec![annotate_length_hook()];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // DESIGN.md 4.3 item 13: a Grant of its own for the work no person starts (its job).
    // TRIAL[notes-9]: a job declares no power; the Grant names the job's own name, and its reach cannot be declared (it is a vault's place).
    // TRIAL[notes-20]: the Gate shows the job only what the pack's own Grant reaches with the core's read power, so the Grant it asks names `memory.read` too; without it the job runs and counts nothing.
    d.grant_asked = GrantAsked { powers: [JOB_DIGEST_COUNT, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// Item 1: the kinds.
fn declared_kinds() -> Vec<KindDecl> {
    use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
    // A note is a record of Memory's shape in Memory's record table, so the core's plain search
    // finds it and an erase reaches its index entries with no body of this pack present (DESIGN.md
    // 4.1, A22). What goes with it on an erase is what goes with Memory's own record.
    // TRIAL[notes-1]: the kind must repeat Memory's table and Memory's `erased_with` list by hand; no door gives "a record kind of this name".
    let mut note = KindDecl::new(kinds::NOTE, TABLE_RECORD, Shape::Record);
    note.indexed = Indexed { words: true, vector: false, graph: false };
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];

    // A plain table of the pack's own. It travels: it is counted on the home machine only.
    // TRIAL[notes-8]: a count kept in a plain table names no sources and no level, so it is not narrowed as the notes it counts are (A19).
    let digest = KindDecl::new(kinds::DIGEST, kinds::TABLE_DIGEST, Shape::Table);
    vec![note, digest]
}

/// Item 2: the verbs. Every one acts at the call's place and shows only to the caller.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_NOTE_ROWS];
    vec![
        VerbDecl::write(verbs::PUT, form::PUT_ARGS, form::PUT_OUTPUT, CLASS_REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ARCHIVE }, &fx),
        // Memory's `restore` undoes an archive, but an undo must be a declared verb; this pack has no
        // restore verb, so the archive names no way and holds on silence.
        // TRIAL[notes-4]: the contract cannot name a core move (Memory's restore) as the undo; `archive` is declared `Unstated`.
        VerbDecl::write(verbs::ARCHIVE, form::ARCHIVE_ARGS, form::ARCHIVE_OUTPUT, CLASS_REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::NOTES),
        VerbDecl::read(verbs::FIND, form::FIND_ARGS, form::FOUND),
        VerbDecl::read(verbs::DIGEST_READ, form::DIGEST_ARGS, form::DIGESTS),
        // The Gate judges and runs a due job as the pack's verb of the job's name (gate-j1-1): a
        // `JobDecl` names no power, class or effect. The count is made again from the notes, so its way
        // back is the count itself: a second count puts the day's row right. Stated, so that the job is
        // reversible work under the pack's standing Grant and fires with no ask (card T13).
        // TRIAL[notes-18]: the contract does not say a job must also be a verb of its name; without this verb every firing is refused `gate.job_not_a_verb`.
        VerbDecl::write(JOB_DIGEST_COUNT, form::COUNT_ARGS, form::COUNTED, CLASS_REVERSIBLE_WORK, Undo::ByVerb { verb: JOB_DIGEST_COUNT }, &[EFFECT_DIGEST_ROWS]),
    ]
}

/// Item 3: the Setting keys. None of their defaults refuses work.
fn declared_keys() -> Vec<KeyDecl> {
    let people_places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    // A preference: the narrowest place's value wins (a person's over the project's).
    // TRIAL[notes-5]: no compare rule says "a preference that refuses nothing"; `NotComparable` makes every change a move that is not safe.
    let default_count =
        KeyDecl::new(keys::DEFAULT_COUNT, Value::Int(DEFAULT_COUNT), Value::Int(DEFAULT_COUNT), CompareRule::NotComparable)
            .at(&people_places);

    // A cap on a note's length stands before none of the four losses, and no accepted page and no
    // word of the owner carries one, nor a proof or a physical fact that is not a quota (DESIGN.md
    // part 5, "Not limits"). So its default is no cap, and it refuses no work. A person who holds the
    // key may set a cap at the vault, a project or themselves; the smaller is stricter. An
    // unreadable row reads as no cap: nothing is lost behind it.
    // CHOICE[C21]: a default that refuses work says what carries it; this one refuses none, so it names none.
    let max_bytes = KeyDecl::new(keys::MAX_BYTES, Value::Int(NO_CAP), Value::Int(NO_CAP), CompareRule::SmallerIsStricter)
        .at(&people_places);

    // The cadence of the digest's job, at the vault only; a change arms the job again.
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    let digest_every = KeyDecl::new(keys::DIGEST_EVERY, daily.clone(), daily, CompareRule::NotComparable)
        .on_change(ChangeHook { jobs_armed_again: vec![JOB_DIGEST_COUNT], waits_cleared: Vec::new() });

    vec![default_count, max_bytes, digest_every]
}

/// Item 4: the job. Late: it runs once and counts on from now (`Late::Run`, SC-2).
fn digest_job() -> JobDecl {
    // The digest rows travel, so the count is made once in the vault: on the home machine, and a
    // run whose lease ran out may be taken again (its batch expects the rows as read).
    // CHOICE[C12]: a job wanted once per vault starts on the home machine and allows automatic takeover.
    JobDecl::new(JOB_DIGEST_COUNT, When::Setting(keys::DIGEST_EVERY)).on_the_home_machine().may_be_taken_again()
}

/// Item 5: the hook after `put`.
fn annotate_length_hook() -> HookDecl {
    HookDecl {
        name: HOOK_ANNOTATE_LENGTH,
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(verbs::PUT)], keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Annotate],
    }
}

/// Item 7: who may put and archive (a member), who may only read (a guest).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
    let reads = [verbs::LIST, verbs::FIND, verbs::DIGEST_READ];
    vec![
        RolePreset { role: MEMBER, powers: [verbs::PUT, verbs::ARCHIVE].into_iter().chain(reads.clone()).collect() },
        RolePreset { role: GUEST, powers: reads.to_vec() },
    ]
}
