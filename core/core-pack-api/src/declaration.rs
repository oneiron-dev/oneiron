//! The declaration: ONE data type that lists everything a pack may declare, and nothing else
//! (DESIGN.md 4.1 and 4.2 items 1 to 9; step 2, 5.2 handles D1, D2, D3, D5, D10). It is vault data:
//! installed, pinned by name, version and content hash, held by every machine of the vault.
//!
//! The kinds, keys and jobs are the lower notions' own declaration types (`core_rows::store::KindDecl`,
//! `core_decls::setting::KeyDecl`, `core_decls::schedule::JobDecl`; step 2, 4.2: "each notion defines the
//! declaration of its own handle"). Pack defines the form of a verb's declaration, the hooks, the
//! ports, the shapes of its forms, the words, the Grants asked for, the files, and the bundle that
//! holds them all.

pub mod act_power;
pub use act_power::{ActPowerDecl, act_power_name, verb_of_act_power};

use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::schedule::JobDecl;
use core_decls::secret::{RequestTable, SealedFormatDecl};
use core_decls::setting::{KeyDecl, Loss, Value};
use core_rows::form;
use core_rows::store::KindDecl;
use serde::{Deserialize, Deserializer, Serialize};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt;

/// The version of the stored form below: version 1 of `core_rows::form`. A new form is added beside the old one.
pub const DECLARATION_FORMAT: u8 = form::FORM_V1;

/// The version of a pack. A newer version of the same pack is an upgrade, not a clash (DESIGN.md 4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A plain BLAKE3 hash of bytes (`core_base::fingerprint::file_hash`): of a declaration's canonical
/// bytes, of a file, of a body's code.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ContentHash(#[serde(with = "core_rows::form::bytes32")] pub [u8; 32]);

impl ContentHash {
    pub fn of(bytes: &[u8]) -> ContentHash {
        ContentHash(core_base::fingerprint::file_hash(bytes))
    }
    pub fn short(&self) -> String {
        self.0[..6].iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({})", self.short())
    }
}

/// A pack pinned by name, version and content hash (ARCH-0070 `#two-planes-h`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pin {
    pub name: Name,
    pub version: Version,
    pub hash: ContentHash,
}

// ---------------------------------------------------------------------------------------------
// Item 2: verbs
// ---------------------------------------------------------------------------------------------

/// Whether a verb reads or writes. A read is no act class: check-in is never asked for it
/// (ARCH-0082 `#read-no-act-class`), so a read carries neither a class nor a way to be undone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access {
    Read,
    Write {
        /// Its class for check-in, by name (ARCH-0082 "The act table": `checkin.reversible_work`,
        /// `checkin.outbound_send`, ...).
        // TRIAL[pack-1]: Check-in's act class is a type of a notion not in Pack's manifest; held as a Name the Gate looks up in Check-in's table.
        class: Name,
        undo: Undo,
    },
}

/// How a write is undone, or that it cannot be (DESIGN.md 3.7 "Silence": "Every verb says how it
/// is undone; one that does not holds on silence"; ARCH-0082's undo classes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Undo {
    /// Undone by this declared verb (a remove by its put, a Grant by its take-back).
    ByVerb { verb: Name },
    /// Undone by this verb until the window the Setting key holds closes (undo-send; a delete kept
    /// in backup for a number of days), then one-way.
    ByVerbWithin { verb: Name, window: Name },
    /// It says it cannot be undone.
    OneWay,
    /// It names no way: "a write whose undo path is not shown carries `unstated`, which holds on
    /// silence" (ARCH-0082 `#unstated-class`).
    Unstated,
}

impl Undo {
    /// True when an act of this verb that was only asked "when unsure" may NOT go ahead on
    /// silence: only an act that can be undone does (DESIGN.md 3.7).
    pub fn holds_on_silence(&self) -> bool {
        matches!(self, Undo::OneWay | Undo::Unstated)
    }
    pub fn verb(&self) -> Option<&Name> {
        match self {
            Undo::ByVerb { verb } | Undo::ByVerbWithin { verb, .. } => Some(verb),
            Undo::OneWay | Undo::Unstated => None,
        }
    }
}

/// Where the place of an act is read from (DESIGN.md 4.2 item 2, A18).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaceFrom {
    /// The place the call was made at.
    Call,
    /// The place the input's frame names ([`crate::ActInput::place`]).
    Input,
}

/// Who an act shows something to, besides the caller (DESIGN.md 4.2 item 2; step 2, D2: "the
/// audience read from the input may be people or contacts").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShownTo {
    /// Nobody but the caller.
    Caller,
    /// The audience the input's frame lists ([`crate::ActInput::audience`]), of the sorts declared.
    Input { people: bool, contacts: bool },
}

/// Omission-safe verb output placement (P10).
///
/// When omitted on a [`VerbDecl`] (or deserialized from an unknown/future tag),
/// [`VerbDecl::effective_output_placement`] resolves safely to [`OutputPlacement::CallerHome`]
/// at [`core_rows::scope::level::UNSTAMPED`], preventing personal tool output from automatically
/// landing in a mixed room while keeping existing serialized pack bytes and pins unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputPlacement {
    /// Caller's Home at the declared sensitivity band (default `core_rows::scope::level::UNSTAMPED`).
    CallerHome { band: u8 },
    /// Derived from an explicit source selector declared on the verb's input/sources.
    SourceSelector { selector: Name },
    /// Placed at the producing act's own place and band.
    ProducingAct,
    /// Unknown or future placement tag: fails safe to `CallerHome { band: UNSTAMPED }`.
    Unknown(String),
}

impl Default for OutputPlacement {
    fn default() -> Self {
        Self::caller_home_unstamped()
    }
}

impl OutputPlacement {
    pub const fn caller_home_unstamped() -> Self {
        Self::CallerHome {
            band: core_rows::scope::level::UNSTAMPED,
        }
    }

    /// Parses a placement tag string; any unknown tag becomes [`OutputPlacement::Unknown`] and
    /// resolves via [`Self::effective`] to caller Home at `UNSTAMPED`.
    pub fn from_tag(tag: &str) -> Self {
        if tag == "caller_home" {
            Self::caller_home_unstamped()
        } else if tag == "producing_act" {
            Self::ProducingAct
        } else if let Some(raw_selector) = tag.strip_prefix("source:") {
            match Name::parse(raw_selector) {
                Ok(selector) => Self::SourceSelector { selector },
                Err(_) => Self::Unknown(tag.to_string()),
            }
        } else {
            Self::Unknown(tag.to_string())
        }
    }

    /// Resolves omission/unknown variants to caller Home at `UNSTAMPED`.
    pub fn effective(&self) -> Self {
        match self {
            Self::Unknown(_) => Self::caller_home_unstamped(),
            other => other.clone(),
        }
    }
}

/// How the amount of a verb that can make money leave is quoted (step 2, seam 1 and D2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quote {
    /// The Setting key holds the amount held for each call (every number is a Setting).
    Setting { key: Name, unit: Name },
    /// The input's frame carries the amount ([`crate::ActInput::amount`]).
    Input { unit: Name },
}

/// How the payer's line is read from the input (step 2, D2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PayerLine {
    /// The input's frame names the line ([`crate::ActInput::payer`]).
    Input,
    /// The line of the act's place, in the quote's unit; Line finds it.
    OfPlace,
    /// The line of the act's place, in the quote's unit, when one exists; no hold when none exists (WEB-N7).
    OfPlaceIfPresent,
}

/// What a verb that can make money leave says (step 2, seam 1: "how the amount is quoted and how
/// the payer's line is read from its input").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyOut {
    pub quote: Quote,
    pub payer: PayerLine,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// The declaration of one verb (DESIGN.md 4.2 item 2; step 2, D2; step 3, 1.14 and 1.17).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbDecl {
    pub name: Name,
    /// The names of its input and output forms. The forms are the pack's; the core reads only
    /// the frame around the input ([`crate::ActInput`]).
    pub input: Name,
    pub output: Name,
    pub access: Access,
    /// The effects it can reach, by declared name. A guarded act is bound to the effect, not to the
    /// verb's name (DESIGN.md 3.7).
    // CHOICE[C16]: guarded rows follow the effect. Only an authorized Setting change can relax a guard.
    pub effects: Vec<Name>,
    /// Which of the four losses it can reach.
    pub losses: Vec<Loss>,
    pub place: PlaceFrom,
    pub shows_to: ShownTo,
    /// Present for a verb that can make money leave.
    pub money: Option<MoneyOut>,
    /// Its answer is not kept for a repeat of the same call (step 2, D2; #7603). The answer of an act that made a paid
    /// read is kept all the same (need WEB-N2): a repeat is handed it, and nothing is paid twice.
    // CHOICE[C74]: a verb may say its answer is not kept for a repeat; a hook's end "could not start" stands apart from "failed".
    pub answer_not_kept: bool,
    /// The power a caller's Grant must name (a power is a verb's name: ARCH-0082 `#powers-title`).
    pub power: Name,
    /// The input's frame carries the addresses the act reaches ([`crate::ActInput::recipients`]); the Gate
    /// resolves each one under the reader's scope. The pack names them; it does not decide their standing.
    // CHOICE[recipients]: a send names its recipients by address in the frame the core reads, not as contact ids the pack looked up.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reads_recipients: bool,
    /// The port operations it may call (card T12). An operation not listed here is stopped, naming the missing line.
    /// Whether its effect leaves the vault, and whether it is safe to send again, is read from these operations.
    // CHOICE[T12]: "leaves the vault" is worked out from the operations a verb declares; it is not a field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<PortCall>,
    /// The verb of this same pack that hears the outcome of its effects outside; only the core calls it (card T12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_outcome: Option<Name>,
    /// The port operation of another pack, or of this one, that this verb FILLS (need G1): the entry the core runs
    /// when a body calls that operation and names this pack as its filler ([`PortCall::filled_by`]). Such a verb
    /// is `Callers::CoreOnly`, and its pack lists the port in `Declaration::ports_filled`. The line names no filler.
    // CHOICE[G1-entry]: a filler is a verb of its pack that says which port operation it fills, as an outcome entry is a verb; the Gate judges, holds and repeats it with the machinery of every verb, and `CompiledBody` gains no entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fills: Option<PortCall>,
    /// Who may call it (card T15). Left out of the bytes when it is the plain way: holders of its power.
    #[serde(default, skip_serializing_if = "Callers::is_holders_of_power")]
    pub callers: Callers,
    /// A READ that is recorded: the kind of row, a plain table of this same pack, in which the Gate leaves ONE row
    /// for each call of this verb that is answered ([`crate::ReadLogged`]: who read, for whom, when, and what was
    /// asked). The body does nothing for it and cannot write the row: the Gate makes it from the proved act, in the
    /// act's commit, so the row never holds the answer. The read stays a read for every other rule: it never waits,
    /// keeps no answer and has no undo. A read that is refused leaves no row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logged_in: Option<Name>,
    /// Omission-safe verb output placement (P10). Left out of the serialized bytes when `None` so
    /// existing compiled pack declarations and pins keep their exact bytes; resolves via
    /// [`VerbDecl::effective_output_placement`] to caller Home at `UNSTAMPED`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_placement: Option<OutputPlacement>,
}

