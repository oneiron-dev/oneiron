//! The declaration of the extract pack: data only; the core installs, pins and judges by it.

use crate::forms::names as form;
use crate::sieve_rules::SieveBounds;
use crate::{PACK, effects, hooks, keys, kinds, theirs, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, RolePreset, Undo, VerbDecl, VerbPattern,
    VerbSelector, Version, Words, WorkDecl, shipped_texts,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 6, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The screen's weights by axis, per mille: today's five (old `dreamer_prefilter/config.rs`, 0.20, 0.15, 0.30,
/// 0.25, 0.10).
/// CHOICE[CE2-NOVELTY]: novelty weighs 0 by default (the old screen: 250). Its window was the turns before a turn in
/// one batch; the sweep has no such batch (a heard stretch is the order of arrival: the same rows must give the same
/// state) and `talk` gives no thread order to read the turns before from (NAMES-GAP[talk]). Every span would read as
/// wholly novel, so the axis would rank nothing. The Owner may weigh it again; it comes back when a window can be read.
pub const SCREEN_WEIGHTS_DEFAULT: [(&str, i64); 5] = [("len", 200), ("ttr", 150), ("entity_density", 300), ("novelty", 0), ("role", 100)];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The one text a request carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(kinds::TEXT, &[crate::body::EXTRACTOR_FILE]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = vec![EffectDecl { name: effects::OWED_ROWS, guarded: false }, EffectDecl { name: effects::HINT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[EXTR-2]: the owed list is this pack's; the entry that hears source content keeps it (G2 built: no
    // cadence job is needed while the feed is heard). The core's `memory.turn` is heard by name, not by the property
    // "source content" (EXTR-G1's second half is not built).
    // A later message is heard too: it changes no turn's version, and must make its turn owed again.
    // A note's seal is a row of its own that leaves the note's row as it was: without hearing it, a note of a kind that
    // is read after its seal would never become owed.
    // A registered kind of note is heard to be shown its row at all: a pack is given another's table row of a kind it
    // hears and of no other. A change of it makes nothing owed: each note is judged by the kind as it stands when read.
    d.hears = vec![theirs::NOTES_NOTE, theirs::TURN, theirs::MESSAGE, theirs::NOTES_SEAL, theirs::NOTES_KIND];
    d.jobs = vec![JobDecl::hearing(verbs::SWEEP).under_power(verbs::SWEEP)];
    d.hooks = declared_hooks();
    d.work = vec![
        WorkDecl::new(verbs::SETTLE_HINTS_WORK),
        WorkDecl::new(verbs::SETTLE_READ_WORK),
    ];
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: role_presets() };
    d.grant_asked = GrantAsked {
        // The entry that hears; the verbs its body calls nested (every holder on the way of a nested call holds them).
        powers: [
            verbs::SWEEP,
            verbs::SETTLE_HINTS_WORK,
            verbs::SETTLE_READ_WORK,
            // The Gate gives an After hook the result only under the settled verb's power.
            theirs::CONSOLIDATE_SETTLE,
            theirs::MEMORY_READ,
            theirs::MEMORY_DELETE,
            theirs::TAG_READ,
            theirs::RESOLVE_READ,
            theirs::MODEL_GENERATE,
            theirs::MODEL_OFFERS,
        ]
        .into_iter()
        .chain(theirs::MODEL_INSIDE_GENERATE)
        .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(crate::body::EXTRACTOR_FILE, crate::body::EXTRACTOR_TEXT.as_bytes()),
    ];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // Written naming the source content as its source: read by that content's readers, erased with it.
    let owed = KindDecl::new(kinds::OWED, kinds::OWED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // A record written from its claim: indexed by words, erased with the claim.
    let mut hint = KindDecl::new(kinds::HINT, TABLE_RECORD, Shape::Record);
    hint.indexed = Indexed { words: true, vector: false, graph: false };
    hint.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // Written naming the turn only: it outlives an erase of the message it ties, and goes with the turn's.
    let turn_of = KindDecl::new(kinds::TURN_OF, kinds::TURN_OF, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // Written naming the source of the last owed row looked at: it goes with that source's erase.
    let recheck_at = KindDecl::new(kinds::RECHECK_AT, kinds::RECHECK_AT, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![owed, hint, turn_of, recheck_at]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let owed_fx = [effects::OWED_ROWS];
    let hint_fx = [effects::HINT_ROWS];
    let by = |verb: Name| Undo::ByVerb { verb };
    let work = |verb, output, effects: &[Name]| VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verb,
            form::SETTLE_KEYS,
            output,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            effects,
        )
    };
    vec![
        // A waitable write whose answer carries words: kept nowhere, so an erase of a source
        // leaves none in the Gate's rows. Declared as a write so the Gate can keep it waiting on a
        // held `model.generate.unkept` reading (GA-8).
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::write(
                verbs::CANDIDATES,
                form::CANDIDATES_ASKED,
                form::CANDIDATES_FOUND,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &owed_fx,
            )
        },
        VerbDecl::read(verbs::SCREEN, form::SCREEN_ASKED, form::SCREENED),
        VerbDecl::read(verbs::PHRASE_READ, form::PHRASE_ASKED, form::PHRASE_READ),
        VerbDecl::read(verbs::OWED_PAGE, form::OWED_PAGE_ASKED, form::OWED_PAGE),
        VerbDecl::write(verbs::OWED_DONE, form::SPANS_NAMED, form::SPANS_CHANGED, REVERSIBLE_WORK, by(verbs::OWED_REOPEN), &owed_fx),
        VerbDecl::write(verbs::OWED_REOPEN, form::SPANS_NAMED, form::SPANS_CHANGED, REVERSIBLE_WORK, by(verbs::OWED_DONE), &owed_fx),
        // No stated undo: the core's undo by verb carries no answer, so it could not name only the rows this very act
        // made (a repeated put makes none, and a drop by the hint's words would take the first put's hint).
        VerbDecl::write(verbs::HINT_PUT, form::HINTS_ASKED, form::HINTS_CHANGED, REVERSIBLE_WORK, Undo::Unstated, &hint_fx),
        // One way: a dropped hint's words stand in no row and no answer (an answer carries counts, never words), and
        // the core's undo by verb carries no answer. It says what it does: the hint goes by the core's
        // `memory.delete`, of the class of a delete of items and a loss of data with no copy, as that verb says.
        VerbDecl { losses: vec![Loss::DataWithNoCopy], ..VerbDecl::write(verbs::HINT_DROP, form::HINT_NAMED, form::HINTS_CHANGED, DELETE_ITEMS, Undo::OneWay, &hint_fx) },
        work(verbs::SETTLE_HINTS_WORK, form::HINTS_CHANGED, &hint_fx),
        work(verbs::SETTLE_READ_WORK, form::SPANS_CHANGED, &owed_fx),
        // The entry that hears: only the core calls it, never held. CHOICE[CE2-SWEEP-CLASS]: the brief names
        // `checkin.class.reversible_work`; the core opens no vault whose entry that hears and writes has another class
        // than `checkin.class.standing_grant_work` (`pack.hearing_entry`).
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(verbs::SWEEP, form::HEARD, form::SWEPT, STANDING_GRANT_WORK, Undo::Unstated, &owed_fx)
        },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let weights = Value::Map(
        SCREEN_WEIGHTS_DEFAULT
            .iter()
            .map(|(axis, w)| (axis.to_string(), Value::Int(*w)))
            .collect::<BTreeMap<_, _>>(),
    );
    vec![
        // Nothing is skipped by default (CHOICE[EXTR-3]); a skipped span stays listed.
        KeyDecl::new(keys::SCREEN_FLOOR, Value::Int(0), Value::Int(1000), CompareRule::LargerIsStricter),
        KeyDecl::new(keys::SCREEN_WEIGHTS, weights.clone(), weights, CompareRule::NotComparable),
        // Ruling (a): outside text steering an agent; changed by the Owner or a Grant that names it. Not set: the
        // words of every speaker are read, and each candidate says who spoke them.
        KeyDecl::new(
            keys::SPEAKERS,
            Value::Absent,
            Value::List(Vec::new()),
            CompareRule::SubsetIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::List)
        .risky(),
        // Old `batch/lexical_query_hints.rs`: eight asked; every hint returned is kept (no silent stop).
        KeyDecl::new(keys::HINTS_ASK, Value::Int(8), Value::Int(8), CompareRule::NotComparable),
    ]
    .into_iter()
    .chain(sieve_keys())
    .collect()
}

/// CHOICE[R1-KEYS]: the sieve's five byte bounds, today's values (`SieveBounds::TODAY`). A set that fails the rules'
/// own check is read as today's.
fn sieve_keys() -> Vec<KeyDecl> {
    let t = SieveBounds::TODAY;
    [(keys::SIEVE_SEGMENT_BYTES, t.segment_bytes), (keys::SIEVE_SEGMENT_REACH, t.segment_reach), (keys::SIEVE_INLINE_CODE_BYTES, t.inline_code_bytes), (keys::SIEVE_PHRASE_BYTES, t.phrase_bytes), (keys::SIEVE_NAME_BYTES, t.name_bytes)]
        .into_iter()
        .map(|(key, today)| KeyDecl::new(key, Value::Int(today as i64), Value::Int(today as i64), CompareRule::NotComparable))
        .collect()
}

/// CHOICE[EXTR-6]: hints and the read mark are written by hooks after `consolidate.settle`.
fn declared_hooks() -> Vec<HookDecl> {
    let after_settle = || HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(theirs::CONSOLIDATE_SETTLE)], keys: Vec::new() });
    vec![
        HookDecl { name: hooks::HINTS_AFTER_SETTLE, at: after_settle(), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Enqueue] },
        HookDecl { name: hooks::READ_AFTER_SETTLE, at: after_settle(), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Enqueue] },
    ]
}

fn role_presets() -> Vec<RolePreset> {
    // CHOICE[CE2-MEMBER-PHRASE]: a member also holds `extract.phrase.read` (the brief's list leaves it out): it reads
    // one phrase against a reference the caller hands in and reaches no row.
    let member = vec![verbs::CANDIDATES, verbs::SCREEN, verbs::PHRASE_READ, verbs::OWED_PAGE, verbs::OWED_DONE, verbs::OWED_REOPEN];
    let steward = member.iter().cloned().chain([verbs::HINT_PUT, verbs::HINT_DROP]).collect();
    vec![RolePreset { role: roles::MEMBER, powers: member }, RolePreset { role: roles::STEWARD, powers: steward }]
}
