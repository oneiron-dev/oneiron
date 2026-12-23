//! The pack `browser` (crate `pack-browser-automation`): how an agent sees and acts on a live screen in a box of
//! its own. This crate is the COMPILED CLIENT: it decides what the agent is shown, which of its acts are effects
//! and of which class, and it keeps the seat and the trail of steps. The driver of the guest is a process outside
//! this crate; the client reaches it through the port [`ports::DRIVER`] and exchanges the forms of
//! [`forms::driver`] with it.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant below.
//! `PORTED.md` says where each pure module comes from.

mod body;
mod declaration;
pub mod effect_class;
pub mod forms;
pub mod observation;
pub mod outline;
pub mod page_origin;
pub mod press;
pub mod progress;
pub mod row;
pub mod secret_fields;
pub mod typed_secret;

#[cfg(test)]
mod tests;

pub use body::BrowserBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("browser");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One guest for one run: a row of the pack's own table, keyed by its run's opening step (`<id>/seat`), so an
    /// erase of that step takes it.
    pub const SEAT: Name = Name::new("browser.seat");
    pub const TABLE_SEAT: Name = Name::new("browser.seat");
    /// One effect, or the opening of a seat: a record of Memory's (evidence). A seat's first step is its run.
    pub const STEP: Name = Name::new("browser.step");
    /// A known control of one site and its class: a record of Memory's.
    pub const SITE_ACTION: Name = Name::new("browser.site_action");
    /// The state of one step: a row of the pack's own table, keyed under its seat's run (`<id>/step/<n>`). It
    /// holds ids, a state and moments, and the step's picture is bound to it.
    pub const STEP_STATE: Name = Name::new("browser.step_state");
    pub const TABLE_STEP_STATE: Name = Name::new("browser.step_state");
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An origin the box is signed in to, as the seat's row keeps it: a fingerprint, never the address.
    pub const ORIGIN: Purpose = Purpose::new("browser.origin");
    /// The event of a takeover's ask: the seat and the moment it was asked.
    pub const TAKEOVER_ASK: Purpose = Purpose::new("browser.takeover_ask");
    /// The event of a step flagged for the Owner: the seat and the step.
    pub const STEP_FLAGGED: Purpose = Purpose::new("browser.step_flagged");
    pub const ALL: [Purpose; 3] = [ORIGIN, TAKEOVER_ASK, STEP_FLAGGED];
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const OPEN: Name = Name::new("browser.open");
    pub const CLOSE: Name = Name::new("browser.close");
    /// The seat as it stands: its state and who has the guest.
    pub const SEAT_READ: Name = Name::new("browser.seat.read");
    pub const OBSERVE: Name = Name::new("browser.observe");
    /// A picture of the page, for one of the named reasons. A read: nothing of it is kept.
    pub const PICTURE_READ: Name = Name::new("browser.picture.read");
    /// An act of no class: open an address, scroll, type plain text, click a target of no class.
    pub const ACT: Name = Name::new("browser.act");
    /// What a press will be about is read and frozen in a step, before anybody is asked. Nothing reaches the page.
    pub const PRESS_PREPARE: Name = Name::new("browser.press.prepare");
    pub const PRESS_SEND: Name = Name::new("browser.press.send");
    pub const PRESS_PUBLISH: Name = Name::new("browser.press.publish");
    pub const PRESS_ACCOUNT: Name = Name::new("browser.press.account");
    pub const PRESS_DESTRUCTIVE: Name = Name::new("browser.press.destructive");
    pub const PRESS_PAY: Name = Name::new("browser.press.pay");
    pub const FILL_SECRET: Name = Name::new("browser.fill_secret");
    pub const TAKEOVER_OFFER: Name = Name::new("browser.takeover.offer");
    pub const TAKEOVER_TAKE: Name = Name::new("browser.takeover.take");
    pub const TAKEOVER_RELEASE: Name = Name::new("browser.takeover.release");
    pub const SITE_ACTION_PUT: Name = Name::new("browser.site_action.put");
    /// The steps of a seat, oldest first.
    pub const STEP_LIST: Name = Name::new("browser.step.list");
    /// What the driver's recorder kept of a seat, for the pack `workflow-replay`.
    pub const RECORDED_READ: Name = Name::new("browser.recorded.read");
    /// The entry only the core calls: the outcome of an act or a press on the page.
    pub const STEP_SETTLE: Name = Name::new("browser.step.settle");
    /// The pack's one kind of work and its entry, which only the core calls: a takeover's ask is shown to the
    /// Owners as an item of the pack `views`.
    pub const TAKEOVER_ASK: Name = Name::new("browser.takeover.ask");
    /// The entry that fills `web.render.render` of the pack `web`.
    pub const WEB_RENDER: Name = Name::new("browser.web_render");

    /// The five press verbs, the strictest first.
    pub const PRESSES: [Name; 5] = [PRESS_PAY, PRESS_DESTRUCTIVE, PRESS_ACCOUNT, PRESS_PUBLISH, PRESS_SEND];
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. On an origin the box is signed in to, a click that is an effect or cannot be classed, and is no
    /// listed site action: `ask` (it goes under a press verb), or `act`.
    pub const SIGNED_IN_UNLISTED_EFFECT: Name = Name::new("browser.signed_in.unlisted_effect");
    /// RISKY. An observation masks a password, a card and a one-time code.
    pub const MASK_SECRET_FIELDS: Name = Name::new("browser.mask.secret_fields");
    /// RISKY. False: while a person holds the guest nothing of the screen is kept.
    pub const PERSON_HOLDS_KEEPS_SCREEN: Name = Name::new("browser.person_holds.keeps_screen");
    pub const STEP_PICTURE: Name = Name::new("browser.step.picture");
    pub const ENGINE_FIRST: Name = Name::new("browser.engine.first");
    /// The seconds after which the driver ends a seat nobody uses, and one that waits for its person. Not set by
    /// default: no seat ends by a clock.
    pub const SEAT_IDLE_END_S: Name = Name::new("browser.seat.idle_end_s");
    pub const SEAT_AWAITS_PERSON_END_S: Name = Name::new("browser.seat.awaits_person_end_s");
    pub const NO_PROGRESS_STEPS: Name = Name::new("browser.no_progress.steps");
    pub const DRIVER_WAITS: Name = Name::new("browser.driver.waits");
    /// What a guest may take (`memory_mib`, `cpu_millis`, `pids`, `tmpfs_mib`). The map names none by default, and a
    /// size it does not name is not bounded.
    pub const GUEST_SIZES: Name = Name::new("browser.guest.sizes");
}

