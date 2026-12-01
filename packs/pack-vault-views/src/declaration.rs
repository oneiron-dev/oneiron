//! The declaration of the views pack: everything the core carries it by. Data only.
//! The brief's section 2, item by item.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, ports, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::READ as MEMORY_READ;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's numbers of the old code (old `crates/oneiron/src/inbox/list.rs`: `INBOX_PAGE_DEFAULT`, `INBOX_SCAN_WINDOW`;
/// old `crates/oneiron/src/context_board/readers.rs`: the reason's cut and the rows shown).
pub const PAGE_DEFAULT: i64 = 100;
pub const SCAN_WINDOW: i64 = 256;
pub const SECTION_REASON_BYTES: i64 = 160;
pub const SECTION_READER_ROWS: i64 = 4;

/// The kind of the core's row a run's try is kept in: the pack hears its end.
// NEED[G2]: the end of a try as a kind a pack may hear.
pub const HEARD_RUN_TRY: Name = Name::new("run.try");

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![JobDecl::hearing(verbs::RUN_END_HEARD).under_power(verbs::RUN_END_HEARD)];
    d.hears = vec![HEARD_RUN_TRY];
    d.ports_filled = vec![ports::BOARD_SECTION];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: the heard entry (it reads the run's end and writes an item), the board's
    // filler entry, and the core's read power, without which an entry is shown no row of Memory's.
    d.grant_asked =
        GrantAsked { powers: [verbs::RUN_END_HEARD, verbs::BOARD_SECTION, verbs::ACTIVITY_ADD, MEMORY_READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A mark holds ids, a mark and moments: no word of content. Its key begins with the reader's id, so an erase
    // of the reader takes it (the reader is its subject); it is given to the body of this pack alone.
    let mark = KindDecl::new(kinds::MARK, kinds::MARK, Shape::Table);
    // An activity item names the row it is about as its source: the view gives it to whoever may read that row and
    // its place, and an erase of that row takes the item.
    let item = KindDecl::new(kinds::ACTIVITY_ITEM, kinds::ACTIVITY_ITEM, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![mark, item]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let mut heard = VerbDecl::write(verbs::RUN_END_HEARD, form::RUN_END_ARGS, form::RUN_END_DONE, STANDING_GRANT_WORK, Undo::Unstated, &fx);
    heard.callers = Callers::CoreOnly;
    let mut section = VerbDecl::read(verbs::BOARD_SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER)
        .filling(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL);
    section.callers = Callers::CoreOnly;
    vec![
        VerbDecl::read(verbs::NEEDS_YOU, form::NEEDS_YOU_ARGS, form::NEEDS_YOU),
        VerbDecl::read(verbs::ACTIVITY, form::ACTIVITY_ARGS, form::ACTIVITY),
        VerbDecl::read(verbs::AGENT_INBOX, form::AGENT_INBOX_ARGS, form::AGENT_INBOX),
        // An item is taken back by deleting it; this pack declares no delete verb, so the undo is unstated.
        VerbDecl::write(verbs::ACTIVITY_ADD, form::ACTIVITY_ADD_ARGS, form::ACTIVITY_ADDED, REVERSIBLE_WORK, Undo::Unstated, &fx),
        // A mark is undone by marking again with the mark it answered as `before`.
        VerbDecl::write(verbs::MARK, form::MARK_ARGS, form::MARKED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::MARK }, &fx),
        section,
        heard,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let show = Value::Name(keys::SHOW_EXCEPTIONS);
    vec![
        KeyDecl::new(keys::NEEDS_YOU_SHOW, show.clone(), show, CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]),
        int_key(keys::PAGE_DEFAULT, PAGE_DEFAULT),
        int_key(keys::SCAN_WINDOW, SCAN_WINDOW),
        int_key(keys::SECTION_REASON_BYTES, SECTION_REASON_BYTES),
        int_key(keys::SECTION_READER_ROWS, SECTION_READER_ROWS),
    ]
}

/// A number of rows or bytes at the vault: it refuses nothing, so no value is stricter than another.
fn int_key(name: Name, default: i64) -> KeyDecl {
    KeyDecl::new(name, Value::Int(default), Value::Int(default), CompareRule::NotComparable).at(&[PlaceKind::Vault])
}

/// Every member reads the views and marks; an agent's or a pack's Grant may ask for `views.activity.add`.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
    let reads = [verbs::NEEDS_YOU, verbs::ACTIVITY, verbs::AGENT_INBOX, verbs::MARK];
    vec![
        RolePreset { role: MEMBER, powers: reads.to_vec() },
        RolePreset { role: GUEST, powers: reads.to_vec() },
    ]
}
