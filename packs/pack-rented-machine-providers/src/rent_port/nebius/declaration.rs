use super::forms::{FAR, FRAME, NOTHING, OUTCOME, REPORT};
use super::{
    API, BOOK, D, DELETE, GET, L, MAX_NEW, MAX_OPEN, PACK, POLICY, POST, Q, REFUSED, STATEMENT,
    TOLD, U, wire,
};
use crate::rent_port as rent;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::setting::{Carrier, CompareRule, KeyDecl, Loss, Value, WorkBound};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation, Reach, Undo,
    VerbDecl,
};

const UPDATE: Name = Name::new("rented.nebius.update_book");
const RENT: Name = Name::new("rented.nebius.rent");

pub(super) fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, crate::VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(BOOK, BOOK, Shape::Table)];
    d.effects = [UPDATE, RENT]
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    d.keys = settings();
    d.ports_filled = vec![rent::PORT];
    d.grant_asked.powers = [Q, U, L, D, TOLD].into_iter().collect();
    let effect = |name| PortOperation {
        look_up: true,
        ..PortOperation::new(name, Reach::EffectOutside, FRAME, FAR)
    };
    d.ports_offered = vec![
        PortDecl::new(API, FRAME, FAR)
            .with(PortOperation::new(GET, Reach::ReadOutside, FRAME, FAR))
            .with(effect(POST))
            .with(effect(DELETE)),
    ];
    d.never_sent_again = vec![(API, POST)];
    d.requests = wire::requests();
    d.verbs = verbs();
    d.words.error_words = vec![REFUSED];
    d.words.purposes = vec![Name::new("rented.nebius.tariff")];
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("PACK.md"))];
    d
}

fn settings() -> Vec<KeyDecl> {
    let cap = |name| {
        KeyDecl::new(
            name,
            Value::Int(2),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .refuses_work(WorkBound::Count, Some(Carrier::Loss(Loss::MoneyLeaving)))
        .risky()
    };
    let empty = Value::Map(Default::default());
    vec![
        cap(MAX_OPEN),
        cap(MAX_NEW),
        KeyDecl::new(POLICY, empty.clone(), empty, CompareRule::NotComparable).risky(),
    ]
}

fn verbs() -> Vec<VerbDecl> {
    let quote = VerbDecl::read(Q, rent::FORM_QUOTE_ASK, rent::FORM_TERMS)
        .calling(API, GET)
        .filling(rent::PORT, rent::QUOTE);
    let lookup = VerbDecl::read(L, rent::FORM_LOOK_UP, rent::FORM_STATE)
        .calling(API, GET)
        .filling(rent::PORT, rent::LOOK_UP);
    let statement = VerbDecl::read(STATEMENT, rent::FORM_LOOK_UP, REPORT).calling(API, GET);
    // The offerer's paid frame owns the Line take. A filler receives only the port request.
    let change = |name, form, class, operation| {
        let mut v = VerbDecl::write(
            name,
            form,
            rent::FORM_STATE,
            class,
            Undo::OneWay,
            &[RENT, UPDATE],
        )
        .calling(API, GET)
        .calling(API, POST)
        .filling(rent::PORT, operation);
        v.on_outcome = Some(TOLD);
        v
    };
    let up = change(U, rent::FORM_UP, OUTBOUND_SEND, rent::UP);
    let down = change(D, rent::FORM_DOWN, DELETE_ITEMS, rent::DOWN).calling(API, DELETE);
    let mut outcome = VerbDecl::write(
        TOLD,
        OUTCOME,
        NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[UPDATE],
    )
    .calling(rent::PORT, rent::UP_TOLD);
    outcome.callers = Callers::CoreOnly;
    vec![quote, up, down, lookup, outcome, statement]
}
