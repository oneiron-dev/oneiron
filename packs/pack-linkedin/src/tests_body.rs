//! The entries below the Gate, on a bench: a real store in memory, Memory's own move for the journal row, and a
//! scripted box whose verbs answer as the browser-automation pack's published names say (a press is two calls, a
//! typed text is settled in the step list, an observed row carries the item's id and sender). The pack's own inner
//! act (`linkedin.journal.put`) runs through the same body and COMMITS AT ONCE, as an inner act does under the Gate.
//! Through the base host the send cannot run yet: a fill may not call another pack's verbs (need G74,
//! `tests/linkedin/gate.rs`). These tests prove the entries' own rules, one door per line of the second reading.

use crate::body::seat_key;
use crate::forms::*;
use crate::*;
use core_memory::narrowed::NarrowedMemory;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Change, Draft, KindDecl, Row, RowKey, Shape, Stamp, View};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, Recipient, RecipientRole, SettingsInForce};
use core_store::{Store, WriteHandle};
use std::cell::{Cell, RefCell};

const TEST: Purpose = Purpose::new("linkedin.bench");
const THREAD: &str = "2-OWE4YTFhMjM";
const WORDS: &str = "the kestrel hovers above the stubble field";
/// The member whose seat it is, and the one other member of the conversation.
const ME: (&str, &str) = ("Mo Member", "mo-member");
const ADA: (&str, &str) = ("Ada Example", "ada-example");
/// What a row the box marks secret holds: it must reach no answer, row or log.
const A_SECRET: &str = "stand-in-one-time-code-0001";

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn owner() -> Holder {
    Holder { kind: HolderKind::Person, id: id("the member") }
}

/// How the scripted site and box answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Site {
    Shows,
    /// The navigation shows another account signed in.
    OtherAccount,
    /// The conversation shows a second member beside the one approved.
    AnotherContact,
    /// The message box holds other words than were typed (the page changed them).
    ComposerDiffers,
    SignedOut,
    /// The box refuses the look: the seat ended.
    SeatEnded,
    ProfilePending,
    ProfileConnectable,
    PersonHoldsTheSeat,
    PressIsHeld,
}

struct TheBox {
    site: Cell<Site>,
    store: Store,
    write: RefCell<WriteHandle>,
    commits: Cell<u64>,
    /// (sender, member, words, the id the page gives the message).
    messages: RefCell<Vec<(&'static str, &'static str, String, String)>>,
    /// The message box: its handle and what it holds.
    composer: RefCell<Option<String>>,
    /// The state the step list tells for a Type; None: the step list does not show the step.
    type_state: Cell<Option<&'static str>>,
    /// What the identity read answers: the person the address speaks for.
    speaks_for: Cell<Id>,
    /// Refuse the pack's journal write from the n-th one on (1: the first).
    refuse_journal_from: Cell<Option<u64>>,
    journal_writes: Cell<u64>,
    /// Every call of a box verb or of the pack's own, in order, with the rows its frame names.
    calls: RefCell<Vec<(Name, Vec<RowKey>)>>,
    prepared: RefCell<Vec<String>>,
    presses: RefCell<Vec<Id>>,
    /// At each press: did a journal row of the send stand COMMITTED in the store?
    journal_at_press: RefCell<Vec<bool>>,
    /// The site takes the press and shows nothing of it (a swallowed send).
    swallows: Cell<bool>,
    /// The box answers a look in two pages: the navigation first, the conversation after `next`.
    pages: Cell<bool>,
    /// The Gate holds the press for an ask (beside `Site::PressIsHeld`, on any page).
    holds_press: Cell<bool>,
    /// The frame of the held press until the Owner's yes; then each applied press's kept answer by its frame (GA-3).
    held_press: RefCell<Option<Vec<u8>>>,
    kept: RefCell<Vec<(Vec<u8>, Vec<u8>)>>,
    /// A body of this pack made the call that runs now (the pack's own inner act).
    in_inner: Cell<bool>,
    /// The box attributes the seat's own messages by the display name, not the profile address.
    own_by_name: Cell<bool>,
    /// From this look on (1: the first), a profile that showed its control to connect shows it pending.
    pending_from_look: Cell<Option<u32>>,
    looks: Cell<u32>,
}

impl TheBox {
    fn new(site: Site) -> TheBox {
        let (store, write) = Store::open_in_memory();
        TheBox {
            site: Cell::new(site),
            store,
            write: RefCell::new(write),
            commits: Cell::new(0),
            messages: RefCell::new(vec![(ADA.0, ADA.1, "Are you free on Thursday?".into(), "urn:li:msg:1".into())]),
            composer: RefCell::new(None),
            type_state: Cell::new(Some(browser::ACTED)),
            speaks_for: Cell::new(owner().id),
            refuse_journal_from: Cell::new(None),
            journal_writes: Cell::new(0),
            calls: RefCell::default(),
            prepared: RefCell::default(),
            presses: RefCell::default(),
            journal_at_press: RefCell::default(),
            swallows: Cell::new(false),
            pages: Cell::new(false),
            holds_press: Cell::new(false),
            held_press: RefCell::default(),
            kept: RefCell::default(),
            in_inner: Cell::new(false),
            own_by_name: Cell::new(false),
            pending_from_look: Cell::new(None),
            looks: Cell::new(0),
        }
    }

    fn apply(&self, batch: Batch, at: Moment) {
        self.commits.set(self.commits.get() + 1);
        let stamp = Stamp { who: owner().id, when: at, basis: id(&format!("commit {}", self.commits.get())), machine: id("machine") };
        self.write.borrow_mut().apply(Change::from_batch(batch, &stamp)).expect("the batch lands over the view it was made from");
    }

    /// The Owner's yes on the held press: the Gate applies it ONCE and keeps its answer for the act that waited.
    fn yes(&self) {
        let frame = self.held_press.borrow_mut().take().expect("a press is held");
        self.holds_press.set(false);
        if self.site.get() == Site::PressIsHeld {
            self.site.set(Site::Shows);
        }
        let InnerCall::Done(answer) = self.call_verb(&browser::PRESS_SEND, &frame) else { panic!("the press applies") };
        self.kept.borrow_mut().push((frame, answer));
    }

    fn calls_of(&self, verb: &Name) -> Vec<Vec<RowKey>> {
        self.calls.borrow().iter().filter(|(called, _)| called == verb).map(|(_, binds)| binds.clone()).collect()
    }

