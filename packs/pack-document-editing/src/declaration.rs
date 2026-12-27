//! The declaration of the documents pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words,
    shipped_texts,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 5, 0);

/// A nonzero `documents.diff.wait` (default 2000) enables the small diff; 0 disables it.
/// The body has no clock. The diff is bounded by 2048 changed characters, not elapsed milliseconds.
pub const DIFF_WAIT_MS: i64 = 2000;

/// The text for models on how to name a span.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
// CHOICE[DOCED-12]: the brief's "Also declared" names two things this declaration does not carry. (1) A `hears`
// for operations that arrive on a document that is no longer the head: in the core's text layer an operation made
// on an older version lands beside the later ones and one fold joins them, so nothing strands and nothing is
// heard (and a declared `hears` wakes nothing today: the need G2). (2) The Grant the pack asks for itself
// (`documents.fork`, for the proposal it would open for those stranded operations): with nothing heard, the pack
// opens no proposal of its own and acts under no power of its own. Should the core's text layer one day strand
// an operation, both are declared then, with its need.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // The body is on the path of every edit of a document.
    d.body = BodyForm::Compiled;
    let (text, preset) = shipped_texts(kinds::TEXT, &["PACK.md"]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.act_powers.push(core_pack_api::ActPowerDecl::open(verbs::STAGE_BUNDLE));
    d.keys = declared_keys();
    d.words = Words { purposes: Vec::new(), receipt_words: receipts::ALL.to_vec(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The three kinds of its rows: rows of tables of the pack's own, each written with its entity as its source. A reader who
/// may not read the entity is given none of them, and an erase of the entity takes them in its own commit.
// CHOICE[DOCED-9]: the brief says `Shape::Record`; the entity's kind is another pack's, so no `erased_with` of this
// pack can name these rows, and a record of Memory's is indexed content. A table read by the readers of its
// sources, written from the entity, is cut by the view and reached by the entity's erase. That reach is the core's
// erase of rows by their source and is NOT proved here: the test of the gate's sentence 7 will assert the three
// tables empty under the entity after its erase, in the erase's own commit.
// CHOICE[DOCED-3]: a pending proposal is a held `documents.accept` of Check-in's; no table of bundles, verdicts or
// settlements.
pub fn declared_kinds() -> Vec<KindDecl> {
    let beside = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    vec![beside(kinds::FORK).both_stand(), beside(kinds::PROPOSAL), beside(kinds::HEAD_MOVE)]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Name| VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::ByVerb { verb: undo }, &fx);
    // An edit is undone by the inverse edit, made from its answer alone: the answer carries where each text landed
    // at the version after and the text it took out (content, so the Gate does not keep the answer).
    let mut edit = write(verbs::EDIT, form::EDIT_ARGS, form::EDITED, verbs::EDIT);
    edit.answer_not_kept = true;
    vec![
        edit,
        // The declared undo is of the branch that writes the head: it is undone by ONE inverse edit per run the
        // answer names (`WholeWritten::MergedIntoHead::runs`, each run's `took` and `landed`). The bounding span
        // (`took`/`landed` of the whole answer) is no undo: a replace of it would drop a later edit of its interior.
        // The other branch (a rewrite fork, with `documents.diff.wait` 0) writes
        // no head: one declaration names one undo, so that answer itself names the verb that takes the fork back
        // (`WholeWritten::RewriteFork::taken_back_by`, `documents.withdraw`).
        write(verbs::WRITE_WHOLE, form::WRITE_WHOLE_ARGS, form::WHOLE_WRITTEN, verbs::EDIT),
        write(verbs::FORK, form::FORK_ARGS, form::FORKED, verbs::WITHDRAW),
        // CHOICE[DOCED-1]: a rewrite is not refused because a person is typing: it is a fork, and the head moves
        // only by a switch.
        write(verbs::REWRITE, form::REWRITE_ARGS, form::FORKED, verbs::WITHDRAW),
        // CHOICE[DOCED-6]: an accept can be undone once, while the accepted version is the head.
        write(verbs::ACCEPT, form::ACCEPT_ARGS, form::SETTLED, verbs::UNDO_ACCEPT),
        write(
            verbs::STAGE_BUNDLE,
            form::STAGE_BUNDLE_ARGS,
            form::BUNDLE_SETTLED,
            verbs::UNDO_ACCEPT,
        ),
        // CHOICE[DOCED-10]: the brief names `documents.accept` as the undo of an undo. The undo is one change of the
        // core's that makes the head read as before; the fork's operations stay in the head, so a second accept of
        // the same fork would bring nothing in. What does take an undo back is the inverse edit of that change.
        write(verbs::UNDO_ACCEPT, form::UNDO_ACCEPT_ARGS, form::SETTLED, verbs::EDIT),
        // CHOICE[DOCED-4]: a reject archives the fork; nothing is deleted.
        // CHOICE[DOCED-7]: the undo of a reject and of a withdraw is a declared verb, `documents.reopen`.
        write(verbs::REJECT, form::FORK_REF, form::SETTLED, verbs::REOPEN),
        write(verbs::WITHDRAW, form::FORK_REF, form::SETTLED, verbs::REOPEN),
        // CHOICE[DOCED-11]: the undo of a reopen is `documents.withdraw`, as the brief names it: the fork's row keeps
        // who reopened it and the state it had, and a withdraw by that caller archives the fork again in exactly
        // that state (rejected or withdrawn). Both presets that give `documents.reopen` give `documents.withdraw`.
        write(verbs::REOPEN, form::FORK_REF, form::SETTLED, verbs::WITHDRAW),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::DOCUMENT_SEEN),
        VerbDecl::read(verbs::ANCHOR, form::ANCHOR_ARGS, form::ANCHOR_SEEN),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // A longer wait is not stricter: no order. Past it nothing is refused: the whole text is kept as a rewrite fork.
    let wait = KeyDecl::new(keys::DIFF_WAIT, Value::Int(DIFF_WAIT_MS), Value::Int(DIFF_WAIT_MS), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]);
    // One person's choice of how they review: no order; it refuses nothing a verdict for each fork would not pass.
    let each = KeyDecl::new(keys::REVIEW_EACH_FORK, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Person]);
    let replace = KeyDecl::new(
        keys::ALLOW_REPLACE,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    vec![wait, each, replace]
}

/// Member edits, forks and takes its own fork back; Admin also settles (the Owner holds every power). A Grant may
/// give `documents.accept` to an agent for a place. `documents.write_whole` is in neither preset, as the brief's
/// list gives it to neither: the Owner holds it, and a Grant gives it.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let member = vec![verbs::READ, verbs::ANCHOR, verbs::EDIT, verbs::FORK, verbs::REWRITE, verbs::WITHDRAW];
    let admin: Vec<_> = member.iter().cloned().chain([
        verbs::ACCEPT, verbs::REJECT, verbs::REOPEN, verbs::UNDO_ACCEPT,
        verbs::STAGE_BUNDLE,
        core_pack_api::act_power_name(verbs::STAGE_BUNDLE.as_str()).expect("a documents verb"),
    ]).collect();
    vec![RolePreset { role: MEMBER, powers: member }, RolePreset { role: ADMIN, powers: admin }]
}
