//! The declaration of the build cache (brief section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, values, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// `buildcache.disk.share`: per mille of the disk; 1000 is no bound (a Setting has no fraction).
pub const DISK_SHARE_ALL: i64 = 1000;

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A plain table of its own, given whole by the view; a result names the commit of its inputs as its source
    // (Memory's lineage), so an erase of that commit takes it, and the body hides a result from a reader who is not
    // shown that commit. A result keyed by its step is read by a scan of one key's prefix ("indexed: none").
    d.kinds = vec![KindDecl::new(kinds::RESULT, kinds::RESULT, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: vec![Name::new(crate::PURPOSE_RESULT.as_str())],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        // A member may key and look up; `buildcache.store` and `buildcache.remove` are given by name to whoever may
        // run checks and builds.
        role_presets: vec![RolePreset { role: MEMBER, powers: vec![verbs::KEY, verbs::LOOKUP] }],
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let at_input = |mut v: VerbDecl| {
        v.place = PlaceFrom::Input;
        v
    };
    vec![
        at_input(VerbDecl::read(verbs::KEY, form::STEP, form::KEY_OUTPUT)),
        at_input(VerbDecl::read(verbs::LOOKUP, form::LOOKUP_ARGS, form::LOOKUP_OUTPUT)),
        at_input(VerbDecl::write(verbs::STORE, form::STORE_ARGS, form::STORE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::REMOVE }, &fx)),
        // Removing a result loses nothing: the step is run again and stored again.
        at_input(VerbDecl::write(verbs::REMOVE, form::REMOVE_ARGS, form::REMOVE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::STORE }, &fx)),
    ]
}

fn name(n: Name) -> Value {
    Value::Name(n)
}

fn declared_keys() -> Vec<KeyDecl> {
    // CHOICE[BCACHE-2]: sharing stops at one vault by default. RISKY: outputs hold the source they were built from
    // (a secret leaving). `account` needs the pack `vault-federation`.
    // TRIAL[buildcache-1]: no compare rule orders a list of names (`vault` stricter than `account`); NotComparable.
    let share = KeyDecl::new(keys::SHARE, name(values::SHARE_VAULT), name(values::SHARE_VAULT), CompareRule::NotComparable)
        .at(&[PlaceKind::Vault])
        .risky();
    // Under the default another run's result is used only when its inputs are a named commit and its fence was
    // proved; else only by the run tree that made it. It refuses no work: the step is run instead.
    let reuse_default = name(values::REUSE_NAMED_COMMIT_AND_PROVED_FENCE);
    let reuse = KeyDecl::new(keys::REUSE, reuse_default.clone(), reuse_default, CompareRule::NotComparable)
        .at(&[PlaceKind::Vault, PlaceKind::Project]);
    // A machine short of disk drops local copies, least used first (the Store's work, not this pack's); nothing is lost.
    let disk = KeyDecl::new(keys::DISK_SHARE, Value::Int(DISK_SHARE_ALL), Value::Int(0), CompareRule::SmallerIsStricter)
        .at(&[PlaceKind::Machine]);
    vec![share, reuse, disk]
}