    fn link(name: &str, member: &str) -> ObservedRow {
        ObservedRow { role: "link".into(), name: name.into(), href: Some(format!("https://www.linkedin.com/in/{member}/")), ..ObservedRow::default() }
    }

    fn observed(&self) -> Observed {
        let mut observed = Observed { origin: Some("https://www.linkedin.com".into()), ..Observed::default() };
        let text = |name: &str| ObservedRow { role: "text".into(), name: name.into(), ..ObservedRow::default() };
        let me = if self.site.get() == Site::OtherAccount { TheBox::link("Me", "eve-example") } else { TheBox::link("Me", ME.1) };
        match self.site.get() {
            Site::SignedOut => observed.address = "https://www.linkedin.com/checkpoint/challenge/x".into(),
            Site::ProfilePending | Site::ProfileConnectable => {
                observed.address = format!("https://www.linkedin.com/in/{}/", ADA.1);
                let control = if self.site.get() == Site::ProfilePending { "Pending, click to withdraw invitation sent to Ada Example" } else { "Invite Ada Example to connect" };
                // A sidebar of other members, with their own words and controls: none of them is the target's.
                observed.rows = vec![
                    me,
                    ObservedRow { role: "heading".into(), name: ADA.0.into(), ..ObservedRow::default() },
                    ObservedRow { role: "button".into(), name: control.into(), target: "relationship".into(), press: Some(browser::PRESS_SEND), ..ObservedRow::default() },
                    text("1st"),
                    ObservedRow { role: "button".into(), name: "Pending".into(), target: "sidebar".into(), ..ObservedRow::default() },
                ];
            }
            _ => {
                observed.address = format!("https://www.linkedin.com/messaging/thread/{THREAD}/");
                observed.rows.push(me);
                observed.rows.push(ObservedRow { role: "textbox".into(), name: "Search messages".into(), target: "search".into(), ..ObservedRow::default() });
                observed.rows.push(ObservedRow { role: "textbox".into(), name: "Verification code".into(), value: Some("[secret]".into()), secret: Some(Name::new("browser.otp")), target: "otp".into(), ..ObservedRow::default() });
                observed.rows.push(ObservedRow { role: "text".into(), name: A_SECRET.into(), secret: Some(Name::new("browser.otp")), ..ObservedRow::default() });
                let mut messages = self.messages.borrow().clone();
                if self.site.get() == Site::AnotherContact {
                    messages.push(("Bo Sample", "bo-sample", "Count me in too".into(), "urn:li:msg:2".into()));
                }
                for (sender, member, words, item) in messages.iter() {
                    observed.rows.push(TheBox::link(sender, member));
                    observed.rows.push(text("10:40 AM"));
                    let from = if self.own_by_name.get() && *member == ME.1 { ME.0.to_string() } else { format!("https://www.linkedin.com/in/{member}/") };
                    observed.rows.push(ObservedRow { item_id: Some(item.clone()), item_from: Some(from), ..text(words) });
                }
                let value = self.composer.borrow().clone().map(|held| if self.site.get() == Site::ComposerDiffers { format!("{held} (edited)") } else { held });
                observed.rows.push(ObservedRow { role: "textbox".into(), name: "Write a message…".into(), target: "composer".into(), value, ..ObservedRow::default() });
                observed.rows.push(ObservedRow { role: "button".into(), name: "Send".into(), target: "send".into(), press: Some(browser::PRESS_SEND), ..ObservedRow::default() });
            }
        }
        observed
    }
}

