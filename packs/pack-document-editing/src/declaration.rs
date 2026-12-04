//! The declaration of the documents pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's wait for the small change of a whole new text, in milliseconds (old `WHOLE_TEXT_TIMEOUT_MS`,
/// `crates/oneiron/src/note/folder_source/reconcile.rs` line 25; `timeout_ms` of
/// `crates/oneiron/src/entity_doc/verbs.rs` line 83).
pub const DIFF_WAIT_MS: i64 = 2000;

/// The text for models on how to name a span.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // The body is on the path of every edit of a document.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words { purposes: Vec::new(), receipt_words: receipts::ALL.to_vec(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The three kinds: rows of tables of the pack's own, each written with its entity as its source. A reader who
/// may not read the entity is given none of them, and an erase of the entity takes them in its own commit.
// CHOICE[DOCED-9]: the brief says `Shape::Record`; the entity's kind is another pack's, so no `erased_with` of this
// pack can name these rows, and a record of Memory's is indexed content. A table read by the readers of its
// sources, written from the entity, is cut by the view and reached by the entity's erase.
// CHOICE[DOCED-3]: a pending proposal is a held `documents.accept` of Check-in's; no table of bundles, verdicts or
// settlements.
pub fn declared_kinds() -> Vec<KindDecl> {
    [kinds::FORK, kinds::PROPOSAL, kinds::HEAD_MOVE].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)).collect()
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Name| VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::ByVerb { verb: undo }, &fx);
    // An edit is undone by the inverse edit: its answer carries the text it took out, so the Gate does not keep it.
    let mut edit = write(verbs::EDIT, form::EDIT_ARGS, form::EDITED, verbs::EDIT);
    edit.answer_not_kept = true;
    vec![
        edit,
        // The small change it made on the head is undone by the inverse edit; the rewrite fork it may open instead
        // is taken back by `documents.withdraw` (the answer says which of the two happened).
        write(verbs::WRITE_WHOLE, form::WRITE_WHOLE_ARGS, form::WHOLE_WRITTEN, verbs::EDIT),
        write(verbs::FORK, form::FORK_ARGS, form::FORKED, verbs::WITHDRAW),
        // CHOICE[DOCED-1]: a rewrite is not refused because a person is typing: it is a fork, and the head moves
        // only by a switch.
        write(verbs::REWRITE, form::REWRITE_ARGS, form::FORKED, verbs::WITHDRAW),
        // CHOICE[DOCED-6]: an accept can be undone once, while the accepted version is the head.
        write(verbs::ACCEPT, form::ACCEPT_ARGS, form::SETTLED, verbs::UNDO_ACCEPT),
        // CHOICE[DOCED-10]: the brief names `documents.accept` as the undo of an undo. The undo is one change of the
        // core's that makes the head read as before; the fork's operations stay in the head, so a second accept of
        // the same fork would bring nothing in. What does take an undo back is the inverse edit of that change.
        write(verbs::UNDO_ACCEPT, form::UNDO_ACCEPT_ARGS, form::SETTLED, verbs::EDIT),
        // CHOICE[DOCED-4]: a reject archives the fork; nothing is deleted.
        // CHOICE[DOCED-7]: the undo of a reject and of a withdraw is a declared verb, `documents.reopen`.
        write(verbs::REJECT, form::FORK_REF, form::SETTLED, verbs::REOPEN),
        write(verbs::WITHDRAW, form::FORK_REF, form::SETTLED, verbs::REOPEN),
        // CHOICE[DOCED-11]: the brief names `documents.withdraw` as the undo of a reopen, but only the fork's opener
        // withdraws, and the presets give `documents.reopen` to an Admin: who reopened a fork archives it again
        // with `documents.reject`, which the same preset gives.
        write(verbs::REOPEN, form::FORK_REF, form::SETTLED, verbs::REJECT),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::DOCUMENT_SEEN),
        VerbDecl::read(verbs::ANCHOR, form::ANCHOR_ARGS, form::ANCHOR_SEEN),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // A longer wait is not stricter: no order. Past it nothing is refused: the whole text is kept as a rewrite fork.
    let wait = KeyDecl::new(keys::DIFF_WAIT, Value::Int(DIFF_WAIT_MS), Value::Int(DIFF_WAIT_MS), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]);
    // One person's choice of how they review: no order; it refuses nothing a verdict for each fork would not pass.
    let each = KeyDecl::new(keys::REVIEW_EACH_FORK, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Person]);
    vec![wait, each]
}

/// Member edits, forks and takes its own fork back; Admin also settles (the Owner holds every power). A Grant may
/// give `documents.accept` to an agent for a place.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let member = vec![verbs::READ, verbs::ANCHOR, verbs::EDIT, verbs::WRITE_WHOLE, verbs::FORK, verbs::REWRITE, verbs::WITHDRAW];
    let admin: Vec<_> = member.iter().cloned().chain([verbs::ACCEPT, verbs::REJECT, verbs::REOPEN, verbs::UNDO_ACCEPT]).collect();
    vec![RolePreset { role: MEMBER, powers: member }, RolePreset { role: ADMIN, powers: admin }]
}
