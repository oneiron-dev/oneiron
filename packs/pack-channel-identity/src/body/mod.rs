//! The compiled body of the identity pack. Every entry is called by the Gate with one context, a view and the
//! input's arguments, and answers with output bytes and a batch. The power was judged before it runs; the body
//! judges none. It cuts every row of its own tables to the call's place: a row out of reach is a row not there.

mod address;
mod select;

use crate::address_form::{AddressKey, check_row_names};
use crate::declaration::declaration;
use crate::forms::{AddressRow, PassportRow, SignalRow, SignalSort};
use crate::standing::{Marks, SignalCounts, Standing, Warmup, standing_of};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

const PURPOSE_ADDRESS: Purpose = Purpose::new("identity.address_id");
const PURPOSE_OWN_ADDRESS: Purpose = Purpose::new("identity.own_address_id");
const PURPOSE_MAKE: Purpose = Purpose::new("identity.make_key");
const PURPOSE_PASSPORT: Purpose = Purpose::new("identity.passport_key");
const PURPOSE_SIGNAL: Purpose = Purpose::new("identity.signal_key");

/// The id of an account a person binds: the fingerprint of its platform and address in their normal form.
/// Another pack makes the same id from the same two texts.
pub fn address_id(platform: &str, address: &str) -> Id {
    let key = AddressKey::of(platform, address);
    Id::of(PURPOSE_ADDRESS, &[key.platform().as_bytes(), key.address().as_bytes()])
}

/// The id of an address of the vault's own: the fingerprint of who it speaks for and of the key it was asked
/// under, never of its text. It is the id of that giving of the address: another holder's is another id.
pub fn own_address_id(speaks_for: Id, key: Id) -> Id {
    Id::of(PURPOSE_OWN_ADDRESS, &[speaks_for.as_bytes(), key.as_bytes()])
}

/// The key one make of an address is asked under at its provider: of the address's id and the asking act's key,
/// so no two addresses share one and a make after a release is another make.
pub fn make_key(identity: Id, key: Id) -> Id {
    Id::of(PURPOSE_MAKE, &[identity.as_bytes(), key.as_bytes()])
}

/// The local part a provider derives for an address it is asked to make without a name: `mail-` and the first
/// 16 bytes of the address's id in hex (the rule the mailbox provider's page publishes; 32 hex digits stay
/// inside the 64 bytes of a local part).
pub fn derived_local_part(identity: Id) -> String {
    format!("mail-{}", core_pack_api::base::hex::encode(&identity.as_bytes()[..16]))
}

/// Whether the row holds the address its own key is made from: an account's id from its text, an address of the
/// vault's own from its holder and the key it was born under. A provider is asked about no other row.
pub(crate) fn is_its_own_rows(identity: Id, row: &AddressRow) -> bool {
    match row.born_under {
        Some(key) if row.life.shape.is_vault_held() => own_address_id(row.speaks_for, key) == identity,
        _ => !row.life.shape.is_vault_held() && address_id(row.platform.as_str(), &row.address) == identity,
    }
}

/// The key of an address's row: its id.
pub fn address_key(identity: Id) -> RowKey {
    RowKey::by_id(kinds::ADDRESS, identity)
}

/// The key of a thread's passport: one row per thread, made from the thread's own key.
pub fn passport_key(thread: &RowKey) -> RowKey {
    RowKey::by_id(kinds::PASSPORT, Id::of(PURPOSE_PASSPORT, &[thread.table.as_str().as_bytes(), &thread.key]))
}

/// The prefix of an address's signals: its stored id, then `/`, so they go with the address.
fn signal_prefix(identity: Id) -> Vec<u8> {
    [identity.to_stored().as_slice(), b"/"].concat()
}