/// The port the driver of a guest answers, and its operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const DRIVER: Name = Name::new("browser.driver");
    /// A read of the page: its rows, its address and title.
    pub const DRIVER_OBSERVE: Name = Name::new("browser.driver.observe");
    /// An act of no class on the page.
    pub const DRIVER_ACT: Name = Name::new("browser.driver.act");
    /// A press of a classed control.
    pub const DRIVER_PRESS: Name = Name::new("browser.driver.press");
    /// A page rendered with its scripts run, read as text.
    pub const DRIVER_RENDER: Name = Name::new("browser.driver.render");
    /// What the recorder kept.
    pub const DRIVER_RECORDED: Name = Name::new("browser.driver.recorded");
    /// A picture of the page as it is, taken and held by the driver.
    pub const DRIVER_SCREENSHOT: Name = Name::new("browser.driver.screenshot");
    /// The bytes of a picture the driver holds, by the id a receipt names.
    pub const DRIVER_IMAGE: Name = Name::new("browser.driver.image");
}

// NAMES[web-access]: the port this pack fills, from that pack's published names.
pub mod web {
    use core_pack_api::base::register::Name;
    pub const RENDER: Name = Name::new("web.render");
    pub const RENDER_RENDER: Name = Name::new("web.render.render");
    pub const FORM_RENDER_REQUEST: Name = Name::new("web.form.render_request");
    pub const FORM_RENDER_ANSWER: Name = Name::new("web.form.render_answer");
}

// NAMES[vault-views]: the verb a takeover's ask is shown through, from that pack's published names.
pub mod views {
    use core_pack_api::base::register::Name;
    pub const ACTIVITY_ADD: Name = Name::new("views.activity.add");
    /// This pack's word for what happened, in the item's `what`.
    pub const WHAT_TAKEOVER_ASKED: Name = Name::new("browser.takeover_asked");
    /// A step waits flagged for the Owner; the item's line is `step <the step's id>: <the word of why>`.
    pub const WHAT_STEP_FLAGGED: Name = Name::new("browser.step_flagged");
}

/// The effects its verbs reach. None is guarded by a row of the core's.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const SEAT_ROWS: Name = Name::new("browser.seat_rows");
    pub const STEP_ROWS: Name = Name::new("browser.step_rows");
    pub const SITE_ACTION_ROWS: Name = Name::new("browser.site_action_rows");
    /// The act on the page.
    pub const PAGE_ACT: Name = Name::new("browser.page_act");
    /// The press of a classed control on the page.
    pub const PAGE_PRESS: Name = Name::new("browser.page_press");
    /// The keystrokes of a secret.
    pub const PAGE_FILL: Name = Name::new("browser.page_fill");
    /// A takeover's ask shown to the Owners.
    pub const ASK_SHOWN: Name = Name::new("browser.ask_shown");
}

