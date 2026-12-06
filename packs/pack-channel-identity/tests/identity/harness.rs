//! The set-up the tests share: a rooted vault with the identity pack, the notes pack (a note stands for a thread:
//! any row the caller is shown) and the test provider, a small pack that fills `identity.provider` and counts in
//! rows of its own how often it was asked to make or release an address. It answers as the mailbox provider's
//! names page says a filler does: its make is a send with no way back, it answers a reference of its own (its
//! instance and its account, no secret), its `prove` answers "held" only when it is handed that reference back,
//! and it offers no release, as the mailbox provider does today (a read entry that refuses with
//! `identity.not_offered`); a test of what a release hands over opens one that closes accounts
//! ([`open_releasing`]). It takes the name it is asked for (the mailbox provider itself derives the local part:
//! that door is `real_filler.rs`).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version};
use pack_channel_identity::forms::{names as form, *};
use pack_channel_identity::{address_id, port, verbs};
use proofs_host::{Build, LetIn, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const PROVIDER: Name = Name::new("mailboxes");
pub const MADE: Name = Name::new("mailboxes.made");
const EFFECT: Name = Name::new("mailboxes.made_rows");
const UNREADABLE: Name = Name::new("mailboxes.unreadable");
pub const EMAIL: Name = Name::new("email");

/// How the test provider answers `provision`.
#[derive(Clone, Copy, PartialEq)]
pub enum Provides {
    /// It holds the address at once.
    AtOnce,
    /// It makes the address and its answer is lost on the way: `prove` then says it is held.
    WithNoAnswer,
    /// It names a price for an address.
    Priced,
    /// It names no price at first and names one from [`PRICED_FROM_MS`] on.
    PricedLater,
    /// Its make's answer is lost and its `prove` can never tell what became of it.
    NeverTells,
    /// It makes the address and answers bytes that are not the port's form.
    AnswersUnreadably,
    /// Its make makes nothing, and its own act says so later (`identity.provider.make_told`).
    NothingAndTellsSo,
    /// Its make's answer is lost, and its own act says later that the address was made.
    LaterAndTellsSo,
    /// It holds the address at once, and its `prove` can tell that a request under a key never arrived (the
    /// mailbox provider cannot: a query that finds no account is no proof for it).
    AtOnceAndProvesNotHeld,
}

/// The provider's own job, armed for one make whose answer nobody got: it tells the identity pack what became of it.
const TELL: Name = Name::new("mailboxes.tell");
/// The provider is shown one signal for an address (as its server's report would show it): it keeps it in a row
/// and its own job tells the identity pack.
pub const SAW: Name = Name::new("mailboxes.saw");
const TELL_SIGNAL: Name = Name::new("mailboxes.tell_signal");
/// The moment from which the provider of the mode `PricedLater` names a price.
pub const PRICED_FROM_MS: u64 = 1_000_000;
/// After how long the provider knows that its make made nothing.
pub const TELLS_AFTER_MS: u64 = 5_000;

/// The provider's reference to what it made under a request's key: its instance and its account. No secret, and
/// no word of the address.
pub fn reference_of(key: Id) -> Vec<u8> {
    format!("mailboxes.example.net/account-{}", key.short()).into_bytes()
}

/// The row the provider keeps per request key: the handle of the login it made for the address.
pub fn made_key(key: Id) -> RowKey {
    RowKey::by_id(MADE, key)
}

/// The key of the provider's count of `provision` calls, and of `release` calls.
pub fn count_key(what: &str) -> RowKey {
    RowKey::new(MADE, what.as_bytes().to_vec())
}

/// A handle of a kept login, visibly made up: an id, never a value.
pub fn login_handle(of: &str) -> Id {
    Id::of(Purpose::new("tests.stand_in_login_handle"), &[of.as_bytes()])
}

/// The pack, how it answers `provision`, and whether it closes an account at a release (the mailbox provider's
/// server closes none: that is how this one answers unless a test says otherwise).
pub struct Provider(Declaration, Provides, bool);

pub fn provider(provides: Provides, releases: bool) -> (Declaration, Provider) {
    let mut d = Declaration::new(PROVIDER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MADE, MADE, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let entry = |last: &str| Name::parse(&format!("mailboxes.{last}")).expect("a name under the pack's own");
    // A mailbox made has no way back: the make is a send, one-way, as the mailbox provider declares its own.
    let make = VerbDecl::write(entry("provision"), form::PROVISION_REQUEST, form::PROVISIONED, classes::OUTBOUND_SEND, Undo::OneWay, &[EFFECT]).filling(port::PROVIDER, port::PROVISION);
    let release = if !releases {
        VerbDecl::read(entry("release"), form::RELEASE_REQUEST, form::RELEASED).filling(port::PROVIDER, port::RELEASE)
    } else {
        VerbDecl::write(entry("release"), form::RELEASE_REQUEST, form::RELEASED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]).filling(port::PROVIDER, port::RELEASE)
    };
    d.verbs = vec![
        VerbDecl::read(entry("describe"), form::NOTHING, form::DESCRIBED).filling(port::PROVIDER, port::DESCRIBE),
        make,
        // The commit of a `provision` alone, as it stands at the provider in the moment before the caller's own
        // batch lands: a fill is reached by no call by hand, so a test that needs that moment calls this.
        VerbDecl::write(entry("provision_committed"), form::PROVISION_REQUEST, form::PROVISIONED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]),
        VerbDecl::read(entry("prove"), form::PROVE_REQUEST, form::PROVED).filling(port::PROVIDER, port::PROVE),
        release,
        VerbDecl::read(entry("signals"), form::SIGNALS_REQUEST, form::SIGNALS_SEEN).filling(port::PROVIDER, port::SIGNALS),
        VerbDecl::write(TELL, form::ARMED, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]).calling(port::PROVIDER, port::MAKE_TOLD),
        VerbDecl::write(SAW, form::SIGNAL_ARGS, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]),
        VerbDecl::write(TELL_SIGNAL, form::ARMED, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]).calling(port::PROVIDER, port::SIGNAL_TOLD),
    ];
    d.jobs = vec![JobDecl::new(TELL, When::PerArming).at_its_subject().under_power(TELL), JobDecl::new(TELL_SIGNAL, When::PerArming).at_its_subject().under_power(TELL_SIGNAL)];
    d.ports_filled = vec![port::PROVIDER];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), Provider(d, provides, releases))
}