impl CoreCalls for TheBox {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame: ActInput = postcard::from_bytes(input).expect("the inner call's frame reads");
        self.calls.borrow_mut().push((verb.clone(), frame.binds.clone()));
        let done = |value: &dyn erased::Encode| InnerCall::Done(value.encode());
        let started = |seat: Id, step: Id, state: &'static str| InnerCall::Done(postcard::to_allocvec(&StepStarted { step, seat, sequence: 1, state: Name::new(state) }).unwrap());
        if verb == &verbs::JOURNAL_PUT {
            self.journal_writes.set(self.journal_writes.get() + 1);
            if self.refuse_journal_from.get().is_some_and(|from| self.journal_writes.get() >= from) {
                return InnerCall::Refused(Refusal::new(Name::new("gate.stale"), "the journal's commit was refused"));
            }
            // The pack's own inner act: judged, run and COMMITTED by itself, before the outer act goes on.
            let at = Moment(100 + self.commits.get());
            let cx = ActContext { actor: owner(), for_whom: owner(), place: home(), settings: SettingsInForce::default(), at, act: id(&format!("inner {}", self.commits.get())), scope: ScopeValue::nothing(owner().id, Moment(10)) };
            self.in_inner.set(true);
            let ran = body().call(verb, &cx, &self.store.snapshot(), input, self);
            self.in_inner.set(false);
            return match ran {
                Ok(answer) => {
                    self.apply(answer.batch.clone(), at);
                    InnerCall::Done(answer.output)
                }
                Err(refusal) => InnerCall::Refused(refusal),
            };
        }
        if verb == &forms::identity::READ_OWN {
            let ReadArgs::Address { identity } = postcard::from_bytes(&frame.args).unwrap() else { panic!("the pack asks one address") };
            let seen = AddressSeen {
                identity,
                platform: PACK,
                address: format!("linkedin:member:{}", ME.1),
                shape: AddressShape::Delegated,
                face: Face::OwnerAccount,
                speaks_for: self.speaks_for.get(),
                facet: None,
                provider: None,
                state: StateSeen::Bound,
                held_back_until: None,
                standing: Standing::Good,
                start_mode: None,
            };
            return done(&ReadAnswer::Addresses(if identity == id("identity") { vec![seen] } else { Vec::new() }));
        }
        if verb == &browser::SEAT_READ {
            let SeatRef { seat } = postcard::from_bytes(&frame.args).unwrap();
            return done(&SeatSeen { seat, state: Name::new("browser.opened"), holder: SeatHolder::Agent, engine: Name::new("browser.light"), steps: 0, guest_fresh: false });
        }
        if verb == &browser::OBSERVE {
            if self.site.get() == Site::PersonHoldsTheSeat {
                return InnerCall::Refused(Refusal::new(Name::new(browser::HELD_BY_PERSON), "a person holds the seat"));
            }
            if self.site.get() == Site::SeatEnded {
                return InnerCall::Refused(Refusal::new(Name::new(browser::SEAT_ENDED), "the seat ended"));
            }
            self.looks.set(self.looks.get() + 1);
            if self.site.get() == Site::ProfileConnectable && self.pending_from_look.get().is_some_and(|from| self.looks.get() >= from) {
                self.site.set(Site::ProfilePending);
            }
            let ObserveArgs { cursor, .. } = postcard::from_bytes(&frame.args).unwrap();
            let mut whole = self.observed();
            if self.pages.get() && whole.rows.len() > 4 {
                let later = whole.rows.split_off(4);
                match cursor.as_deref() {
                    None => whole.next = Some("page-2".into()),
                    Some(_) => whole.rows = later,
                }
            }
            return done(&whole);
        }
        if verb == &browser::ACT {
            let ActArgs { seat, act } = postcard::from_bytes(&frame.args).unwrap();
            let Act::Type { target, text, .. } = act else { panic!("the pack types and does nothing else") };
            // The box applies it only when its step settles made.
            // The page drops the whitespace at the ends of what is typed into its message box.
            if target == "composer" && self.type_state.get() == Some(browser::ACTED) || text.is_empty() {
                *self.composer.borrow_mut() = (!text.is_empty()).then(|| text.trim().to_owned());
            }
            return started(seat, id("typed"), "browser.unknown");
        }
        if verb == &browser::STEP_LIST {
            let SeatRef { seat } = postcard::from_bytes(&frame.args).unwrap();
            let steps = self.type_state.get().map(|state| StepSeen {
                step: id("typed"),
                sequence: 1,
                verb: browser::ACT,
                class: None,
                origin: None,
                control: None,
                state: Name::new(state),
                picture: None,
                at: Moment(1),
                quote: None,
                picture_not_kept: None,
                counterparty: None,
                flagged: None,
            });
            let _ = seat;
            return done(&Steps { steps: steps.into_iter().collect() });
        }
        if verb == &browser::PRESS_PREPARE {
            let PressArgs { seat, target } = postcard::from_bytes(&frame.args).unwrap();
            self.prepared.borrow_mut().push(target);
            return started(seat, id(&format!("prepared {}", self.prepared.borrow().len())), "browser.prepared");
        }
        assert_eq!(verb, &browser::PRESS_SEND, "the body calls the identity read, the box's look, act, step list, prepare and press, and its own journal");
        let PressStep { seat, step } = postcard::from_bytes(&frame.args).unwrap();
        assert!(frame.binds.contains(&record_key(RecordId(step))), "the press names its prepared step in the frame");
        if let Some((_, kept)) = self.kept.borrow().iter().find(|(frame, _)| frame.as_slice() == input) {
            return InnerCall::Done(kept.clone());
        }
        if self.site.get() == Site::PressIsHeld || self.holds_press.get() {
            *self.held_press.borrow_mut() = Some(input.to_vec());
            return InnerCall::Held(HeldAct(id("held press")));
        }
        let journalled = self.store.snapshot().scan(&kinds::SEND, &[]).iter().any(|(_, row)| row.read_in_form::<SendRow>().is_ok_and(|row| row.state == SendState::Asked));
        self.journal_at_press.borrow_mut().push(journalled);
        self.presses.borrow_mut().push(step);
        // Send sends what the message box holds; a press of the target's control makes the request pending.
        match self.site.get() {
            Site::ProfileConnectable => self.site.set(Site::ProfilePending),
            _ if self.swallows.get() => *self.composer.borrow_mut() = None,
            _ => {
                if let Some(words) = self.composer.borrow_mut().take() {
                    let n = self.messages.borrow().len() + 1;
                    self.messages.borrow_mut().push((ME.0, ME.1, words, format!("urn:li:msg:{n}")));
                }
            }
        }
        started(seat, step, "browser.unknown")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("the body calls no port: {}", call.port)))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &BenchMemory
    }
    fn calling_pack(&self) -> Option<Name> {
        self.in_inner.get().then_some(PACK)
    }
}