/// Who may call a verb (card T15: "A verb says who may call it in one of three ways"), and the entry only the core
/// calls (card T12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Callers {
    /// Holders of its power.
    #[default]
    HoldersOfPower,
    /// The subject's own: the person an invitation names accepts it, one's own export, one's own mode row.
    SubjectOwn,
    /// By the holder rule of the item it changes: a Setting key's mark, a job's class.
    ByItemHolderRule,
    /// Only the core calls it: the entry that hears the outcome of an effect outside (no caller's input reaches it),
    /// or the entry that fills a port operation (`VerbDecl::fills`), which is reached through a call of that
    /// operation and by no call of the verb's name.
    CoreOnly,
}

impl Callers {
    pub fn is_holders_of_power(&self) -> bool {
        matches!(self, Callers::HoldersOfPower)
    }
}

/// One port operation: the port by its declared name and the operation by its name (card T12), and, in a call of an
/// operation that answers inside the vault's machines, the ONE pack that fills it for this call (need G1).
///
/// A line of a declaration (`VerbDecl::ports`, `VerbDecl::fills`) names no filler. A call of an operation that
/// leaves the vault names none either: a host fills that port. There is no call of every filler and the core keeps
/// no default filler: the caller reads the filler's name from a row or a Setting of its own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PortCall {
    pub port: Name,
    pub operation: Name,
    /// The pack that fills the operation for this call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filler: Option<Name>,
    /// The place the fill is judged at ([`PortCall::at`]); none: the place of the calling act.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<core_rows::scope::Place>,
    /// The caller's stated deadline of an awaited send ([`PortCall::until`], need MW-16); none: none is stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<core_rows::scope::Moment>,
    /// The address of this plain read says `http` ([`PortCall::in_the_clear`], need G26). It is said by the call a
    /// body makes and is in no stored or carried form: a call that is read from bytes leaves over TLS.
    #[serde(skip)]
    pub in_the_clear: bool,
}

impl PortCall {
    /// The operation of the port, with no filler named: a line of a declaration, or a call of an operation that
    /// leaves the vault.
    pub fn new(port: Name, operation: Name) -> PortCall {
        PortCall {
            port,
            operation,
            filler: None,
            at: None,
            until: None,
            in_the_clear: false,
        }
    }
    /// The same call of an operation INSIDE the vault, judged AT `place` (the packs' needs TASK-FILL-PLACE and
    /// C-9): the filler's entry gets it as `cx.place` and may write its rows there. Only a pack's OWN act may name
    /// one (its job's firing, its entry that hears, and an act inside one), and only a place inside the place that
    /// act was judged at; a job at the vault's level (so every entry that hears) names a place where a row its
    /// view gave it stands: the heard row's place, read from the row (`view.get(&change.key)?.place`). The fill
    /// passes every check a call of the entry at that place passes: the calling pack's own Grant must reach the
    /// place. An inner call of a verb names its place the same way, in its frame (`ActInput::place`).
    /// It can NOT: reach a place the calling pack's Grant does not reach, widen an act of a person (refused with
    /// `gate.outside_the_place`), or place an operation that leaves the vault.
    pub fn at(self, place: core_rows::scope::Place) -> PortCall {
        PortCall {
            at: Some(place),
            ..self
        }
    }
    /// The same call of an awaited send, with the deadline its caller stated (need MW-16): the Gate waits for the
    /// far side's answer to that moment when the wait of `gate.awaited_send_wait_ms` would end sooner. It can NOT
    /// end a wait sooner than that Setting does, and it says nothing on a call that is not an awaited send.
    pub fn until(self, deadline: core_rows::scope::Moment) -> PortCall {
        PortCall {
            until: Some(deadline),
            ..self
        }
    }
    /// The same plain read of any host (`RequestShape::ANY_HOST_UNDER`, need G26) of an address that says `http`: it
    /// leaves in the clear, at port 80 when the address names none. Without it such a read leaves over TLS, as an
    /// `https` address says, and never in the clear in its place. It says nothing on any other call, nor of a host
    /// whose way the machine's own network table states.
    pub fn in_the_clear(self) -> PortCall {
        PortCall {
            in_the_clear: true,
            ..self
        }
    }
    /// The same operation, filled by this pack for this call.
    pub fn filled_by(self, pack: Name) -> PortCall {
        PortCall {
            filler: Some(pack),
            ..self
        }
    }
    /// The line a declaration holds for this call: the port and the operation, no filler.
    pub fn line(&self) -> PortCall {
        PortCall::new(self.port.clone(), self.operation.clone())
    }
}

impl VerbDecl {
    /// A read that shows only to the caller, reaches no effect and no loss, at the call's place,
    /// under a power of its own name.
    pub fn read(name: Name, input: Name, output: Name) -> VerbDecl {
        VerbDecl {
            power: name.clone(),
            name,
            input,
            output,
            access: Access::Read,
            effects: Vec::new(),
            losses: Vec::new(),
            place: PlaceFrom::Call,
            shows_to: ShownTo::Caller,
            money: None,
            answer_not_kept: false,
            reads_recipients: false,
            ports: Vec::new(),
            on_outcome: None,
            fills: None,
            callers: Callers::HoldersOfPower,
            logged_in: None,
            output_placement: None,
        }
    }
    /// Sets an explicit [`OutputPlacement`] on this verb declaration.
    pub fn with_output_placement(self, placement: OutputPlacement) -> VerbDecl {
        VerbDecl {
            output_placement: Some(placement),
            ..self
        }
    }
    /// Effective output placement: omitted or unknown declarations default safely to caller Home
    /// at [`core_rows::scope::level::UNSTAMPED`].
    pub fn effective_output_placement(&self) -> OutputPlacement {
        match &self.output_placement {
            Some(p) => p.effective(),
            None => OutputPlacement::caller_home_unstamped(),
        }
    }
    /// The same read, recorded: each answered call leaves one row of `kind`, a plain table of this pack
    /// ([`VerbDecl::logged_in`]).
    pub fn logged_in(self, kind: Name) -> VerbDecl {
        VerbDecl {
            logged_in: Some(kind),
            ..self
        }
    }
    /// The same verb, whose body may also call this operation of this port.
    pub fn calling(mut self, port: Name, operation: Name) -> VerbDecl {
        self.ports.push(PortCall::new(port, operation));
        self
    }
    /// The same verb as the entry that fills this operation of this port: only the core calls it.
    pub fn filling(self, port: Name, operation: Name) -> VerbDecl {
        VerbDecl {
            fills: Some(PortCall::new(port, operation)),
            callers: Callers::CoreOnly,
            ..self
        }
    }
    /// A write of the class and undo given, reaching the effects given, under a power of its own name.
    pub fn write(
        name: Name,
        input: Name,
        output: Name,
        class: Name,
        undo: Undo,
        effects: &[Name],
    ) -> VerbDecl {
        VerbDecl {
            access: Access::Write { class, undo },
            effects: effects.to_vec(),
            ..VerbDecl::read(name, input, output)
        }
    }
    pub fn is_write(&self) -> bool {
        matches!(self.access, Access::Write { .. })
    }
    /// A write that names no way to be undone, or says it cannot be, holds on silence. A read is
    /// never asked, so it never holds (DESIGN.md 3.7).
    pub fn holds_on_silence(&self) -> bool {
        match &self.access {
            Access::Read => false,
            Access::Write { undo, .. } => undo.holds_on_silence(),
        }
    }
    pub fn can_make_money_leave(&self) -> bool {
        self.losses.contains(&Loss::MoneyLeaving)
    }
    /// Whether this verb's SHAPE makes it direct-only (need G34, design part e): no forward reaches it, nor any call
    /// nested inside a forward. True when holders of its power are not who calls it (the subject's own, the item's
    /// holder rule, the core alone; a filler's entry excepted), or it reaches a guarded effect (an erase, a signature as the vault, a vault's
    /// delete, a change of ownership, of keys or recovery, a security control off, secrets out in bulk, a
    /// protected ref moved, a world widened: `core_decls::checkin::effects::ALL`). A declaration adds its own list
    /// ([`Declaration::is_direct_only`]); the core's own list (Grant changes, risky Settings, mode rows, installs,
    /// people, the crypto policy, a carry session) sits on the core's declaration.
    // CHOICE[G34-guarded]: every guarded effect is direct-only, not the erase alone: the design names the erase and "an act of the Owner's root", and the guarded list is the one list both sit in.
    pub fn is_direct_only(&self) -> bool {
        // A filler's entry is only-the-core's by its shape, and is reached through its port operation alone, under
        // the filler's own Grant on the way: whether it is direct-only is its effects'.
        (!self.callers.is_holders_of_power() && self.fills.is_none())
            || self
                .effects
                .iter()
                .any(|e| core_decls::checkin::effects::ALL.contains(e))
    }
}

