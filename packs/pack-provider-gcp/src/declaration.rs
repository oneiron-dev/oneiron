//! The declaration of the pack: everything the core carries it by. Data only.

use crate::forms::names as own;
use crate::{PACK, VERSION, effects, keys, kinds, ports, purposes, verbs, wire, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, Undo, VerbDecl, Words,
};
use forms_compute::names::{RENT, form, op};
use std::collections::BTreeMap;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    let table = |name: Name| KindDecl::new(name.clone(), name, Shape::Table);
    d.kinds = vec![
        table(kinds::ACCOUNT).both_stand(),
        table(kinds::REQUEST),
        table(kinds::READOUT),
    ];
    d.effects = effects::ALL
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![api_port()];
    d.ports_filled = vec![RENT];
    // What nobody can tell the end of is not sent a second time.
    d.never_sent_again = vec![(ports::API, ports::CREATE)];
    d.grant_asked = GrantAsked {
        powers: [
            verbs::QUOTE,
            verbs::UP,
            verbs::DOWN,
            verbs::LOOK_UP,
            verbs::METER,
            verbs::OUTCOME,
            verbs::COLLECT,
        ]
        .into_iter()
        .collect(),
    };
    d.jobs = vec![
        JobDecl::new(verbs::COLLECT, When::Setting(keys::COLLECT_EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(verbs::COLLECT),
    ];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = wire::requests();
    d
}

/// The port to Google Cloud. A request that changes something there is asked about again by its key when nobody can tell
/// what became of it.
fn api_port() -> PortDecl {
    let request =
        |name: Name, reach| PortOperation::new(name, reach, own::REQUEST_FRAME, own::FAR_ANSWER);
    let effect = |name: Name| PortOperation {
        look_up: true,
        ..request(name, Reach::EffectOutside)
    };
    // A message that was pulled comes again until it is acknowledged, and one is acknowledged twice as well as once.
    let again = |name: Name| PortOperation {
        safe_to_repeat: true,
        ..request(name, Reach::EffectOutside)
    };
    PortDecl::new(ports::API, own::REQUEST_FRAME, own::FAR_ANSWER)
        .with(request(ports::GET, Reach::ReadOutside))
        .with(effect(ports::CREATE))
        .with(effect(ports::END))
        .with(again(ports::PULL))
        .with(again(ports::ACKNOWLEDGE))
}

/// The verb, allowed to call these operations of the port to Google Cloud.
fn asking(verb: VerbDecl, operations: &[Name]) -> VerbDecl {
    let call = |verb: VerbDecl, operation: &Name| verb.calling(ports::API, operation.clone());
    operations.iter().fold(verb, call)
}

fn declared_verbs() -> Vec<VerbDecl> {
    let read = |name: Name, input: Name, output: Name, operation: Name| {
        asking(VerbDecl::read(name, input, output), &[ports::GET]).filling(RENT, operation)
    };
    // Each of these sends, so the core tells it what became of the request.
    let write =
        |name: Name, input: Name, output: Name, class: Name, operation: Name, asks: &[Name]| {
            let verb = VerbDecl::write(
                name,
                input,
                output,
                class,
                Undo::OneWay,
                &[effects::BOX, effects::ROWS],
            );
            let mut verb = asking(verb, asks).filling(RENT, operation);
            verb.on_outcome = Some(verbs::OUTCOME);
            verb
        };
    // It costs money from its create on. NOT PASSED G103/MW-1: a filler's frame carries no amount, so the loss and the
    // amount stand on the scheduler's verb that calls it, whose hold this request leaves under.
    let mut up = write(
        verbs::UP,
        form::UP,
        form::RENT_STATE,
        OUTBOUND_SEND,
        op::UP,
        &[ports::GET, ports::CREATE],
    );
    // The pairing link goes with it, and nothing takes it back.
    up.losses = vec![Loss::SecretLeaving];
    // What stood on the box or the volume and nowhere else is gone.
    let mut down = write(
        verbs::DOWN,
        form::DOWN,
        form::RENT_STATE,
        DELETE_ITEMS,
        op::DOWN,
        &[ports::GET, ports::END],
    );
    down.losses = vec![Loss::DataWithNoCopy];
    let own = |name: Name, input: Name, output: Name, effect: Name| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect],
        )
    };
    let outcome = VerbDecl {
        callers: Callers::CoreOnly,
        ..own(
            verbs::OUTCOME,
            own::OUTCOME_TOLD,
            own::NOTHING,
            effects::ROWS,
        )
    }
    .calling(RENT, op::UP_TOLD)
    // What a pull brought is kept and acknowledged in one act: the acknowledgement leaves only after the figure stands.
    .calling(ports::API, ports::ACKNOWLEDGE);
    let mut collect = asking(
        own(verbs::COLLECT, own::NOTHING, own::NOTHING, effects::ROWS),
        &[ports::PULL],
    );
    collect.on_outcome = Some(verbs::OUTCOME);
    vec![
        read(verbs::QUOTE, form::QUOTE_ASK, form::QUOTE_REPLY, op::QUOTE),
        up,
        down,
        read(
            verbs::LOOK_UP,
            form::LOOK_UP,
            form::LOOKUP_REPLY,
            op::LOOK_UP,
        ),
        read(verbs::METER, form::METER_ASK, form::METER_PAGE, op::METER),
        outcome,
        collect,
        // A connect again replaces the login's handle; no verb takes the first connect back.
        own(
            verbs::ACCOUNT_CONNECT,
            own::CONNECT_ARGS,
            own::ACCOUNT_SEEN,
            effects::ACCOUNT_ROWS,
        ),
        VerbDecl::read(verbs::ACCOUNT_LIST, own::NOTHING, own::ACCOUNTS),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let unset = Value::Text(String::new());
    let every = Trigger::Every {
        period_ms: 300_000,
        first: None,
    }
    .to_value();
    let none = Value::Map(BTreeMap::new());
    vec![
        KeyDecl::new(
            keys::CLASSES,
            none.clone(),
            none,
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::BOOT_IMAGE,
            unset.clone(),
            unset,
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(
            keys::COLLECT_EVERY,
            every.clone(),
            every,
            CompareRule::NotComparable,
        )
        .on_change(ChangeHook {
            jobs_armed_again: vec![verbs::COLLECT],
            waits_cleared: Vec::new(),
        }),
    ]
}