/// A firing of a job armed for a row whose key is a request's key: the pack tells the identity pack what became of
/// the make under it, as a provider's outcome entry does: a fill of the identity pack's own operation.
fn tell(core: &dyn CoreCalls, input: &[u8], made: bool) -> Result<Answer, Refusal> {
    let key = Id::from_stored(&core_pack_api::armed_about(input)?.key).ok_or_else(|| Refusal::new(UNREADABLE, "the armed row's key is no id"))?;
    let told = MakeTold { key, made, reason: if made { String::new() } else { "unavailable".into() } };
    let to = PortCall::new(port::PROVIDER, port::MAKE_TOLD).filled_by(pack_channel_identity::PACK);
    match core.call_port(&to, &postcard::to_allocvec(&told).expect("plain data"), None) {
        PortAnswer::Refused(refusal) => Err(refusal),
        PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
        _ => Ok(Answer::default()),
    }
}

/// A pack that provides no address: handed a request's key, its own job tells the identity pack that the make
/// under it made nothing. It must not be heard.
pub const MEDDLER: Name = Name::new("meddler");
pub const MEDDLER_NOTE: Name = Name::new("meddler.note");
const MEDDLER_TELL: Name = Name::new("meddler.tell");
const MEDDLER_KEY: Name = Name::new("meddler.key");
const MEDDLER_EFFECT: Name = Name::new("meddler.key_rows");
const MEDDLER_UNREADABLE: Name = Name::new("meddler.unreadable");

pub struct Meddler(Declaration);

pub fn meddler() -> (Declaration, Meddler) {
    let mut d = Declaration::new(MEDDLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MEDDLER_KEY, MEDDLER_KEY, Shape::Table)];
    d.effects = vec![EffectDecl { name: MEDDLER_EFFECT, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(MEDDLER_NOTE, form::ADDRESS_REF, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[MEDDLER_EFFECT]),
        VerbDecl::write(MEDDLER_TELL, form::ARMED, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[MEDDLER_EFFECT]).calling(port::PROVIDER, port::MAKE_TOLD),
    ];
    d.jobs = vec![JobDecl::new(MEDDLER_TELL, When::PerArming).at_its_subject().under_power(MEDDLER_TELL)];
    d.grant_asked.powers = [MEDDLER_TELL].into_iter().collect();
    d.words.error_words = vec![MEDDLER_UNREADABLE];
    (d.clone(), Meddler(d))
}

impl CompiledBody for Meddler {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &MEDDLER_TELL {
            return tell(core, input, false);
        }
        // `meddler.note`: the key it is handed (in the form of an address's reference), kept in a row its job is armed for.
        let unreadable = || Refusal::new(MEDDLER_UNREADABLE, "the key does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let key = postcard::from_bytes::<AddressRef>(&args).map_err(|_| unreadable())?.identity;
        let row = RowKey::by_id(MEDDLER_KEY, key);
        Ok(Answer { batch: Batch::new().put(Draft::of(row.clone(), MEDDLER_KEY, cx.place, &key)), ..Answer::default() }.arming(MEDDLER_TELL, row, cx.at))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn out<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() })
}

