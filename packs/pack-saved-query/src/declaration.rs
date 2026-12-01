//! The declaration of the saved-query pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's values (old `crates/oneiron-server/src/saved_query_sweep.rs`: a loop of 60 s; old `S/sweep.rs`: a page of
/// 256 entities; old `S/evaluator.rs`: a "why" of at most 512 bytes).
pub const SWEEP_EVERY_SECS: i64 = 60;
pub const SWEEP_PAGE_ROWS: i64 = 256;
pub const WHY_MAX_BYTES: i64 = 512;
/// Old `crates/oneiron-store/src/query_memo_codec.rs`, `MAX_TEXT_BYTES`.
pub const FILTER_TEXT_MAX_BYTES: i64 = 512;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The sweep: armed for one query by the write that puts or resumes it, at the query's place; each firing arms
    // the next. NEEDS[G12]: today it fires as the pack's own act, not as the query's owner (see `body/evaluate.rs`).
    d.jobs = vec![JobDecl::new(verbs::SWEEP, When::PerArming).at_its_subject().under_power(verbs::SWEEP)];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: the sweep's power alone (an armed job's power is in the Grant its pack asks). No
    // `memory.read`: an evaluation reads as the query's owner (G12), never with a read of the pack's own that is
    // wider than the owner's. The effect `savedquery.judge_call` and the loss "money leaving" of evaluate and sweep
    // are declared in the commit that calls the judge (G9): no judge is called today.
    d.grant_asked = GrantAsked { powers: [verbs::SWEEP].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The kinds. A verdict and a change name the query, the entity and the evidence rows that decided them as their
/// sources: the reader rule shows them only to a reader of every one, and an erase of one takes them.
pub fn declared_kinds() -> Vec<KindDecl> {
    let mut query = KindDecl::new(kinds::QUERY, TABLE_ENTITY, Shape::Entity { document: None });
    query.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // CHOICE[SQ-2]: changes travel, verdicts do not: a verdict is worked out again from its evidence.
    let verdict = KindDecl::new(kinds::VERDICT, kinds::VERDICT, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources)
        .stays_on_one_machine("a verdict is worked out again from its evidence on each machine");
    let change = KindDecl::new(kinds::CHANGE, kinds::CHANGE, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // The pair's highest epoch names the query and the entity alone: an erase of a claim does not reach it.
    let epoch = KindDecl::new(kinds::EPOCH, kinds::EPOCH, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let watch = KindDecl::new(kinds::WATCH, kinds::WATCH, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![query, verdict, change, epoch, watch]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name, input, output, undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx);
    vec![
        VerbDecl::read(verbs::READ, form::QUERY_REF, form::QUERY_VIEW),
        VerbDecl::read(verbs::VERDICTS, form::VERDICTS_ARGS, form::VERDICTS),
        VerbDecl::read(verbs::CHANGES, form::CHANGES_ARGS, form::CHANGES),
        VerbDecl::read(verbs::HEALTH, form::QUERY_REF, form::HEALTH),
        VerbDecl::read(verbs::WATCH_LIST, form::WATCH_LIST_ARGS, form::WATCHES),
        // A put of the version before undoes a put: it writes that definition again as the next version.
        write(verbs::PUT, form::PUT_ARGS, form::PUT_ANSWER, Undo::ByVerb { verb: verbs::PUT }),
        write(verbs::PAUSE, form::STATE_ARGS, form::STATE_ANSWER, Undo::ByVerb { verb: verbs::RESUME }),
        write(verbs::RESUME, form::STATE_ARGS, form::STATE_ANSWER, Undo::ByVerb { verb: verbs::PAUSE }),
        write(verbs::ARCHIVE, form::STATE_ARGS, form::STATE_ANSWER, Undo::OneWay),
        // Verdicts and changes are worked out from evidence: no verb takes them back.
        write(verbs::EVALUATE, form::EVALUATE_ARGS, form::EVALUATE_ANSWER, Undo::Unstated),
        write(verbs::SWEEP, form::SWEEP_ARGS, form::EVALUATE_ANSWER, Undo::Unstated),
        write(verbs::WATCH_SET, form::WATCH_ARGS, form::WATCH_ANSWER, Undo::ByVerb { verb: verbs::WATCH_CLEAR }),
        write(verbs::WATCH_CLEAR, form::WATCH_ARGS, form::WATCH_ANSWER, Undo::ByVerb { verb: verbs::WATCH_SET }),
    ]
}

/// The keys: every one NORMAL, at the vault, a preference that refuses nothing.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name, value| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    vec![
        int(keys::SWEEP_EVERY_SECS, SWEEP_EVERY_SECS),
        int(keys::SWEEP_PAGE_ROWS, SWEEP_PAGE_ROWS),
        int(keys::WHY_MAX_BYTES, WHY_MAX_BYTES),
        int(keys::FILTER_TEXT_MAX_BYTES, FILTER_TEXT_MAX_BYTES),
    ]
}

/// Every person and agent may keep queries and watches of their own (CHOICE[SQ-4]).
fn role_presets() -> Vec<RolePreset> {
    let all = [
        verbs::READ, verbs::VERDICTS, verbs::CHANGES, verbs::HEALTH, verbs::WATCH_LIST, verbs::PUT, verbs::PAUSE, verbs::RESUME,
        verbs::ARCHIVE, verbs::EVALUATE, verbs::SWEEP, verbs::WATCH_SET, verbs::WATCH_CLEAR,
    ];
    [MEMBER, DELEGATE].into_iter().map(|role| RolePreset { role, powers: all.to_vec() }).collect()
}
