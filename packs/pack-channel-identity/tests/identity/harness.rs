//! The set-up the tests share: a rooted vault with the identity pack, the notes pack (a note stands for a thread:
//! any row the caller is shown) and the test provider, a small pack that fills `identity.provider` and counts in
//! rows of its own how often it was asked to make or release an address.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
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

pub struct Provider(Declaration, Provides);

pub fn provider(provides: Provides) -> (Declaration, Provider) {
    let mut d = Declaration::new(PROVIDER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MADE, MADE, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let entry = |last: &str| Name::parse(&format!("mailboxes.{last}")).expect("a name under the pack's own");
    let write = |last: &str, input, output, operation| VerbDecl::write(entry(last), input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]).filling(port::PROVIDER, operation);
    d.verbs = vec![
        VerbDecl::read(entry("describe"), form::NOTHING, form::DESCRIBED).filling(port::PROVIDER, port::DESCRIBE),
        write("provision", form::PROVISION_REQUEST, form::PROVISIONED, port::PROVISION),
        VerbDecl::read(entry("prove"), form::PROVE_REQUEST, form::PROVED).filling(port::PROVIDER, port::PROVE),
        write("release", form::RELEASE_REQUEST, form::RELEASED, port::RELEASE),
        VerbDecl::read(entry("signals"), form::SIGNALS_REQUEST, form::SIGNALS_SEEN).filling(port::PROVIDER, port::SIGNALS),
    ];
    d.ports_filled = vec![port::PROVIDER];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), Provider(d, provides))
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        match name.as_str() {
            "mailboxes.describe" => out(&Described { platform: EMAIL, shapes: vec![AddressShape::OwnAddress], rotates: false, price_minor: None, currency: None }, Batch::new()),
            "mailboxes.provision" => {
                let asked: ProvisionRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let login = login_handle(&asked.address);
                // Under a key it holds a row for it makes nothing again and answers from that row.
                if view.get(&made_key(asked.key)).is_some() {
                    return out(&Provisioned::Held { login: Some(login) }, Batch::new());
                }
                let batch = counted(view, cx, "provisions", Batch::new().put(Draft::of(made_key(asked.key), MADE, cx.place, &login)));
                out(&if self.1 == Provides::AtOnce { Provisioned::Held { login: Some(login) } } else { Provisioned::Unknown }, batch)
            }
            "mailboxes.prove" => {
                let asked: ProveRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let made = view.get(&made_key(asked.key)).and_then(|row| row.read::<Id>());
                out(&made.map_or(Proved::CannotTell, |login| Proved::Held { login: Some(login) }), Batch::new())
            }
            "mailboxes.release" => out(&Released::Done, counted(view, cx, "releases", Batch::new())),
            _ => out(&SignalsSeen { signals: Vec::new() }, Batch::new()),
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
    let (provider_declaration, provider_body) = provider(provides);
    let build = Build::default()
        .with_pack(pack_channel_identity::declaration(), pack_channel_identity::body())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(provider_declaration.clone(), provider_body);
    let mut vault = Vault::open(build);
    for declaration in [pack_channel_identity::declaration(), pack_notes::declaration(), provider_declaration] {
        vault.install(&declaration);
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
    let note: pack_notes::forms::PutOutput = vault.done_by(who.map(|who| who.key), pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: words.into() }, home());
    record_key(RecordId(note.note))
}

/// A call of a verb of the pack at home that ends done.
pub fn call<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> O {
    vault.done_by(who.map(|who| who.key), verb, args, home())
}

/// The refusal of a call of a verb of the pack at home.
pub fn refusal<T: Serialize>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> Refusal {
    let answer = match who {
        Some(who) => vault.call_as(&who.key, verb, args, home()),
        None => vault.owner_answer(verb, args, home()),
    };
    proofs_host::refused(answer)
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

/// One address as `identity.read` gives it to `who` at home.
pub fn address(vault: &mut Vault, who: Option<&LetIn>, identity: Id) -> Option<AddressSeen> {
    match call(vault, who, verbs::READ, &ReadArgs::Address { identity }) {
        ReadAnswer::Addresses(mut rows) => rows.pop(),
        other => panic!("an address is answered as addresses: {other:?}"),
    }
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

/// How often the provider was asked to make (`provisions`) or to release (`releases`) an address.
pub fn provider_count(vault: &mut Vault, what: &str) -> u64 {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(key, _)| key == &count_key(what)).and_then(|(_, row)| row.read::<u64>()).unwrap_or(0)
}
