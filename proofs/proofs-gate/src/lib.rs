//! H4, twin vaults, over the real Gate (design chapter 6, "The one test: twin vaults"; the reader rule NI-1: what a
//! reader may not read does not reach the reader and does not change what the reader gets).
//!
//! [`GateTwins`] is the one `impl proofs_harness::twin_vaults::Twins` over the Gate. One vault is made through
//! `open` and `call` ([`Vault`]); its folders are copied, so every twin starts from the same bytes, keys and ids.
//! After that the same acts go into every twin through `call` ([`GateTwins::in_every_twin`]) and hidden acts go
//! into the woven twin only ([`GateTwins::hidden`]). [`GateTwins::ask`] is the reader's call of one verb in each
//! twin, and [`Asked::leak`] says what the reader could tell apart.
//!
//! There are three twins, not two: `plain` and `control` get the same acts. An answer that differs between those
//! two is not a leak: the bench cannot make that answer twice, and the verb is "not driven".
//!
//! [`scene`] is the one weave the tests of this crate read: a reader, the rows the reader may read, and the hidden
//! acts. [`read_verbs`] is the list every test walks: it comes from the declarations.

pub mod plots;
pub mod scene;
mod vault;

pub use vault::{Vault, Who, at, declared_verbs, decode, done, done_as, encode, id, line_spec, vault_place};

use core_gate::core_body::part_a::memory::{self as memory_verbs, SeenRow, TableSelection};
use core_gate::{CallAnswer, Receipt};
use core_pack_api::VerbDecl;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_secret::{KeyHandle, Keystore};
use proofs_harness::twin_vaults::Twins;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// Every verb whose declared class is a read, with the pack that declares it (`core` for the core's own), by name.
pub fn read_verbs() -> Vec<(Name, VerbDecl)> {
    declared_verbs().into_values().filter(|(_, decl)| !decl.is_write()).collect()
}

/// Everything one vault handed back for one call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// How the call ended and what it answered with: the output of an applied act, the id of a held one, the word
    /// and the sentence of a refusal.
    pub answer: Vec<u8>,
    pub applied: bool,
    pub receipt: Option<Receipt>,
}

impl Told {
    pub fn of(answer: &CallAnswer) -> Told {
        match answer {
            CallAnswer::Done { output, receipt } => Told { answer: [b"applied:".as_slice(), output].concat(), applied: true, receipt: Some(receipt.clone()) },
            CallAnswer::Held { held, receipt } => Told { answer: format!("held:{held:?}").into_bytes(), applied: false, receipt: Some(receipt.clone()) },
            CallAnswer::Refused { refusal, receipt } => {
                Told { answer: format!("refused:{}:{}", refusal.word, refusal.why).into_bytes(), applied: false, receipt: receipt.clone() }
            }
        }
    }

    /// Every byte the caller got: the answer, then the receipt in its stored form.
    pub fn bytes(&self) -> Vec<u8> {
        [self.answer.clone(), encode(&self.receipt)].concat()
    }
}

/// The fields of a receipt that two vaults filled differently, by name.
pub fn receipt_fields_that_differ(a: &Receipt, b: &Receipt) -> Vec<&'static str> {
    let fields = [
        ("id", a.id == b.id),
        ("call", a.call == b.call),
        ("verb", a.verb == b.verb),
        ("actor", a.actor == b.actor),
        ("for_whom", a.for_whom == b.for_whom),
        ("place", a.place == b.place),
        ("at", a.at == b.at),
        ("machine", a.machine == b.machine),
        ("under", a.under == b.under),
        ("end", a.end == b.end),
        ("word", a.word == b.word),
        ("changed", a.changed == b.changed),
        ("acts", a.acts == b.acts),
        ("outer", a.outer == b.outer),
    ];
    fields.into_iter().filter(|(_, same)| !same).map(|(name, _)| name).collect()
}

/// Where two vaults' answers to the same call differ.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Difference {
    /// The answer's own bytes differ (the output of an applied act, or how the call ended).
    pub answer: bool,
    /// The fields of the receipt that differ; `receipt` itself when one vault gave a receipt and the other none.
    pub receipt: Vec<&'static str>,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let receipt = (!self.receipt.is_empty()).then(|| format!("the receipt's {}", self.receipt.join(", ")));
        let parts: Vec<String> = self.answer.then(|| "the answer's bytes".to_string()).into_iter().chain(receipt).collect();
        write!(f, "{}", parts.join(" and "))
    }
}