/// An effect a pack's verbs can reach, declared once by its owner. `guarded` names a row of the
/// guarded acts bound to it (DESIGN.md 3.7: "the two that belong to a pack's verbs (signing; the
/// protected ref) arrive with that pack").
// TRIAL[pack-2]: DESIGN.md 4.2 does not list effects as a thing a pack declares; 3.7 needs a pack's guarded rows to arrive with it, so they are an item here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectDecl {
    pub name: Name,
    pub guarded: bool,
}

// ---------------------------------------------------------------------------------------------
// Item 3: values for keys that exist
// ---------------------------------------------------------------------------------------------

/// A value a pack brings for a key that exists: "A pack installed while the vault runs brings
/// values, not keys" (DESIGN.md 4.2 item 3). It lands as the pack's own default, under the
/// pack-trust Grant when it is looser (ARCH-0093 1.7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValue {
    pub key: Name,
    pub value: Value,
}

// ---------------------------------------------------------------------------------------------
// Item 5: hooks (ARCH-0080)
// ---------------------------------------------------------------------------------------------

/// Actor classes, the closed set of ARCH-0067 section 4 (ARCH-0080 "The selector").
// TRIAL[pack-3]: Scope's ActorKind has no System and is no serde type; this closed set is Pack's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

/// Before or after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Before,
    After,
}

/// The host's own moments that no verb causes (ARCH-0080 section 5, the six host verbs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HostMoment {
    TurnGenerate,
    SessionOpen,
    SessionClose,
    Compact,
    Wake,
    BudgetHit,
}

/// Which verbs a hook binds to: a name, or every verb under a prefix (ARCH-0080's glob, cut to
/// what a `Name` can spell).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerbPattern {
    Exact(Name),
    Under(Name),
}

impl VerbPattern {
    pub fn matches(&self, verb: &Name) -> bool {
        match self {
            VerbPattern::Exact(n) => n == verb,
            VerbPattern::Under(prefix) => verb.is_under(prefix),
        }
    }
}

/// The verbs a hook binds to, and, for a hook before the core's set verb, the keys it is bound to
/// (step 2, D5: "A hook before the core's set verb may be bound to the pack's own keys").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VerbSelector {
    pub verbs: Vec<VerbPattern>,
    pub keys: Vec<Name>,
}

/// Where a hook attaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookAt {
    Before(VerbSelector),
    After(VerbSelector),
    Host { moment: HostMoment, phase: Phase },
}

impl HookAt {
    pub fn phase(&self) -> Phase {
        match self {
            HookAt::Before(_) => Phase::Before,
            HookAt::After(_) => Phase::After,
            HookAt::Host { phase, .. } => *phase,
        }
    }
}

/// The kinds of outcome a hook may return (DESIGN.md 4.2 item 5). There is no kind that grants:
/// "A hook never grants".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OutcomeKind {
    /// Before or after: go on.
    Continue,
    /// Before: rewrite the arguments, which are then checked and judged again.
    Rewrite,
    /// Before: do not run the verb; the caller gets the reason.
    Skip,
    /// Before: ask, through the one ask.
    Ask,
    /// Before or after: add a note for the model.
    AddNote,
    /// After: annotate the receipt.
    Annotate,
    /// After: redact what the caller sees. The vault keeps the real result.
    Redact,
    /// After: propose, through the Gate as a proposal.
    Propose,
    /// After: enqueue work for later.
    Enqueue,
}

impl OutcomeKind {
    /// True when the kind may be returned in this phase (DESIGN.md 4.2 item 5; ARCH-0080 "Outcomes":
    /// AddBlock and Continue in both phases).
    pub fn allowed_in(self, phase: Phase) -> bool {
        use OutcomeKind::*;
        match phase {
            Phase::Before => matches!(self, Continue | Rewrite | Skip | Ask | AddNote),
            Phase::After => matches!(
                self,
                Continue | AddNote | Annotate | Redact | Propose | Enqueue
            ),
        }
    }
}

/// The start of the name of every power to run before a verb ([`run_before`]): under the core's own `pack`, so no
/// pack declares a verb, and so a power, of that name.
const RUN_BEFORE: &str = "pack.run_before.";

/// The power "run before the verb `verb`": a pack that declares a hook BEFORE a verb of another pack asks for it
/// (`grant_asked.powers`), and its hook is then run for that verb's acts. It is the power of no verb: holding it
/// does NOT let the pack call the verb, read what the verb reads, or run a hook AFTER the verb (which is handed
/// the verb's result and needs the verb's own power). The verb may be one of a pack that is not installed: the
/// name needs no declaration.
pub fn run_before(verb: &Name) -> Name {
    Name::parse(&format!("{RUN_BEFORE}{verb}")).expect("a name under a name is a name")
}

/// The verb a power to run before a verb names ([`run_before`]); `None` for every other power.
pub fn verb_run_before(power: &Name) -> Option<Name> {
    power
        .as_str()
        .strip_prefix(RUN_BEFORE)
        .and_then(|verb| Name::parse(verb).ok())
}

/// The declaration of one hook (ARCH-0080 "The selector").
// TRIAL[pack-11]: ARCH-0080's `scope`, `budget_ms` and `blocking` are not here: a place is a vault's own id, a budget is a Setting, blocking is the owner's dial.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookDecl {
    pub name: Name,
    pub at: HookAt,
    /// The actor classes it fires for; empty: every class.
    pub actors: Vec<ActorClass>,
    /// Higher runs first; ties break on the content hash of the declaration.
    pub priority: i32,
    /// The outcome kinds it may return. The engine refuses any other kind.
    pub outcomes: Vec<OutcomeKind>,
}

// ---------------------------------------------------------------------------------------------
// Items 6 to 9
// ---------------------------------------------------------------------------------------------

/// A port a pack offers for others to fill (DESIGN.md 4.2 item 6). It is called with a context as
/// narrow as a verb's; it is not a second way in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortDecl {
    pub name: Name,
    pub input: Name,
    pub output: Name,
    /// Its operations, each with its reach (card T12). A port that lists none is called whole, inside the vault.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<PortOperation>,
}

impl PortDecl {
    /// A port called whole, inside the vault, with these forms.
    pub fn new(name: Name, input: Name, output: Name) -> PortDecl {
        PortDecl {
            name,
            input,
            output,
            operations: Vec::new(),
        }
    }
    pub fn operation(&self, name: &Name) -> Option<&PortOperation> {
        self.operations.iter().find(|o| &o.name == name)
    }
    /// The same port, with one more operation.
    pub fn with(mut self, operation: PortOperation) -> PortDecl {
        self.operations.push(operation);
        self
    }
}

/// How far a port operation reaches (card T12, "Declared").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reach {
    /// Inside the vault's machines: it answers while the body runs.
    Inside,
    /// A read outside: it changes nothing on the far side and is safe to repeat; sent inside the act.
    /// A request of it that its pack's table of requests sorts as `Pay` is a PAID READ (need WEB-N2: one search a
    /// provider charges for), and that is not safe to repeat: it is sent once for its act, on the act's hold where a
    /// line covers it, and the act run again is handed its first answer. Only a verb declared a write makes one, and
    /// its body states what it cost ([`crate::Answer::cost`]).
    ReadOutside,
    /// An effect outside (a send, a charge, a key handed out): journalled, sent after the commit, and its outcome
    /// reaches the pack through its entry.
    EffectOutside,
}

/// One operation of a port (card T12): its reach, the forms of its request and its answer, whether the far side can
/// be asked by the act's id, and whether it is safe to send again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortOperation {
    pub name: Name,
    pub reach: Reach,
    pub request: Name,
    pub answer: Name,
    /// The far side can be asked by the act's id what became of the request.
    #[serde(default, skip_serializing_if = "is_false")]
    pub look_up: bool,
    /// Sent again under the same key, it does no more (GA-5).
    #[serde(default, skip_serializing_if = "is_false")]
    pub safe_to_repeat: bool,
    /// MW-1, an awaited send: the body that calls this effect outside waits for its answer. The request is journalled
    /// with the act's commit, which keeps the act waiting (`PortAnswer::Held`); it leaves at the tick after that
    /// commit, and the act runs again with the far side's answer. Read only for an effect outside. Left out of the
    /// bytes when false, so a declaration written before it keeps its hash.
    #[serde(default, skip_serializing_if = "is_false")]
    pub awaited: bool,
    /// An operation inside the vault filled locally by the host, never by a pack.
    #[serde(default, skip_serializing_if = "is_false")]
    pub host_filled: bool,
}

impl PortOperation {
    /// An operation of this reach with these forms: the far side cannot be asked what became of it, and it is not
    /// declared safe to send again.
    pub fn new(name: Name, reach: Reach, request: Name, answer: Name) -> PortOperation {
        PortOperation {
            name,
            reach,
            request,
            answer,
            look_up: false,
            safe_to_repeat: false,
            awaited: false,
            host_filled: false,
        }
    }
    pub fn host_filled(self) -> PortOperation {
        PortOperation {
            host_filled: true,
            ..self
        }
    }
    pub fn is_host_filled(&self) -> bool {
        self.reach == Reach::Inside && self.host_filled
    }
    /// The same operation, whose caller waits for the far side's answer (MW-1): see [`PortOperation::awaited`].
    pub fn awaited(self) -> PortOperation {
        PortOperation {
            awaited: true,
            ..self
        }
    }
    /// An effect outside whose body waits for its answer.
    pub fn is_awaited_send(&self) -> bool {
        self.reach == Reach::EffectOutside && self.awaited
    }
    /// An operation inside the vault is safe to repeat by what it is; one that leaves the vault (`ReadOutside` or
    /// `EffectOutside`) only when it says so (`safe_to_repeat`).
    pub fn repeats_safely(&self) -> bool {
        self.reach == Reach::Inside || self.safe_to_repeat
    }
    pub fn leaves_vault(&self) -> bool {
        self.reach != Reach::Inside
    }
}

