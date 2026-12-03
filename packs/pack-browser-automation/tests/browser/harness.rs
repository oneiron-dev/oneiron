//! What the tests in a real vault share: a scripted stand-in of the driver of a guest on this machine's loopback,
//! and the pack's verbs as a test calls them. The machine, its rooted vault opened by the base host, the calls,
//! the ticks, the members and the scan of the stored rows are `proofs-host`'s.
//!
//! The stand-in answers in the forms of the old driver's contract; the pack's `NOTES.md` says from which old file
//! each answer's shape comes. It makes no page and runs no browser: it keeps a page as rows and counts what it is
//! asked to do. No request goes to any other machine.

use core_gate::tick::TickReport;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_browser_automation::effect_class::effect_class_on;
use pack_browser_automation::forms::driver::HOST;
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_browser_automation::forms::{Act, ActArgs, ObserveArgs, Observed, OpenArgs, PressArgs, PressStep, SeatRef, SeatSeen, StepSeen, StepStarted, Steps};
use pack_browser_automation::{body, declaration, verbs};
pub use proofs_host::{Build, decode, done, refused};
use proofs_host::{Answer, Route, Seen, Service};
use core_gate::host::CallAnswer;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("browser.gate_test");
pub const SITE: &str = "https://shop.example";
/// What the page's password field holds at the far side. No row, answer or receipt of the vault may hold it.
pub const PASSWORD: &str = "stand-in-password-0001";
/// A card number the stand-in leaves readable in a field it did not mark: the client's own mask must take it.
pub const CARD: &str = "4111111111111111";
/// What the far side keeps as a session's cookie, and writes into every answer in a field the contract does not
/// have (`set_cookie`). No verb answers it.
pub const COOKIE: &str = "session=stand-in-cookie-0001";
/// The bytes of the picture the stand-in holds for an effect.
pub const PICTURE: &[u8] = b"\x89PNG stand-in picture of the page 0001";
/// Words only the rendered page holds.
pub const PAGE_WORDS: &str = "fourteen herons at the north shore";

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The far side: one guest's page as rows, and what the driver was asked to do.
pub struct Guest {
    pub url: String,
    pub title: String,
    pub rows: Vec<Value>,
    pub seq: u64,
    /// The receipt of every effect it made, in order (old `EffectReceipt`).
    pub receipts: Vec<Value>,
    /// The body of every act and of every press it took, in order.
    pub acts: Vec<Value>,
    pub presses: Vec<Value>,
    pub images: BTreeMap<String, Vec<u8>>,
    /// The code the next effect fails with before any input is sent (old `BrowserError::code`).
    pub next_effect_fails: Option<&'static str>,
    /// What its rows are read from (old `Observation::scope`): the session, the tab and the document.
    pub scope: String,
    /// The guest's generation.
    pub generation: u64,
    /// What the page's pay control asks for from the moment the next press is dispatched: the page changed its
    /// price after the press was admitted.
    pub quote_at_dispatch: Option<Value>,
    /// The first outcome of every act id it was asked for: an act id is carried out at most once, for good.
    pub answered: BTreeMap<String, (u16, Vec<u8>)>,
    /// Its history cannot be read: a look-up of a receipt is answered "unavailable".
    pub receipts_unavailable: bool,
    /// A look-up of a receipt is answered with the receipt of another act.
    pub receipt_of_another_act: bool,
    /// A read of a held image is answered with bytes that are no answer at all: the picture cannot be read.
    pub images_break: bool,
    /// The page's rows are answered in two pages, the first with this many rows.
    pub page_rows: Option<usize>,
    /// The second page of rows is of another capture than the first (the page changed between the two reads).
    pub second_page_of_another_capture: bool,
    /// How many of its answers carried the cookie it keeps.
    pub cookie_carried: usize,
    /// The recorder's trail: the receipt of every effect with its act's operands beside it.
    pub recorded: Vec<Value>,
}