/// One more in the count row `what`.
fn counted(view: &dyn View, cx: &ActContext, what: &str, batch: Batch) -> Batch {
    let key = count_key(what);
    let before = view.get(&key);
    let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
    batch.expect(key.clone(), before.map_or(Expected::Absent, |row| Expected::Version(row.version()))).put(Draft::of(key, MADE, cx.place, &count))
}

impl CompiledBody for Provider {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as the port's form"));
        // Its own job: it tells the identity pack what became of the make under this key.
        if name == &TELL {
            return tell(core, input, self.1 == Provides::LaterAndTellsSo);
        }
        // Its own job: it tells the identity pack the signal it keeps in the row the firing is about.
        if name == &TELL_SIGNAL {
            let seen: SignalArgs = view.get(&core_pack_api::armed_about(input)?).and_then(|row| row.read()).ok_or_else(unreadable)?;
            let to = PortCall::new(port::PROVIDER, port::SIGNAL_TOLD).filled_by(pack_channel_identity::PACK);
            return match core.call_port(&to, &postcard::to_allocvec(&seen).expect("plain data"), None) {
                PortAnswer::Refused(refusal) => Err(refusal),
                PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                _ => Ok(Answer::default()),
            };
        }
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        match name.as_str() {
            "mailboxes.saw" => {
                let seen: SignalArgs = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let row = RowKey::new(MADE, [b"saw/".as_slice(), &request].concat());
                Ok(Answer { batch: Batch::new().put(Draft::of(row.clone(), MADE, cx.place, &seen)), ..Answer::default() }.arming(TELL_SIGNAL, row, cx.at))
            }
            "mailboxes.describe" => {
                let price = (self.1 == Provides::Priced || (self.1 == Provides::PricedLater && cx.at.0 >= PRICED_FROM_MS)).then_some(500);
                out(&Described { platform: EMAIL, shapes: vec![AddressShape::OwnAddress], rotates: false, price_minor: price, currency: price.map(|_| "EUR".to_owned()) }, Batch::new())
            }
            "mailboxes.provision" | "mailboxes.provision_committed" => {
                let asked: ProvisionRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let (login, reference) = (login_handle(&asked.address), reference_of(asked.key));
                // Under a key it holds a row for it makes nothing again and answers from that row.
                // Every call is counted (`attempts`), whatever its key; a make (`provisions`) once per key.
                if view.get(&made_key(asked.key)).is_some() {
                    return out(&Provisioned::Held { login: Some(login), reference }, counted(view, cx, "attempts", Batch::new()));
                }
                let batch = counted(view, cx, "attempts", counted(view, cx, "provisions", Batch::new().put(Draft::of(made_key(asked.key), MADE, cx.place, &login))));
                match self.1 {
                    Provides::AtOnce | Provides::Priced | Provides::PricedLater | Provides::AtOnceAndProvesNotHeld => out(&Provisioned::Held { login: Some(login), reference }, batch),
                    Provides::WithNoAnswer | Provides::NeverTells => out(&Provisioned::Unknown { reference }, batch),
                    // Variant 0 (`Held`), a login that is none, and a reference said to be nine bytes long with none after it.
                    Provides::AnswersUnreadably => Ok(Answer { output: vec![0, 0, 9], batch, ..Answer::default() }),
                    Provides::NothingAndTellsSo | Provides::LaterAndTellsSo => Ok(Answer { output: postcard::to_allocvec(&Provisioned::Unknown { reference }).expect("plain data"), batch, ..Answer::default() }.arming(TELL, made_key(asked.key), Moment(cx.at.0 + TELLS_AFTER_MS))),
                }
            }
            "mailboxes.prove" => {
                let asked: ProveRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let made = view.get(&made_key(asked.key)).and_then(|row| row.read::<Id>()).filter(|_| self.1 != Provides::NothingAndTellsSo && self.1 != Provides::NeverTells);
                // Held only for the account it is handed the reference of: an empty or another reference proves nothing.
                let its_own = asked.reference == reference_of(asked.key);
                if self.1 == Provides::AtOnceAndProvesNotHeld && view.get(&made_key(asked.key)).is_none() {
                    return out(&Proved::NotHeld, Batch::new());
                }
                out(&made.filter(|_| its_own).map_or(Proved::CannotTell, |login| Proved::Held { login: Some(login), reference: asked.reference }), Batch::new())
            }
            "mailboxes.release" if !self.2 => Err(Refusal::new(Name::new("identity.not_offered"), "this server closes no account")),
            "mailboxes.release" => {
                let asked: ReleaseRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                // What it was handed, kept for the test to compare with what it answered at the make.
                let handed = count_key("released_with");
                out(&Released::Done, counted(view, cx, "releases", Batch::new().put(Draft::of(handed, MADE, cx.place, &asked.reference))))
            }
            "mailboxes.signals" => out(&SignalsSeen { signals: Vec::new() }, Batch::new()),
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A world of the vault for content, and another one beside it.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("tests.identity"), &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("tests.identity"), &[b"elsewhere"]))
}