/// A role preset for the pack's own verbs: these powers of its own join the role's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePreset {
    /// A role of the role table (`member`, `steward`, ...).
    pub role: Name,
    pub powers: Vec<Name>,
}

/// Item 7: purposes for fingerprints, the words a receipt of its verbs can end in, its error
/// words, role presets for its own verbs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Words {
    // TRIAL[pack-4]: `core_base::fingerprint::Purpose` holds a `&'static str` and has no serde form, so a stored declaration names its purposes as `Name`s.
    pub purposes: Vec<Name>,
    pub receipt_words: Vec<Name>,
    pub error_words: Vec<Name>,
    pub role_presets: Vec<RolePreset>,
}

/// Item 8, first half: the Grant the pack asks for itself, for work no person started (its jobs
/// and hooks). Given at install or later, shown, revocable (DESIGN.md 4.3 item 13).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GrantAsked {
    pub powers: BTreeSet<Name>,
}

/// Item 8, second half: the pack-trust Grant under which its looser defaults may land: the
/// setting classes it may change by default (ARCH-0093 1.7, SETTING-PACK-TRUST = A).
// TRIAL[pack-5]: Setting's KeyDecl has no class, so the Gate cannot tell which keys a class names; the classes are held as names only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrustAsked {
    pub setting_classes: BTreeSet<Name>,
}

/// Item 9: a file (text for models, a skill). The core stores and hashes it and does not read it.
/// The bytes are kept beside the rows under their hash; the declaration pins them by hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDecl {
    /// A relative path inside the pack's folder (`skills/triage/SKILL.md`).
    pub path: String,
    pub hash: ContentHash,
    pub len: u64,
}

impl FileDecl {
    pub fn of(path: &str, bytes: &[u8]) -> FileDecl {
        FileDecl {
            path: path.to_string(),
            hash: ContentHash::of(bytes),
            len: bytes.len() as u64,
        }
    }
}

// CHOICE[unsafe-switch]: a pack that wants a guard relaxed says which risky Setting and why in its declaration; the one ask of the owner is made from that line.
/// A risky Setting the pack asks the Owner to relax, and why (draft.md chapter 2, "The pack's own list, and the
/// vault's"; the owner's ruling of 1 Dec 2026: a guard is a risky Setting, not a switch). Declaring it changes nothing:
/// the Owner is asked once, and his change of the key, or of its mark, is a row in the list of changes. On the wire
/// under the names it had as a switch (`switch`, `why`), so older declarations keep their bytes and pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskyAsked {
    /// The risky Setting, by its key. Setting's table of keys owns the name.
    #[serde(rename = "switch")]
    pub key: Name,
    /// Why the pack wants it relaxed, in words the owner reads in the ask.
    pub why: String,
}

// CHOICE[T15]: a class, an effect, a power, a port and a switch are names of a table that owns them; a declaration lists every such name it uses and the build resolves each one.
/// The table that owns a name a declaration uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NameTable {
    /// Check-in's act classes.
    CheckinClass,
    /// The effects: the core's, and each pack's own.
    Effect,
    /// Grant's powers: the core's, and every verb's own name.
    Power,
    /// The ports that are offered, by the core or by a pack.
    Port,
    /// Setting's keys: a pack asks the Owner to relax a risky one ([`RiskyAsked`]).
    #[serde(rename = "Switch")]
    SettingKey,
    /// The verbs: only the verb a hook names exactly (`VerbPattern::Exact`). The build answers it among the names
    /// that WAIT when the verb's pack is not installed: the hook stays idle until then. It is NOT listed by
    /// [`Declaration::names_used`]; the last two cases were added last, so the bytes of every older value stay.
    Verb,
    /// The kinds: only a kind a pack names in `hears`. The build answers it among the names that wait when no
    /// installed pack declares the kind: the hearing tells nothing until then. Not listed by `names_used` either.
    Kind,
}

/// One name a declaration uses, with the table that owns it and the item that uses it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameUsed {
    pub table: NameTable,
    pub name: Name,
    /// The verb or the job that uses the name; the pack's own name for a name the declaration itself uses.
    pub by: Name,
}

/// The tables of names in force, as the build puts them together from the core and the installed packs.
pub trait NameTables {
    fn holds(&self, table: NameTable, name: &Name) -> bool;
}

// ---------------------------------------------------------------------------------------------
// The shapes of its forms (ARCH-0053)
// ---------------------------------------------------------------------------------------------

/// A form of the pack's own: the name its offers already say, and the shape behind it. An offer says a form's name in
/// one of six places: [`VerbDecl::input`] and [`VerbDecl::output`]; [`PortDecl::input`] and [`PortDecl::output`] of a
/// whole port; [`PortOperation::request`] and [`PortOperation::answer`] of an operation. Every place that says one
/// name means the one form declared under it, so a form that is shared is declared once.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FormDecl {
    pub name: Name,
    pub shape: FormShape,
}

/// The shape of a form: what its bytes hold, in the order they hold it. The bytes are the postcard bytes of one Rust
/// type ([`crate::FormWalker`]) and name no field and no case, so a place in `Tuple`, `Record` or `OneOf` is meaning:
/// these lists are never sorted, and another order is another shape.
///
/// A shape is written by its variant's name in snake case (`text`, `one_of`), in a PACK.md as in the stored bytes. The
/// words are in the pin of every declaration that states a form: another word for one is another pin.
///
/// A shape nests at most [`FORM_DEPTH_LIMIT`] levels: bytes that nest deeper do not read as one, in any format.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormShape {
    /// No bytes: a form that says nothing, or a case that carries nothing.
    Nothing,
    Bool,
    U8,
    U16,
    U32,
    U64,
    U128,
    I8,
    I16,
    I32,
    I64,
    I128,
    F32,
    F64,
    /// Words in UTF-8; a name and a single character are written so too.
    Text,
    /// A run of bytes with its length before it; an id is written so too. As the shape of a whole form: the bytes
    /// taken as they come, with no length ([`crate::FormWalker::bytes`]).
    Bytes,
    /// One value, or none.
    Optional(#[serde(deserialize_with = "read_one_level_down")] Box<FormShape>),
    /// Any number of values of one shape.
    List(#[serde(deserialize_with = "read_one_level_down")] Box<FormShape>),
    /// Any number of pairs of a key and its value.
    Map {
        #[serde(deserialize_with = "read_one_level_down")]
        key: Box<FormShape>,
        #[serde(deserialize_with = "read_one_level_down")]
        value: Box<FormShape>,
    },
    /// Values without names, each of its own shape; an array of a fixed length is written so too.
    Tuple(#[serde(deserialize_with = "read_one_level_down")] Vec<FormShape>),
    /// Named fields, every one of them always there.
    Record(#[serde(deserialize_with = "read_one_level_down")] Vec<FieldDecl>),
    /// One of these named cases; the bytes say which by its place in the list.
    OneOf(#[serde(deserialize_with = "read_one_level_down")] Vec<FieldDecl>),
    /// The form of this name: how a shape shares a part with other forms, and how it holds itself.
    Form(Name),
}

/// One field of a [`FormShape::Record`], or one case of a [`FormShape::OneOf`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FieldDecl {
    pub name: String,
    pub shape: FormShape,
}

/// The levels a [`FormShape`] may nest, the shape itself counted: a text is one level, a list of texts two. A read uses
/// stack for every level, and a declaration is read from the bytes a stranger's pack came with, so the read counts the
/// levels and refuses what lies below the last one before it reads it, as the read of a Setting's value does
/// (`core_decls::setting::VALUE_DEPTH_LIMIT`). A form that holds itself says its own name and needs no levels for it.
pub const FORM_DEPTH_LIMIT: usize = 64;

thread_local! {
    /// The shapes, one inside the other, whose read is under way on this thread.
    static LEVELS_BEING_READ: Cell<usize> = const { Cell::new(0) };
}

/// The inside of one shape being read: counted from its making to its drop, also when the read fails or unwinds.
struct LevelBeingRead;

impl Drop for LevelBeingRead {
    fn drop(&mut self) {
        LEVELS_BEING_READ.set(LEVELS_BEING_READ.get() - 1);
    }
}

/// Reads what a [`FormShape`] holds, one level below it. The shape at the top is the first level, so one at the last
/// level that has room for another is refused here, full or empty, before anything it holds is read.
fn read_one_level_down<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<T, D::Error> {
    LEVELS_BEING_READ.set(LEVELS_BEING_READ.get() + 1);
    let _counted = LevelBeingRead;
    if LEVELS_BEING_READ.get() >= FORM_DEPTH_LIMIT {
        return Err(serde::de::Error::custom(format_args!(
            "the shape of a form nests at most {FORM_DEPTH_LIMIT} levels"
        )));
    }
    T::deserialize(from)
}

// ---------------------------------------------------------------------------------------------
// The body's form (DESIGN.md 4.6)
// ---------------------------------------------------------------------------------------------

/// The form a pack's body takes (DESIGN.md 4.6). Append only: kept declarations use
/// the variant index on the postcard wire, independently of the merge tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyForm {
    /// No code: words and data, the pack as the docs define it.
    None,
    /// Sandboxed code that can only propose (ARCH-0080). Its code is rows in the vault, pinned here.
    Sandboxed { code: ContentHash },
    /// An organ, a process of its own (ARCH-0075): a pinned build the organ host starts.
    Organ { build: ContentHash },
    // OPEN[S1-Q3]: answer A built; under B this variant goes and a compiled pack's verbs become organs, the declaration unchanged.
    /// Compiled code in a crate of its own that arrives with a build ([`crate::CompiledBody`]).
    Compiled,
    /// A pinned WebAssembly component run by the Gate through the in-program Wasm fence.
    Wasm { module: ContentHash },
}

impl BodyForm {
    /// "Code that is installed lands as a candidate" (DESIGN.md 4.3 item 17).
    pub fn carries_code(&self) -> bool {
        !matches!(self, BodyForm::None)
    }
}

// ---------------------------------------------------------------------------------------------
// The declaration
// ---------------------------------------------------------------------------------------------

/// The pack's own kinds and policy keys for Memory's checked settlement moves.
/// These are bound at registration, never chosen by a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementDecl {
    pub round: Name,
    pub conflict_open: Name,
    pub conflict_resolved: Name,
    pub strength: Name,
    pub restored: Name,
    pub access_restricting_predicates: Name,
    pub conflict_may_lift_restriction: Name,
    pub archive_quiet_ms: Name,
}

/// The pack's own Setting keys and taint labels for the Gate's runner fence policy.
/// Bound at registration, never chosen by a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FencePolicyDecl {
    pub foreign_fence: Name,
    pub unproven_fence: Name,
    pub unproven_fence_payment_keys: Name,
    pub network: Name,
    pub label_fence_unproven: Name,
    pub label_foreign_code_reaches_the_engine: Name,
}

