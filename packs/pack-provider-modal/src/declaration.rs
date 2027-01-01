//! The declaration of the pack: everything the core carries it by. Data only.

use crate::forms::names as own;
use crate::{PACK, VERSION, effects, kinds, ports, purposes, verbs as v, wire, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, Undo, VerbDecl, Words,
};
use forms_compute::names::{RENT, form as f, op};

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The control app the Owner deploys to each workspace. The pack asks nothing of an app with another digest.
pub const CONTROL_APP: &[u8] = include_bytes!("../ctl/oneiron_ctl.py");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    let table = |name: Name| KindDecl::new(name.clone(), name, Shape::Table);
    d.kinds = vec![table(kinds::ACCOUNT).both_stand(), table(kinds::REQUEST)];
    let effect = |name| EffectDecl {
        name,
        guarded: false,
    };
    d.effects = effects::ALL.into_iter().map(effect).collect();
    d.verbs = declared_verbs();
    d.ports_offered = vec![api_port()];
    d.ports_filled = vec![RENT];
    // What nobody can tell the end of is not sent a second time.
    d.never_sent_again = vec![(ports::API, ports::CREATE), (ports::API, ports::EXEC)];
    let filled = d.verbs.iter().filter(|verb| verb.fills.is_some());
    let filled = filled.map(|verb| verb.name.clone());
    d.grant_asked = GrantAsked {
        powers: filled.chain([v::OUTCOME]).collect(),
    };
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: Vec::new(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("ctl/oneiron_ctl.py", CONTROL_APP),
    ];
    d.requests = wire::requests();
    d
}

/// The port to Modal. A request that changes something there is asked about again by its key when nobody can tell
/// what became of it.
fn api_port() -> PortDecl {
    let request =
        |name: Name, reach| PortOperation::new(name, reach, own::REQUEST_FRAME, own::FAR_ANSWER);
    let effect = |name: Name| PortOperation {
        look_up: true,
        ..request(name, Reach::EffectOutside)
    };
    PortDecl::new(ports::API, own::REQUEST_FRAME, own::FAR_ANSWER)
        .with(request(ports::GET, Reach::ReadOutside))
        .with(effect(ports::CREATE))
        .with(effect(ports::END))
        .with(effect(ports::EXEC))
}

fn declared_verbs() -> Vec<VerbDecl> {
    let read = |name: Name, input: Name, output: Name, operation: Name| {
        let verb = VerbDecl::read(name, input, output);
        verb.calling(ports::API, ports::GET)
            .filling(RENT, operation)
    };
    // Each of these sends, so the core tells it what became of the request.
    let write = |name: Name, forms: [Name; 2], class: Name, operation: Name, sends: Name| {
        let ([input, output], does) = (forms, [effects::BOX, effects::ROWS]);
        let mut verb = VerbDecl::write(name, input, output, class, Undo::OneWay, &does);
        verb.on_outcome = Some(v::OUTCOME);
        verb.calling(ports::API, ports::GET)
            .calling(ports::API, sends)
            .filling(RENT, operation)
    };
    let own = |name: Name, input: Name, output: Name, effect: Name| {
        let undo = Undo::Unstated;
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effect])
    };
    // It costs money from its create on. NOT PASSED G103/MW-1: a filler's frame carries no amount, so the loss and the
    // amount stand on the scheduler's verb that calls it, whose hold this request leaves under.
    let up = [f::UP, f::RENT_STATE];
    let up = write(v::UP, up, OUTBOUND_SEND, op::UP, ports::CREATE);
    // What stood on the box or the volume and nowhere else is gone.
    let down = [f::DOWN, f::RENT_STATE];
    let mut down = write(v::DOWN, down, DELETE_ITEMS, op::DOWN, ports::END);
    down.losses = vec![Loss::DataWithNoCopy];
    let exec = [f::EXEC_ASK, f::EXEC_SEEN];
    let exec = write(v::EXEC, exec, OUTBOUND_SEND, op::EXEC, ports::EXEC);
    let (told, rows) = (own::OUTCOME_TOLD, effects::ROWS);
    let mut outcome = own(v::OUTCOME, told, own::NOTHING, rows)
        .calling(RENT, op::UP_TOLD)
        .calling(RENT, op::EXEC_TOLD);
    outcome.callers = Callers::CoreOnly;
    let (seen, rows) = (own::ACCOUNT_SEEN, effects::ACCOUNT_ROWS);
    vec![
        read(v::QUOTE, f::QUOTE_ASK, f::QUOTE_REPLY, op::QUOTE),
        up,
        down,
        read(v::LOOK_UP, f::LOOK_UP, f::LOOKUP_REPLY, op::LOOK_UP),
        read(v::METER, f::METER_ASK, f::METER_PAGE, op::METER),
        exec,
        read(v::EXEC_READ, f::EXEC_READ, f::EXEC_SEEN, op::EXEC_READ),
        outcome,
        // A bind again replaces the login's handle, and an unbind takes the first bind back.
        own(v::ACCOUNT_BIND, own::BIND_ARGS, seen, rows.clone()),
        own(v::ACCOUNT_UNBIND, own::UNBIND_ARGS, own::NOTHING, rows),
        VerbDecl::read(v::ACCOUNT_LIST, own::NOTHING, own::ACCOUNTS),
    ]
}