/// What two vaults told for the same call, where they differ: `None` when every byte is the same.
pub fn difference(a: &Told, b: &Told) -> Option<Difference> {
    if a.bytes() == b.bytes() {
        return None;
    }
    let receipt = match (&a.receipt, &b.receipt) {
        (Some(x), Some(y)) => receipt_fields_that_differ(x, y),
        (None, None) => Vec::new(),
        _ => vec!["receipt"],
    };
    Some(Difference { answer: a.answer != b.answer, receipt })
}

/// One call asked of every twin.
#[derive(Clone, Debug)]
pub struct Asked {
    pub plain: Told,
    pub control: Told,
    pub woven: Told,
}

impl Asked {
    /// What the caller could tell the woven vault from the plain one by, in words. `None`: the same bytes.
    pub fn leak(&self) -> Option<Difference> {
        difference(&self.plain, &self.woven)
    }

    /// What differs between the two vaults that got the same acts: the bench cannot make this answer twice.
    pub fn not_made_twice(&self) -> Option<Difference> {
        difference(&self.plain, &self.control)
    }
}

// TRIAL[seam-h4-door]: the Gate has no public door to the view a reader's read is handed (its read state and the narrowed view are made inside `call`), so this view is rebuilt from the reader's own calls and its `seq` is the host's `Gate::seq`.
/// One twin as one reader reads it. As a `View`, every `get` and `scan` is a call of the core's own read verbs
/// through the Gate, proved by the reader's key: what a body of the reader's would be shown, seen from outside.
pub struct ReadersDoor {
    vault: RefCell<Vault>,
    devices: Rc<Keystore>,
    reader: KeyHandle,
    place: Place,
}

impl ReadersDoor {
    fn act(&self, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.vault.borrow_mut().act(&self.devices, who, verb, args, place)
    }

    /// A read of the view: a call of this vault's own, so the moments and call ids the twins share do not move.
    fn read(&self, verb: &Name, args: Vec<u8>) -> Option<Vec<u8>> {
        match self.vault.borrow_mut().act_of_its_own(&self.devices, Who::Device(self.reader), verb, args, self.place) {
            CallAnswer::Done { output, .. } => Some(output),
            _ => None,
        }
    }
}

impl View for ReadersDoor {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let seen: Option<SeenRow> = decode(&self.read(&memory_verbs::READ_ROW, encode(key))?);
        seen.map(|seen| seen.row)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let Some(output) = self.read(&memory_verbs::READ_BY_PLACE, encode(&TableSelection { table: table.clone(), limit: 0 })) else { return Vec::new() };
        let seen: Vec<SeenRow> = decode(&output);
        seen.into_iter().filter(|s| s.key.key.starts_with(prefix)).map(|s| (s.key.key, s.row)).collect()
    }

    /// The Store's own commit number: the number the Gate's narrowed view hands a body today (`View::seq` of
    /// `core-gate-read`'s `NarrowedView`). NI-12 asks for a number of the reader's own.
    fn seq(&self) -> u64 {
        self.vault.borrow().gate().seq()
    }
}

/// Three vaults in three temporary folders that started as one. `plain` and `control` get the same acts; `woven`
/// gets them too, with acts the reader may not read woven in.
pub struct GateTwins {
    plain: ReadersDoor,
    control: ReadersDoor,
    woven: ReadersDoor,
    keys: Vec<RowKey>,
}

impl GateTwins {
    /// The twins of `base` for the reader who signs with `reader` and reads at `place`.
    // CHOICE[twins-by-copy]: the twins are copies of one vault's folders, not vaults opened apart: a vault's keys, its storage id and its first person's id are drawn at open, so two vaults opened apart never answer with the same bytes.
    pub fn of(mut base: Vault, devices: Keystore, reader: KeyHandle, place: Place) -> GateTwins {
        let devices = Rc::new(devices);
        let (control, woven) = (base.copy(), base.copy());
        let door = |vault: Vault| ReadersDoor { vault: RefCell::new(vault), devices: devices.clone(), reader, place };
        GateTwins { plain: door(base), control: door(control), woven: door(woven), keys: Vec::new() }
    }