fn row(target: &str, role: &str, name: &str, value: Option<&str>) -> Value {
    let mut row = json!({ "ref": target, "locator": format!("loc-{target}"), "role": role, "name": name, "depth": 1 });
    if let Some(value) = value {
        row["value"] = Value::from(value);
    }
    row
}

impl Guest {
    /// The test site's account page: a link and a field of no class, a password the driver marked, a card number
    /// it left readable, and one control of each class.
    pub fn at_the_account_page() -> Arc<Mutex<Guest>> {
        let mut password = row("e3", "textbox", "Password", Some("[secret sc1]"));
        password["secret"] = json!({ "kind": "password", "handle": "sc1" });
        // The pay control carries the quote the driver read for it: 19.99 in the smallest unit of its currency.
        let mut pay = row("e8", "button", "Pay now", None);
        pay["quote"] = json!({ "amount": 1_999, "currency": "EUR" });
        // A link that sends a mail: whom it reaches is in its href.
        let mut mail = row("e10", "link", "Send email to the shop", None);
        mail["href"] = Value::from("mailto:orders@shop.example?subject=An%20order");
        // A message the page shows: the id the page gives it, and who it is from.
        let mut message = row("e11", "article", "Thanks for your order", None);
        (message["item_id"], message["item_from"]) = (Value::from("msg-0001"), Value::from("Orders at the shop"));
        let rows = vec![
            row("e1", "link", "Help", None),
            row("e2", "textbox", "Email", Some("ann@example.com")),
            password,
            row("e4", "textbox", "Card number", Some(CARD)),
            row("e5", "button", "Send message", None),
            row("e6", "button", "Delete account", None),
            row("e7", "button", "", None),
            pay,
            row("e9", "button", "Publish post", None),
            mail,
            message,
        ];
        Arc::new(Mutex::new(Guest { url: format!("{SITE}/account"), title: "Account".into(), rows, seq: 0, receipts: Vec::new(), acts: Vec::new(), presses: Vec::new(), images: BTreeMap::new(), next_effect_fails: None, scope: "page:s1:t1:d1".into(), generation: 1, quote_at_dispatch: None, answered: BTreeMap::new(), receipts_unavailable: false, receipt_of_another_act: false, images_break: false, page_rows: None, second_page_of_another_capture: false, cookie_carried: 0, recorded: Vec::new() }))
    }

    fn observation(&mut self, receipt: Option<Value>) -> Value {
        self.seq += 1;
        let mut observation = self.with_cookie(json!({ "seq": self.seq, "scope": self.scope, "generation": self.generation, "url": self.url, "title": self.title, "full": true, "rows": self.rows }));
        if let Some(receipt) = receipt {
            observation["receipt"] = receipt;
        }
        observation
    }

    /// An answer of the far side with its cookie in a field the contract does not have.
    fn with_cookie(&mut self, mut answer: Value) -> Value {
        answer["set_cookie"] = Value::from(COOKIE);
        self.cookie_carried += 1;
        answer
    }

    /// The answer to `observe`: the whole page, or one of its two pages. Both pages of one capture carry the same
    /// `seq` (the old contract repeated the capture's identity on every page).
    fn observed(&mut self, cursor: Option<String>) -> Value {
        let Some(first) = self.page_rows else { return self.observation(None) };
        let capture = self.seq + 1;
        let mut page = self.observation(None);
        match cursor {
            None => (page["rows"], page["next"]) = (Value::from(self.rows[..first].to_vec()), Value::from("the-second-page")),
            Some(_) => {
                page["rows"] = Value::from(self.rows[first..].to_vec());
                if !self.second_page_of_another_capture {
                    (self.seq, page["seq"]) = (capture - 1, Value::from(capture - 1));
                }
            }
        }
        page
    }

    fn name_of(&self, target: &str) -> Option<String> {
        self.rows.iter().find(|row| row["ref"] == target || row["locator"] == target).map(|row| row["name"].as_str().unwrap_or_default().to_string())
    }

