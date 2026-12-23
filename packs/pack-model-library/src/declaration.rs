use crate::forms::{INPUT, LIST, QUERY, SAVED};
use crate::{
    ACTIVE_JOBS, BUDGET, DIGEST, ENTRY_DIGEST, FACTS_PER_DAY, GPU_MACHINES, GPU_MS_PER_DAY, HEAD,
    INVALID_PLAN, JOB, JOB_APPROVE, JOB_CONFLICT, JOB_HELD, JOB_INVALID, JOB_OVER_LIMIT, JOB_READ,
    JOB_REQUEST, JOB_RETURN, JOB_SNAPSHOT, JOB_UNKNOWN, OWNER_REQUIRED, PACK, PUT, READ, REVISION,
    ROWS, RUN_MS_PER_JOB, STALE_REVISION, UNREADABLE, job,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, Undo, VerbDecl, Version};

pub const VERSION: Version = Version::new(0, 4, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = vec![
        KindDecl::new(HEAD, HEAD, Shape::Table).both_stand(),
        KindDecl::new(REVISION, REVISION, Shape::Table).both_stand(),
        KindDecl::new(JOB, JOB, Shape::Table),
    ];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[ROWS])
    };
    // A lead holds an explicit Grant. No general role can replace a plan, ask for a job or approve one.
    d.verbs = vec![
        write(PUT, INPUT, SAVED, Undo::Unstated),
        VerbDecl::read(READ, QUERY, LIST),
        write(JOB_REQUEST, job::ASK, job::MOVED, Undo::Unstated),
        write(JOB_APPROVE, job::APPROVE, job::MOVED, Undo::Unstated),
        // A job that came back is not opened again.
        write(JOB_RETURN, job::RETURN, job::MOVED, Undo::OneWay),
        VerbDecl::read(JOB_READ, job::QUERY, job::JOBS),
    ];
    // An operator says yes in person: no other pack's body can say it for them.
    d.direct_only = vec![JOB_APPROVE];
    // Each is the Owner's to set, and none has a figure of the pack's behind it.
    d.keys = [
        BUDGET,
        GPU_MS_PER_DAY,
        ACTIVE_JOBS,
        RUN_MS_PER_JOB,
        FACTS_PER_DAY,
    ]
    .map(cap)
    .into();
    d.keys.push(
        KeyDecl::new(
            GPU_MACHINES,
            Value::Absent,
            Value::List(Vec::new()),
            CompareRule::SubsetIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::List)
        .risky(),
    );
    d.words.purposes = [DIGEST, ENTRY_DIGEST, JOB_SNAPSHOT]
        .map(|purpose| Name::parse(purpose.as_str()).expect("a library purpose is a name"))
        .into();
    d.words.error_words = vec![
        INVALID_PLAN,
        OWNER_REQUIRED,
        STALE_REVISION,
        UNREADABLE,
        JOB_INVALID,
        JOB_OVER_LIMIT,
        JOB_CONFLICT,
        JOB_HELD,
        JOB_UNKNOWN,
    ];
    crate::copy::declare(&mut d);
    d
}

/// A cap of the Owner's: the smaller is stricter, zero is a real cap and no value is none.
pub(crate) fn cap(name: Name) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Absent,
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .absent(AbsentEnd::Loosest, ValueType::Int)
    .risky()
}
