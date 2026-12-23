//! The declaration of the affect pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, receipts, tagging, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// Below this count of outcomes the lookup also offers the general ways (old `coping_lookup.rs`).
pub const COPING_COLD_START: i64 = 3;

/// The confidence a general way is offered with, in thousandths (`COPING_PRIOR_CONFIDENCE`, 0.2, old
/// `memory/coping_lookup.rs` line 24).
pub const COPING_PRIOR_CONFIDENCE: i64 = 200;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");


/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::VAD_ROWS, effects::RATING_ROWS, effects::COPING_CLAIMS]
        .into_iter()
        .map(|name| EffectDecl { name, guarded: false })
        .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // Armed for one claim; fires once at the claim's place. NOT DECLARED in this build (NOTES.md, "What is NOT
    // done"): the entry that hears `tag.observation` and arms this job, with `hears`: it can arm nothing while a
    // claim's sources cannot be read (NEED[AFFECT-N2], NEED[AFFECT-N3]), and an entry that acknowledges a stretch
    // without doing its work loses that stretch for good. Nor the state (`affect.state`, its verbs, keys and job).
    d.jobs = vec![JobDecl::new(verbs::RATE_PAY, When::PerArming).at_its_subject().under_power(verbs::RATE_PAY).on_the_home_machine().may_be_taken_again()];
    d.words.receipt_words = vec![receipts::CLEARED, receipts::RATED, receipts::NO_EVIDENCE];
    d.words.error_words = words::ALL.to_vec();
    d.words.role_presets = vec![RolePreset {
        role: MEMBER,
        powers: [
            verbs::READ,
            verbs::COPING_LOOKUP,
            verbs::ANNOTATE,
            verbs::ANNOTATE_REMOVE,
            verbs::COPING_RECORD,
            verbs::COPING_UPDATE,
            verbs::COPING_WITHDRAW,
        ]
        .into_iter()
        .collect(),
    }];
    d.grant_asked.powers = [verbs::RATE_PAY, powers::READ, powers::WORK, tagging::READ].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A reading by hand: read by the readers of the turn it is on; goes with an erase of the turn (named source).
    let vad = KindDecl::new(kinds::VAD, kinds::VAD, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources)
        .both_stand();
    // A claim's rating: read by whoever reads the claim AND every evidence turn in its mean; goes with an erase of any.
    let claim_vad = KindDecl::new(kinds::CLAIM_VAD, kinds::CLAIM_VAD, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // `// CHOICE[AFFECT-processed]`: the processed mark stays here as the brief gives it.
    let processed = KindDecl::new(kinds::PROCESSED, kinds::PROCESSED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let mut coping = KindDecl::new(kinds::COPING, TABLE_CLAIM, Shape::Claim).both_stand();
    coping.indexed = Indexed { words: false, vector: false, graph: true };
    vec![vad, claim_vad, processed, coping]
}

fn declared_verbs() -> Vec<VerbDecl> {
    vec![
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_OUTPUT),
        VerbDecl::read(verbs::COPING_LOOKUP, form::LOOKUP_ARGS, form::LOOKUP_OUTPUT),
        // One row per target and writer: a writer's second reading replaces their first, and taking it away brings
        // no earlier reading back. So no undo is stated for the write; taking away is undone by writing again.
        VerbDecl::write(verbs::ANNOTATE, form::ANNOTATE_ARGS, form::ANNOTATE_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::VAD_ROWS]),
        VerbDecl::write(verbs::ANNOTATE_REMOVE, form::REMOVE_ARGS, form::REMOVE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ANNOTATE }, &[effects::VAD_ROWS]),
        // The rating is made again from its sources: no verb takes it back, so no undo is stated; it is not one-way.
        // The job's firing and a call by hand of one claim the caller is shown: the body asks whose act it is.
        VerbDecl::write(verbs::RATE_PAY, form::RATE_ARGS, form::RATE_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::RATING_ROWS]),
        VerbDecl::write(verbs::PROCESSED_MARK, form::PROCESSED_ARGS, form::PROCESSED_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::RATING_ROWS]),
        VerbDecl::write(verbs::COPING_RECORD, form::COPING_RECORD_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::COPING_WITHDRAW }, &[effects::COPING_CLAIMS]),
        // An update is a nested call of Memory's core verb `memory.supersede_claim` (no move of `MemoryCalls`
        // supersedes); a withdraw is Memory's move from this pack's seat. Neither names an undo: withdrawing the
        // newer claim does not believe the replaced one again, and recording again does not bring a count back.
        VerbDecl::write(verbs::COPING_UPDATE, form::COPING_UPDATE_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::COPING_CLAIMS]),
        VerbDecl::write(verbs::COPING_WITHDRAW, form::COPING_WITHDRAW_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::COPING_CLAIMS]),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    // The lookup reads the values of its one act; both keys sit at the vault.
    vec![
        int(keys::COPING_COLD_START, COPING_COLD_START).at(&[PlaceKind::Vault]),
        int(keys::COPING_PRIOR_CONFIDENCE, COPING_PRIOR_CONFIDENCE).at(&[PlaceKind::Vault]),
    ]
}