    /// An act or a press by its act id: carried out AT MOST ONCE for a seat, for good. A repeat of an act id answers
    /// the first outcome and does nothing (the contract of `DriverAct::act`).
    fn effect(&mut self, asked: &Value, press: bool) -> Answer {
        let act = asked["act"].as_str().unwrap_or_default().to_string();
        if let Some((status, body)) = self.answered.get(&act) {
            return Answer::new(*status, body.clone());
        }
        let first = self.effect_once(asked, press);
        self.answered.insert(act, (first.status, first.body.clone()));
        first
    }

    /// One effect, as the old driver made it: the row is found, the driver's own check of the press stands (a
    /// click whose row is of another class than the request says needs a press: old `BrowserError::NeedsPress`),
    /// the input is sent, a picture is taken and the receipt is kept.
    fn effect_once(&mut self, asked: &Value, press: bool) -> Answer {
        let failure = |status: u16, code: &str, message: &str| Answer::new(status, json!({ "code": code, "message": message }).to_string());
        if let Some(code) = self.next_effect_fails.take() {
            return failure(409, code, "the act was not made");
        }
        // Every request that names a row carries what was seen of it (a press: what it was admitted for), and the
        // driver compares it with the page as it is at dispatch: on any change, and on a request that names a row
        // and carries no identity or another row's, no input is sent (the contract of `DriverAct::frozen`).
        if press || !asked["input"]["ref"].is_null() {
            let frozen = &asked["frozen"];
            let row = self.rows.iter().find(|row| row["ref"] == frozen["ref"]).filter(|_| asked["input"]["ref"] == frozen["ref"]);
            let same_control = row.is_some_and(|row| row["role"] == frozen["role"] && row["name"] == frozen["name"] && row["locator"] == frozen["locator"]);
            // Whom the press reaches, resolved again by the contract's rule: a mail or phone link's recipient, else
            // the page's origin.
            let reaches = row.and_then(|row| row["href"].as_str()).and_then(pack_browser_automation::row::href_recipient).or_else(|| pack_browser_automation::page_origin::origin_of(&self.url).ok().flatten());
            if !(same_control && frozen["url"] == self.url.as_str() && frozen["scope"] == self.scope.as_str() && frozen["generation"] == self.generation && frozen["counterparty"] == reaches.unwrap_or_default().as_str()) {
                return failure(409, "browser_stale_ref", "the page is not the one the act was made for; observe again");
            }
        }
        // A pay press carries the amount the Gate holds; the driver reads the control's quote again and presses only
        // when it reads one, in that currency, of at most that amount (the contract of `DriverAct::held`).
        if press && asked["effect_class"] == "browser.pay" {
            if let Some(quote) = self.quote_at_dispatch.take() {
                self.rows[7]["quote"] = quote;
            }
            let (held, quote) = (&asked["held"], &self.rows.iter().find(|row| row["ref"] == asked["frozen"]["ref"]).expect("compared above")["quote"]);
            let covered = quote["amount"].as_u64().zip(held["amount"].as_u64()).is_some_and(|(asks, held)| asks <= held) && quote["currency"].is_string() && quote["currency"] == held["currency"];
            if !covered {
                return failure(409, "browser_quote_differs", "the page asks for more than is held, in another currency, or shows no quote");
            }
        }
        let verb = asked["verb"].as_str().unwrap_or_default().to_string();
        let target = asked["input"]["ref"].as_str().map(str::to_string);
        let name = target.as_deref().and_then(|target| self.name_of(target));
        if verb == "click" {
            let Some(name) = &name else { return failure(409, "browser_stale_ref", "no element has that ref now; observe again") };
            let class = effect_class_on(name, Some(&self.url)).expect("within the ceiling");
            let said = asked["effect_class"].as_str();
            if class.is_some() && class != said {
                return failure(409, "needs_press", "the action would send, pay, submit or sign in");
            }
        }
        if press { self.presses.push(asked.clone()) } else { self.acts.push(asked.clone()) }
        if verb == "open" {
            self.url = asked["input"]["url"].as_str().unwrap_or_default().to_string();
        }
        let seq = self.receipts.len() as u64 + 1;
        let mut receipt = json!({ "seq": seq, "verb": verb, "url": self.url, "title": self.title, "press": if press { "per_send" } else { "none" }, "act": asked["act"], "duration_ms": 12 });
        if let Some(name) = name {
            receipt["target_name"] = Value::from(name);
        }
        if let Some(class) = asked["effect_class"].as_str().filter(|class| *class != pack_browser_automation::forms::driver::CLASS_NONE) {
            receipt["effect_class"] = Value::from(class);
        }
        if asked["screenshot"] == true {
            let image = format!("img-{seq}");
            self.images.insert(image.clone(), PICTURE.to_vec());
            receipt["screenshot"] = Value::from(image);
        }
        self.receipts.push(receipt.clone());
        // The recorder keeps the act's operands beside the receipt: the control's role and locator, the option
        // chosen, the text typed (this stand-in's page takes typed text only in fields that are no secret).
        let mut recorded = receipt.clone();
        if let Some(row) = target.as_deref().and_then(|target| self.rows.iter().find(|row| row["ref"] == target)) {
            (recorded["target_role"], recorded["target_locator"]) = (row["role"].clone(), row["locator"].clone());
        }
        for operand in ["option", "text"] {
            if !asked["input"][operand].is_null() {
                recorded[operand] = asked["input"][operand].clone();
            }
        }
        self.recorded.push(recorded);
        Answer::new(200, self.observation(Some(receipt)).to_string())
    }
}