/// Postcard bytes of any answer form, for the scripted box.
mod erased {
    pub trait Encode {
        fn encode(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn encode(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}

/// Memory's own moves over the bench's whole view: every row is shown, and the side rows are the view's.
struct BenchMemory;

impl MemoryCalls for BenchMemory {
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        NarrowedMemory.put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        NarrowedMemory.archive(view, cx, key)
    }
    fn put_table_row(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
        core_memory::put_table_row(view, core_memory::SideRows(view), &|_| true, kind, cx, row, written_from)
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        NarrowedMemory.read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        NarrowedMemory.read_rows(view, table, filter, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        NarrowedMemory.plain_search(view, query)
    }
}

struct Bench {
    core: TheBox,
    acts: u64,
    settings: SettingsInForce,
    turn: RowKey,
}

impl Bench {
    /// A store with the turn the words come from (a record of Memory's), and the member's seat named.
    fn new(site: Site) -> Bench {
        let core = TheBox::new(site);
        let settings = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
        let kind = KindDecl::new(Name::new("linkedin.bench_turn"), TABLE_RECORD, Shape::Record);
        let new = NewRecord { place: home(), text: WORDS.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: Vec::new(), origin: b"the turn".to_vec() };
        let writer = WriteContext { writer: Writer { id: owner().id, class: WriterClass::Agent }, at: Moment(1) };
        let (record, batch) = BenchMemory.put_record(&core.store.snapshot(), &kind, &writer, new).expect("the turn is made");
        core.apply(batch, Moment(1));
        let mut bench = Bench { core, acts: 0, settings, turn: record_key(record) };
        let set: SeatSet = bench.run(&verbs::SEAT_SET, &SeatArgs { identity: id("identity"), seat: id("seat") }, Vec::new()).expect("the seat is named");
        assert_eq!(set.seat, id("seat"));
        bench.core.calls.borrow_mut().clear();
        bench
    }

    /// One act: the body answers over the store as it stands, and its batch is stamped and applied.
    fn act<T: serde::Serialize>(&mut self, entry: &Name, args: &T, recipients: Vec<Recipient>) -> Result<Answer, Refusal> {
        self.acts += 1;
        let cx = ActContext { actor: owner(), for_whom: owner(), place: home(), settings: self.settings.clone(), at: Moment(10 + self.acts), act: id(&format!("act {}", self.acts)), scope: ScopeValue::nothing(owner().id, Moment(10)) };
        let input = ActInput { args: postcard::to_allocvec(args).unwrap(), recipients, ..ActInput::default() }.encode();
        let answer = body().call(entry, &cx, &self.core.store.snapshot(), &input, &self.core)?;
        self.core.apply(answer.batch.clone(), cx.at);
        Ok(answer)
    }

    /// The last act run again by the Gate (after a yes): the same act, the same frame.
    fn again<T: serde::Serialize>(&mut self, entry: &Name, args: &T, recipients: Vec<Recipient>) -> Result<Encoded, Refusal> {
        self.acts -= 1;
        self.act(entry, args, recipients).map(|answer| postcard::from_bytes(&answer.output).expect("the entry answers its form"))
    }

    fn run<T: serde::Serialize, A: serde::de::DeserializeOwned>(&mut self, entry: &Name, args: &T, recipients: Vec<Recipient>) -> Result<A, Refusal> {
        self.act(entry, args, recipients).map(|answer| postcard::from_bytes(&answer.output).expect("the entry answers its form"))
    }

    fn request(&self, word: &str, key: &str, thread: &str, text: &str) -> EncodeRequest {
        EncodeRequest { word: word.into(), key: id(key), identity: id("identity"), from: ME.1.into(), thread: thread.into(), text: text.into(), about: None, mark: None, take_back: false, source: self.turn.clone(), source_revision: id("revision") }
    }

    fn send(&mut self, key: &str) -> Result<Encoded, Refusal> {
        self.run(&verbs::ENCODE, &self.request("send", key, THREAD, WORDS), one(ADA.1))
    }

    fn journal(&self) -> Vec<SendRow> {
        self.core.store.snapshot().scan(&kinds::SEND, &[]).into_iter().map(|(_, row)| row.read_in_form().expect("the journal row reads")).collect()
    }

    fn typed(&self) -> usize {
        self.core.calls_of(&browser::ACT).len()
    }

    fn pressed(&self) -> usize {
        self.core.presses.borrow().len()
    }
}

fn one(to: &str) -> Vec<Recipient> {
    vec![Recipient { role: RecipientRole::To, address: to.into() }]
}

/// Sentence 1's filler half, and sentence 2's "nothing pressed a second time": the send journals what it saw, types
/// the words into the message box, prepares and presses Send ONCE; a repeat under the same key answers from the
/// journal and presses nothing; the journal holds no word of the send.
#[test]
fn a_send_journals_what_it_saw_types_and_presses_once_and_a_repeat_under_its_key_presses_nothing() {
    let mut bench = Bench::new(Site::Shows);
    assert_eq!(bench.send("send 1").expect("the send answers"), Encoded::Leaving, "a press is no proof: the outcome is the read-back's");
    assert_eq!((bench.core.prepared.borrow().clone(), bench.pressed(), bench.core.messages.borrow().len()), (vec!["send".to_string()], 1, 2), "one press of the Send control, the words typed into the message box and not into the search box above it");
    let journal = bench.journal();
    assert_eq!(journal.len(), 1);
    assert_eq!(
        (journal[0].seat, journal[0].before.len(), &journal[0].state, journal[0].word, journal[0].identity),
        (id("seat"), 3, &SendState::Pressed, SendWord::Message, id("identity")),
        "the ids it saw before the press: two by the page's text, one by the box's attribution"
    );
    let stored = bench.core.store.snapshot().scan(&kinds::SEND, &[]);
    assert!(!stored[0].1.body.windows(WORDS.len()).any(|w| w == WORDS.as_bytes()), "the journal holds no word of the send");
    assert_eq!((bench.send("send 1").expect("the repeat answers"), bench.pressed()), (Encoded::Leaving, 1), "the repeat pressed nothing");
}

/// HIGH body.rs:198 (B1): NO PRESS WITHOUT ITS JOURNAL. The row that says what was asked (the word, the identity,
/// the destination) is COMMITTED before anything reaches the page; a send whose journal could not be written types
/// nothing and presses nothing; and a row whose end nobody knows (the press asked, its last write refused) is "not
/// confirmed" to a repeat, which presses nothing.
#[test]
fn the_journal_is_committed_before_the_page_is_touched_and_a_send_without_it_presses_nothing() {
    let mut bench = Bench::new(Site::Shows);
    bench.send("send 1").unwrap();
    let order: Vec<Name> = bench.core.calls.borrow().iter().map(|(verb, _)| verb.clone()).filter(|verb| verb == &verbs::JOURNAL_PUT || verb == &browser::ACT).collect();
    assert_eq!(order.first(), Some(&verbs::JOURNAL_PUT), "the journal is written before the words are typed");
    assert_eq!(bench.core.journal_at_press.borrow().clone(), vec![true], "at the press the journal row stood committed");

    let mut refused = Bench::new(Site::Shows);
    refused.core.refuse_journal_from.set(Some(1));
    assert!(refused.send("send 1").is_err(), "no journal: the send is refused");
    assert_eq!((refused.typed(), refused.pressed(), refused.journal().len()), (0, 0, 0), "nothing typed, nothing pressed");

    // The second write says the press is asked: refused, the press is never asked and the box is cleared.
    let mut unsaid = Bench::new(Site::Shows);
    unsaid.core.refuse_journal_from.set(Some(2));
    assert_eq!(unsaid.send("send 1").unwrap(), Encoded::Failed { reason: "journal_not_written".into() });
    assert_eq!((unsaid.pressed(), unsaid.core.composer.borrow().clone()), (0, None), "nothing pressed, the words cleared");

    let mut unknown = Bench::new(Site::Shows);
    unknown.core.refuse_journal_from.set(Some(3));
    assert_eq!(unknown.send("send 1").unwrap(), Encoded::Leaving, "the press was asked; its last write was refused");
    assert_eq!(unknown.journal()[0].state, SendState::Asked);
    unknown.core.refuse_journal_from.set(None);
    assert_eq!((unknown.send("send 1").unwrap(), unknown.pressed()), (Encoded::Unknown, 1), "not confirmed, and never sent again");
}

/// Sentence 2 on the bench (the reading's MED tests_body.rs:241): a site that takes the press and shows nothing of
/// it. The journal stands `Pressed`; every look-up says "cannot tell", never "not there"; a repeat of the send under
/// its key, after the store is read again from the start, presses nothing.
#[test]
fn a_swallowed_send_stays_unknown_to_every_look_up_and_a_repeat_presses_nothing() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.swallows.set(true);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Leaving);
    assert_eq!(bench.core.messages.borrow().len(), 1, "the site shows nothing of the press");
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    for _ in 0..2 {
        assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::CannotTell);
    }
    assert_eq!(bench.journal().iter().map(|row| row.state.clone()).collect::<Vec<_>>(), vec![SendState::Pressed]);
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Leaving, 1), "one press in all");
}

