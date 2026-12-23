//! The declaration of the build cache (brief section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, values, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::decls::grant::powers::DELETE_OWN;
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 2, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A result is content (output paths, the fence's name, the large bytes of what a build made): a record of
    // Memory's, written from the commits that name its inputs. The view narrows it as every record, and an erase of
    // one of those commits or of the record itself takes it with its lineage and its large bytes, with no body of this
    // pack present. Indexed: none (brief section 2): it is read by its key's field, not found by its words.
    // Its row of ids goes with it: a delete and an erase of the record take the row written from it (need G85).
    let mut result = KindDecl::new(kinds::RESULT, TABLE_RECORD, Shape::Record);
    result.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK, kinds::RESULT_IDS];
    // The ids of the results under one key at one place, one small row for a result (its key alone: the content
    // is the record's), written from that record in the record's own batch: its readers are the record's.
    let ids = KindDecl::new(kinds::RESULT_IDS, kinds::RESULT_IDS, Shape::Table);
    d.kinds = vec![result, ids];
    // `buildcache.remove` takes the caller's OWN result out by the core's `memory.delete_own`, an act inside the
    // caller's: every holder on the way needs that power, so the pack asks for it, and for no wider delete.
    d.grant_asked = GrantAsked { powers: [DELETE_OWN].into_iter().collect() };
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: Vec::new(),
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
        // A remove IS the core's delete of one's own record (`memory.delete_own`): the same class, and one-way as
        // that delete is: no verb brings the removed record back (a store after it makes a NEW record). It removes
        // the caller's OWN result alone; another storer's is refused with the core's `gate.not_own_row`. The
        // delete it rides on declares `Loss::DataWithNoCopy`; this verb declares none, because what it takes is
        // derived: running the step again makes the same result (sentence 8's test proves that, not this list).
        at_input(VerbDecl::write(verbs::REMOVE, form::REMOVE_ARGS, form::REMOVE_OUTPUT, DELETE_ITEMS, Undo::OneWay, &fx)),
    ]
}

fn name(n: Name) -> Value {
    Value::Name(n)
}

fn declared_keys() -> Vec<KeyDecl> {
    // CHOICE[BCACHE-2]: sharing stops at one vault. `buildcache.share` (RISKY) is not declared while no code shares
    // wider (a key no code reads is a promise not kept): it comes back with the pack `vault-federation`.
    // With nothing set a result serves every reader who is shown it (`any`): the storer's word is trusted, for that a
    // fence was proved and which run tree asks are a caller's words until the core proves them (need BCACHE-N4). Under
    // `named_commit_and_proved_fence` a result is used only by the one whose act stored it (the row's stamp). It
    // refuses no work: the step is run instead.
    let own = name(values::REUSE_NAMED_COMMIT_AND_PROVED_FENCE);
    let reuse = KeyDecl::new(
        keys::REUSE,
        name(values::REUSE_ANY),
        own,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project]);
    // `buildcache.disk.share` (brief section 2) is NOT declared: a machine's local copies are the Store's to drop and
    // the Store reads no key of a pack; a key no code reads is a promise not kept (the guide, part 3). Need BCACHE-N3.
    vec![reuse]
}