fn asked(path: &str, name: &str) -> Option<String> {
    let query = path.split_once('?').map_or("", |(_, q)| q);
    query.split('&').filter_map(|pair| pair.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.replace("%3A", ":").replace("%2F", "/"))
}

/// The routes of the driver's stand-in: the old contract's `observe`, an act, a press, the receipt of an act, the
/// bytes of a held image, a rendered page and the recorder's trail.
pub fn routes(guest: &Arc<Mutex<Guest>>) -> Vec<Route> {
    let with = |guest: &Arc<Mutex<Guest>>, answer: fn(&mut Guest, &Seen) -> Answer| {
        let guest = guest.clone();
        move |seen: &Seen| answer(&mut guest.lock().expect("the guest"), seen)
    };
    let body = |seen: &Seen| serde_json::from_slice::<Value>(&seen.body).unwrap_or(Value::Null);
    vec![
        Route::new("GET", "/observe", with(guest, |guest, seen| Answer::new(200, guest.observed(asked(&seen.path, "cursor")).to_string()))),
        Route::new("POST", "/act", with(guest, move |guest, seen| guest.effect(&serde_json::from_slice::<Value>(&seen.body).unwrap_or(Value::Null), false))),
        Route::new("POST", "/press", { let guest = guest.clone(); move |seen: &Seen| guest.lock().expect("the guest").effect(&body(seen), true) }),
        // The driver's history: the receipt of the act the client names, or "no receipt of that act".
        Route::new("GET", "/receipt", with(guest, |guest, seen| {
            let act = asked(&seen.path, "act").unwrap_or_default();
            if guest.receipts_unavailable {
                return Answer::new(503, json!({ "code": "browser_unavailable", "message": "the history cannot be read now" }).to_string());
            }
            if guest.receipt_of_another_act {
                let mut other = guest.receipts.first().cloned().unwrap_or(Value::Null);
                other["act"] = Value::from("the-id-of-another-act");
                return Answer::new(200, other.to_string());
            }
            match guest.receipts.iter().find(|receipt| receipt["act"] == act.as_str()) {
                Some(receipt) => Answer::new(200, receipt.to_string()),
                None => Answer::new(404, json!({ "code": "browser_input_invalid", "message": "no receipt of that act" }).to_string()),
            }
        })),
        Route::new("GET", "/image", with(guest, |guest, seen| match asked(&seen.path, "image").and_then(|image| guest.images.get(&image).cloned()) {
            Some(_) if guest.images_break => Answer::as_written(b"this is no answer of a web server\r\n".to_vec()),
            Some(bytes) => Answer::new(200, bytes),
            None => Answer::new(404, json!({ "code": "browser_no_image", "message": "this session holds no such image" }).to_string()),
        })),
        // The old `screenshot`: a picture is taken for a named trigger and held under an id (old `ScreenshotOutput`).
        Route::new("GET", "/screenshot", with(guest, |guest, seen| {
            let trigger = asked(&seen.path, "trigger").unwrap_or_default();
            if !["outline_thin", "no_postcondition", "decider_reobserve", "no_accessibility_tree"].contains(&trigger.as_str()) {
                return Answer::new(409, json!({ "code": "browser_input_invalid", "message": "a screenshot needs a named trigger" }).to_string());
            }
            let image = format!("shot-{}", guest.images.len() + 1);
            guest.images.insert(image.clone(), PICTURE.to_vec());
            let taken = json!({ "image": image, "media_type": "image/png", "width": 1280, "height": 800, "bytes": PICTURE.len(), "trigger": trigger, "url": guest.url, "title": guest.title, "capture_id": format!("cap-{image}") });
            Answer::new(200, guest.with_cookie(taken).to_string())
        })),
        Route::new("GET", "/render", with(guest, |_, seen| {
            let address = asked(&seen.path, "address").unwrap_or_default();
            let text = format!("{PAGE_WORDS} {}", "and more words of the page ".repeat(12));
            Answer::new(200, json!({ "url": address, "title": "Heron count", "text": text, "links": [format!("{SITE}/next")] }).to_string())
        })),
        Route::new("GET", "/recorded", with(guest, |guest, _| {
            let steps: Vec<Value> = guest.recorded.clone().into_iter().map(|step| guest.with_cookie(step)).collect();
            Answer::new(200, guest.with_cookie(json!({ "steps": steps })).to_string())
        })),
    ]
}

