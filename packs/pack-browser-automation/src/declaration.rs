//! The declaration of the pack `browser`: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, ports, purposes, verbs, views, web, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{
    BILLING, OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK,
};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut,
    PayerLine, PortDecl, PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl, Version, Words,
    WorkDecl, act_power_name,
};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The unit of a pay press's quote: the amount in the frame is in the unit of the payer's line.
pub const UNIT_OF_PAYER: Name = Name::new("line.unit_of_payer");

/// Today's values of the numbers the old code held as constants.
pub mod defaults {
    /// `browser.signed_in.unlisted_effect`: `ask` or `act`.
    pub const ASK: &str = "ask";
    pub const ACT: &str = "act";
    /// `browser.engine.first`: `light` or `full` (the old `BrowserEngine::agent_default` and its other value).
    pub const ENGINE_LIGHT: &str = "light";
    pub const ENGINE_FULL: &str = "full";
    /// The old seats' timer (`crates/oneiron-server/src/server/desktop_seats.rs` in the old repository). Nobody has
    /// set either by default, and then no seat ends by a clock: these bind while the key's row cannot be read.
    pub const SEAT_IDLE_END_S: i64 = 1_800;
    pub const SEAT_AWAITS_PERSON_END_S: i64 = 86_400;
    /// The old `NO_PROGRESS_STEPS`.
    pub const NO_PROGRESS_STEPS: i64 = 3;
    /// The old drivers' waits: the page driver's and the desktop driver's.
    pub const PAGE_WAITS: [(&str, i64); 4] = [
        ("poll_ms", 50),
        ("call_s", 10),
        ("load_s", 10),
        ("change_window_ms", 1_000),
    ];
    pub const DESKTOP_WAITS: [(&str, i64); 4] = [
        ("poll_ms", 100),
        ("call_s", 15),
        ("launch_s", 30),
        ("click_check_px", 16),
    ];
    /// The old guest's sizes (`crates/oneiron-server/src/config/browser.rs` in the old repository, its defaults). The
    /// map names none by default, and a size it does not name is not bounded: these bind while its row cannot be read.
    pub const GUEST_SIZES: [(&str, i64); 4] = [
        ("memory_mib", 2_048),
        ("cpu_millis", 2_000),
        ("pids", 512),
        ("tmpfs_mib", 512),
    ];
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[two-crates]: this crate is the compiled client; the driver is a process the client reaches through
    // the port `browser.driver`.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [
        effects::SEAT_ROWS,
        effects::STEP_ROWS,
        effects::SITE_ACTION_ROWS,
        effects::PAGE_ACT,
        effects::PAGE_PRESS,
        effects::PAGE_FILL,
        effects::ASK_SHOWN,
    ]
    .into_iter()
    .map(|name| EffectDecl {
        name,
        guarded: false,
    })
    .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = declared_act_powers();
    d.ports_offered = vec![driver_port()];
    // NEVER SENT AGAIN (the pack's need BROWSER-N6, in the core since its landing 70): the driver carries out an act
    // id at most once for a seat (`forms::driver::DriverAct::act`), so a click, a typed line or a press whose end
    // nobody can tell is sent by nobody a second time; the act ends not confirmed and the step waits flagged for the
    // Owner. Listed here, by the port's offerer, so that a pack that calls these verbs declares nothing.
    d.never_sent_again = vec![
        (ports::DRIVER, ports::DRIVER_ACT),
        (ports::DRIVER, ports::DRIVER_PRESS),
    ];
    d.ports_filled = vec![web::RENDER];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its three entries only the core calls, the read of the rows they settle
    // and show, and the verb a takeover's ask is shown through.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::STEP_SETTLE,
            verbs::WEB_RENDER,
            verbs::TAKEOVER_ASK,
            core_pack_api::decls::grant::powers::READ,
            views::ACTIVITY_ADD,
        ]
        .into_iter()
        .collect(),
    };
    // A takeover's ask is shown by a piece of work of the pack's own: inside a member's act the nested call of
    // `views.activity.add` is refused (the power is in no role preset).
    // By the vault's start a pack's own call of another pack's verb is asked about: the try that meets the held
    // call ends `gate.work_entry_guarded` and is taken again, and the next try finds the same call, done after
    // the Owner's yes (or at once, where his own row lets reversible work go).
    d.work = vec![
        WorkDecl::new(verbs::TAKEOVER_ASK)
            .may_be_taken_again(&[Name::new("gate.work_entry_guarded")]),
    ];
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = requests();
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A step is evidence: a record of Memory's, found by no search of words. A seat's first step is its run: the
    // seat's row hangs on it (`<id>/seat`) and every later step names it as its source, so an erase of the run
    // takes the seat, the steps, their states and their pictures with the body switched off.
    let mut step = KindDecl::new(kinds::STEP, TABLE_RECORD, Shape::Record);
    step.erased_with = vec![
        kinds::SEAT,
        kinds::STEP_STATE,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let mut site_action = KindDecl::new(kinds::SITE_ACTION, TABLE_RECORD, Shape::Record);
    site_action.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // The seat's row and a step's state hold ids, states and moments, and no word of a page. Neither is given whole
    // to the place: each is written from its run's record (the seat) or its step's record (the state) and read by
    // the readers of those sources; a verb then answers only a caller of the run.
    let seat = KindDecl::new(kinds::SEAT, kinds::TABLE_SEAT, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources);
    let step_state = KindDecl::new(kinds::STEP_STATE, kinds::TABLE_STEP_STATE, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources);
    vec![seat, step_state, step, site_action]
}

