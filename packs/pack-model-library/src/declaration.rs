use crate::forms::{INPUT, LIST, QUERY, SAVED};
use crate::{
    BUDGET, DIGEST, HEAD, INVALID_PLAN, OWNER_REQUIRED, PACK, PUT, READ, REVISION, ROWS,
    STALE_REVISION, UNREADABLE,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, Undo, VerbDecl, Version};

pub const VERSION: Version = Version::new(0, 1, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = vec![
        KindDecl::new(HEAD, HEAD, Shape::Table),
        KindDecl::new(REVISION, REVISION, Shape::Table),
    ];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    // A lead holds an explicit Grant. No general role can replace a plan.
    d.verbs = vec![
        VerbDecl::write(PUT, INPUT, SAVED, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::read(READ, QUERY, LIST),
    ];
    d.keys = vec![
        KeyDecl::new(
            BUDGET,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .risky(),
    ];
    d.words.purposes = vec![Name::parse(DIGEST.as_str()).expect("library digest purpose")];
    d.words.error_words = vec![INVALID_PLAN, OWNER_REQUIRED, STALE_REVISION, UNREADABLE];
    d
}