pub struct Vault {
    vault: proofs_host::Vault,
    pub service: Service,
    pub guest: Arc<Mutex<Guest>>,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.vault
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }
}

impl Vault {
    /// A vault of a new machine whose network leads the driver's name to the stand-in, with the pack `browser`
    /// compiled in, and beside it the pack `web` whose port it fills and the two stand-in callers of
    /// `seat_caller`. Nothing is installed yet.
    pub fn open() -> Vault {
        let guest = Guest::at_the_account_page();
        let service = Service::start(routes(&guest));
        let build = Build::default().with_pack(pack_web_access::declaration(), pack_web_access::body()).with_pack(pack_vault_views::declaration(), pack_vault_views::body()).with_pack(declaration(), body()).with_pack(crate::seat_caller::declaration(), crate::seat_caller::body()).with_pack(crate::seat_caller::blind_declaration(), crate::seat_caller::blind_body()).reaching(HOST, &service);
        Vault { vault: proofs_host::Vault::open(build), service, guest }
    }

    /// The Owner installs the pack, and the pack `views` its asks are shown through, with the core's own verb;
    /// nothing by hand.
    pub fn installed() -> Vault {
        let mut vault = Vault::open();
        vault.vault.install(&pack_vault_views::declaration());
        vault.install();
        vault
    }

    pub fn install(&mut self) -> TickReport {
        self.vault.install(&declaration())
    }

    /// The Owner installs the pack `web` as well and names this pack as its one renderer.
    pub fn install_web_with_this_renderer(&mut self) {
        self.vault.install(&pack_web_access::declaration());
        let order = core_pack_api::decls::setting::Value::List(vec![core_pack_api::decls::setting::Value::Text(pack_browser_automation::PACK.as_str().into())]);
        let set = self.vault.set(None, pack_web_access::keys::RENDER_ORDER, order);
        self.vault.done_or_confirmed(set, &core_pack_api::base::register::Name::new("setting.set"));
    }

