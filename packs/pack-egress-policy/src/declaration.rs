//! The declaration of the egress pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_HELP_ROWS, PACK, SENDS_JUDGED, hooks, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words, run_before};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's bounds of a rule's name and a pattern's expression (old `POLICY_PATTERN_ID_MAX_LEN`, `POLICY_PATTERN_MAX_LEN`).
pub const NAME_MAX_BYTES: i64 = 64;
pub const PATTERN_MAX_BYTES: i64 = 512;

/// The value an unreadable row of `egress.rules` or `egress.patterns` reads as: an entry no reader takes for a rule,
/// so the judgement is refused (`egress.rule_unreadable`) and nothing leaves on a rule set that could not be read.
fn unreadable_list() -> Value {
    Value::List(vec![Value::Text("egress.unreadable".into())])
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Read by the Owner and whoever may read the row the judged text came from (its source), and taken by that
    // row's erase. "An Owner and the person concerned" is need G95.
    d.kinds = vec![KindDecl::new(kinds::HELP, kinds::HELP, Shape::Table).read_by(ReaderRule::ReadersOfSources)];
    let mut judge = VerbDecl::write(verbs::JUDGE, form::JUDGE_ARGS, form::VERDICT, classes::REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_HELP_ROWS]);
    // It answers the verdict for a text, not ids alone: the answer is not kept for a repeat of the call.
    judge.answer_not_kept = true;
    d.effects = vec![EffectDecl { name: EFFECT_HELP_ROWS, guarded: false }];
    d.verbs = vec![judge, VerbDecl::read(verbs::HELP_READ, form::HELP_READ_ARGS, form::HELP_ROWS)];
    d.keys = declared_keys();
    d.hooks = vec![before_send()];
    d.words = Words { purposes: Vec::new(), receipt_words: words::OUTCOMES.to_vec(), error_words: words::REFUSALS.to_vec(), role_presets: Vec::new() };
    // The power to run before each send it judges, and no power of the sends themselves: the hook answers Continue,
    // AddNote and Skip only (shared/core page 13, line 2).
    d.grant_asked = GrantAsked { powers: SENDS_JUDGED.iter().map(|(verb, _)| run_before(verb)).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_keys() -> Vec<KeyDecl> {
    let here = [PlaceKind::Vault, PlaceKind::Project];
    let reach = Value::List(vec![Value::Name(classes::LEGAL_SEND), Value::Name(classes::OUTBOUND_SEND)]);
    vec![
        // RISKY (the lead's ruling on the brief's ruling (a)): the switch and the content of a guard the Owner put
        // before content leaves; the agent whose send a rule holds must not be the one who removes it.
        KeyDecl::new(keys::ON, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&here).risky(),
        KeyDecl::new(keys::RULES, Value::List(Vec::new()), unreadable_list(), CompareRule::SupersetIsStricter).at(&here).risky(),
        KeyDecl::new(keys::PATTERNS, Value::List(Vec::new()), unreadable_list(), CompareRule::SupersetIsStricter).at(&here).risky(),
        KeyDecl::new(keys::REACH, reach.clone(), reach, CompareRule::SupersetIsStricter).at(&here).risky(),
        KeyDecl::new(keys::NAME_MAX_BYTES, Value::Int(NAME_MAX_BYTES), Value::Int(NAME_MAX_BYTES), CompareRule::NotComparable),
        KeyDecl::new(keys::PATTERN_MAX_BYTES, Value::Int(PATTERN_MAX_BYTES), Value::Int(PATTERN_MAX_BYTES), CompareRule::NotComparable),
    ]
}

/// Before each sending verb, by its exact name until need G33. An entry that keeps the send back is a skip with its name, so it
/// is a blocking hook: it stops the act when it fails. A send of a pack that is not installed waits: the hook runs
/// from the act after that pack declares the verb (shared/core page 13, line 4).
fn before_send() -> HookDecl {
    let verbs: Vec<VerbPattern> = SENDS_JUDGED.iter().map(|(verb, _): &(Name, Name)| VerbPattern::Exact(verb.clone())).collect();
    HookDecl {
        name: hooks::BEFORE_SEND,
        at: HookAt::Before(VerbSelector { verbs, keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote, OutcomeKind::Skip],
    }
}
