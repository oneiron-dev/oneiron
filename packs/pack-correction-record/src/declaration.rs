//! The declaration of the correction pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_RECORD_ROWS, PACK, keys, kinds, verbs, words};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's weight of a moved part: `MOVE_DISCOUNT` 0.1 on the delete-and-insert pair of cost 2, so a moved unit
/// costs 0.2 of an added or removed one (old `crates/oneiron-records/src/edit_distance/myers.rs`).
pub const MOVED_PER_MILLE: i64 = 200;

/// The pairs one page of `correction.pairs` answers. (The old `reservoir.rs` exported its whole reservoir in one
/// act and had no page.)
pub const PAIRS_PAGE: i64 = 100;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![record_kind()];
    d.effects = vec![EffectDecl { name: EFFECT_RECORD_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: a holder on the way of every nested call, it reads the two versions of changed
    // work through `document-editing`'s read (its brief, section 2: "for nested calls the read of a document's
    // versions"). Every holder on the way narrows the view, so it asks the core's read power too. NAMES[document-editing]
    d.grant_asked = GrantAsked { powers: [crate::body::DOCUMENTS_READ, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The record: ids, states, refs and counts, in a table of the pack's own. Its row names the settlement and both
/// versions as its sources, so a reader who may not read both reads no record of them, and an erase of either takes
/// it. It holds no word of content.
// CHOICE[corr-record-table]: the brief says `Shape::Record`; a record of Memory's holds content, this one holds none,
// and the guide puts ids, states and counts in a table of one's own with the reader rule of its sources.
pub fn record_kind() -> KindDecl {
    KindDecl::new(kinds::RECORD, kinds::TABLE_RECORD, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_RECORD_ROWS];
    vec![
        // A capture is taken back by a later record that voids it: the tally, the streak and the pairs skip it.
        VerbDecl::write(verbs::CAPTURE, form::CAPTURE_ARGS, form::CAPTURED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::VOID }, &fx),
        // A void is taken back by a capture of the same settlement: it writes a new standing record, whose id comes
        // from the settlement and the voided record.
        VerbDecl::write(verbs::VOID, form::VOID_ARGS, form::VOIDED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::CAPTURE }, &fx),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::RECORD_SEEN),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::RECORDS),
        VerbDecl::read(verbs::TALLY, form::TALLY_ARGS, form::TALLY),
        VerbDecl::read(verbs::PAIRS, form::PAIRS_ARGS, form::PAIRS),
        VerbDecl::read(verbs::STREAK, form::STREAK_ARGS, form::STREAK),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // A change of the weight is a new version of the measure: no order between two weights. Each record keeps the
    // weight it was measured with; the tally's mean reads the records of the weight in force and counts the rest.
    let moved = KeyDecl::new(keys::MEASURE_MOVED, Value::Int(MOVED_PER_MILLE), Value::Int(MOVED_PER_MILLE), CompareRule::NotComparable);
    // The size of one page of pairs; the next page is asked with the cursor. No order between two sizes.
    let page = KeyDecl::new(keys::PAIRS_PAGE, Value::Int(PAIRS_PAGE), Value::Int(PAIRS_PAGE), CompareRule::NotComparable);
    vec![moved, page]
}

/// Member holds the reads; Steward also capture; Admin also void (the Owner holds every power).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER, STEWARD};
    let reads = vec![verbs::READ, verbs::LIST, verbs::TALLY, verbs::PAIRS, verbs::STREAK];
    let steward: Vec<_> = reads.iter().cloned().chain([verbs::CAPTURE]).collect();
    let admin: Vec<_> = steward.iter().cloned().chain([verbs::VOID]).collect();
    vec![
        RolePreset { role: MEMBER, powers: reads },
        RolePreset { role: STEWARD, powers: steward },
        RolePreset { role: ADMIN, powers: admin },
    ]
}
