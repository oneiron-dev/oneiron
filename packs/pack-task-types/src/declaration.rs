//! The declaration of the tasktype pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's values of the numbers the old code held as constants (`oneiron-records/src/task_type/mod.rs`).
pub const SPLIT_MIN_RUNS_PER_WINNER: i64 = 3;
pub const PROMOTE_MIN_HELD_OUT_RUNS: i64 = 8;
pub const THIN_LEAF_MIN_RECEIPTS: i64 = 8;

/// The text for models: what the pack is for and how a task is placed.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        // The fingerprints it makes: a type's id, a split child's node id, a version's mark.
        purposes: vec![Name::new("tasktype.type"), Name::new("tasktype.split_child"), Name::new("tasktype.version")],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: none. Every verb runs for its caller; it has no job, hears nothing, fills no port.
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[tree-rows]: the tree is a row of a table of the pack's own, one row per version of a tree (a world's,
    // or a project's fork at the project's place), written once; versions stand beside each other. The seed (version 1) is data in
    // the crate until the core reads a pack's file by its kind (G14). It holds no person's words: types, the
    // decision axes and the winners' names. An entity's document at the whole of a world is not read back for a caller at a
    // place inside it, who must read the world's tree, so the brief's entity with a document of the form `Tree`
    // is a request (CORE-CHANGE-REQUESTS.md, TT-1).
    let tree = KindDecl::new(kinds::TREE, kinds::TREE, Shape::Table);
    // A placement names the placed row as its source: it is read by whoever may read that row and its place, and
    // goes with that row on an erase. Each is written once: a judgment, a pin and the lifting of a pin are rows of
    // their own that the read orders.
    // CHOICE[placement-rows]: a table of the pack's own, not a record of Memory's: a record's key is Memory's own
    // (a fingerprint), so the placements of one placed row could not be listed by the start of their keys, and the
    // list of the rows written from a source answers nothing in a real vault yet (NOTES.md).
    let placement = KindDecl::new(kinds::PLACEMENT, kinds::PLACEMENT, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![tree, placement]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    let at_input = |mut verb: VerbDecl| {
        // The placed row's place: the caller names it in the frame, and the Gate judges the act there.
        verb.place = PlaceFrom::Input;
        verb
    };
    vec![
        // No verb takes a judgment back (placing again adds a judgment; it does not bring back what stood before).
        at_input(write(verbs::PLACE, form::PLACE_ARGS, form::PLACED, Undo::Unstated)),
        // An unpin lifts the newest pin: what stood before that pin is read again.
        at_input(write(verbs::PIN, form::PIN_ARGS, form::PLACED, Undo::ByVerb { verb: verbs::UNPIN })),
        // A pin of the same type brings back the type the unpin took away.
        at_input(write(verbs::UNPIN, form::PLACED_REF, form::TYPE_OF, Undo::ByVerb { verb: verbs::PIN })),
        // A new version is undone by proposing the version before again (`Change::Restore`), but no proposal brings a
        // forked place back to the world's tree: the verb names no undo.
        // CHOICE[upkeep]: the rules and the thresholds of a change are here, behind this verb; WHEN the tree is reshaped
        // is the Coach's recipe on its own wake (old `coach_host/type_tree_upkeep.rs`, dropped), which calls it.
        write(verbs::PROPOSE, form::PROPOSE_ARGS, form::PROPOSED, Undo::Unstated),
        at_input(VerbDecl::read(verbs::OF, form::PLACED_REF, form::TYPE_OF)),
        VerbDecl::read(verbs::TREE_READ, form::TREE_ARGS, form::TREE_SEEN),
        VerbDecl::read(verbs::PATH, form::PATH_ARGS, form::PATH_SEEN),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(value), Value::Int(value), rule).at(&[PlaceKind::Vault]);
    vec![
        // More runs per winner refuse more splits.
        int(keys::SPLIT_MIN_RUNS_PER_WINNER, SPLIT_MIN_RUNS_PER_WINNER, CompareRule::LargerIsStricter),
        int(keys::PROMOTE_MIN_HELD_OUT_RUNS, PROMOTE_MIN_HELD_OUT_RUNS, CompareRule::LargerIsStricter),
        // A number handed to readers; it refuses nothing.
        int(keys::THIN_LEAF_MIN_RECEIPTS, THIN_LEAF_MIN_RECEIPTS, CompareRule::NotComparable),
    ]
}

/// Owner (every power), admin, member and an agent's Grant (`delegate`) read and place; admin pins. The Coach's own
/// Grant asks for `tasktype.tree.propose`; no role is given it.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
    let reads_and_place = [verbs::OF, verbs::TREE_READ, verbs::PATH, verbs::PLACE];
    let admin = reads_and_place.iter().cloned().chain([verbs::PIN, verbs::UNPIN]).collect();
    vec![
        RolePreset { role: ADMIN, powers: admin },
        RolePreset { role: MEMBER, powers: reads_and_place.to_vec() },
        RolePreset { role: DELEGATE, powers: reads_and_place.to_vec() },
    ]
}