/// An exact member address. An absent repository denotes the index's own repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleMember {
    pub repo: Option<String>,
    #[serde(rename = "ref")]
    pub reference: String,
    pub commit: String,
    pub subdirectory: Option<String>,
    pub member_path: String,
    pub integrity: Option<String>,
}

/// Evidence produced by resolving a member, never by its declaration. The reference and
/// the package are stamped together. A later fetch or re-pin invalidates the pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedMember {
    pub member: BundleMember,
    pub reference: core_rows::store::RowKey,
    pub content_hash: String,
    pub member_hash: ContentHash,
}

/// What the index says a package is; a discovery index names no version. A form of the ports (postcard, in this
/// order): the taker, who reads the package's own record, compares the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedPackage {
    pub name: String,
    pub description: String,
    pub version: Option<String>,
}

/// The body of a `hubs.package` row: what the large bytes hold, for ONE source (the hub and the ref of its key).
/// The bytes are the postcard of `Vec<PackageFile>`, shared by their hash with every row that uses them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageRow {
    pub kind: Name,
    /// The pack that fills `hubs.taker` for it, from the followed ref's row.
    pub taker: Name,
    /// The hash of the large bytes the row uses, and their length.
    pub blob: core_rows::store::BlobHash,
    pub bytes_len: u64,
    pub files: u32,
    /// The hub and ref of the fetch that wrote the row: what a take names as the origin.
    pub hub: core_base::fingerprint::Id,
    pub ref_string: String,
    /// What the hub's listing said the package is, for the taker to compare.
    pub expected: Option<ExpectedPackage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<ResolvedMember>,
}

/// A request to replace a stock binding. Compatibility names the exact seed the provider
/// understands, not the current selection. A target is a Setting, never a verb alias or a mark.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplaceTarget {
    pub target: Name,
    pub purpose: String,
    pub compatibility: Value,
    pub value: Value,
}

/// A request to disable a boolean policy, including a guard. No authorization travels with it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchOffAsk {
    pub target: Name,
    pub purpose: String,
}

/// Extended input to `pack.agents_brought`, in the same named form as a declaration.
/// `package` names the actual kept bytes, not a caller's description of a moving ref.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallPreview {
    #[serde(with = "core_rows::form::bytes")]
    pub declaration: Vec<u8>,
    pub package: Option<core_rows::store::RowKey>,
    /// Restore the slots changed by this receipt, leaving the provider installed but optional.
    pub rollback: Option<core_base::fingerprint::Id>,
    pub receipt_requested: bool,
}

/// A yes is outside the manifest. It binds the entire screen and is effective only under
/// the signer's live authority. Changing the screen requires another yes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallConsent {
    pub preview: InstallPreview,
    pub approved: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallSetting {
    pub key: Name,
    pub seed: Value,
    /// None means inherit, not an explicit copy of today's default.
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub risky: bool,
    pub guard: Option<Name>,
    pub version: Option<core_base::fingerprint::Id>,
    pub heads: Vec<core_base::fingerprint::Id>,
    pub under: Option<core_base::fingerprint::Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallImpact {
    pub pin: Pin,
    pub installed: Option<core_base::fingerprint::Id>,
    pub actor: core_decls::grant::Holder,
    pub place: core_rows::scope::Place,
    pub package: Option<core_rows::store::RowKey>,
    pub resolved: Option<ResolvedMember>,
    pub ref_version: Option<core_base::fingerprint::Id>,
    pub package_version: Option<core_base::fingerprint::Id>,
    pub replaces: Vec<ReplaceTarget>,
    pub switches_off: Vec<SwitchOffAsk>,
    pub settings: Vec<InstallSetting>,
    pub grant: GrantAsked,
    pub visibility: Vec<(Name, ShownTo)>,
    pub spend: Vec<(Name, MoneyOut)>,
    pub effects: Vec<(Name, Vec<Name>)>,
    pub rollback: Option<core_base::fingerprint::Id>,
    pub receipt_requested: bool,
}

/// Legacy readers receive the original list. An explicit preview adds a card after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallScreen {
    pub agents: Vec<crate::AgentOnScreen>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::room_binding::read_tail"
    )]
    pub impact: Option<InstallImpact>,
}

impl InstallScreen {
    pub fn approval(&self) -> ContentHash {
        ContentHash::of(&form::encode(self).expect("a screen holds only plain data"))
    }
}