/// The states of a seat, the states of a step and the words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    // The states of a seat (`SeatRow::state`) and the words a receipt ends in.
    pub const OPENED: Name = Name::new("browser.opened");
    pub const NEEDS_PERSON: Name = Name::new("browser.needs_person");
    pub const TAKEN_OVER: Name = Name::new("browser.taken_over");
    pub const RELEASED: Name = Name::new("browser.released");
    pub const ENDED: Name = Name::new("browser.ended");
    // The states of a step (`browser.step`'s field `state`).
    /// A press was prepared: what it is about is frozen in the step, and nothing has left.
    pub const PREPARED: Name = Name::new("browser.prepared");
    /// The act left for the driver and its outcome is not known yet.
    pub const UNKNOWN: Name = Name::new("browser.unknown");
    pub const ACTED: Name = Name::new("browser.acted");
    pub const PRESSED: Name = Name::new("browser.pressed");
    /// The driver answered that the act was not made.
    pub const NOT_MADE: Name = Name::new("browser.not_made");

    /// The answer told for a step carried the receipt of another act: the step stays unknown, is not closed, and
    /// is flagged for the Owner with this word.
    pub const RECEIPT_OF_ANOTHER_ACT: Name = Name::new("browser.receipt_of_another_act");
    /// Not known, seen: a flagged step an Owner closed by handing back the guest they had taken. Its outcome
    /// stays unknown, it waits for no answer and is never sent again; its flag keeps the word of why.
    pub const UNKNOWN_SEEN: Name = Name::new("browser.unknown_seen");
    /// A step whose act was sent once and that nobody could confirm: the core sends it to nobody again, and the
    /// step stays unknown, flagged for the Owner with this word.
    pub const NOT_CONFIRMED: Name = Name::new("browser.not_confirmed");
    pub const RECEIPT_WORDS: &[Name] = &[OPENED, NEEDS_PERSON, TAKEN_OVER, RELEASED, ENDED, PREPARED, UNKNOWN, ACTED, PRESSED, NOT_MADE, RECEIPT_OF_ANOTHER_ACT, UNKNOWN_SEEN, NOT_CONFIRMED];

    /// The target is a classed control: the text names its class and the press verb of that class.
    pub const USE_PRESS_VERB: Name = Name::new("browser.use_press_verb");
    /// The typed text reads as a secret: it is typed by its handle, with `browser.fill_secret`.
    pub const USE_FILL_SECRET: Name = Name::new("browser.use_fill_secret");
    /// A person holds the guest, or is awaited: the agent's calls are refused until the release.
    pub const HELD_BY_PERSON: Name = Name::new("browser.held_by_person");
    /// The page's origin is not the one the secret's binding names.
    pub const ORIGIN_DIFFERS: Name = Name::new("browser.origin_differs");
    /// A secret is typed by the core's use `fill`, which the core does not have yet.
    pub const FILL_NOT_BUILT: Name = Name::new("browser.fill_not_built");
    pub const INPUT_UNREADABLE: Name = Name::new("browser.input_unreadable");
    pub const NO_SUCH_SEAT: Name = Name::new("browser.no_such_seat");
    pub const SEAT_ENDED: Name = Name::new("browser.seat_ended");
    pub const NO_SUCH_TARGET: Name = Name::new("browser.no_such_target");
    pub const NO_SUCH_ENTRY: Name = Name::new("browser.no_such_entry");
    /// The driver's answer does not read as its contract's form, or it answered a failure.
    pub const DRIVER_FAILED: Name = Name::new("browser.driver_failed");
    /// A page, a name or a list past its ceiling.
    pub const TOO_LARGE: Name = Name::new("browser.too_large");
    /// The agent has the guest: nobody holds it and nobody is awaited.
    pub const AGENT_HAS_IT: Name = Name::new("browser.agent_has_it");
    /// A pay press names its amount and its payer.
    pub const AMOUNT_NOT_NAMED: Name = Name::new("browser.amount_not_named");
    /// A person takes a guest and hands it back; an agent, a machine or a pack does neither.
    pub const PERSON_ONLY: Name = Name::new("browser.person_only");

    /// A press names a prepared step of its seat that was not pressed yet.
    pub const NO_SUCH_STEP: Name = Name::new("browser.no_such_step");
    /// The page, the tab, the document, the guest or the control is not what the step was prepared for.
    pub const PAGE_CHANGED: Name = Name::new("browser.page_changed");
    /// No pay press without a quote the driver read from the page for that control.
    pub const QUOTE_NOT_READ: Name = Name::new("browser.quote_not_read");
    /// The page asks for more than the amount the call names, or in another currency than the step froze.
    pub const QUOTE_DIFFERS: Name = Name::new("browser.quote_differs");
    /// The site actions listed for the page's origin could not be read whole: no control is classed from a part.
    pub const LISTING_NOT_WHOLE: Name = Name::new("browser.listing_not_whole");
    /// Whom a press would reach cannot be resolved (no recipient of a link, no origin of the page): no release
    /// covers it.
    pub const COUNTERPARTY_UNKNOWN: Name = Name::new("browser.counterparty_unknown");

    pub const ERROR_WORDS: &[Name] = &[
        USE_PRESS_VERB, USE_FILL_SECRET, HELD_BY_PERSON, ORIGIN_DIFFERS, FILL_NOT_BUILT, INPUT_UNREADABLE, NO_SUCH_SEAT, SEAT_ENDED, NO_SUCH_TARGET,
        NO_SUCH_ENTRY, DRIVER_FAILED, TOO_LARGE, AGENT_HAS_IT, AMOUNT_NOT_NAMED, PERSON_ONLY, NO_SUCH_STEP, PAGE_CHANGED, QUOTE_NOT_READ, QUOTE_DIFFERS, LISTING_NOT_WHOLE, COUNTERPARTY_UNKNOWN,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> BrowserBody {
    BrowserBody::new()
}
