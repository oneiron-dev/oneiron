//! The declaration of the pack `workspace`: everything the core carries it by. Data only.

use crate::{EFFECT_ROWS, EFFECT_UNSAVED_DELETED, PACK, keys, kinds, leaned, port, verbs, words};
use crate::forms::names as folder;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, GrantAsked, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, WorkDecl, Words};

pub const VERSION: Version = Version::new(0, 2, 0);

/// The name of a verb's input or output form: `workspace.form.<last>`.
fn form(last: &str) -> Name {
    Name::parse(&format!("workspace.verb_form.{last}")).expect("a form's name")
}

pub fn declared_verbs() -> Vec<VerbDecl> {
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    let write = |name: Name, input: &str, output: &str, undo: Name| at_input(VerbDecl::write(name, form(input), form(output), REVERSIBLE_WORK, Undo::ByVerb { verb: undo }, &[EFFECT_ROWS]));
    let filler_calls = |verb: VerbDecl| verb.calling(port::FORM, port::LAY).calling(port::FORM, port::CHANGED).calling(port::FORM, port::READ_BACK);
    vec![
        at_input(VerbDecl::read(verbs::LIST, form("list"), form("areas"))),
        filler_calls(at_input(VerbDecl::read(verbs::READ, form("area_ref"), form("area_read")))),
        write(verbs::OPEN, "open", "area_named", verbs::CLOSE),
        // CHOICE[CWS-9]: the undo of `workspace.adopt` is `workspace.close` (the design names no verb).
        write(verbs::ADOPT, "adopt", "area_named", verbs::CLOSE),
        // The save's forks are under one change of `code-history`: its withdrawal undoes them.
        filler_calls(write(verbs::SAVE, "held_area_ref", "saved", leaned::CODE_CHANGE_OPEN_UNDO)),
        // The brief's undo of a close is `workspace.open`: it gives back a NEW area at the same commit, whose save
        // goes on under the closed area's saved change; never the closed row itself. A close loses nothing: an area
        // whose save could not be done is not closed but kept with the reason (`end_or_keep`).
        filler_calls(write(verbs::CLOSE, "held_area_ref", "area_named", verbs::OPEN)),
        // Data with no copy: Check-in asks for the class `delete_items`; the answer names paths and is not kept.
        VerbDecl { answer_not_kept: true, losses: vec![Loss::DataWithNoCopy], ..at_input(VerbDecl::write(verbs::DROP, form("area_ref"), form("dropped"), DELETE_ITEMS, Undo::OneWay, &[EFFECT_UNSAVED_DELETED])) },
        filler_calls(VerbDecl::write(verbs::SALVAGE, form("salvage"), form("salvaged"), REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])),
        filler_calls(VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::FILL, form("work_try"), form("laid"), STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) }),
        // A folder is a row: the fill and the save write the pack's own row at the call's place; the read gives one
        // file of it to whoever holds its power.
        VerbDecl::write(verbs::FOLDER_FILL, folder::FOLDER_FILL, folder::FOLDER_FILLED, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_ROWS]),
        VerbDecl::write(verbs::FOLDER_SAVE, folder::FOLDER_SAVE, folder::FOLDER_SAVED, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_ROWS]),
        VerbDecl::read(verbs::FOLDER_READ, folder::FOLDER_FILE_REF, folder::FOLDER_FILE),
    ]
}

/// The salvage's cadence. NEED[CWS-N1]: the brief's default is "only when the machine starts", and no job fires at a
/// machine's start (a cadence of 0 is refused: it never fires). CHOICE[CWS-10]: every minute until then; the old
/// code had no cadence (it swept at a start), so the number is this pack's and a key.
pub const SALVAGE_EVERY_MS: u64 = 60_000;

fn salvage_every() -> Value {
    Trigger::Every { period_ms: SALVAGE_EVERY_MS, first: None }.to_value()
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The area is written FROM its repository's row: a reader not shown the repository is not shown the area, and
    // the repository's erase takes the row.
    // A folder area's row declares no reader rule: no read of another pack is given it, only this pack's verbs.
    d.kinds = vec![
        KindDecl::new(kinds::AREA, kinds::AREA, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::FOLDER, kinds::FOLDER, Shape::Table).both_stand(),
    ];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }, EffectDecl { name: EFFECT_UNSAVED_DELETED, guarded: false }];
    d.verbs = declared_verbs();
    // Ruling (a) of the brief: every key is NORMAL; no value of a key deletes unsaved work. `workspace.disk.share`
    // waits for G38 (a folder the Store knows): no code reads a disk yet.
    // A key is offered where its reader reads it: `workspace.open` reads the form at a project; only the job reads
    // what happens at a try's end, and a job reads the values of its one act at the vault, so that key sits there alone.
    let name = |key: Name, default: &str| KeyDecl::new(key, Value::Text(default.to_owned()), Value::Text(default.to_owned()), CompareRule::NotComparable);
    d.keys = vec![
        name(keys::FORM, keys::FORM_FILES).at(&[PlaceKind::Vault, PlaceKind::Project]),
        name(keys::AT_END, keys::AT_END_SAVE_THEN_DELETE),
        KeyDecl::new(keys::SALVAGE_EVERY, salvage_every(), salvage_every(), CompareRule::NotComparable),
    ];
    d.jobs = vec![JobDecl::new(verbs::SALVAGE, When::Setting(keys::SALVAGE_EVERY)).may_be_taken_again()];
    d.work = vec![WorkDecl::new(verbs::FILL)];
    d.ports_offered = vec![
        PortDecl::new(port::FORM, port::FORM_LAY, port::FORM_LAID)
            .with(PortOperation::new(port::LAY, Reach::Inside, port::FORM_LAY, port::FORM_LAID))
            .with(PortOperation::new(port::CHANGED, Reach::Inside, port::FORM_CHANGED, port::FORM_CHANGED_SINCE))
            .with(PortOperation::new(port::READ_BACK, Reach::Inside, port::FORM_READ_BACK, port::FORM_READ_BACKS)),
    ];
    // The Grant it asks for itself: its job and its work, the reads of a task's try and of a commit's tree (the open
    // checks the commit in the caller's act) and the opening of a change. Not `workspace.drop`.
    d.grant_asked = GrantAsked { powers: [verbs::SALVAGE, verbs::FILL, leaned::TASKS_GET, leaned::CODE_READ, leaned::CODE_CHANGE_OPEN, powers::READ].into_iter().collect() };
    d.words = Words {
        purposes: vec![Name::new(crate::body::AREA_ID.as_str())],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::LIST, verbs::READ, verbs::OPEN, verbs::ADOPT, verbs::SAVE, verbs::CLOSE, verbs::FOLDER_FILL, verbs::FOLDER_SAVE, verbs::FOLDER_READ] }],
    };
    d
}