/// Everything a pack may declare (DESIGN.md 4.2; step 2, 5.2). An ask grants nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    /// The pack's own name: every name it declares sits under it.
    pub name: Name,
    pub version: Version,
    pub body: BodyForm,
    /// Item 1 (D1).
    pub kinds: Vec<KindDecl>,
    /// Item 2 (D2).
    pub verbs: Vec<VerbDecl>,
    /// The effects its verbs reach that it declares itself (TRIAL[pack-2]).
    pub effects: Vec<EffectDecl>,
    /// Item 3 (D3), for a pack whose code arrives with a build.
    pub keys: Vec<KeyDecl>,
    /// Item 3, for a pack installed while the vault runs.
    pub values: Vec<KeyValue>,
    /// Item 4.
    pub jobs: Vec<JobDecl>,
    /// Item 5 (D5).
    pub hooks: Vec<HookDecl>,
    /// The kinds whose committed changes it hears, from a cursor the core keeps for it
    /// (DESIGN.md 4.3 item 8: "an ordered feed of committed changes to the kinds it named").
    // TRIAL[pack-13]: 4.3 item 8 relies on "the kinds it named" and 4.2 lists no item that names them; added here.
    pub hears: Vec<Name>,
    /// Item 6: the ports it offers, and the ports of others it fills (by name).
    pub ports_offered: Vec<PortDecl>,
    pub ports_filled: Vec<Name>,
    /// Item 7.
    pub words: Words,
    /// Item 8.
    pub grant_asked: GrantAsked,
    pub trust_asked: TrustAsked,
    /// Item 9.
    pub files: Vec<FileDecl>,
    /// D10: the shapes of the outside requests its verbs make with a secret, each with its class.
    // CHOICE[C73]: D10 is pack data, Secret's own `RequestTable`; placing the key and stripping the answer stay the broker's.
    pub requests: RequestTable,
    /// The risky Settings the pack asks the Owner to relax, each with its reason.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        rename = "switches_asked"
    )]
    pub risky_asked: Vec<RiskyAsked>,
    /// The kinds of work of its own the pack declares (need G4), each run by the core as tries of its entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work: Vec<WorkDecl>,
    /// The pack's sealed formats: each purpose its capsules are sealed for, with the class they are registered
    /// under (the encryption switch, design version 2, part 6). A purpose is under the pack's own name and is named
    /// once; the install refuses a format whose class conflicts with its purpose's. A declaration that names none
    /// keeps the bytes and the pin it had before this item existed.
    /// It can NOT: add a class beyond the three, name a purpose of the core's or of another pack, or change
    /// which algorithms a class is sealed with (that is the vault's policy, the Owner's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sealed_formats: Vec<SealedFormatDecl>,
    /// The agents the pack brings (`crate::agents`), each with its definition and the Grant it declares: the act
    /// that installs or upgrades this declaration names them all, and its one signature lets the pack's body admit
    /// them. A declaration that brings none keeps the bytes and the pin it had before this item existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<crate::agents::AgentBrought>,
    /// Kinds of this pack's own that a body of ANOTHER pack may name among the rows a held call of one of this
    /// pack's verbs binds (`crate::ActInput::binds`): such a row is frozen at the ask through the called verb's own
    /// view, and an act below the held call bound to it goes under the one yes. The ask shows the person only the
    /// row's key and this pack's name. A row of another kind of this pack's is refused at the ask
    /// (`gate.named_row_not_nameable`); a marked row the called verb's view does not give is held as an absent one,
    /// whether the vault holds it or not, so the caller learns nothing of it. A declaration that names none keeps
    /// the bytes and the pin it had before this item existed.
    /// It can NOT: show the calling pack's body a row, its content or its version; name a kind of the core's or of
    /// another pack (a name that is not one of this declaration's kinds marks nothing); or widen what any body reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_by_callers: Vec<Name>,
    /// Operations of ports, each as (port, operation), whose request is never sent a second time (need BROWSER-N6:
    /// a press, a payment): a request of one that this pack's verb sends, or that goes through a port this pack
    /// offers. When nobody can tell what became of such a send (no look-up, or one that cannot tell), the core asks
    /// nobody "send again": the act ends not confirmed and nothing leaves again. It wins over `safe_to_repeat`. A
    /// declaration that names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: stop a look-up, take back a request that left, or give back a hold (not confirmed is never zero).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub never_sent_again: Vec<(Name, Name)>,
    /// Entity kinds of this pack's own whose entities name their parent (an entity of the same kind, by its id in
    /// hex) in one of their fields, each as (kind, field) (need TASK-DEL). A delete or erase of such an entity
    /// takes the caller's pick for its children: the whole subtree goes with it, or the children are handed to its
    /// parent; a parent asked with no pick is refused (`memory.children_need_a_pick`), a leaf goes at once. A kind
    /// not named here is deleted and erased as before. A declaration that names none keeps the bytes and the pin
    /// it had before this item existed.
    /// It can NOT: name a kind of the core's or of another pack (such an entry marks nothing), reach an entity of
    /// another kind, or widen who may delete or erase: each row below is judged as its own delete or erase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parent_fields: Vec<(Name, String)>,
    /// Plain facts about verbs of this pack's own, each as (verb, mark) ([`crate::VerbMark`]): the core reads the mark
    /// where it would otherwise have to know the pack by its name. A verb may have more than one. A declaration that
    /// names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: name a verb of the core's or of another pack, or let in a call that fails a check the core has
    /// around the place where it reads the mark.
    // The marks and the citations are lists here, not fields of `VerbDecl` or `KindDecl`: a compiled pack's kinds come from the declaration the Owner accepted last, so letters said on a kind would be missing on every old vault until the Owner accepts the upgrade.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verb_marks: Vec<(Name, crate::VerbMark)>,
    /// Plain facts about kinds of this pack's own, each as (kind, mark) ([`crate::KindMark`]): the core reads the mark
    /// where it would otherwise have to know the pack by its name. A kind may have more than one. A declaration that
    /// names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: name a kind of the core's or of another pack, or let in a row that fails a check the core has
    /// around the place where it reads the mark.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kind_marks: Vec<(Name, crate::KindMark)>,
    /// How rows of this pack's own kinds are cited to a model, each as (kind, citation) ([`crate::Citation`]): the
    /// letters of the short number a row takes, or that it takes none. A kind not named here is cited by the ordinary
    /// letters of its table. A declaration that names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: name a kind of the core's or of another pack, take letters that the core or a pack in force longer
    /// has, or change a number that was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited: Vec<(Name, crate::Citation)>,
    /// The kinds of file this pack keeps ([`crate::FileKindDecl`]): for each, the kind of a file and of its versions,
    /// the fields by which a version's row says its number, its bytes and that it is archived, and the read whose power
    /// opens a file at its place. The core reads a person's picture face and a pack's file check by this alone: where
    /// no pack names a kind of file, no picture face is set or shown. A declaration that names none keeps the bytes
    /// and the pin it had before this item existed.
    /// It can NOT: name a kind or a verb of the core's or of another pack, or show anybody a row: the core reads the
    /// rows as this pack's own body would be shown them in that act, and judges the read's power as for a call of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_kinds: Vec<crate::FileKindDecl>,
    /// Only a pack declaring these bindings may ask Memory to settle claims.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement: Option<SettlementDecl>,
    /// The carries this pack declares as a BRIDGE (need G34, [`crate::CarryDecl`]): the entry whose run forwards
    /// calls of the person who started it, and the verbs it may forward. The install shows the Owner one line per
    /// carry and refuses a target that is direct-only, missing, another bridge's entry, or a write under
    /// `reads_only`. A declaration that names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: name a caller, a power, a payer or a place; give the bridge any power of a target (the forward
    /// is judged for the caller alone, and the bridge's Grant is never read for it).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carries: Vec<crate::CarryDecl>,
    /// The kinds of room binding this pack keeps ([`crate::room_binding::RoomBindingDecl`]): the
    /// plain table kind, the write that makes a binding, and the purpose the room's conversation
    /// id is made under. Kept on `Declaration` (not `KindDecl`) so a compiled pack's guard holds
    /// on an older vault before the Owner accepts an upgrade. A declaration that names none keeps
    /// its bytes and its pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub room_bindings: Vec<crate::room_binding::RoomBindingDecl>,
    /// Verbs of this pack's own that run under a room binding ([`crate::room_binding::BoundVerbDecl`]),
    /// naming the binding kind (own or another pack's) and the closed event shape for writes. A
    /// declaration that names none keeps its bytes and its pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bound_verbs: Vec<crate::room_binding::BoundVerbDecl>,
    /// Verbs of this pack's own that no forward reaches, nor any call nested inside a forward (need G34, design
    /// part e): the caller calls them directly. [`Declaration::is_direct_only`] adds what every verb's shape
    /// already says ([`VerbDecl::is_direct_only`]). A declaration that names none keeps the bytes and the pin it
    /// had before this item existed.
    /// It can NOT: lift the mark a verb's shape sets, or mark a verb of the core's or another pack's.
    // CHOICE[G34-direct-only]: the declared flag is a list on the declaration, not a field of `VerbDecl`: 95 verb literals across the workspace, six packs among them, name every field of `VerbDecl`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct_only: Vec<Name>,
    /// Verbs that run the caller's program. Only these may use [`crate::CoreCalls::call_as_caller`].
    /// Omit an empty list so older declarations keep their exact bytes and pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs_caller_program: Vec<Name>,
    /// Read-outside operations (port, operation) that send only bare GETs under this pack's
    /// any-host floor, even when a provider's paid GET has the same destination and path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plain_reads: Vec<(Name, Name)>,
    /// The forms its offers name, each with its shape ([`FormDecl`], ARCH-0053): what each verb, each port it offers
    /// and each operation of one takes and gives. A form here is under the pack's own name and is declared once; the
    /// shape of another owner's form is that owner's to state, and a form declared nowhere stays a name alone. A
    /// declaration that names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: change what a verb or a port is called with, widen what the pack may do, or have the core read a
    /// form: the core reads the frame around it alone. A form that no offer and no other form names is idle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<FormDecl>,
    /// The kinds of definition this pack understands (a board, a start: [`crate::definition`]), each with the block
    /// kinds it reads in one, and where it has them the presets it ships and the policy its author wrote. A
    /// declaration that names none keeps the bytes and the pin it had before this item existed.
    /// It can NOT: name a kind that is not this pack's own text entity laid out as a tree, or a file this
    /// declaration does not list; make a definition, or give anybody a read or a write of one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<crate::definition::DefinitionDecl>,
    /// Privileged act powers (`x.power.y`) declared by this pack or the core, replacing live
    /// `<first>.owner_open.<rest>` Setting keys. A declaration that names none keeps the exact
    /// canonical bytes and pin it had before this item existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub act_powers: Vec<ActPowerDecl>,
    /// The keys this pack keeps no longer as Settings: each choice is a field of a preset it ships, which it reads there
    /// ([`crate::CoreCalls::setting_decided`]). The name stays a route to that field, with the places and the type it
    /// had and under the same authority: `setting.read`, `setting.set` and `setting.clear` of it read, make and take back
    /// an edit of the preset at a place, and the values an old vault holds become such edits when it opens. A name is
    /// here or in `keys`, never in both. A declaration that names none keeps the bytes and the pin it had before this
    /// item existed.
    /// It can NOT: take a name a declaration still uses as a Setting, have its values meet, or put a default in a vault.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired_keys: Vec<KeyDecl>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<ReplaceTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switches_off: Vec<SwitchOffAsk>,
    /// Setting keys and taint labels for the Gate's runner fence policy.
    /// Omitted when `None` so declarations without one keep their exact serialized bytes and pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence_policy: Option<FencePolicyDecl>,
    /// One or two sentences stating why this pack exists (rebuild-from-reason / UP-2).
    /// Omitted when `None` so declarations without one keep their exact serialized bytes and pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    /// Member pack pins brought together by a Bundle declaration (`BodyForm::None` + `brings`).
    /// Omitted when empty so declarations without one keep their exact serialized bytes and pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brings: Vec<Pin>,
    /// Lineage pins of the parent pack(s) this declaration split from (1) or merged from (2) (B19 / UP-9).
    /// Omitted when empty so declarations without parents keep their exact serialized bytes and pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<Pin>,
}

/// A kind of work a pack declares (need G4; DESIGN.md 3.15 Run, direction D4: "a run can be cut at any point and
/// opened again with every effect done once"; choice C75: "a pack declares 'may be taken again' on a kind of
/// work"). A body enqueues one piece of it with its answer ([`crate::EnqueueWork`]); the core then runs the kind's
/// ENTRY, the verb of the same name, once per try ([`crate::WorkTry`]), as the pack's own act, and the entry
/// answers with the next move ([`crate::NextMove`]). The entry is declared [`Callers::CoreOnly`] with the class
/// of an entry only the core calls, so no caller's input reaches it. Run keeps the work, its tries and their
/// ends; the pack keeps no state of the queue.
/// It can NOT: be enqueued by another pack; run under any power but its own pack's Grant; be tried again without
/// a person unless it says so here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDecl {
    /// The kind's name, and the name of its entry: a verb of this pack that only the core calls.
    pub name: Name,
    /// "May be taken again": a next try needs no person. Off (the design's default): a try that was cut short
    /// after it started stays unconfirmed and blocks the next one, and a try that failed waits for a person.
    pub may_be_taken_again: bool,
    /// The words of the entry's own refusals after which the core makes the next try by itself, for a kind that
    /// may be taken again. The entry's own answer "try again after" is always one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried_again_on: Vec<Name>,
}