/// The port the driver answers. A read is sent inside the act; an act and a press leave after the act's commit,
/// once, and their outcome is looked up and never sent again blindly.
fn driver_port() -> PortDecl {
    let read = |name: Name| {
        PortOperation::new(
            name,
            Reach::ReadOutside,
            form::DRIVER_REQUEST,
            form::DRIVER_ANSWER,
        )
    };
    let effect = |name: Name| PortOperation {
        look_up: true,
        ..PortOperation::new(
            name,
            Reach::EffectOutside,
            form::DRIVER_REQUEST,
            form::DRIVER_ANSWER,
        )
    };
    PortDecl::new(ports::DRIVER, form::DRIVER_REQUEST, form::DRIVER_ANSWER)
        .with(read(ports::DRIVER_OBSERVE))
        .with(read(ports::DRIVER_RENDER))
        .with(read(ports::DRIVER_RECORDED))
        .with(read(ports::DRIVER_SCREENSHOT))
        .with(read(ports::DRIVER_IMAGE))
        .with(effect(ports::DRIVER_ACT))
        .with(effect(ports::DRIVER_PRESS))
}

/// One row per request the client shapes for the driver.
fn requests() -> RequestTable {
    use crate::forms::driver::{
        HOST, PATH_ACT, PATH_IMAGE, PATH_OBSERVE, PATH_PRESS, PATH_RECEIPT, PATH_RECORDED,
        PATH_RENDER, PATH_SCREENSHOT,
    };
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape {
        host: HOST.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    RequestTable {
        shapes: vec![
            shape("GET", PATH_OBSERVE, RequestClass::Read),
            shape("GET", PATH_RENDER, RequestClass::Read),
            shape("GET", PATH_RECORDED, RequestClass::Read),
            shape("GET", PATH_RECEIPT, RequestClass::Read),
            shape("GET", PATH_IMAGE, RequestClass::Read),
            shape("GET", PATH_SCREENSHOT, RequestClass::Read),
            shape("POST", PATH_ACT, RequestClass::Write),
            shape("POST", PATH_PRESS, RequestClass::Send),
        ],
    }
}

fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name: Name, input: Name, output: Name, undo: Undo, fx: &[Name]| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, fx)
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    // A press: the client reads the row first (a read of the driver), then the press leaves once and its outcome
    // reaches `browser.step.settle`.
    let press = |name: Name, class: Name, undo: Undo, losses: &[Loss]| {
        let mut verb = VerbDecl::write(
            name,
            form::PRESS_STEP,
            form::STEP_STARTED,
            class,
            undo,
            &[effects::PAGE_PRESS, effects::STEP_ROWS],
        )
        .calling(ports::DRIVER, ports::DRIVER_OBSERVE)
        .calling(ports::DRIVER, ports::DRIVER_PRESS);
        verb.losses = losses.to_vec();
        verb.on_outcome = Some(verbs::STEP_SETTLE);
        verb
    };
    let mut act = work(
        verbs::ACT,
        form::ACT_ARGS,
        form::STEP_STARTED,
        Undo::Unstated,
        &[effects::PAGE_ACT, effects::STEP_ROWS],
    )
    .calling(ports::DRIVER, ports::DRIVER_OBSERVE)
    .calling(ports::DRIVER, ports::DRIVER_ACT);
    act.losses = vec![Loss::SecretLeaving];
    act.on_outcome = Some(verbs::STEP_SETTLE);
    // Pay: money leaves. The amount and the payer are in the frame of the call. In no preset (ruling (a)).
    let mut pay = press(
        verbs::PRESS_PAY,
        BILLING,
        Undo::OneWay,
        &[Loss::MoneyLeaving],
    );
    pay.money = Some(MoneyOut {
        quote: Quote::Input {
            unit: UNIT_OF_PAYER,
        },
        payer: PayerLine::Input,
    });
    // The fill of a secret: declared for its callers; its body refuses until the core has the use `fill` (G5).
    let mut fill = VerbDecl::write(
        verbs::FILL_SECRET,
        form::FILL_ARGS,
        form::STEP_STARTED,
        OUTBOUND_SEND,
        Undo::OneWay,
        &[effects::PAGE_FILL, effects::STEP_ROWS],
    )
    .calling(ports::DRIVER, ports::DRIVER_OBSERVE);
    fill.losses = vec![Loss::SecretLeaving];
    let settle = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::STEP_SETTLE,
            form::OUTCOME_TOLD,
            form::NOTHING,
            STANDING_GRANT_WORK,
            Undo::OneWay,
            &[effects::STEP_ROWS],
        )
        .calling(ports::DRIVER, ports::DRIVER_IMAGE)
    };
    // NAMES[web-access]: a filler's entry is a read, so the Gate keeps no page's text in a row of its own.
    let render = VerbDecl::read(
        verbs::WEB_RENDER,
        web::FORM_RENDER_REQUEST,
        web::FORM_RENDER_ANSWER,
    )
    .calling(ports::DRIVER, ports::DRIVER_RENDER)
    .filling(web::RENDER, web::RENDER_RENDER);
    let ask = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::TAKEOVER_ASK,
            form::ASK_TO_SHOW,
            form::NOTHING,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[effects::ASK_SHOWN],
        )
    };
    vec![
        ask,
        // A close undoes an open: the seat ends. An open after a close is another seat, so a close names no way back.
        work(
            verbs::OPEN,
            form::OPEN_ARGS,
            form::SEAT_SEEN,
            by(verbs::CLOSE),
            &[effects::SEAT_ROWS, effects::STEP_ROWS],
        ),
        work(
            verbs::CLOSE,
            form::SEAT_REF,
            form::SEAT_SEEN,
            Undo::Unstated,
            &[effects::SEAT_ROWS],
        ),
        VerbDecl::read(verbs::SEAT_READ, form::SEAT_REF, form::SEAT_SEEN),
        VerbDecl::read(verbs::OBSERVE, form::OBSERVE_ARGS, form::OBSERVED)
            .calling(ports::DRIVER, ports::DRIVER_OBSERVE),
        VerbDecl::read(verbs::PICTURE_READ, form::PICTURE_ARGS, form::PICTURED)
            .calling(ports::DRIVER, ports::DRIVER_SCREENSHOT)
            .calling(ports::DRIVER, ports::DRIVER_IMAGE),
        act,
        // What a press will be about is frozen in a step before anybody is asked: a read of the page and rows of the
        // pack's own. A prepared step that is never pressed stays as it is, as evidence of what was seen.
        work(
            verbs::PRESS_PREPARE,
            form::PRESS_ARGS,
            form::STEP_STARTED,
            Undo::Unstated,
            &[effects::STEP_ROWS],
        )
        .calling(ports::DRIVER, ports::DRIVER_OBSERVE),
        // A send and a publication at a site are one-way: what left is not taken back by any verb of this pack.
        press(
            verbs::PRESS_SEND,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[Loss::SecretLeaving],
        ),
        press(
            verbs::PRESS_PUBLISH,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[Loss::SecretLeaving],
        ),
        // CHOICE[account-class]: a pack cannot declare a check-in class of its own, so a change of an account at a
        // site is judged as a send. The loss named is the nearest of the four: the person locked out of the account.
        press(
            verbs::PRESS_ACCOUNT,
            OUTBOUND_SEND,
            Undo::Unstated,
            &[Loss::OwnerLockedOut],
        ),
        // CHOICE[destructive-class]: the brief names `checkin.class.delete_items`, and its gate says the press asks.
        // By the core's shipped table a member's and a delegate's delete of items goes with no ask (it is a delete
        // inside the vault), so a delete at a site, one-way and with no copy, is judged as a send: it asks.
        press(
            verbs::PRESS_DESTRUCTIVE,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[Loss::DataWithNoCopy],
        ),
        pay,
        fill,
        // The takeover: a take is undone by a release (the guest goes back). An offer states no undo: a release
        // hands the guest back, but the reason's record stays with the run and an item that was shown stays shown.
        work(
            verbs::TAKEOVER_OFFER,
            form::OFFER_ARGS,
            form::SEAT_SEEN,
            Undo::Unstated,
            &[effects::SEAT_ROWS, effects::STEP_ROWS],
        ),
        work(
            verbs::TAKEOVER_TAKE,
            form::SEAT_REF,
            form::SEAT_SEEN,
            by(verbs::TAKEOVER_RELEASE),
            &[effects::SEAT_ROWS],
        ),
        work(
            verbs::TAKEOVER_RELEASE,
            form::RELEASE_ARGS,
            form::SEAT_SEEN,
            Undo::Unstated,
            &[effects::SEAT_ROWS, effects::STEP_ROWS],
        ),
        // The newest row for an origin and a control counts. No undo is stated: listing a control again adds a row,
        // and nothing brings back "not listed" or says what the class was before.
        work(
            verbs::SITE_ACTION_PUT,
            form::SITE_ACTION,
            form::SITE_ACTION_PUT,
            Undo::Unstated,
            &[effects::SITE_ACTION_ROWS],
        ),
        VerbDecl::read(verbs::STEP_LIST, form::SEAT_REF, form::STEPS),
        VerbDecl::read(verbs::RECORDED_READ, form::SEAT_REF, form::RECORDED)
            .calling(ports::DRIVER, ports::DRIVER_RECORDED),
        settle,
        render,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let word = |text: &str| {
        Value::Name(Name::parse(text).expect("a word of the pack's defaults is a name"))
    };
    let map = |entries: &[(&str, i64)]| {
        Value::Map(
            entries
                .iter()
                .map(|(name, n)| (name.to_string(), Value::Int(*n)))
                .collect::<BTreeMap<_, _>>(),
        )
    };
    let int = |name: Name, value: i64| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(value),
            CompareRule::NotComparable,
        )
    };
    let waits = Value::Map(
        [
            ("page".to_string(), map(&PAGE_WAITS)),
            ("desktop".to_string(), map(&DESKTOP_WAITS)),
        ]
        .into_iter()
        .collect(),
    );
    let machine = [PlaceKind::Machine];
    // A bound nobody has set is no bound; one that is set binds.
    let not_set = |name: Name, unreadable: i64| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(unreadable),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let declared = vec![
        // The three risky keys (ruling (a): the design's three guards with no switch).
        KeyDecl::new(
            keys::SIGNED_IN_UNLISTED_EFFECT,
            word(ASK),
            word(ASK),
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(
            keys::MASK_SECRET_FIELDS,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::PERSON_HOLDS_KEEPS_SCREEN,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::STEP_PICTURE,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::ENGINE_FIRST,
            word(ENGINE_LIGHT),
            word(ENGINE_LIGHT),
            CompareRule::NotComparable,
        ),
        int(keys::NO_PROGRESS_STEPS, NO_PROGRESS_STEPS),
        // Read by the driver's process at its start, on the machine that has the guest.
        not_set(keys::SEAT_IDLE_END_S, SEAT_IDLE_END_S).at(&machine),
        not_set(keys::SEAT_AWAITS_PERSON_END_S, SEAT_AWAITS_PERSON_END_S).at(&machine),
        KeyDecl::new(
            keys::DRIVER_WAITS,
            waits.clone(),
            waits,
            CompareRule::NotComparable,
        )
        .at(&machine),
        KeyDecl::new(
            keys::GUEST_SIZES,
            Value::Map(BTreeMap::new()),
            map(&GUEST_SIZES),
            CompareRule::NotComparable,
        )
        .at(&machine),
    ];
    declared
}