/// A rooted vault with the identity pack, the notes pack and the test provider, each installed with the core's
/// verb and one tick.
pub fn open(provides: Provides) -> Vault {
    open_beside(provides, None, false)
}

/// [`open`], with a test provider that closes the account at a release and answers that it is done.
pub fn open_releasing(provides: Provides) -> Vault {
    open_beside(provides, None, true)
}

/// [`open`], with the pack `meddler` installed beside the three.
pub fn open_beside_a_meddler(provides: Provides) -> Vault {
    open_beside(provides, Some(false), false)
}

/// [`open`], with the pack `rearm` installed beside the three.
pub fn open_beside_rearm() -> Vault {
    open_beside(Provides::AtOnce, Some(true), false)
}

/// A pack whose armed job arms itself again for the moment of its own firing: today's truth of the core (need
/// CHID-N3) is tried with it. Its one row counts its firings.
pub const REARM_START: Name = Name::new("rearm.start");
const REARM_STEP: Name = Name::new("rearm.step");
const REARM_COUNT: Name = Name::new("rearm.count");
const REARM_EFFECT: Name = Name::new("rearm.count_rows");
pub const REARM_DUE_AFTER_MS: u64 = 1_000;

fn rearm_key() -> RowKey {
    RowKey::new(REARM_COUNT, b"count".to_vec())
}

pub struct Rearm(Declaration);

