//! The declaration of the pack `git`: everything the core carries it by. Data only.

use crate::{EFFECT_ROWS, PACK, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, PlaceFrom, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

fn form(last: &str) -> Name {
    Name::parse(&format!("git.verb_form.{last}")).expect("a form's name")
}

pub fn declared_verbs() -> Vec<VerbDecl> {
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    vec![
        at_input(VerbDecl::read(verbs::REFS, form("refs_args"), form("refs_seen"))),
        // CHOICE[GIT-1]: the ref moves land in one commit. The brief's undo `queue.withdraw` holds once a push is a
        // change in the queue (G3: its pack). A plain ref move names no verb that takes it back: Unstated.
        // NEEDS[GITB-N1]: the guarded effect on a protected ref that is forced back or deleted, per move.
        at_input(VerbDecl::write(verbs::PUSH, form("push_args"), form("pushed"), REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])),
        // CHOICE[GIT-8]: a move back is the same verb naming the machine before.
        at_input(VerbDecl::write(verbs::ORIGIN_MOVE, form("origin_move_args"), form("origin_moved"), REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ORIGIN_MOVE }, &[EFFECT_ROWS])),
        // A keep row is never taken by a verb of this build (what needs it ends, and its erase takes the row).
        at_input(VerbDecl::write(verbs::KEEP, form("keep_args"), form("kept"), REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])),
        // CHOICE[GIT-4]: the store of large files is the Store's; the row binds its bytes. No verb takes a file back.
        at_input(VerbDecl::write(verbs::LFS_PUT, form("lfs_put_args"), form("lfs_put"), REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])),
        at_input(VerbDecl::read(verbs::LFS_GET, form("lfs_get_args"), form("lfs_bytes"))),
        at_input(VerbDecl::read(verbs::LFS_VERIFY, form("lfs_verify_args"), form("lfs_verified"))),
    ]
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[GIT-2]: the brief's body is an organ that wraps stock git; no host starts one (NEEDS[NEW]). This
    // build's verbs run no process: a compiled body.
    d.body = BodyForm::Compiled;
    // Each row is written FROM its repository's row: a reader not shown the repository is shown none of them, and
    // the repository's erase takes them.
    d.kinds = [kinds::ORIGIN, kinds::REF, kinds::KEEP, kinds::LFS].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)).collect();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.words = Words { purposes: vec![Name::new(crate::body::REF_KEY.as_str()), Name::new(crate::body::KEEP_KEY.as_str()), Name::new(crate::body::LFS_KEY.as_str())], receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: vec![] };
    d
}