/// The reading's MED body.rs:281: the box's look is walked over every page it has (`Observed.next`): with the
/// conversation and the message box on the second page, the send still finds them and the pull still hands on
/// the other member's message (the first page alone holds neither).
#[test]
fn a_look_of_two_pages_is_read_whole_by_the_send_the_look_up_and_the_pull() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.pages.set(true);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Leaving);
    assert_eq!(bench.pressed(), 1);
    let looked: LookedUp = bench.run(&verbs::LOOKUP, &LookupRequest { identity: id("identity"), key: id("send 1") }, Vec::new()).unwrap();
    assert_eq!(looked, LookedUp::Taken { service_id: "urn:li:msg:2".into() });
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
    assert_eq!(page.messages.iter().map(|m| m.from.as_str()).collect::<Vec<_>>(), vec![ADA.1]);
}

/// HIGH body.rs:174 (B2): THE TYPE IS PROVED APPLIED before the press is asked: the step list must show its step
/// settled `browser.acted` (not known, not made, or not shown is not applied), and a fresh look must show the same
/// conversation with exactly the words in the message box. Anything else: nothing prepared, nothing pressed, the
/// message box cleared, the journal says why.
#[test]
fn the_press_goes_only_after_the_typed_words_are_proved_applied_and_read_back_in_the_message_box() {
    for (site, state, reason) in [(Site::Shows, Some("browser.unknown"), "not_typed"), (Site::Shows, Some("browser.not_made"), "not_typed"), (Site::Shows, None, "not_typed"), (Site::ComposerDiffers, Some(browser::ACTED), "composer_differs")] {
        let mut bench = Bench::new(site);
        bench.core.type_state.set(state);
        assert_eq!(bench.send("send 1").unwrap(), Encoded::Failed { reason: reason.into() }, "{site:?} {state:?}");
        assert_eq!((bench.core.prepared.borrow().len(), bench.pressed()), (0, 0), "nothing prepared or pressed: {site:?} {state:?}");
        assert_eq!(bench.journal()[0].state, SendState::NotPressed { reason: reason.into() });
        assert_eq!(bench.core.composer.borrow().clone(), None, "the message box is cleared");
        assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Failed { reason: reason.into() }, 0), "a repeat presses nothing");
    }
}

/// HIGH body.rs:154 (A1): WHO SENDS. The identity must be the member's own live delegated LinkedIn address (the
/// channel-identity pack's read of the person the act is for), the request must speak from that address, and the
/// page must show that account signed in. Any mismatch: refused, nothing typed, nothing pressed, nothing journalled;
/// the pull is refused the same way.
#[test]
fn a_send_or_a_pull_is_refused_unless_the_identity_is_the_members_own_and_the_page_shows_that_account() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.speaks_for.set(id("another member"));
    assert_eq!(bench.send("send 1").unwrap_err().word, words::NOT_THE_MEMBERS_ADDRESS, "the address speaks for another person");
    bench.core.speaks_for.set(owner().id);
    let mut other_from = bench.request("send", "send 2", THREAD, WORDS);
    other_from.from = "eve-example".into();
    assert_eq!(bench.act(&verbs::ENCODE, &other_from, one(ADA.1)).unwrap_err().word, words::NOT_THE_MEMBERS_ADDRESS, "the request speaks from another address");
    bench.core.site.set(Site::OtherAccount);
    assert_eq!(bench.send("send 3").unwrap_err().word, words::OTHER_ACCOUNT, "the page shows another account signed in");
    let pull = bench.act(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap_err();
    assert_eq!(pull.word, words::OTHER_ACCOUNT);
    assert_eq!((bench.typed(), bench.pressed(), bench.journal().len()), (0, 0, 0));
}

/// HIGH body.rs:327 and the chief's rule of landing 61 (A2): every call of a send that may be held names, in
/// `ActInput::binds`, the turn whose words it carries AND the member's seat mapping (a mapping unset or replaced
/// before the yes ends the press with nothing sent); the press names its prepared step too.
#[test]
fn every_call_of_a_send_that_may_be_held_names_the_turn_and_the_members_seat_row() {
    let mut bench = Bench::new(Site::Shows);
    bench.send("send 1").unwrap();
    let seat_row = seat_key(&owner().id, &id("identity"));
    for verb in [verbs::JOURNAL_PUT, browser::ACT, browser::PRESS_PREPARE, browser::PRESS_SEND] {
        let calls = bench.core.calls_of(&verb);
        assert!(!calls.is_empty(), "{verb} was called");
        for binds in calls {
            assert!(binds.contains(&bench.turn) && binds.contains(&seat_row), "{verb} names the turn and the seat's row: {binds:?}");
        }
    }
}

/// HIGH body.rs:147 (C): TO WHOM, FAIL CLOSED. The approved recipients must reach the fill and be exactly the people
/// the live conversation shows: none (as the channels pack hands its fill today), another person, or a conversation
/// that shows one more person than approved: refused, nothing typed, nothing pressed, nothing journalled. The
/// conversation's id in the address alone is no proof.
#[test]
fn a_send_whose_approved_recipients_are_not_the_people_of_the_live_conversation_is_refused() {
    for (site, recipients) in [(Site::Shows, Vec::new()), (Site::Shows, one("bo-sample")), (Site::AnotherContact, one(ADA.1))] {
        let mut bench = Bench::new(site);
        let refusal = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), recipients.clone()).unwrap_err();
        assert_eq!(refusal.word, words::RECIPIENTS_NOT_MATCHED, "{site:?} {recipients:?}");
        assert_eq!((bench.typed(), bench.pressed(), bench.journal().len()), (0, 0, 0));
    }
}

