//! The declaration of the agent-voices pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, intake, keys, kinds, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{owner_open_key, roles};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Restore, Sync, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, MoneyOut, PayerLine, PortDecl, PortOperation,
    Quote, Reach, RolePreset, Undo, VerbDecl, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The unit the price of a voice is quoted in: the payer line's own unit (a provider's price, from the input).
pub const UNIT_PRICE: Name = Name::new("agentvoice.unit.price_minor");

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Both tables are read by whoever may read the row's place and every source it names (need G95). A captured
    // clip names its person's row as its source, so a reader who may not read that person gets neither the clip nor
    // its row, and an erase of the person takes the row (need G85: an erase takes a row that names it as a source).
    // A target made from a captured pack names that pack's person the same way (a source is a row of Memory).
    // CHOICE[AVOICE-designed-reader]: a designed or generated pack has no person to name as its source (Memory refuses
    // such a row of this rule, `memory.no_source_named`), so it sits in a table of its own read by anyone in its place.
    d.kinds = vec![
        KindDecl::new(kinds::REF, kinds::REF, Shape::Table).read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::DESIGNED_REF, kinds::DESIGNED_REF, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(kinds::TARGET, kinds::TARGET, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources),
        KindDecl::new(kinds::DESIGNED_TARGET, kinds::DESIGNED_TARGET, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
        // A last drop holds no voice label and no person (the filler, the drop's act, the end told of it): a plain
        // table, so the filler's own act that tells its end is shown it.
        KindDecl::new(kinds::TARGET_DROP, kinds::TARGET_DROP, Shape::Table),
        // A told make holds ids, a state, a moment and a word: plain, so the told entry is shown it (need AV-5).
        KindDecl::new(kinds::TOLD_MAKE, kinds::TOLD_MAKE, Shape::Table),
    ];
    d.effects = vec![
        EffectDecl {
            name: effects::REF_ROWS,
            guarded: false,
        },
        EffectDecl {
            name: effects::VOICE_AT_PROVIDER,
            guarded: false,
        },
        EffectDecl {
            name: effects::TARGET_ROWS,
            guarded: false,
        },
    ];
    d.ports_offered = vec![
        PortDecl::new(port::CLONER, port::FORM_MAKE_REQUEST, port::FORM_MADE)
            .with(PortOperation::new(
                port::MAKE,
                Reach::Inside,
                port::FORM_MAKE_REQUEST,
                port::FORM_MADE,
            ))
            .with(PortOperation::new(
                port::LOOK,
                Reach::Inside,
                port::FORM_LOOK_REQUEST,
                port::FORM_SEEN,
            ))
            .with(PortOperation::new(
                port::DELETE,
                Reach::Inside,
                port::FORM_DELETE_REQUEST,
                port::FORM_DELETED,
            ))
            .with(PortOperation::new(
                port::TOLD,
                Reach::Inside,
                port::FORM_TOLD_REQUEST,
                port::FORM_NOTHING,
            )),
    ];
    // The told end is this pack's own operation: a filler calls it, this pack's entry fills it under this pack's own
    // Grant (the power of the entry that fills, as a filling pack asks it).
    d.ports_filled = vec![port::CLONER];
    d.grant_asked.powers = [verbs::TARGET_TOLD].into_iter().collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.words = Words {
        purposes: vec![
            crate::bank::PURPOSE_VOICE_NAME,
            crate::bank::PURPOSE_CLIPS_NAME,
        ],
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let refs = [effects::REF_ROWS];
    let at_provider = [effects::VOICE_AT_PROVIDER];
    // A send that spends: a make after a drop is a new voice for a new charge, not an undo (the guide wins over the
    // brief's section 2, which named the two sends as each other's undo).
    let mut make = VerbDecl::write(
        verbs::TARGET_MAKE,
        form::TARGET_MAKE,
        form::TARGET_STATE,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &at_provider,
    )
    .calling(port::CLONER, port::MAKE);
    make.losses = vec![Loss::MoneyLeaving];
    make.money = Some(MoneyOut {
        quote: Quote::Input { unit: UNIT_PRICE },
        payer: PayerLine::OfPlace,
    });
    // The look declares no money: it asks the provider what became of a make and writes what it tells of the pointer.
    // Its undo is unstated: it changes nothing at the provider, but a pointer it drops on "not there" is not put back
    // (the class waits for the lead's word, LEAD AV2-4).
    let look = VerbDecl::write(
        verbs::TARGET_LOOK,
        form::TARGET_LOOK,
        form::TARGET_LOOKED,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::TARGET_ROWS],
    )
    .calling(port::CLONER, port::LOOK);
    let mut remove = VerbDecl::write(
        verbs::REF_REMOVE,
        form::REF_REMOVE,
        form::REF_REMOVED,
        classes::DELETE_ITEMS,
        Undo::OneWay,
        &refs,
    );
    remove.losses = vec![Loss::DataWithNoCopy];
    // A drop can clear a pointer no provider can tell of: it asks as a delete of data with no copy asks.
    let mut drop = VerbDecl::write(
        verbs::TARGET_DROP,
        form::TARGET_DROP,
        form::TARGET_DROPPED,
        classes::DELETE_ITEMS,
        Undo::OneWay,
        &at_provider,
    )
    .calling(port::CLONER, port::LOOK)
    .calling(port::CLONER, port::DELETE);
    drop.losses = vec![Loss::DataWithNoCopy];
    // The told end writes only the end on the row as read and asks nobody: a filler's outcome entry calls it.
    let told = VerbDecl::write(
        verbs::TARGET_TOLD,
        port::FORM_TOLD_REQUEST,
        port::FORM_NOTHING,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::TARGET_ROWS],
    )
    .filling(port::CLONER, port::TOLD);
    vec![
        VerbDecl::write(
            verbs::REF_ADD,
            form::REF_ADD,
            form::REF_ADDED,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::REF_REMOVE,
            },
            &refs,
        ),
        remove,
        make,
        look,
        drop,
        VerbDecl::read(verbs::VOICE_FOR, form::VOICE_FOR, form::VOICE_GIVEN),
        told,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // Today's six intake rows of the old policy manifest; they measure and report, and refuse nothing.
    let intake = KeyDecl::new(
        keys::REF_INTAKE,
        intake::default_rows(),
        intake::default_rows(),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Person]);
    // Empty: no fallback, and a call to speak with no voice it may use is refused `agentvoice.no_voice`.
    let fallback = KeyDecl::new(
        keys::FALLBACK_VOICE,
        Value::Text(String::new()),
        Value::Text(String::new()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault]);
    // The Owner's one confirmation for our cloud's voice service; a lost or unreadable row reads "not confirmed".
    let rights = KeyDecl::new(
        keys::RIGHTS_CONFIRMED,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .sync(Sync::Vault)
    .restore(Restore::Live)
    .risky();
    let opening = |verb: Name| {
        let key = owner_open_key(verb.as_str()).expect("a voice verb has an opening key");
        KeyDecl::new(
            key,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky()
    };
    vec![
        intake,
        fallback,
        rights,
        opening(verbs::REF_REMOVE),
        opening(verbs::TARGET_DROP),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let member = vec![verbs::VOICE_FOR, verbs::REF_ADD, verbs::REF_REMOVE];
    let steward = member
        .iter()
        .cloned()
        .chain([verbs::TARGET_MAKE, verbs::TARGET_LOOK, verbs::TARGET_DROP])
        .collect();
    vec![
        RolePreset {
            role: roles::MEMBER,
            powers: member,
        },
        RolePreset {
            role: roles::STEWARD,
            powers: steward,
        },
    ]
}