/// The key of one signal: one of a sort per row it was seen on, so a repeat writes the same row.
fn signal_key(identity: Id, sort: SignalSort, about: &RowKey) -> RowKey {
    let seen = Id::of(PURPOSE_SIGNAL, &[&[sort as u8], about.table.as_str().as_bytes(), &about.key]);
    RowKey::new(kinds::SIGNAL, [signal_prefix(identity), seen.to_stored().to_vec()].concat())
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

fn unreadable(what: &str) -> Refusal {
    refuse(words::UNREADABLE, format!("{what} does not read as its form"))
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

/// The arguments of `identity.select`, whole or with its LAST field left out: a caller that knows no
/// relationship writes the thread and the platform alone, and that reads as no relationship named. Bytes cut
/// anywhere else, and bytes with anything after the last field, do not read.
fn select_args(bytes: &[u8]) -> Result<crate::forms::SelectArgs, Refusal> {
    let exactly = |bytes: &[u8]| match postcard::take_from_bytes::<crate::forms::SelectArgs>(bytes) {
        Ok((args, [])) => Ok(args),
        Ok(_) => Err(postcard::Error::DeserializeBadEncoding),
        Err(error) => Err(error),
    };
    match exactly(bytes) {
        Err(postcard::Error::DeserializeUnexpectedEnd) => exactly(&[bytes, &[0]].concat()),
        read => read,
    }
    .map_err(|_| unreadable("the selection"))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn done<T: Serialize>(output: &T, answer: Answer) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), ..answer })
}

/// A moment of the act in seconds, the unit of `identity.release.hold` and of an address's life.
fn secs(cx: &ActContext) -> u64 {
    cx.at.0 / 1000
}

/// The platform and the address in their normal form, inside the bounds of a row. A platform's name is written
/// in its normal form already (lower case, no space around it).
fn normal(platform: &Name, address: &str) -> Result<AddressKey, Refusal> {
    let key = AddressKey::of(platform.as_str(), address);
    if key.platform() != platform.as_str() {
        return Err(refuse(words::UNREADABLE, "the platform's name is not in its normal form (lower case, trimmed)"));
    }
    check_row_names(key.platform(), key.address()).map_err(|refusal| refuse(words::UNREADABLE, format!("the address is out of form: {}", refusal.word())))?;
    Ok(key)
}

/// One run of an entry: what the Gate handed it.
struct Run<'a> {
    decl: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

impl Run<'_> {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The proved writer of the act: a person, an agent, or the outside (the pack's own job).
    fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Outside });
        WriteContext { writer, at: self.cx.at }
    }

    /// A whole number of a Setting in force, or its declared default.
    fn int(&self, key: &Name) -> u64 {
        let default = || self.decl.keys.iter().find(|decl| &decl.name == key).and_then(|decl| decl.default.as_int());
        self.cx.settings.get(key).and_then(Value::as_int).or_else(default).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }

    /// One number of a map Setting in force; a missing or unreadable entry reads as the default's.
    fn of_map(&self, key: &Name, entry: &str, default: u64) -> u64 {
        self.cx.settings.get(key).and_then(Value::as_map).and_then(|map| map.get(entry)).and_then(Value::as_int).and_then(|n| u64::try_from(n).ok()).unwrap_or(default)
    }

    /// The row of an address when it lies inside the call's place; else it is not there for this caller.
    fn address(&self, identity: Id) -> Option<(Row, AddressRow)> {
        let row = self.view.get(&address_key(identity)).filter(|row| row.place.is_inside(&self.cx.place))?;
        let body = row.read_in_form::<AddressRow>().ok()?;
        Some((row, body))
    }

    fn address_or_refuse(&self, identity: Id) -> Result<(Row, AddressRow), Refusal> {
        self.address(identity).ok_or_else(|| refuse(words::NO_SUCH_ADDRESS, "no address stands under that id here"))
    }

    /// Every address row the view gives, wherever it stands.
    fn every_address(&self) -> Vec<(Id, Row, AddressRow)> {
        let rows = self.view.scan(&kinds::ADDRESS, &[]);
        rows.into_iter().filter_map(|(key, row)| Some((Id::from_stored(&key)?, row.read_in_form::<AddressRow>().ok()?, row))).map(|(id, body, row)| (id, row, body)).collect()
    }

    /// Every address inside the call's place.
    fn addresses(&self) -> Vec<(Id, AddressRow)> {
        self.every_address().into_iter().filter(|(_, row, _)| row.place.is_inside(&self.cx.place)).map(|(id, _, body)| (id, body)).collect()
    }

    /// The passport of a thread, when this reader is shown it (the view gives it to who reads the thread).
    fn passport(&self, thread: &RowKey) -> Option<(Row, PassportRow)> {
        let row = self.view.get(&passport_key(thread)).filter(|row| row.place.is_inside(&self.cx.place))?;
        let body = row.read_in_form::<PassportRow>().ok()?;
        Some((row, body))
    }

    fn signals(&self, identity: Id) -> Vec<SignalRow> {
        self.view.scan(&kinds::SIGNAL, &signal_prefix(identity)).into_iter().filter_map(|(_, row)| row.read_in_form::<SignalRow>().ok()).collect()
    }

    /// The standing of an address, from its signal rows and the two Settings; `and` is a signal this act adds.
    fn standing(&self, identity: Id, and: Option<SignalSort>) -> Standing {
        let mut counts = SignalCounts::default();
        for sort in self.signals(identity).into_iter().map(|signal| signal.sort).chain(and) {
            match sort {
                SignalSort::Delivery => counts.deliveries += 1,
                SignalSort::Bounce => counts.bounces += 1,
                SignalSort::Complaint => counts.complaints += 1,
                SignalSort::Reply => counts.replies += 1,
            }
        }
        let (m, w) = (Marks::DEFAULT, Warmup::DEFAULT);
        let mark = |entry, default| self.of_map(&keys::STANDING_MARKS, entry, default);
        let warm = |entry, default| self.of_map(&keys::STANDING_WARMUP, entry, default);
        let marks = Marks {
            complaints_constrained: mark("complaints_constrained", m.complaints_constrained),
            bounces_constrained: mark("bounces_constrained", m.bounces_constrained),
            complaints_degraded: mark("complaints_degraded", m.complaints_degraded),
            bounces_degraded: mark("bounces_degraded", m.bounces_degraded),
        };
        let warmup = Warmup {
            warming_deliveries: warm("warming_deliveries", w.warming_deliveries),
            warming_replies: warm("warming_replies", w.warming_replies),
            good_deliveries: warm("good_deliveries", w.good_deliveries),
            good_replies: warm("good_replies", w.good_replies),
        };
        standing_of(counts, marks, warmup)
    }
}