impl WorkDecl {
    /// A kind of work that is not taken again without a person.
    pub fn new(name: Name) -> WorkDecl {
        WorkDecl {
            name,
            may_be_taken_again: false,
            tried_again_on: Vec::new(),
        }
    }
    /// The kind may be taken again: the core makes the next try after a try that lapsed, after the entry's own
    /// "try again after", and after a refusal of the entry with one of these words.
    pub fn may_be_taken_again(mut self, after_refusals: &[Name]) -> WorkDecl {
        self.may_be_taken_again = true;
        self.tried_again_on = after_refusals.to_vec();
        self
    }
}

impl Declaration {
    /// An empty declaration of a pack of this name and version, with no body.
    pub fn new(name: Name, version: Version) -> Declaration {
        Declaration {
            name,
            version,
            body: BodyForm::None,
            kinds: Vec::new(),
            verbs: Vec::new(),
            effects: Vec::new(),
            keys: Vec::new(),
            values: Vec::new(),
            jobs: Vec::new(),
            hooks: Vec::new(),
            hears: Vec::new(),
            ports_offered: Vec::new(),
            ports_filled: Vec::new(),
            words: Words::default(),
            grant_asked: GrantAsked::default(),
            trust_asked: TrustAsked::default(),
            files: Vec::new(),
            requests: RequestTable::default(),
            risky_asked: Vec::new(),
            work: Vec::new(),
            sealed_formats: Vec::new(),
            agents: Vec::new(),
            named_by_callers: Vec::new(),
            never_sent_again: Vec::new(),
            parent_fields: Vec::new(),
            verb_marks: Vec::new(),
            kind_marks: Vec::new(),
            cited: Vec::new(),
            file_kinds: Vec::new(),
            settlement: None,
            carries: Vec::new(),
            room_bindings: Vec::new(),
            bound_verbs: Vec::new(),
            direct_only: Vec::new(),
            runs_caller_program: Vec::new(),
            plain_reads: Vec::new(),
            forms: Vec::new(),
            definitions: Vec::new(),
            act_powers: Vec::new(),
            retired_keys: Vec::new(),
            replaces: Vec::new(),
            switches_off: Vec::new(),
            fence_policy: None,
            intent: None,
            brings: Vec::new(),
            parents: Vec::new(),
        }
    }

    /// Whether this pack brings other pins together without a body of its own.
    pub fn is_bundle(&self) -> bool {
        self.body == BodyForm::None && !self.brings.is_empty()
    }

    /// Why this pack exists, when its author says so.
    pub fn intent(&self) -> Option<&str> {
        self.intent.as_deref()
    }

    /// Whether `verb`, a verb of this declaration, is DIRECT-ONLY (need G34, design part e): its shape says so
    /// ([`VerbDecl::is_direct_only`]) or this declaration lists it in `direct_only`. No forward reaches it, nor any
    /// call nested inside a forward: the Gate asks this at every forward and at every nested call under one.
    pub fn is_direct_only(&self, verb: &VerbDecl) -> bool {
        verb.is_direct_only() || self.direct_only.contains(&verb.name)
    }

    /// Only a pack's own verbs can be marked as running the caller's program.
    pub fn runs_caller_program(&self, verb: &Name) -> bool {
        self.runs_caller_program.contains(verb) && verb.is_under(&self.name)
    }

    /// The form an offer of this declaration says by `name`: a verb's `input` or `output`, a port's, an operation's
    /// `request` or `answer`. `None`: this declaration does not state its shape.
    pub fn form(&self, name: &Name) -> Option<&FormDecl> {
        self.forms.iter().find(|form| &form.name == name)
    }

    /// What this pack says of the definitions kept as `kind`: which block kinds it reads there. `None`: it
    /// understands no such definition.
    pub fn definition(&self, kind: &Name) -> Option<&crate::definition::DefinitionDecl> {
        self.definitions
            .iter()
            .find(|definition| definition.kind == *kind)
    }

    /// The same declaration with every list in one order, so that two declarations that say the
    /// same thing encode to the same bytes. Lists are sorted by their name (a file by its path, a
    /// request shape by host, method and path); lists inside the lower notions' types that are
    /// sets are sorted too. A list a duplicate sits in keeps both copies: `validate` refuses it.
    /// The places inside a form are no set and stay as they were declared ([`FormShape`]).
    pub fn canonical(&self) -> Declaration {
        let mut d = self.clone();
        d.replaces.sort();
        d.switches_off.sort();
        d.brings.sort();
        d.parents.sort();
        d.kinds.sort_by(|a, b| a.name.cmp(&b.name));
        for k in &mut d.kinds {
            k.erased_with.sort();
            k.goes_with.sort();
        }
        d.verbs.sort_by(|a, b| a.name.cmp(&b.name));
        for v in &mut d.verbs {
            v.ports.sort();
            v.effects.sort();
            v.losses.sort_by_key(|l| loss_rank(*l));
        }
        d.effects.sort_by(|a, b| a.name.cmp(&b.name));
        d.carries.sort_by(|a, b| a.entry.cmp(&b.entry));
        d.room_bindings.sort();
        d.bound_verbs.sort();
        d.direct_only.sort();
        d.runs_caller_program.sort();
        d.plain_reads.sort();
        d.keys.sort_by(|a, b| a.name.cmp(&b.name));
        d.retired_keys.sort_by(|a, b| a.name.cmp(&b.name));
        for k in d.keys.iter_mut().chain(&mut d.retired_keys) {
            k.places.sort();
            k.on_change.jobs_armed_again.sort();
            k.on_change.waits_cleared.sort();
        }
        d.values.sort_by(|a, b| a.key.cmp(&b.key));
        d.jobs.sort_by(|a, b| a.name.cmp(&b.name));
        d.hooks.sort_by(|a, b| a.name.cmp(&b.name));
        for h in &mut d.hooks {
            h.actors.sort();
            h.outcomes.sort();
            if let HookAt::Before(s) | HookAt::After(s) = &mut h.at {
                s.keys.sort();
            }
        }
        d.hears.sort();
        d.ports_offered.sort_by(|a, b| a.name.cmp(&b.name));
        for p in &mut d.ports_offered {
            p.operations.sort_by(|a, b| a.name.cmp(&b.name));
        }
        d.ports_filled.sort();
        d.words.purposes.sort();
        d.words.receipt_words.sort();
        d.words.error_words.sort();
        d.words.role_presets.sort_by(|a, b| a.role.cmp(&b.role));
        for p in &mut d.words.role_presets {
            p.powers.sort();
        }
        d.files.sort_by(|a, b| a.path.cmp(&b.path));
        d.requests
            .shapes
            .sort_by(|a, b| (&a.host, &a.method, &a.path).cmp(&(&b.host, &b.method, &b.path)));
        d.risky_asked.sort_by(|a, b| a.key.cmp(&b.key));
        d.work.sort_by(|a, b| a.name.cmp(&b.name));
        for w in &mut d.work {
            w.tried_again_on.sort();
        }
        d.sealed_formats.sort_by(|a, b| a.purpose.cmp(&b.purpose));
        d.agents.sort_by(|a, b| a.name.cmp(&b.name));
        d.named_by_callers.sort();
        d.never_sent_again.sort();
        d.parent_fields.sort();
        d.verb_marks.sort();
        d.kind_marks.sort();
        d.cited.sort();
        d.file_kinds.sort();
        d.forms.sort();
        d.definitions.sort_by(|a, b| a.kind.cmp(&b.kind));
        for definition in &mut d.definitions {
            definition.sort();
        }
        d.act_powers
            .sort_by(|a, b| a.verb.cmp(&b.verb).then(a.power.cmp(&b.power)));
        d
    }

    // CHOICE[T16]: a declaration's bytes are the stored form, version 1, of its canonical value; its pin is the plain hash of exactly those bytes.
    /// The canonical bytes: the stored form, version 1 (`core_rows::form`), of [`Self::canonical`]. Every field
    /// is written by name, and an item that says nothing new (no effect outside, no switch asked) is left out, so
    /// a declaration written before such an item existed keeps its bytes and its pin.
    pub fn encode(&self) -> Vec<u8> {
        form::encode(&self.canonical()).expect("a declaration encodes: every field is plain data")
    }

    /// The content hash: the plain hash of the canonical bytes.
    pub fn content_hash(&self) -> ContentHash {
        ContentHash::of(&self.encode())
    }

    pub fn pin(&self) -> Pin {
        Pin {
            name: self.name.clone(),
            version: self.version,
            hash: self.content_hash(),
        }
    }

    /// Reads canonical bytes back. Only bytes that are exactly the canonical encoding of what they
    /// decode to are taken, so one declaration has one form and one hash.
    pub fn decode(bytes: &[u8]) -> Result<Declaration, Refusal> {
        let unreadable = |why: String| Refusal::new(words::DECLARATION_UNREADABLE, why);
        let decl: Declaration = form::decode(bytes).map_err(|e| unreadable(e.to_string()))?;
        if decl.encode() != bytes {
            return Err(unreadable(
                "the bytes are not the declaration's canonical form: a list is out of its order"
                    .to_string(),
            ));
        }
        decl.check_overrides()?;
        Ok(decl)
    }

    /// Reads the bytes a pin was made of: the pin is checked against the bytes as stored, then they are read.
    pub fn decode_pinned(bytes: &[u8], hash: &ContentHash) -> Result<Declaration, Refusal> {
        if ContentHash::of(bytes) != *hash {
            return Err(Refusal::new(
                words::DECLARATION_UNREADABLE,
                "the bytes are not the ones the pin was made of",
            ));
        }
        Declaration::decode(bytes)
    }

    /// The one list used for the preview, authority checks and writes. There is no entry for
    /// `risky_asked`: that earlier form asks a question, without specifying a value.
    pub fn overrides(&self) -> impl Iterator<Item = (&Name, Value)> {
        self.replaces
            .iter()
            .map(|r| (&r.target, r.value.clone()))
            .chain(
                self.switches_off
                    .iter()
                    .map(|s| (&s.target, Value::Bool(false))),
            )
    }

