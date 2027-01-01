//! The declaration of the pack: everything the core carries it by. Data only.

use crate::forms::names as own;
use crate::{PACK, VERSION, effects, keys, kinds, ports, purposes, verbs, wire, words};
use core_pack_api::base::fingerprint::Purpose;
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
    let [account, request, readout] = [kinds::ACCOUNT, kinds::REQUEST, kinds::READOUT].map(table);
    d.kinds = vec![account.both_stand(), request, readout];
    #[rustfmt::skip]
    let effect = |name| EffectDecl { name, guarded: false };
    d.effects = effects::ALL.into_iter().map(effect).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![api_port()];
    d.ports_filled = vec![RENT];
    // What nobody can tell the end of is not sent a second time.
    d.never_sent_again = vec![(ports::API, ports::CREATE)];
    // Everything but the two verbs of a person, who connects an account and lists them.
    let by_hand = [verbs::ACCOUNT_CONNECT, verbs::ACCOUNT_LIST];
    let powers = d.verbs.iter().map(|verb| verb.name.clone());
    let powers = powers.filter(|name| !by_hand.contains(name)).collect();
    d.grant_asked = GrantAsked { powers };
    d.jobs = vec![
        JobDecl::new(verbs::COLLECT, When::Setting(keys::COLLECT_EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(verbs::COLLECT),
    ];
    let purpose = |p: &Purpose| Name::parse(p.as_str()).expect("a purpose of the pack is a name");
    d.words = Words {
        purposes: purposes::ALL.iter().map(purpose).collect(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = wire::requests();
    d
}

/// The port to Google Cloud. A change whose outcome nobody can tell is asked about again by its key.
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

/// The entry, filling its operation of the port; one that sends is told by the core what became of the request.
fn filling(verb: VerbDecl, operation: Name, asks: &[Name]) -> VerbDecl {
    let sends = asks.iter().any(|asked| asked != &ports::GET);
    let mut verb = asking(verb, asks).filling(RENT, operation);
    verb.on_outcome = sends.then_some(verbs::OUTCOME);
    verb
}

fn declared_verbs() -> Vec<VerbDecl> {
    let read = |name: Name, input: Name, output: Name, operation: Name| {
        let verb = VerbDecl::read(name, input, output);
        filling(verb, operation, &[ports::GET])
    };
    let write = |name: Name, input: Name, class: Name| {
        let changes = [effects::BOX, effects::ROWS];
        VerbDecl::write(name, input, form::RENT_STATE, class, Undo::OneWay, &changes)
    };
    // It costs money from its create on. NOT PASSED G103/MW-1: a filler's frame carries no amount, so the loss and the
    // amount stand on the scheduler's verb that calls it, whose hold this request leaves under.
    let up = filling(
        write(verbs::UP, form::UP, OUTBOUND_SEND),
        op::UP,
        &[ports::GET, ports::CREATE],
    );
    // What stood on the box or the volume and nowhere else is gone.
    let down = write(verbs::DOWN, form::DOWN, DELETE_ITEMS);
    let mut down = filling(down, op::DOWN, &[ports::GET, ports::END]);
    down.losses = vec![Loss::DataWithNoCopy];
    let own = |name: Name, input: Name, output: Name, effect: Name| {
        let undo = Undo::Unstated;
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effect])
    };
    let (told, nothing, rows) = (own::OUTCOME_TOLD, own::NOTHING, effects::ROWS);
    let mut outcome = own(verbs::OUTCOME, told, nothing.clone(), rows.clone());
    outcome.callers = Callers::CoreOnly;
    // What a pull brought is kept and acknowledged in one act: the acknowledgement leaves only after the figure stands.
    let outcome = asking(outcome, &[ports::ACKNOWLEDGE]).calling(RENT, op::UP_TOLD);
    let collect = own(verbs::COLLECT, nothing.clone(), nothing, rows);
    let mut collect = asking(collect, &[ports::PULL]);
    collect.on_outcome = Some(verbs::OUTCOME);
    let (connect, seen) = (own::CONNECT_ARGS, own::ACCOUNT_SEEN);
    let connects = own(verbs::ACCOUNT_CONNECT, connect, seen, effects::ACCOUNT_ROWS);
    let (looked, found) = (form::LOOK_UP, form::LOOKUP_REPLY);
    vec![
        read(verbs::QUOTE, form::QUOTE_ASK, form::QUOTE_REPLY, op::QUOTE),
        up,
        down,
        read(verbs::LOOK_UP, looked, found, op::LOOK_UP),
        read(verbs::METER, form::METER_ASK, form::METER_PAGE, op::METER),
        outcome,
        collect,
        // A connect again replaces the login's handle; no verb takes the first connect back.
        asking(connects, &[ports::GET]),
        VerbDecl::read(verbs::ACCOUNT_LIST, own::NOTHING, own::ACCOUNTS),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let key = |name: Name, value: Value| {
        KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable)
    };
    let every = Trigger::Every {
        period_ms: 300_000,
        first: None,
    };
    let armed = ChangeHook {
        jobs_armed_again: vec![verbs::COLLECT],
        waits_cleared: Vec::new(),
    };
    vec![
        // RISKY: it sets what a machine is said to cost, and which the trial is said to pay for.
        key(keys::CLASSES, Value::Map(BTreeMap::new())).risky(),
        key(keys::BOOT_IMAGE, Value::Text(String::new())).risky(),
        key(keys::COLLECT_EVERY, every.to_value()).on_change(armed),
    ]
}