pub struct IdentityBody(Declaration);

impl IdentityBody {
    pub fn new() -> IdentityBody {
        IdentityBody(declaration())
    }
}

impl Default for IdentityBody {
    fn default() -> IdentityBody {
        IdentityBody::new()
    }
}

impl CompiledBody for IdentityBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let run = Run { decl: &self.0, cx, view, core };
        // The job's verb: run only as the pack's own act, with the core's frame of the row its firing is about.
        // A call by hand, whoever holds the power, is told that there is no such entry.
        if name == &verbs::SETTLE {
            if !cx.is_own_act_of(&crate::PACK) {
                return Err(refuse(words::NO_SUCH_ENTRY, format!("{name} is the pack's own job: no call by hand reaches it")));
            }
            return run.settle(core_pack_api::armed_about(input)?);
        }
        // The entry that hears: the core's own frame, and only as the pack's own act (it reads at the vault's level).
        if name == &verbs::HEARD {
            if !cx.is_own_act_of(&crate::PACK) {
                return Err(refuse(words::NO_SUCH_ENTRY, format!("{name} is the pack's own entry: no call by hand reaches it")));
            }
            return run.heard(input);
        }
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the identity pack has no entry {name}")))?;
        let read = read_input(verb, &cx.place, input)?;
        let args = read.args;
        match name {
            n if n == &verbs::SELECT => run.select(select_args(&args)?, read.place),
            n if n == &verbs::READ => run.read(decode(&args, "the read")?, false),
            n if n == &verbs::READ_OWN => run.read(decode(&args, "the read")?, true),
            n if n == &verbs::PIN => run.pin(decode(&args, "the pin")?, false),
            n if n == &verbs::REPIN => run.pin(decode(&args, "the pin")?, true),
            n if n == &verbs::BIND => run.bind(decode(&args, "the binding")?),
            n if n == &verbs::UNBIND => run.unbind(decode(&args, "the address")?),
            n if n == &verbs::REQUEST => run.request(decode(&args, "the request")?),
            n if n == &verbs::RESERVE => run.reserve(decode(&args, "the reservation")?),
            n if n == &verbs::OPEN_MAKE => run.open_make(decode(&args, "the address")?),
            n if n == &verbs::MAKE => run.make(decode(&args, "the address")?),
            n if n == &verbs::WITHDRAW => run.withdraw(decode(&args, "the address")?),
            n if n == &verbs::RELEASE => run.release(decode(&args, "the address")?),
            n if n == &verbs::SIGNAL => run.note_signal(decode(&args, "the signal")?),
            n if n == &verbs::MAKE_TOLD => run.make_told(decode(&args, "the provider's telling")?),
            _ => Err(refuse(words::NO_SUCH_ENTRY, format!("the identity pack has no entry {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