/// The reading's MED body.rs:174: a message's words are not blank and at most 16 KiB (the old content bound); a
/// request to connect carries no note (`describe` says so). Refused before anything is read or typed.
#[test]
fn blank_or_oversized_words_and_a_note_on_a_connect_are_refused_before_the_page_is_read() {
    let mut bench = Bench::new(Site::Shows);
    for (word, text) in [("send", "   ".to_string()), ("send", "x".repeat(body::MAX_TEXT_BYTES + 1)), ("connect", "hello".to_string())] {
        let refusal = bench.act(&verbs::ENCODE, &bench.request(word, "send 1", THREAD, &text), one(ADA.1)).unwrap_err();
        assert_eq!(refusal.word, words::TEXT_NOT_SENDABLE, "{word} {}", text.len());
    }
    assert!(bench.core.calls.borrow().is_empty(), "nothing was read, typed or pressed");
    assert!(body::described().words.iter().any(|w| w.word == "connect" && !w.carries_text), "a connect is described as carrying no text");
}

/// The read-back, and HIGH body.rs:252 (B3): proved only by the box's ATTRIBUTED read (a message with the id the
/// page gives it, from the member's own profile, with the words, absent before: BA-1), and only for the journal's
/// own identity and word; otherwise "cannot tell", never "not there". A seat a person holds waits for that person.
#[test]
fn the_read_back_is_proved_only_by_the_attributed_message_and_only_for_its_own_identity() {
    let mut bench = Bench::new(Site::Shows);
    bench.send("send 1").unwrap();
    let ask = |identity: &str, key: &str| LookupRequest { identity: id(identity), key: id(key) };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("identity", "send 1"), Vec::new()).unwrap(), LookedUp::Taken { service_id: "urn:li:msg:2".into() });
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("another identity", "send 1"), Vec::new()).unwrap(), LookedUp::CannotTell, "another identity's look-up takes nothing");
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("identity", "never sent"), Vec::new()).unwrap(), LookedUp::CannotTell, "no row proves nothing");
    // A message's journal read on a profile page whose target's control shows pending: not a connect, not taken.
    bench.core.site.set(Site::ProfilePending);
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("identity", "send 1"), Vec::new()).unwrap(), LookedUp::CannotTell);
    bench.core.site.set(Site::PersonHoldsTheSeat);
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask("identity", "send 1"), Vec::new()).unwrap(), LookedUp::WaitsForAPerson);
    assert_eq!(bench.pressed(), 1, "the look-up pressed nothing");
}

/// HIGH conversation.rs:193 (B3): a request to connect presses the TARGET's own control and is settled only by
/// that control read after the press (pending); a `1st` or a `Pending` elsewhere on the page settles nothing.
#[test]
fn a_connect_presses_the_targets_own_control_and_is_settled_only_by_it() {
    let mut bench = Bench::new(Site::ProfileConnectable);
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("connect", "connect 1", ADA.1, ""), one(ADA.1)).unwrap();
    assert_eq!((encoded, bench.core.prepared.borrow().clone()), (Encoded::Leaving, vec!["relationship".to_string()]));
    let ask = LookupRequest { identity: id("identity"), key: id("connect 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: format!("connect:{}", ADA.1) });
    // The target's control back to "connect" (the press did not take), with the sidebar's `1st` and `Pending` still there.
    bench.core.site.set(Site::ProfileConnectable);
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::CannotTell);
}

/// Sentence 7, the first loss: a session that ended (a checkpoint asks the member's second factor) presses nothing,
/// writes nothing, and the refusal says the member signs in again; the pull stops the same way and moves no cursor.
#[test]
fn a_session_that_ended_presses_nothing_and_the_send_and_the_pull_are_refused_with_linkedin_session_ended() {
    let mut bench = Bench::new(Site::SignedOut);
    assert_eq!(bench.send("send 1").unwrap_err().word, words::SESSION_ENDED);
    let pull = bench.act(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: Some("fallback-0011223344556677".into()) }, Vec::new()).unwrap_err();
    assert_eq!(pull.word, words::SESSION_ENDED, "the pull stops; a refusal moves no cursor");
    // The box's own word for a seat that ended is the member's session that ended (the reading's MED conversation.rs:54).
    bench.core.site.set(Site::SeatEnded);
    assert_eq!(bench.send("send 2").unwrap_err().word, words::SESSION_ENDED);
    assert!(bench.pressed() == 0 && bench.journal().is_empty());
}

/// Sentence 5: a request to connect to a member whose request is pending (the target's own control) presses nothing
/// and reports what exists; its look-up reports it again.
#[test]
fn a_request_to_connect_to_a_pending_member_presses_nothing_and_reports_already_pending() {
    let mut bench = Bench::new(Site::ProfilePending);
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("connect", "connect 1", ADA.1, ""), one(ADA.1)).unwrap();
    assert_eq!(encoded, Encoded::Failed { reason: "already_pending".into() });
    assert_eq!(bench.pressed(), 0, "nothing pressed");
    let looked: LookedUp = bench.run(&verbs::LOOKUP, &LookupRequest { identity: id("identity"), key: id("connect 1") }, Vec::new()).unwrap();
    assert_eq!(looked, LookedUp::Refused { reason: "already_stands".into() });
}

/// A press the Gate holds for an ask: the send waits on it; its journal stands committed (`Asked`), so that the same
/// act after the yes goes on and any other act under the key presses nothing.
#[test]
fn a_held_press_makes_the_send_wait_on_it_with_its_journal_committed() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let answer = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one(ADA.1)).unwrap();
    assert_eq!(answer.waits_on, Some(HeldAct(id("held press"))));
    assert_eq!(bench.journal().iter().map(|row| row.state.clone()).collect::<Vec<_>>(), vec![SendState::Asked]);
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Unknown, 0), "another act under the key: not confirmed, no press");
}