    pub fn reopen(&mut self) {
        self.vault.build = self.vault.build.clone().reaching(HOST, &self.service);
        self.vault.reopen();
    }

    pub fn open_seat(&mut self, who: Option<KeyHandle>) -> SeatSeen {
        self.vault.done_by(who, verbs::OPEN, &OpenArgs::default(), home())
    }

    pub fn observe(&mut self, who: Option<KeyHandle>, seat: Id) -> CallAnswer {
        self.call_with(who, verbs::OBSERVE, &ObserveArgs { seat, full: true, cursor: None }, home())
    }

    pub fn observed(&mut self, who: Option<KeyHandle>, seat: Id) -> Observed {
        let answer = self.observe(who, seat);
        decode(&done(answer, &verbs::OBSERVE).0)
    }

    pub fn act(&mut self, who: Option<KeyHandle>, seat: Id, act: Act) -> CallAnswer {
        self.call_with(who, verbs::ACT, &ActArgs { seat, act }, home())
    }

    /// `browser.press.prepare`: what a press will be about is frozen in a step.
    pub fn prepare(&mut self, who: Option<KeyHandle>, seat: Id, target: &str) -> CallAnswer {
        self.call_with(who, verbs::PRESS_PREPARE, &PressArgs { seat, target: target.into() }, home())
    }

    /// A press of a prepared step, as a caller makes it: the frame names the step's record in `binds`.
    pub fn press_step(&mut self, who: Option<KeyHandle>, verb: core_pack_api::base::register::Name, seat: Id, step: Id) -> CallAnswer {
        let frame = ActInput { args: postcard::to_allocvec(&PressStep { seat, step }).expect("a test's arguments encode"), binds: vec![record_key(RecordId(step))], ..ActInput::default() };
        self.vault.call(who, verb, frame, home())
    }

    /// A press as a caller makes it: the same caller prepares it, then presses the prepared step. A refusal of
    /// the preparation is answered as it is.
    pub fn press(&mut self, who: Option<KeyHandle>, verb: core_pack_api::base::register::Name, seat: Id, target: &str) -> CallAnswer {
        let prepared = self.prepare(who, seat, target);
        let CallAnswer::Done { output, .. } = &prepared else { return prepared };
        let step = decode::<StepStarted>(output).step;
        self.press_step(who, verb, seat, step)
    }

    /// The steps of a seat that left for the page, oldest first: a step that was prepared and never pressed is
    /// not among them.
    pub fn steps(&mut self, who: Option<KeyHandle>, seat: Id) -> Vec<StepSeen> {
        self.all_steps(who, seat).into_iter().filter(|step| step.state != pack_browser_automation::words::PREPARED).collect()
    }

    pub fn all_steps(&mut self, who: Option<KeyHandle>, seat: Id) -> Vec<StepSeen> {
        let steps: Steps = self.vault.done_by(who, verbs::STEP_LIST, &SeatRef { seat }, home());
        steps.steps
    }

    /// One call with a verb's arguments, by the Owner (`None`) or a person on the device: the set-up's own two
    /// calls, chosen by who calls.
    pub fn call_with<T: serde::Serialize>(&mut self, who: Option<KeyHandle>, verb: core_pack_api::base::register::Name, args: &T, place: Place) -> CallAnswer {
        match who {
            Some(key) => self.vault.call_as(&key, verb, args, place),
            None => self.vault.owner_answer(verb, args, place),
        }
    }

    pub fn presses_seen(&self) -> usize {
        self.guest.lock().expect("the guest").presses.len()
    }

    pub fn acts_seen(&self) -> usize {
        self.guest.lock().expect("the guest").acts.len()
    }
}

pub fn started(answer: CallAnswer, verb: &core_pack_api::base::register::Name) -> StepStarted {
    decode(&done(answer, verb).0)
}