fn declared_act_powers() -> Vec<ActPowerDecl> {
    vec![
        // Open (shipped to member + delegate, or member alone for takeover.release)
        ActPowerDecl::open(verbs::CLOSE),
        ActPowerDecl::open(verbs::TAKEOVER_OFFER),
        ActPowerDecl::open(verbs::TAKEOVER_RELEASE),
        ActPowerDecl::open(verbs::PRESS_PREPARE),
        // Shut (no shipped role; guarded loss explains why)
        ActPowerDecl::shut(verbs::SEAT_READ, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::OBSERVE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::PICTURE_READ, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::STEP_LIST, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::RECORDED_READ, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::TAKEOVER_TAKE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::SITE_ACTION_PUT, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::ACT, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::PRESS_SEND, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::PRESS_PUBLISH, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::PRESS_ACCOUNT, Loss::OwnerLockedOut),
        ActPowerDecl::shut(verbs::PRESS_DESTRUCTIVE, Loss::DataWithNoCopy),
        ActPowerDecl::shut(verbs::PRESS_PAY, Loss::MoneyLeaving),
        ActPowerDecl::shut(verbs::FILL_SECRET, Loss::SecretLeaving),
    ]
}

/// A member holds every verb but the pay press; an agent of theirs holds the seat's verbs and the presses, and
/// neither the pay press nor a person's side of a takeover. Nobody holds `browser.press.pay` (ruling (a)).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER};
    use verbs::*;
    let agent = vec![
        OPEN,
        CLOSE,
        SEAT_READ,
        OBSERVE,
        PICTURE_READ,
        ACT,
        PRESS_PREPARE,
        PRESS_SEND,
        PRESS_PUBLISH,
        PRESS_ACCOUNT,
        PRESS_DESTRUCTIVE,
        FILL_SECRET,
        TAKEOVER_OFFER,
        STEP_LIST,
        RECORDED_READ,
        act_power_name(CLOSE.as_str()).expect("browser.power.close"),
        act_power_name(TAKEOVER_OFFER.as_str()).expect("browser.power.takeover.offer"),
        act_power_name(PRESS_PREPARE.as_str()).expect("browser.power.press.prepare"),
    ];
    let member: Vec<Name> = agent
        .iter()
        .cloned()
        .chain([
            TAKEOVER_TAKE,
            TAKEOVER_RELEASE,
            act_power_name(TAKEOVER_RELEASE.as_str()).expect("browser.power.takeover.release"),
            SITE_ACTION_PUT,
        ])
        .collect();
    vec![
        RolePreset {
            role: MEMBER,
            powers: member,
        },
        RolePreset {
            role: DELEGATE,
            powers: agent,
        },
    ]
}