    /// The same act in every twin.
    pub fn in_every_twin(&self, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> Asked {
        let told = |door: &ReadersDoor| Told::of(&door.act(who, verb, args.clone(), place));
        Asked { plain: told(&self.plain), control: told(&self.control), woven: told(&self.woven) }
    }

    /// An act that only the woven twin gets, at a moment between two shared ones.
    pub fn hidden(&self, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.woven.vault.borrow_mut().act_of_its_own(&self.woven.devices, who, verb, args, place)
    }

    /// A project the Owner starts in the woven twin only, in `world`, in the root project: the card, then its birth
    /// signed with `key`, a key of a device of the Owner's own. The card's moment is read from the receipt of the
    /// act that proposed it.
    pub fn start_hidden_project(&self, key: &KeyHandle, owner: core_people::PersonId, name: &str, world: core_pack_api::base::fingerprint::Id) -> Result<core_project::ProjectId, String> {
        use core_gate::core_body::part_a::project::{self as project_verbs, CardProposal, StartInput, Started};
        use core_project::moves::{Card, CardState, NewCard, birth_of, root_id};
        let new = NewCard { name: name.into(), goal: None, lead: None, board: vec![owner], members: Vec::new(), parents: vec![root_id(owner)], world, slice: core_project::Slice::default() };
        let proposal = CardProposal { card: new.clone(), shown_to: owner };
        let (card, at) = match self.hidden(Who::Owner, &project_verbs::PROPOSE, encode(&proposal), vault_place()) {
            CallAnswer::Done { output, receipt } => (decode(&output), receipt.at),
            other => return Err(format!("the card was not proposed: {}", String::from_utf8_lossy(&Told::of(&other).answer))),
        };
        let card = Card { card, shown_to: owner, proposer: owner, proposed: new, at, state: CardState::Open };
        let signed = core_project::SignedRevision::sign(birth_of(&card), owner, &self.woven.devices, key).ok_or("the Owner's device does not sign the birth")?;
        match self.hidden(Who::Owner, &project_verbs::START, encode(&StartInput { card: card.card, signed: Some(signed) }), vault_place()) {
            CallAnswer::Done { output, .. } => Ok(decode::<Started>(&output).project),
            other => Err(format!("the project was not started: {}", String::from_utf8_lossy(&Told::of(&other).answer))),
        }
    }

    /// An act that the plain twin and its control get and the woven twin does not, at the moment a hidden act
    /// made next would take: for two ways to the same end (card T8: a delete here, a move out of sight there).
    pub fn in_the_plain_twins_only(&self, who: Who, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        self.control.vault.borrow_mut().act_of_its_own(&self.control.devices, who, verb, args.clone(), place);
        self.plain.vault.borrow_mut().act_of_its_own(&self.plain.devices, who, verb, args, place)
    }

    /// The reader's call of one verb in every twin.
    pub fn ask(&self, verb: &Name, args: Vec<u8>, place: Place) -> Asked {
        self.in_every_twin(Who::Device(self.plain.reader), verb, args, place)
    }

    /// One tick in every twin, at the same moment.
    pub fn tick_every_twin(&self) {
        for door in [&self.plain, &self.control, &self.woven] {
            door.vault.borrow_mut().tick();
        }
    }

    /// A row to ask about: a readable one, a hidden one, or a key no row ever had.
    pub fn ask_about(&mut self, key: RowKey) {
        self.keys.push(key);
    }

    /// The Store's commit number in the plain twin and in the woven one, as a host reads it (`Gate::seq`).
    pub fn commit_numbers(&self) -> (u64, u64) {
        (self.plain.seq(), self.woven.seq())
    }
}

impl fmt::Debug for GateTwins {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (plain, woven) = self.commit_numbers();
        write!(f, "GateTwins {{ commits: {plain} plain, {woven} woven; keys asked about: {:?} }}", self.keys)
    }
}

impl Twins for GateTwins {
    fn plain(&self) -> &dyn View {
        &self.plain
    }
    fn woven(&self) -> &dyn View {
        &self.woven
    }
    fn keys(&self) -> Vec<RowKey> {
        self.keys.clone()
    }
}
