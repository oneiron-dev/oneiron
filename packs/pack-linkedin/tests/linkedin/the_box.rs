//! A STAND-IN of the box: the pack `browser` (crate `pack-browser-automation`), whose first build runs beside this
//! one and has not landed. It answers its verbs EXACTLY as that pack's published names say (`shared/names/
//! browser-automation.md`): `browser.open` answers `SeatSeen`; `browser.seat.read` and `browser.observe` are reads;
//! `browser.act` is reversible work and `browser.press.send` of the class of a send, each answering `StepStarted` in
//! the state `browser.unknown`; a click of a send control names `browser.press.send` in `ObservedRow::press`; a
//! seat a person holds refuses the agent's look with `browser.held_by_person`.
//!
//! Its far side is a test site that looks like a LinkedIn conversation (run by the test, not LinkedIn): the rows of
//! its own tables. ONE row per press the site took (`browser.pressed`, keyed by the press's act), so "one press" is
//! counted at the far side. Where the real pack's press leaves AFTER the commit through its driver, this stand-in's
//! press lands in the commit itself: the read-back of the next act sees it either way.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_linkedin::forms::{Act, ActArgs, Observed, ObservedRow, PressArgs, SeatHolder, SeatRef, SeatSeen, StepStarted, browser};
use serde::{Deserialize, Serialize};

pub const OPEN: Name = Name::new("browser.open");
pub const SITE: Name = Name::new("browser.site");
pub const TYPED: Name = Name::new("browser.typed");
pub const PRESSED: Name = Name::new("browser.pressed");
const ROWS: Name = Name::new("browser.rows");

/// The conversation the site shows, its counterparty and the member whose seat it is.
pub const THREAD: &str = "2-OWE4YTFhMjM";
pub const COUNTERPARTY: (&str, &str) = ("Ada Example", "ada-example");
pub const MEMBER: (&str, &str) = ("Mo Member", "mo-member");

/// How the test site behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    /// A press of Send puts the typed words into the conversation, as this seat's turn.
    Shows,
    /// A press is taken and the conversation never shows the words.
    Swallows,
    /// The session ended: every page is LinkedIn's sign-in page.
    SignedOut,
    /// The profile of the counterparty, whose request to connect is pending.
    ProfilePending,
}