pub fn rearm() -> (Declaration, Rearm) {
    let mut d = Declaration::new(Name::new("rearm"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REARM_COUNT, REARM_COUNT, Shape::Table)];
    d.effects = vec![EffectDecl { name: REARM_EFFECT, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(REARM_START, form::NOTHING, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[REARM_EFFECT]),
        VerbDecl::write(REARM_STEP, form::ARMED, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[REARM_EFFECT]),
    ];
    d.jobs = vec![JobDecl::new(REARM_STEP, When::PerArming).at_its_subject().under_power(REARM_STEP)];
    d.grant_asked.powers = [REARM_STEP].into_iter().collect();
    (d.clone(), Rearm(d))
}

impl CompiledBody for Rearm {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let counted = |count: u64| Answer { batch: Batch::new().put(Draft::of(rearm_key(), REARM_COUNT, cx.place, &count)), ..Answer::default() };
        match (name == &REARM_START, view.get(&rearm_key()).and_then(|row| row.read::<u64>())) {
            // The start: the row, and the job armed for a moment to come.
            (true, _) => Ok(counted(0).arming(REARM_STEP, rearm_key(), Moment(cx.at.0 + REARM_DUE_AFTER_MS))),
            // The first firing counts itself and arms the job again for the moment of this firing.
            (false, Some(0)) => Ok(counted(1).arming(REARM_STEP, rearm_key(), cx.at)),
            (false, Some(fired)) => Ok(counted(fired + 1)),
            (false, None) => Ok(Answer::default()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// How often the job of the pack `rearm` fired.
pub fn rearm_fired(vault: &mut Vault) -> u64 {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, _)| key == &rearm_key()).and_then(|(_, row)| row.read::<u64>()).unwrap_or(0)
}

/// `beside`: none, the pack `meddler` (false) or the pack `rearm` (true).
fn open_beside(provides: Provides, beside: Option<bool>, releases: bool) -> Vault {
    let (provider_declaration, provider_body) = provider(provides, releases);
    let mut build = Build::default()
        .with_pack(pack_channel_identity::declaration(), pack_channel_identity::body())
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(provider_declaration.clone(), provider_body);
    let mut declarations = vec![pack_channel_identity::declaration(), proofs_test_client::declaration(), provider_declaration];
    match beside {
        Some(false) => {
            let (declaration, body) = meddler();
            build = build.with_pack(declaration.clone(), body);
            declarations.push(declaration);
        }
        Some(true) => {
            let (declaration, body) = rearm();
            build = build.with_pack(declaration.clone(), body);
            declarations.push(declaration);
        }
        None => {}
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

pub fn id_of(person: &LetIn) -> Id {
    Holder::person(person.person).id
}

pub fn owner_id(vault: &mut Vault) -> Id {
    Holder::person(vault.owner_person()).id
}

/// A row that stands for a thread: a note `who` writes at home. Any row the caller is shown can be one.
pub fn thread(vault: &mut Vault, who: Option<&LetIn>, words: &str) -> RowKey {
    let note: proofs_test_client::forms::PutOutput = vault.done_by(who.map(|who| who.key), proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: words.into() }, home());
    record_key(RecordId(note.note))
}

/// A call of a verb of the pack at home that ends done.
pub fn call<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> O {
    let answer = vault.call(who.map(|who| who.key), verb.clone(), frame(&verb, args), home());
    postcard::from_bytes(&proofs_host::done(answer, &verb).0).expect("the answer reads as its form")
}

/// The frame of a call at home. `identity.select` reads its place from its frame, and the tests' threads are
/// rows at home, so its frame names home: the thread's own place. Every other verb acts at the call's place.
fn frame<T: Serialize>(verb: &Name, args: &T) -> ActInput {
    ActInput { place: (verb == &verbs::SELECT).then(home), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// The refusal of a call of a verb of the pack at home.
pub fn refusal<T: Serialize>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> Refusal {
    let frame = frame(&verb, args);
    proofs_host::refused(vault.call(who.map(|who| who.key), verb, frame, home()))
}

/// `who` binds an account they have; the answer's id is the address's.
pub fn bind(vault: &mut Vault, who: Option<&LetIn>, address: &str) -> Id {
    let changed: Changed = call(vault, who, verbs::BIND, &BindArgs { platform: EMAIL, address: address.into(), login: login_handle(address), facet: None });
    assert_eq!((changed.identity, changed.state), (address_id("email", address), StateSeen::Bound));
    changed.identity
}

pub fn request_for(speaks_for: Id, address: &str) -> RequestArgs {
    RequestArgs { provider: PROVIDER, platform: EMAIL, address: address.into(), shape: AddressShape::OwnAddress, face: Face::AgentNamedAddress, speaks_for, facet: None }
}

/// The read verb `who` holds at home: the Owner's read of every address, anyone else's read of their own.
pub fn read_verb(who: Option<&LetIn>) -> Name {
    if who.is_some() { verbs::READ_OWN } else { verbs::READ }
}

/// One address as `identity.read` (the Owner) or `identity.read.own` (anyone else) gives it to `who` at home.
pub fn address(vault: &mut Vault, who: Option<&LetIn>, identity: Id) -> Option<AddressSeen> {
    match call(vault, who, read_verb(who), &ReadArgs::Address { identity }) {
        ReadAnswer::Addresses(mut rows) => rows.pop(),
        other => panic!("an address is answered as addresses: {other:?}"),
    }
}

/// Every address `who` is given at home.
pub fn addresses(vault: &mut Vault, who: Option<&LetIn>) -> Vec<AddressSeen> {
    match call(vault, who, read_verb(who), &ReadArgs::Addresses) {
        ReadAnswer::Addresses(rows) => rows,
        other => panic!("addresses are answered as addresses: {other:?}"),
    }
}

/// The provider is shown one signal for an address; its own job tells the identity pack at the next tick.
pub fn provider_saw(vault: &mut Vault, identity: Id, sort: SignalSort, n: u8) {
    let seen = SignalArgs { identity, sort, about: RowKey::new(Name::new("tests.delivery"), vec![n]) };
    proofs_host::done(vault.owner_answer(SAW, &seen, home()), &SAW);
}

pub fn select(thread: &RowKey, relationship: Option<Relationship>) -> SelectArgs {
    SelectArgs { thread: thread.clone(), platform: EMAIL, relationship }
}

/// The rows of one table of the pack's, read from the closed store in their stored form; the vault is open again.
pub fn stored<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}

/// The reference the provider was handed at its last release.
pub fn released_with(vault: &mut Vault) -> Option<Vec<u8>> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, _)| key == &count_key("released_with")).and_then(|(_, row)| row.read::<Vec<u8>>())
}

/// How often the provider made an address (`provisions`), was called to make one under any key (`attempts`), or
/// was asked to release one (`releases`).
pub fn provider_count(vault: &mut Vault, what: &str) -> u64 {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, _)| key == &count_key(what)).and_then(|(_, row)| row.read::<u64>()).unwrap_or(0)
}