/// HIGH body.rs:263 (the second mend's reading): after the Owner's yes on a held press the Gate applies the press
/// and runs the send again under the SAME act. ON A RUN AGAIN THE OUTCOME IS READ FIRST: it looks at, types and
/// judges nothing anew, asks the same press (its kept answer), journals Pressed with the ids seen BEFORE the press,
/// and answers Leaving; ONE message went, the look-up answers Taken, and another act under the key presses nothing.
#[test]
fn after_the_yes_on_a_held_press_the_run_again_reads_the_outcome_first_and_one_message_goes() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    assert_eq!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on, Some(HeldAct(id("held press"))));
    let asked = bench.journal();
    assert_eq!((asked.len(), &asked[0].state, asked[0].press.is_some()), (1, &SendState::Asked, true), "the journal says the press is asked before it is asked");
    bench.core.yes();
    bench.core.calls.borrow_mut().clear();
    let encoded = bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap();
    let called: Vec<Name> = bench.core.calls.borrow().iter().map(|(verb, _)| verb.clone()).collect();
    assert_eq!(called, vec![browser::PRESS_SEND, verbs::JOURNAL_PUT], "no look, no Type, no prepare: the same press (its kept answer), then the journal");
    assert_eq!((encoded, bench.pressed(), bench.core.messages.borrow().len()), (Encoded::Leaving, 1, 2), "ONE message went");
    let sent = bench.journal();
    assert_eq!((sent.len(), &sent[0].state, &sent[0].before), (1, &SendState::Pressed, &asked[0].before), "the journal says sent, with the ids seen before the press");
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: "urn:li:msg:2".into() });
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Leaving, 1), "a second call under the same key presses nothing");
}

/// The twin of HIGH body.rs:263 for a request to connect: after the yes the run again does not read the target's
/// control anew (it shows pending now) and answers the press it asked, not "already pending".
#[test]
fn after_the_yes_on_a_held_connect_the_run_again_answers_the_press_not_already_pending() {
    let mut bench = Bench::new(Site::ProfileConnectable);
    bench.core.holds_press.set(true);
    let request = bench.request("connect", "connect 1", ADA.1, "");
    assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
    bench.core.yes();
    assert_eq!((bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), bench.pressed()), (Encoded::Leaving, 1));
    let ask = LookupRequest { identity: id("identity"), key: id("connect 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: format!("connect:{}", ADA.1) });
}

/// MED body.rs:160 (the second mend's reading): the journal is written only by this pack's own body (`encode`;
/// `CoreCalls::calling_pack`) and never over the row of another act. A holder of the power who calls
/// `linkedin.journal.put` from outside neither pre-writes a send's key nor writes a `Pressed` row a look-up takes.
#[test]
fn the_journal_is_written_only_by_the_packs_own_send_and_never_over_another_acts_row() {
    let mut bench = Bench::new(Site::Shows);
    let row = |state: SendState| SendRow { act: id("a forger's act"), word: SendWord::Message, identity: id("identity"), seat: id("seat"), from: id("x"), thread: id("x"), words: id("x"), before: Vec::new(), press: None, state };
    let put = |row: SendRow, turn: &RowKey| JournalPut { key: id("send 1"), source: turn.clone(), row };
    let turn = bench.turn.clone();
    let from_outside = bench.act(&verbs::JOURNAL_PUT, &put(row(SendState::Pressed), &turn), Vec::new()).unwrap_err();
    assert_eq!((from_outside.word, bench.journal().len()), (words::NOT_OWN_JOURNAL, 0), "a put from outside is refused");
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Leaving, 1), "the send under the key goes");
    bench.core.in_inner.set(true);
    let over = bench.act(&verbs::JOURNAL_PUT, &put(row(SendState::NotPressed { reason: "forged".into() }), &turn), Vec::new());
    bench.core.in_inner.set(false);
    assert_eq!((over.unwrap_err().word, &bench.journal()[0].state), (words::NOT_OWN_JOURNAL, &SendState::Pressed), "no put over another act's row");
}

/// MED conversation.rs:150 (the second mend's reading): the pull hands on only messages whose sender is the profile
/// key of another member the conversation shows; the seat's own message, which the box attributed by the display
/// name, is not handed on as someone else's.
#[test]
fn a_pull_hands_on_no_message_whose_sender_is_not_another_members_profile_key() {
    let mut bench = Bench::new(Site::Shows);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Leaving);
    bench.core.own_by_name.set(true);
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
    assert_eq!(page.messages.iter().map(|m| (m.id.as_str(), m.from.as_str())).collect::<Vec<_>>(), vec![("urn:li:msg:1", ADA.1)]);
}

/// HALF MED body.rs:281 and LOW body.rs:508 (the second mend's reading): a pull skips what stands up to its cursor;
/// a page cut at the ceiling answers `more` and its cursor at the last message handed on, and the next pull goes on.
#[test]
fn a_pull_skips_up_to_its_cursor_and_a_page_past_the_ceiling_says_more() {
    let mut bench = Bench::new(Site::Shows);
    let pull = |bench: &mut Bench, cursor: Option<&str>| -> (Vec<String>, Option<String>, bool) {
        let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: cursor.map(str::to_owned) }, Vec::new()).unwrap();
        let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
        (page.messages.into_iter().map(|m| m.id).collect(), pulled.cursor, pulled.more)
    };
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "And Friday?".into(), "urn:li:msg:2".into()));
    assert_eq!(pull(&mut bench, Some("urn:li:msg:1")), (vec!["urn:li:msg:2".to_string()], Some("urn:li:msg:2".to_string()), false));
    assert_eq!(pull(&mut bench, Some("urn:li:msg:2")), (Vec::new(), Some("urn:li:msg:2".to_string()), false), "nothing new: nothing handed on again");
    let past = body::MAX_PULLED_MESSAGES + 1;
    bench.core.messages.borrow_mut().extend((3..=past + 1).map(|n| (ADA.0, ADA.1, format!("line {n}"), format!("urn:li:msg:{n}"))));
    let (ids, cursor, more) = pull(&mut bench, Some("urn:li:msg:1"));
    assert_eq!((ids.len(), cursor.as_deref(), more), (body::MAX_PULLED_MESSAGES, Some(format!("urn:li:msg:{}", body::MAX_PULLED_MESSAGES + 1).as_str()), true));
    let (ids, _, more) = pull(&mut bench, cursor.as_deref());
    assert_eq!((ids, more), (vec![format!("urn:li:msg:{}", past + 1)], false), "the next pull goes on from the cut");
}