/// One message the site shows, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteMessage {
    pub order: u64,
    pub sender: String,
    pub member: String,
    pub time: String,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Typed {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pressed {
    pub target: String,
}

pub struct TheBox {
    declaration: Declaration,
    site: Site,
}

pub fn the_box(site: Site) -> (Declaration, TheBox) {
    let mut d = Declaration::new(Name::new("browser"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [SITE, TYPED, PRESSED].into_iter().map(|t| KindDecl::new(t.clone(), t, Shape::Table)).collect();
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(OPEN, Name::new("browser.form.open_args"), Name::new("browser.form.seat_seen"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS.clone()]),
        VerbDecl::read(browser::SEAT_READ, Name::new("browser.form.seat_ref"), Name::new("browser.form.seat_seen")),
        VerbDecl::read(browser::OBSERVE, Name::new("browser.form.observe_args"), Name::new("browser.form.observed")),
        VerbDecl::write(browser::ACT, Name::new("browser.form.act_args"), Name::new("browser.form.step_started"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS.clone()]),
        VerbDecl::write(browser::PRESS_SEND, Name::new("browser.form.press_args"), Name::new("browser.form.step_started"), classes::OUTBOUND_SEND, Undo::Unstated, &[ROWS.clone()]),
    ];
    d.words.error_words = vec![Name::new("browser.held_by_person"), Name::new("browser.no_such_seat"), Name::new("browser.input_unreadable")];
    (d.clone(), TheBox { declaration: d, site })
}

fn started(cx: &ActContext, seat: Id) -> Vec<u8> {
    postcard::to_allocvec(&StepStarted { step: cx.act, seat, sequence: 1, state: Name::new("browser.unknown") }).expect("plain data")
}

fn text_row(name: &str) -> ObservedRow {
    ObservedRow { role: "text".into(), name: name.into(), ..ObservedRow::default() }
}

impl CompiledBody for TheBox {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("browser.input_unreadable"), "the input does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let out = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let seat_seen = |seat: Id| postcard::to_allocvec(&SeatSeen { seat, state: Name::new("browser.opened"), holder: SeatHolder::Agent, engine: Name::new("browser.light"), steps: 0 }).expect("plain data");
        let messages = || {
            let mut all: Vec<SiteMessage> = view.scan(&SITE, &[]).into_iter().filter_map(|(_, row)| row.read::<SiteMessage>()).collect();
            all.sort_by_key(|m| m.order);
            all
        };
        if name == &OPEN {
            // The seat, and the conversation as it stood before: one message of the counterparty's.
            let first = SiteMessage { order: 0, sender: COUNTERPARTY.0.into(), member: COUNTERPARTY.1.into(), time: "10:40 AM".into(), words: "Are you free on Thursday?".into() };
            let batch = Batch::new().put(Draft::of(RowKey::by_id(SITE, cx.act), SITE, cx.place, &first));
            return out(seat_seen(cx.act), batch);
        }
        if name == &browser::SEAT_READ {
            let SeatRef { seat } = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            return out(seat_seen(seat), Batch::new());
        }
        if name == &browser::OBSERVE {
            let mut observed = Observed { origin: Some("https://www.linkedin.com".into()), ..Observed::default() };
            match self.site {
                Site::SignedOut => observed.address = "https://www.linkedin.com/login?session_redirect=x".into(),
                Site::ProfilePending => {
                    observed.address = format!("https://www.linkedin.com/in/{}/", COUNTERPARTY.1);
                    observed.rows = vec![text_row(COUNTERPARTY.0), ObservedRow { role: "button".into(), name: "Pending".into(), target: "pending".into(), ..ObservedRow::default() }];
                }
                Site::Shows | Site::Swallows => {
                    observed.address = format!("https://www.linkedin.com/messaging/thread/{THREAD}/");
                    for message in messages() {
                        observed.rows.push(ObservedRow { role: "link".into(), name: message.sender.clone(), href: Some(format!("https://www.linkedin.com/in/{}/", message.member)), ..ObservedRow::default() });
                        observed.rows.push(text_row(&message.time));
                        observed.rows.push(text_row(&message.words));
                    }
                    observed.rows.push(ObservedRow { role: "textbox".into(), name: "Write a message…".into(), target: "composer".into(), ..ObservedRow::default() });
                    observed.rows.push(ObservedRow { role: "button".into(), name: "Send".into(), target: "send".into(), press: Some(browser::PRESS_SEND), ..ObservedRow::default() });
                }
            }
            return out(postcard::to_allocvec(&observed).expect("plain data"), Batch::new());
        }
        if name == &browser::ACT {
            let ActArgs { seat, act } = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let Act::Type { text, .. } = act else { return out(started(cx, seat), Batch::new()) };
            return out(started(cx, seat), Batch::new().put(Draft::of(RowKey::by_id(TYPED, seat), TYPED, cx.place, &Typed { text })));
        }
        // browser.press.send
        let PressArgs { seat, target } = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let mut batch = Batch::new().put(Draft::of(RowKey::by_id(PRESSED, cx.act), PRESSED, cx.place, &Pressed { target }));
        let typed = view.get(&RowKey::by_id(TYPED, seat)).and_then(|row| row.read::<Typed>());
        if let (Site::Shows, Some(typed)) = (self.site, typed) {
            let order = messages().len() as u64;
            let mine = SiteMessage { order, sender: MEMBER.0.into(), member: MEMBER.1.into(), time: "10:45 AM".into(), words: typed.text };
            batch = batch.put(Draft::of(RowKey::by_id(SITE, cx.act), SITE, cx.place, &mine));
        }
        out(started(cx, seat), batch)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
