//! The declaration of the views pack: everything the core carries it by. Data only.
//! The brief's section 2, item by item, less what no code of this build ends in (NOTES.md, "What is not done").

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{owner_open_key, powers::READ as MEMORY_READ};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl,
    Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

/// Rows a page holds when the caller names no number: old `crates/oneiron/src/inbox/list.rs`, `INBOX_PAGE_DEFAULT`.
pub const PAGE_DEFAULT: i64 = 100;
/// Rows one window reads: the same file, `INBOX_SCAN_WINDOW`.
pub const SCAN_WINDOW: i64 = 256;

/// The core's kind of a person or an agent: a reader's marks go with that row's erase.
pub const PERSON: Name = Name::new("people.person");

/// The text for models (`PACK.md`).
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
    d.ports_filled = vec![ports::BOARD_SECTION];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The board's filler entry, and the core's read power, without which an entry is shown no row of Memory's
    // (the board's names, "two more rules for a filler").
    d.grant_asked = GrantAsked {
        powers: [verbs::BOARD_SECTION, MEMORY_READ].into_iter().collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The two kinds. Neither holds a word that its source's erase does not reach.
pub fn declared_kinds() -> Vec<KindDecl> {
    // A mark holds ids, a mark and moments. It names the row its item is about as its source (a source is a row of
    // Memory's), so an erase of that row takes the item and the mark. Its key hangs on its reader's id, and it goes
    // with the erase of that person or agent. It has no reader rule: it is given to the body of this pack alone.
    let mark = KindDecl::new(kinds::MARK, kinds::MARK, Shape::Table).goes_with(&[PERSON]);
    // An activity item names the row it is about as its source: the view gives it to whoever may read that row and
    // its place, and an erase of that row takes the item.
    let item = KindDecl::new(kinds::ACTIVITY_ITEM, kinds::ACTIVITY_ITEM, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources);
    vec![mark, item]
}

pub(crate) fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let mut section = VerbDecl::read(
        verbs::BOARD_SECTION,
        form::SECTION_REQUEST,
        form::SECTION_ANSWER,
    )
    .filling(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL);
    section.callers = Callers::CoreOnly;
    vec![
        VerbDecl::read(verbs::NEEDS_YOU, form::NEEDS_YOU_ARGS, form::NEEDS_YOU),
        VerbDecl::read(verbs::ACTIVITY, form::ACTIVITY_ARGS, form::ACTIVITY),
        VerbDecl::read(
            verbs::AGENT_INBOX,
            form::AGENT_INBOX_ARGS,
            form::AGENT_INBOX,
        ),
        // An item is taken back by deleting it; this pack declares no delete verb, so no undo is named.
        VerbDecl::write(
            verbs::ACTIVITY_ADD,
            form::ACTIVITY_ADD_ARGS,
            form::ACTIVITY_ADDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &fx,
        ),
        // A mark is undone by marking again with the mark it answered as `before`.
        VerbDecl::write(
            verbs::MARK,
            form::MARK_ARGS,
            form::MARKED,
            REVERSIBLE_WORK,
            Undo::ByVerb { verb: verbs::MARK },
            &fx,
        ),
        section,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let show = Value::Name(keys::SHOW_EXCEPTIONS);
    vec![
        // One person's choice about their own view: NORMAL, at the vault and at the person.
        KeyDecl::new(
            keys::NEEDS_YOU_SHOW,
            show.clone(),
            show,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
        // A page's size refuses nothing: no value is stricter than another. It counts ROWS, as the old page did; a
        // page ends at the first thread boundary at or past it.
        int_key(keys::PAGE_DEFAULT, PAGE_DEFAULT),
        int_key(keys::SCAN_WINDOW, SCAN_WINDOW),
        // Not set: a line is quoted whole in a row of the board's section (old
        // `crates/oneiron/src/context_board/inbox.rs`, `REVIEW_REASON_SHOWN_BYTES`, cut at 160).
        KeyDecl::new(
            keys::SECTION_REASON_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault]),
        KeyDecl::new(
            owner_open_key(verbs::AGENT_INBOX.as_str())
                .expect("views.agent_inbox has an opening key"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ]
}

/// A NORMAL number of the vault; no value is stricter than another.
fn int_key(key: Name, default: i64) -> KeyDecl {
    KeyDecl::new(
        key,
        Value::Int(default),
        Value::Int(default),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
}

/// Members and guests read their own views and mark their own items. No preset opens another inbox
/// or gives `views.activity.add`.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
    let powers = [
        verbs::NEEDS_YOU,
        verbs::ACTIVITY,
        verbs::AGENT_INBOX,
        verbs::MARK,
    ];
    vec![
        RolePreset {
            role: MEMBER,
            powers: powers.to_vec(),
        },
        RolePreset {
            role: GUEST,
            powers: powers.to_vec(),
        },
    ]
}