/// LOW body.rs:342 (the second mend's reading): the words are trimmed once, as the old plan did, and the trimmed
/// words are typed and read back: whitespace the page drops at their ends no longer ends the send.
#[test]
fn words_with_whitespace_at_their_ends_are_trimmed_typed_and_read_back_and_the_send_goes() {
    let mut bench = Bench::new(Site::Shows);
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, &format!("  {WORDS}\n")), one(ADA.1)).unwrap();
    assert_eq!((encoded, bench.pressed()), (Encoded::Leaving, 1));
    assert_eq!(bench.core.messages.borrow().last().map(|m| m.2.clone()), Some(WORDS.to_string()));
}

/// LOW body.rs:353 (the second mend's reading): a request to connect reads the target's own control again just
/// before the prepare, as a message reads its box; a control that turned pending since the first look is not pressed.
#[test]
fn a_connect_reads_the_targets_control_again_before_the_press_and_a_changed_one_is_not_pressed() {
    let mut bench = Bench::new(Site::ProfileConnectable);
    bench.core.pending_from_look.set(Some(2));
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("connect", "connect 1", ADA.1, ""), one(ADA.1)).unwrap();
    assert_eq!((encoded, bench.pressed(), bench.core.prepared.borrow().len()), (Encoded::Failed { reason: "control_differs".into() }, 0, 0));
    assert_eq!(bench.journal()[0].state, SendState::NotPressed { reason: "control_differs".into() });
}

/// Sentence 7, the second loss: with `linkedin.sweeps` off, a send that names a list of people in one act is
/// refused and the refusal names the key; with the key on it goes (when the conversation shows those people).
#[test]
fn with_sweeps_off_a_send_to_a_list_of_people_is_refused_naming_the_key_and_with_the_key_on_it_goes() {
    let mut bench = Bench::new(Site::AnotherContact);
    let two = vec![Recipient { role: RecipientRole::To, address: ADA.1.into() }, Recipient { role: RecipientRole::To, address: "bo-sample".into() }];
    let refusal = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), two.clone()).unwrap_err();
    assert_eq!(refusal.word, words::NO_SWEEPS);
    assert!(refusal.why.contains(keys::SWEEPS.as_str()), "{refusal:?}");
    assert_eq!(bench.pressed(), 0);
    bench.settings.insert(keys::SWEEPS, core_pack_api::decls::setting::Value::Bool(true));
    let encoded: Encoded = bench.run(&verbs::ENCODE, &bench.request("send", "send 2", THREAD, WORDS), two).unwrap();
    assert_eq!((encoded, bench.pressed()), (Encoded::Leaving, 1));
}

/// Sentence 4's filler half, and HIGH body.rs:282 (D): the pull hands on ONLY the messages of other members (id,
/// profile key, words): no row of the look, no value of the message box, nothing of a row the box marked secret;
/// decoded, one event per message of another member; the same page gives the same events.
#[test]
fn a_pull_hands_on_only_the_messages_of_other_members_and_they_decode_the_same_twice() {
    let mut bench = Bench::new(Site::Shows);
    *bench.core.composer.borrow_mut() = Some("a draft not sent".into());
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    assert_eq!(pulled.cursor.as_deref(), Some("urn:li:msg:1"), "the cursor is the id of the last message handed on: LinkedIn's own, not the member's own turn after it");
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).expect("the pulled bytes are the allowlist's form");
    assert_eq!(page.messages.iter().map(|m| (m.from.as_str(), m.text.as_str())).collect::<Vec<_>>(), vec![(ADA.1, "Are you free on Thursday?")]);
    for kept_out in [A_SECRET, "a draft not sent", "Search", "linkedin.com", ME.1] {
        assert!(!pulled.bytes.windows(kept_out.len()).any(|w| w == kept_out.as_bytes()), "{kept_out} is not handed on");
    }
    let request = DecodeRequest { identity: id("identity"), bytes: pulled.bytes };
    let decoded: Decoded = bench.run(&verbs::DECODE, &request, Vec::new()).unwrap();
    assert_eq!(decoded.events.iter().map(|e| (e.thread.as_str(), e.from.as_str(), e.text.as_str())).collect::<Vec<_>>(), vec![(THREAD, ADA.1, "Are you free on Thursday?")], "the seat's own turn is no event");
    let again: Decoded = bench.run(&verbs::DECODE, &request, Vec::new()).unwrap();
    assert_eq!(decoded.events.iter().map(|e| &e.id).collect::<Vec<_>>(), again.events.iter().map(|e| &e.id).collect::<Vec<_>>());
}

/// The reading's MED body.rs:292 and :296: the pull takes LinkedIn's own ids where the box attributes the rows; where
/// it reads the page's text, a display name that two members of the conversation share binds no message to either.
#[test]
fn a_pull_takes_linkedins_own_ids_and_a_display_name_two_members_share_names_nobody() {
    let mut bench = Bench::new(Site::Shows);
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
    assert_eq!(page.messages.iter().map(|m| (m.id.as_str(), m.from.as_str())).collect::<Vec<_>>(), vec![("urn:li:msg:1", ADA.1)]);
    let members = vec![("Ada Example".to_string(), "ada-example".to_string()), ("Ada Example".to_string(), "ada-example-2".to_string()), ("Bo Sample".to_string(), "bo-sample".to_string())];
    let index = body::member_index(&members);
    assert_eq!((index.get("ada example"), index.get("bo sample")), (Some(&None), Some(&Some("bo-sample".to_string()))));
}

/// HIGH body.rs:130 (A3), the entry's half: a seat taken back is UNBOUND at the same key with its moment (a put,
/// which travels), not deleted; a send and a pull for it are refused as for no seat. Two machines: `tests/`.
#[test]
fn a_seat_taken_back_is_unbound_at_its_key_and_a_send_and_a_pull_find_no_seat() {
    let mut bench = Bench::new(Site::Shows);
    let unset: SeatUnset = bench.run(&verbs::SEAT_UNSET, &SeatUnsetArgs { identity: id("identity") }, Vec::new()).unwrap();
    assert!(unset.removed);
    let row: SeatRow = bench.core.store.snapshot().get(&seat_key(&owner().id, &id("identity"))).expect("the row stays at its key").read_in_form().unwrap();
    assert_eq!((row.seat, row.unbound_at.is_some()), (id("seat"), true));
    assert_eq!(bench.send("send 1").unwrap_err().word, words::NO_SEAT);
    assert_eq!(bench.act(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap_err().word, words::NO_SEAT);
    assert_eq!((bench.typed(), bench.pressed()), (0, 0));
}