    pub fn check_overrides(&self) -> Result<(), Refusal> {
        let mut targets = BTreeSet::new();
        let invalid = |target: &Name| {
            Refusal::new(
                words::DECLARATION_UNREADABLE,
                format!(
                    "{target}: an override needs one qualified target, a purpose and a compatible value"
                ),
            )
        };
        for (target, purpose) in self
            .replaces
            .iter()
            .map(|r| (&r.target, &r.purpose))
            .chain(self.switches_off.iter().map(|s| (&s.target, &s.purpose)))
        {
            if !target.as_str().contains('.')
                || purpose.trim().is_empty()
                || !targets.insert(target)
                || self.values.iter().any(|v| &v.key == target)
            {
                return Err(invalid(target));
            }
        }
        for r in &self.replaces {
            if std::mem::discriminant(&r.compatibility) != std::mem::discriminant(&r.value) {
                return Err(invalid(&r.target));
            }
        }
        Ok(())
    }

    /// Every class, effect, power, port and switch this declaration names, each with the table that owns it.
    /// Made from the declaration's own fields, so a name cannot be used and left out of the list.
    pub fn names_used(&self) -> Vec<NameUsed> {
        let mut used = Vec::new();
        let mut add = |table: NameTable, name: &Name, by: &Name| {
            used.push(NameUsed {
                table,
                name: name.clone(),
                by: by.clone(),
            })
        };
        for verb in &self.verbs {
            if let Access::Write { class, .. } = &verb.access {
                add(NameTable::CheckinClass, class, &verb.name);
            }
            for effect in &verb.effects {
                add(NameTable::Effect, effect, &verb.name);
            }
            add(NameTable::Power, &verb.power, &verb.name);
            for call in verb.ports.iter().chain(&verb.fills) {
                add(NameTable::Port, &call.port, &verb.name);
            }
        }
        for job in &self.jobs {
            if let Some(power) = &job.power {
                add(NameTable::Power, power, &job.name);
            }
            if let core_decls::schedule::ArmBy::Power(power) = &job.arm_by {
                add(NameTable::Power, power, &job.name);
            }
        }
        for power in &self.grant_asked.powers {
            add(NameTable::Power, power, &self.name);
        }
        for preset in &self.words.role_presets {
            for power in &preset.powers {
                add(NameTable::Power, power, &self.name);
            }
        }
        for port in &self.ports_filled {
            add(NameTable::Port, port, &self.name);
        }
        for asked in &self.risky_asked {
            add(NameTable::SettingKey, &asked.key, &self.name);
        }
        for (target, _) in self.overrides() {
            add(NameTable::SettingKey, target, &self.name);
        }
        used.sort();
        used.dedup();
        used
    }

    /// True when this declaration itself declares the name: an effect of its own, a port it offers, the power
    /// that is the name of one of its verbs, or `setting.key.<K>` for one of its own risky Setting keys.
    pub fn declares(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::Effect => self.effects.iter().any(|e| &e.name == name),
            NameTable::Port => self.ports_offered.iter().any(|p| &p.name == name),
            NameTable::Power => {
                self.verbs.iter().any(|v| &v.name == name)
                    || self.act_powers.iter().any(|ap| &ap.power == name)
                    || name
                        .as_str()
                        .strip_prefix("setting.key.")
                        .is_some_and(|key| {
                            self.keys
                                .iter()
                                .any(|k| k.name.as_str() == key && !k.set_by.is_normal())
                        })
            }
            NameTable::Verb => self.verbs.iter().any(|v| &v.name == name),
            NameTable::Kind => self.kinds.iter().any(|k| &k.name == name),
            NameTable::CheckinClass | NameTable::SettingKey => false,
        }
    }

    /// The names this declaration uses that neither it nor a table in force declares. The build refuses a
    /// declaration for which this is not empty.
    pub fn unresolved(&self, tables: &dyn NameTables) -> Vec<NameUsed> {
        self.names_used()
            .into_iter()
            .filter(|u| !self.declares(u.table, &u.name) && !tables.holds(u.table, &u.name))
            .collect()
    }
}

/// A fixed order of the four losses, for the canonical form (Setting's `Loss` has no `Ord`).
pub fn loss_rank(loss: Loss) -> u8 {
    match loss {
        Loss::DataWithNoCopy => 0,
        Loss::MoneyLeaving => 1,
        Loss::SecretLeaving => 2,
        Loss::OwnerLockedOut => 3,
    }
}

#[cfg(test)]
mod output_placement_tests {
    use super::*;

    #[test]
    fn verb_decl_omitted_output_placement_defaults_to_caller_home_unstamped_and_keeps_legacy_bytes()
    {
        let mut decl = Declaration::new(Name::new("sample"), Version::new(0, 1, 0));
        let verb = VerbDecl::read(
            Name::new("sample.read"),
            Name::new("sample.in"),
            Name::new("sample.out"),
        );
        assert_eq!(verb.output_placement, None);
        assert_eq!(
            verb.effective_output_placement(),
            OutputPlacement::CallerHome {
                band: core_rows::scope::level::UNSTAMPED,
            }
        );
        decl.verbs.push(verb);
        let bytes = decl.encode();
        assert!(
            !bytes
                .windows(b"output_placement".len())
                .any(|w| w == b"output_placement"),
            "omitted output_placement must not appear in serialized declaration bytes"
        );
        let decoded = Declaration::decode(&bytes).expect("legacy bytes decode cleanly");
        assert_eq!(decoded.pin(), decl.pin());
        assert_eq!(
            decoded.verbs[0].effective_output_placement(),
            OutputPlacement::caller_home_unstamped()
        );

        let unknown = OutputPlacement::from_tag("future.unknown.target");
        assert!(matches!(unknown, OutputPlacement::Unknown(_)));
        assert_eq!(
            unknown.effective(),
            OutputPlacement::caller_home_unstamped()
        );

        let mut explicit = decl.clone();
        explicit.verbs[0] =
            explicit.verbs[0]
                .clone()
                .with_output_placement(OutputPlacement::SourceSelector {
                    selector: Name::new("sample.source"),
                });
        let explicit_bytes = explicit.encode();
        let explicit_back = Declaration::decode(&explicit_bytes).expect("explicit round-trips");
        assert_eq!(
            explicit_back.verbs[0].effective_output_placement(),
            OutputPlacement::SourceSelector {
                selector: Name::new("sample.source"),
            }
        );
    }
}

#[cfg(test)]
mod fence_policy_tests {
    use super::*;

    #[test]
    fn declaration_fence_policy_omits_none_bytes_and_round_trips_some() {
        let base = Declaration::new(Name::new("sample"), Version::new(0, 1, 0));
        assert_eq!(base.fence_policy, None);
        let bytes_none = base.encode();
        assert!(
            !bytes_none
                .windows(b"fence_policy".len())
                .any(|w| w == b"fence_policy"),
            "omitted fence_policy must not appear in serialized declaration bytes"
        );
        let decoded_none = Declaration::decode(&bytes_none).expect("none declaration decodes");
        assert_eq!(decoded_none.fence_policy, None);
        assert_eq!(decoded_none.encode(), bytes_none);
        assert_eq!(decoded_none.pin(), base.pin());

        let policy = FencePolicyDecl {
            foreign_fence: Name::new("sample.foreign.fence"),
            unproven_fence: Name::new("sample.unproven_fence"),
            unproven_fence_payment_keys: Name::new("sample.unproven_fence.payment_keys"),
            network: Name::new("sample.network"),
            label_fence_unproven: Name::new("sample.fence_unproven"),
            label_foreign_code_reaches_the_engine: Name::new(
                "sample.foreign_code_reaches_the_engine",
            ),
        };
        let mut with_policy = base.clone();
        with_policy.fence_policy = Some(policy.clone());
        let bytes_some = with_policy.encode();
        assert_ne!(bytes_some, bytes_none);
        let decoded_some =
            Declaration::decode(&bytes_some).expect("some fence_policy declaration decodes");
        assert_eq!(decoded_some.fence_policy.as_ref(), Some(&policy));
        assert_eq!(decoded_some.encode(), bytes_some);
        assert_eq!(decoded_some.pin(), with_policy.pin());
    }
}

#[test]
fn b19_declaration_parents_omits_empty_bytes_and_round_trips_two_parents() {
    let version = Version::new(1, 0, 0);
    let mut pack = Declaration::new(Name::new("inbox"), version);
    pack.intent = Some("Read incoming mail.".into());
    let mut split = pack.clone();
    split
        .parents
        .push(Declaration::new(Name::new("mail"), version).pin());

    // Recreate the old named record independently of the empty-field omission rule.
    // Once the pin is removed there are no binary fields in this example.
    let mut old = serde_json::to_value(&split).unwrap();
    old.as_object_mut().unwrap().remove("parents").unwrap();
    let before = form::encode(&old).unwrap();
    let bytes = pack.encode();
    assert_eq!(bytes, before);
    assert!(!bytes.windows(b"parents".len()).any(|w| w == b"parents"));
    assert_eq!(
        pack.pin(),
        Pin {
            name: pack.name.clone(),
            version,
            hash: ContentHash::of(&before),
        }
    );
    assert_eq!(Declaration::decode(&before).unwrap(), pack);

    let mut merged = split.clone();
    merged
        .parents
        .push(Declaration::new(Name::new("alerts"), version).pin());
    let pin = merged.pin();
    merged.parents.reverse();
    assert_eq!(pin, merged.pin());
    for decl in [split, merged] {
        let decoded = Declaration::decode_pinned(&decl.encode(), &decl.pin().hash).unwrap();
        assert_eq!(decoded, decl.canonical());
        assert_eq!(decoded.pin(), decl.pin());
    }
}
