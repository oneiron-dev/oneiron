//! What a body may rely on while it runs, and how it answers (DESIGN.md 4.3 items 2, 4 and 11;
//! 4.6; 4.7).
//!
//! A compiled body ([`CompiledBody`]) is called with ONE context ([`ActContext`]), a view already
//! narrowed by the Gate, and its input bytes, and ANSWERS with its output bytes and a `Batch`. It
//! never writes, never checks a permission, never asks on its own. What it may ask of the core
//! while it runs is the narrow [`CoreCalls`], which the Gate implements.
//!
//! The core reads what it must judge (the place, the audience, the amount and the payer's line)
//! from a frame around the input ([`ActInput`]), as the verb's declaration says; the arguments
//! inside the frame are the pack's and the core never reads them.

use crate::declaration::{
    HookDecl, OutcomeKind, PayerLine, Phase, PlaceFrom, PortCall, Quote, ShownTo, VerbDecl,
};
use crate::leave::{Plan, Report, WaitMode, Window, WindowCodec};
use crate::outside::PortAnswer;
use crate::outside::named;
use crate::run_evidence::{EvidenceRef, ProducerFact, RunPage, RunWindow};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
pub use core_decls::grant::OwnerAccess;
use core_decls::setting::Value;
use core_rows::form;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The Settings in force for an act, by key, as values (read by the Gate at one moment: SG-3).
pub type SettingsInForce = BTreeMap<Name, Value>;

/// Issuer snapshot at a cap event or an upward usage sample.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetHit {
    /// The line's stored key, as Line names it.
    pub line: Vec<u8>,
    /// The line's period: a new period starts with no marks.
    pub period: u64,
    pub held: u64,
    pub spent: u64,
    pub cap: u64,
}

/// The one context a verb's body is called with: what a pack may rely on (DESIGN.md 4.3 item 2).
/// The power was judged before the body ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActContext {
    /// The proved actor: a person, or for work no person started the pack under its own Grant.
    // TRIAL[pack-9]: People's PersonId is not in Pack's manifest; the proved person is Grant's `Holder` (a person, a machine or a pack, by id).
    pub actor: Holder,
    /// Who the act is for (the person an agent acts for; the actor itself otherwise).
    pub for_whom: Holder,
    /// The place of the act, as its declaration reads it (`PlaceFrom`).
    pub place: Place,
    /// The Settings in force, as values: the keys the pack declared, read at one moment.
    pub settings: SettingsInForce,
    /// The moment of the act, on the recording clock.
    pub at: Moment,
    /// The act's id: the key an outside effect is sent under (idempotent sends; GA-5).
    pub act: Id,
    /// What the reader of this act may see, at the act's moment: the one scope value, made by the Gate from
    /// proved facts. The body reads it; neither its input nor its view supplies one.
    // CHOICE[T13]: the body is handed the reader's scope as the one read-only value of core-rows; judging it stays core-scope's.
    pub scope: ScopeValue,
}

impl ActContext {
    /// True when this act is `pack`'s OWN: an act the core started for the pack itself under the pack's own Grant
    /// (its job's firing, its armed job at a subject, its entry that hears, its outcome entry, its work's try),
    /// and every call a body makes inside such an act back into the same pack. False for a call by hand: a
    /// person's, a machine's, and another pack's call of the same verb, whoever holds the power. A body passes its
    /// own pack's name. The answer is read from the proved actor the Gate filled (`actor`), by the rule the Gate
    /// itself names a pack's holder with (`core_decls::grant::pack_holder`): nothing of the input reaches it.
    /// A FILL is the act of whoever started the call it answers: an entry that fills a port for another pack's
    /// job is NOT the filler's own act (its actor is the first holder of the chain, the calling pack; need G1).
    /// The answer says who STARTED the chain of calls, not who called last: inside the pack's own act, a verb of
    /// another pack that calls back into this pack is still inside the pack's own act, with arguments that other
    /// pack chose. A verb that must be reached by the core alone, with input the core made, is declared
    /// `Callers::CoreOnly`; this function does not say that.
    /// It can NOT tell which of the pack's own acts this is (the body's `name` says that), and it says nothing of
    /// who the act is for (`for_whom`).
    pub fn is_own_act_of(&self, pack: &Name) -> bool {
        self.actor == core_decls::grant::pack_holder(pack)
    }

    /// True when the act's proved actor (`actor`) is a person among `owners`, the list the Gate read for this act
    /// (`cx.actor_is_owner(&core.owners()?)`; the packs' need CRIT-OWNER). False for a pack's own act, for a
    /// machine, and for an agent or a member who acts FOR an Owner: `for_whom` is not asked.
    /// Like [`ActContext::is_own_act_of`] it says who STARTED the chain of calls, not who called last: a verb that
    /// another pack's body calls inside an Owner's act is told "an Owner", with arguments that other pack chose.
    /// "The Owner decided this call" is `actor_is_owner(..) && !core.called_by_a_body()`.
    /// It can NOT tell how the actor was proved (a sign-in or the Owner's key: an act that needs the key is the
    /// core's to ask), whether that Owner is a human or an agent, or anything of any other person.
    pub fn actor_is_owner(&self, owners: &[Id]) -> bool {
        self.actor
            .person_id()
            .is_some_and(|person| owners.contains(&person))
    }
}

/// The effect a verb's declaration lists (`VerbDecl::effects`) to say that a MODEL ANSWERS it (need N4): only such a
/// verb's body may name the model that made its words ([`Answer::served_by_model`]), and only at the MODEL SLOT, the
/// port `model.slot`: a verb of the pack that offers that port, or the entry that fills an operation of it when a
/// verb of that pack called it. The effect alone opens nothing: a pack's own word is not the door. The core
/// declares the effect; it is not guarded and asks nobody.
pub const EFFECT_A_MODEL_ANSWERS: Name = Name::new("gate.a_model_answers");
/// The longest name of a model an answer may give ([`Answer::served_by_model`]), in bytes, for each of its two
/// names: the bound of a name in the catalogue of models. Receipts carry the names to every machine.
pub const MODEL_NAME_BYTES: usize = 200;
/// The effect a verb's declaration lists to say that it COMPILES A KIT for a model to read (need N4): only such a
/// verb's body may hand on the kit's id ([`Answer::handed_kit`]). Declared by the core; not guarded.
pub const EFFECT_COMPILES_A_KIT: Name = Name::new("gate.compiles_a_kit");

// CHOICE[C62]: a body answers with the changes it proposes and what must still be true; the Gate alone writes the whole batch.
/// What a body answers with: its output bytes, and the rows it wants changed with what it expects
/// to be still true. The Gate applies the batch whole, with the receipt, or refuses a stale one
/// (DESIGN.md 4.7; GA-6).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Answer {
    pub output: Vec<u8>,
    pub batch: Batch,
    /// Set when the body cannot finish before an inner act it started is decided ([`InnerCall::Held`]). The
    /// act is then not done and not refused: the Gate applies nothing of this answer, keeps the act waiting on
    /// that inner act, and calls the body again when it is decided.
    pub waits_on: Option<HeldAct>,
    /// What the try this act is a step of was asked to read, one entry per source; empty (the
    /// default): the try reads no named source, and the core writes no read coverage for it. The
    /// pack tells what was ASKED; what was READ the core's view witnesses, and no body can say it.
    pub asked: Vec<AskedToRead>,
    /// The jobs of its own pack the body arms or disarms with this act (need G81); empty: none. The Gate writes
    /// the due rows in the commit of this answer's batch, or refuses the whole act.
    pub arms: Vec<ArmMove>,
    /// The pieces of work of its own pack's declared kinds the body enqueues with this act (need G4); empty: none.
    /// The Gate makes Run's work and its first try in the commit of this answer's batch, or refuses the whole act.
    pub work: Vec<EnqueueWork>,
    /// For the entry of a kind of work only (need G4): what the core does with the work after this try. Every
    /// other act leaves the default, and the Gate reads it for no other.
    pub next: NextMove,
    /// The word the receipt of this act ends in when the act is DONE (needs SLATE-CR-3, CLIP-N3): one of the
    /// `words.receipt_words` the body's own pack declared; `None` (the default): the receipt carries no word, as
    /// before. A word the pack did not declare refuses the whole act (`gate.receipt_word_not_declared`). It can
    /// NOT name a word of another pack or of the core, change how the act ended, or reach the receipt of an act
    /// that waits or is refused (a refusal's word is the refusal's own).
    pub ends_in: Option<Name>,
    /// The model that made the words of this act (need N4): the id of the model that was asked, then the model the
    /// answer itself said had answered when that is another one. Honoured only for a verb whose declaration lists
    /// the effect [`EFFECT_A_MODEL_ANSWERS`] and whose act stands at the model slot (a verb of the pack that offers
    /// the port `model.slot`, or the fill of that port when that pack called it); from any other verb it refuses
    /// the whole act (`gate.made_with_not_declared`). Each name is at most [`MODEL_NAME_BYTES`] bytes and neither
    /// empty nor only blanks, else the act is refused (`gate.model_name_out_of_bounds`). The Gate writes it on the
    /// receipt of this act and of every later act of the same try (`Receipt::made_with`), until a later answer
    /// names another; a next try of the same work says it too, until one of its own steps names another. It can
    /// NOT name a model for another act's receipt that is already written, for a try of another work, or for an
    /// act of a person that is a step of no try.
    pub served_by_model: Option<(String, Option<String>)>,
    /// The kit this act compiled for a model to read (need N4): its id. Honoured only for a verb whose declaration
    /// lists the effect [`EFFECT_COMPILES_A_KIT`]; from any other verb it refuses the whole act
    /// (`gate.made_with_not_declared`). The try keeps the last one, and the receipts that name a model name it
    /// too. It can NOT name a kit for another try, nor put a kit on a receipt that names no model.
    pub handed_kit: Option<Id>,
    /// The rows pieces of work of [`Answer::work`] are about (need MQ-N2), one entry per piece and row; empty (the
    /// default): about no row. The erase of a named row takes the work's key, bytes and left-over from Run's index
    /// (work still open keeps them until it ends), and the work stays a bare fact that it ran. It can NOT make the work's entry read
    /// the row, nor name a piece this answer does not enqueue (such an entry is ignored).
    pub work_about: Vec<WorkAbout>,
}

/// What a delete of an entity with children does with them (need TASK-DEL; [`CoreCalls::delete_own_kind_picked`]).
pub use core_rows::memory::ChildPick;

/// A row one piece of enqueued work is about ([`Answer::work_about`]): the piece by its kind and key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkAbout {
    pub kind: Name,
    pub key: Vec<u8>,
    pub about: RowKey,
}

/// One piece of work a body enqueues with its answer (need G4): a declared kind of its own pack
/// ([`crate::WorkDecl`]), a key, and the work's own bytes. The same kind and key is ONE piece of work: enqueued
/// again, while it is queued or after it ended, nothing is made and its bytes are not changed. The core runs the
/// kind's entry for it, on one machine, as the pack's own act ([`ActContext::is_own_act_of`]) at the place of
/// the act that enqueued it, under the pack's own Grant.
/// It can NOT: enqueue a kind another pack declared; be enqueued from a read; hand the entry anything but these
/// bytes (no caller's input reaches the entry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnqueueWork {
    pub kind: Name,
    pub key: Vec<u8>,
    pub bytes: Vec<u8>,
}

/// What the entry of a kind of work answers with, beside its batch (need G4): the next move, from Run's own
/// closed list. The entry's batch and the end of its try are ONE commit. A refusal of the entry ends the try
/// failed with the refusal's word and applies nothing. An entry can NOT wait on a held inner act yet: an answer of
/// [`Answer::waiting_on`] ends the try failed (`gate.work_entry_guarded`), so an entry calls only what is never held.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum NextMove {
    /// The work is done: no try follows, ever.
    #[default]
    Done,
    /// This try is over and the work is not done: the next try not before `after_ms` from now, handed `left`
    /// ([`WorkTry::left`]). Of a kind that may not be taken again the next try waits for a person.
    TryAgainAfter { after_ms: u64, left: Vec<u8> },
    /// The work is given up with this word: no try follows.
    GiveUp { word: Name },
}

/// What the entry of a kind of work is handed (need G4), as the `args` of its input frame: the work's key and
/// its own bytes as they were enqueued, the number of this try (1 for the first), and what the try before left.
/// Only the core makes this frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkTry {
    pub key: Vec<u8>,
    pub bytes: Vec<u8>,
    pub number: u32,
    /// What the try before answered with "try again after"; `None` for the first try, and after a try that
    /// left nothing (it refused, or it was cut short).
    pub left: Option<Vec<u8>>,
}

impl WorkTry {
    /// The try an entry of a kind of work was handed, from its input frame.
    pub fn read(input: &[u8]) -> Result<WorkTry, Refusal> {
        args_of_the_cores_frame(
            input,
            "the input of the entry of a kind of work is the core's frame of the try",
        )
    }
}

/// The row the Gate leaves for one answered call of a read that is recorded ([`crate::VerbDecl::logged_in`]), in the
/// pack's own kind, keyed by the act's id: who read, for whom, when, and what was asked (the arguments of the
/// call, as the caller sent them). It holds nothing of the answer and nothing the body made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadLogged {
    pub verb: Name,
    pub actor: Holder,
    pub for_whom: Holder,
    pub at: Moment,
    #[serde(with = "form::bytes")]
    pub asked: Vec<u8>,
}

impl ReadLogged {
    /// Reads the row of a logged read, as a body of the pack lists its log.
    pub fn read(row: &core_rows::store::Row) -> Option<ReadLogged> {
        row.read_in_form().ok()
    }
}

/// One move a body asks of the Schedule with its answer (need G81): "arm this declared job of mine for this row,
/// due at", and "disarm". The Gate alone writes the due row, in the same commit as the act's batch; Schedule keeps
/// the row and its back-off. A job is armed for ONE ROW of the pack's own (an account, an event, a checkout):
/// one due row per job and row, so arming again replaces the due time, and a disarm of what is not armed is no
/// fault. When it is due the tick fires the job ONCE, on the machine that holds the due row, as the pack's own
/// act ([`ActContext::is_own_act_of`]) at the place of that row, under the power the job declares from the
/// pack's own Grant, and hands the entry the row's key ([`armed_about`]). A due time in the past fires at the
/// next tick, late, once. A firing that fails is tried again after the job's own back-off. The arming ENDS, with
/// no firing, when the row it is about no longer stands (deleted, erased) and when the pack's Grant no longer
/// gives the job's power.
/// A firing may arm its own job again for the same row with another due time: the row stays, due then (a pull
/// that asks for its next pull). One firing per job, row and due time: an arming for a due time that already
/// fired for that row is not a new occurrence.
/// The job is declared per arming and at its subject (`JobDecl::new(name, When::PerArming).at_its_subject()`).
/// It can NOT: arm a job another pack declared or a job of the core; arm a job declared at the vault's level;
/// arm for a row of a kind its own pack did not declare, or for a row that neither its act's view gives nor its batch puts; arm from a read; reach any
/// row or power through the firing that the pack's own job would not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArmMove {
    /// Arm `job` for the row at `about`, due once at `due_at`.
    Arm {
        job: Name,
        about: RowKey,
        due_at: Moment,
    },
    /// Disarm `job` for the row at `about`.
    Disarm { job: Name, about: RowKey },
}

/// The row a firing of an armed job is about (need G81): the key the arming named, from the firing's input.
/// Only the core makes this frame for a firing; a call by hand of the same verb carries the caller's own
/// arguments, so a body asks [`ActContext::is_own_act_of`] before it trusts the key.
pub fn armed_about(input: &[u8]) -> Result<RowKey, Refusal> {
    args_of_the_cores_frame(
        input,
        "the input of a firing of an armed job is the core's frame of the row it is about",
    )
}

/// The arguments of a frame only the core makes, read as their form: the frame is decoded, then its `args`.
/// `what` is the sentence of the refusal for an input that is not such a frame.
fn args_of_the_cores_frame<T: serde::de::DeserializeOwned>(
    input: &[u8],
    what: &'static str,
) -> Result<T, Refusal> {
    let bad = |_| Refusal::new(words::INPUT_FRAME, what);
    let frame: ActInput = postcard::from_bytes(input).map_err(bad)?;
    postcard::from_bytes(&frame.args).map_err(bad)
}

/// One source a try was asked to read, as its pack tells it with a body's answer (Run's read
/// coverage, kind `run.read_coverage`): the row, the version of it the plan was made for, and the
/// parts of it, ranges `(from, up to)` in bytes of the row. No parts: the whole row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedToRead {
    pub source: RowKey,
    pub version: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<(u64, u64)>>,
}

impl AskedToRead {
    /// The whole row at this version.
    pub fn whole(source: RowKey, version: Id) -> AskedToRead {
        AskedToRead {
            source,
            version,
            parts: None,
        }
    }
}

impl Answer {
    /// The answer of a body that waits on an inner act.
    pub fn waiting_on(held: HeldAct) -> Answer {
        Answer {
            waits_on: Some(held),
            ..Answer::default()
        }
    }
    /// The same answer, which also arms `job` for the row at `about`, due once at `due_at` ([`ArmMove::Arm`]).
    pub fn arming(mut self, job: Name, about: RowKey, due_at: Moment) -> Answer {
        self.arms.push(ArmMove::Arm { job, about, due_at });
        self
    }
    /// The same answer, which also enqueues one piece of work of the pack's own kind `kind` under `key`
    /// ([`EnqueueWork`]).
    pub fn enqueuing(mut self, kind: Name, key: &[u8], bytes: Vec<u8>) -> Answer {
        self.work.push(EnqueueWork {
            kind,
            key: key.to_vec(),
            bytes,
        });
        self
    }
    /// [`Answer::enqueuing`] of work about the row `about` ([`Answer::work_about`], need MQ-N2). The `key` must be
    /// the row's id, or carry nothing of the row's content: Run keeps the work's id, a hash of the key, after the
    /// erase, so a key built from content could be found again by hashing guesses.
    pub fn enqueuing_about(
        mut self,
        kind: Name,
        key: &[u8],
        bytes: Vec<u8>,
        about: RowKey,
    ) -> Answer {
        self.work_about.push(WorkAbout {
            kind: kind.clone(),
            key: key.to_vec(),
            about,
        });
        self.enqueuing(kind, key, bytes)
    }
    /// The same answer, as the entry of a kind of work gives it: with the next move ([`NextMove`]).
    pub fn then(mut self, next: NextMove) -> Answer {
        self.next = next;
        self
    }
    /// The same answer, whose receipt ends in `word` when the act is done ([`Answer::ends_in`]).
    pub fn ending_in(mut self, word: Name) -> Answer {
        self.ends_in = Some(word);
        self
    }
    /// The same answer, made by `model`; `answered`: the model the answer itself named, when another
    /// ([`Answer::served_by_model`]).
    pub fn served_by(mut self, model: &str, answered: Option<&str>) -> Answer {
        self.served_by_model = Some((
            model.to_string(),
            answered.filter(|other| *other != model).map(str::to_string),
        ));
        self
    }
    /// The same answer, which hands on the kit it compiled ([`Answer::handed_kit`]).
    pub fn handing_kit(mut self, kit: Id) -> Answer {
        self.handed_kit = Some(kit);
        self
    }
    /// The same answer, which also disarms `job` for the row at `about` ([`ArmMove::Disarm`]).
    pub fn disarming(mut self, job: Name, about: RowKey) -> Answer {
        self.arms.push(ArmMove::Disarm { job, about });
        self
    }
}

// CHOICE[inner-call]: a call of another verb from a body ends done, held or refused; a held act is named by an opaque id and is no refusal.
/// How a call of another verb from a body ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a held inner act is neither done nor refused"]
pub enum InnerCall {
    /// The inner act is done: its output.
    Done(Vec<u8>),
    /// The inner act waits (for an ask, for a decision). The body answers [`Answer::waiting_on`] with this id.
    /// When the act is decided, the same call from the same outer act gives `Done` or `Refused` for that same
    /// inner act; no second act is started.
    Held(HeldAct),
    /// The inner act is done and its answer is not at hand, with why. Met when the outer act runs again (after a
    /// hold, a stale refusal, a close and reopen) and finds its inner act applied before: no second act is
    /// started, and this is NOT an empty answer.
    DoneNotAtHand(AnswerNotAtHand),
    /// The inner act was refused.
    Refused(Refusal),
}

/// Why the answer of an inner act that is done is not at hand ([`InnerCall::DoneNotAtHand`],
/// [`crate::PortAnswer::DoneNotAtHand`]). It says nothing of the rows the inner act read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnswerNotAtHand {
    /// The verb's own declaration says its answer is kept nowhere ([`crate::VerbDecl::answer_not_kept`]), or the
    /// inner act read large bytes ([`CoreCalls::read_blob`]): a body that needs the bytes after a hold calls a
    /// verb that keeps them, or reads the large bytes again.
    NotKept,
    /// The answer is kept, and the rule of the view that served the inner act's rows withholds it today: a row it
    /// read was erased or left that view since, or a source is not proved.
    Withheld,
}

/// What happened to a row whose change a pack hears (need G2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeardHow {
    /// A row stands at the key, and it is the first change of this row the pack is told.
    Written,
    /// A row stands at the key, and the pack was told of this row before.
    Changed,
    /// The row stands and is archived (Memory's archive of a row of a kind the pack hears).
    Archived,
    /// No row stands at the key any more: it was erased or deleted. An ERASE is told whether or not the pack was
    /// told of the row before (a row from before its install too; the packs' need VOL-HEARD-ERASE), where the
    /// pack's own act could read the row; a plain delete only of a row the pack was told of before.
    Erased,
}

/// One committed change to a row of a kind the pack hears: the row's key and what happened to it. It carries
/// NOTHING of the row: the body reads the row through the view of its act, the same narrowed view every act of
/// the pack gets, and a row that view does not give is not told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeardChange {
    pub key: RowKey,
    /// The declared kind of the row, one of the kinds the pack's declaration lists in `hears`.
    pub kind: Name,
    pub how: HeardHow,
}

/// What the entry that hears is handed (need G2), as the `args` of its input frame: one bounded stretch of the
/// changes committed since the core's cursor for the pack, in commit order on the machine that runs the entry.
/// The entry acknowledges by answering: the cursor moves past the stretch in the SAME commit as the entry's own
/// batch, so a stretch is done once; an entry that is refused or fails moves nothing and is handed the changes
/// again after its job's back-off. The entry is declared as the job [`core_decls::schedule::JobDecl::hearing`]
/// and as the verb of the same name with [`crate::Callers::CoreOnly`]; it is never held and must reach no
/// guarded effect. It can NOT reach: a row its own acts could not read, the bytes of any row through this value,
/// a plain delete of a row it was never told of, or any input a caller chose (only the core makes this).
/// A stretch is BOUNDED and may end between two commits that belong together (a turn and its message): past the
/// core's read-on of 4,096 feed entries, at the job's own bound, or between two ticks. An entry that hears must give
/// the same result when the second change comes in a later stretch: it guards by its own rows, never by one stretch
/// per turn. A try again after a refusal is the same act, handed the stretch as it stands then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeardChanges {
    pub changes: Vec<HeardChange>,
    /// True when more changes wait after this stretch: the entry runs again at a later tick.
    pub more: bool,
}

impl HeardChanges {
    /// The stretch an entry that hears was handed, from its input frame.
    pub fn read(input: &[u8]) -> Result<HeardChanges, Refusal> {
        args_of_the_cores_frame(
            input,
            "the input of an entry that hears is the core's frame of heard changes",
        )
    }
}

/// The id of an act that waits. Opaque: it names the waiting act and says nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HeldAct(pub Id);

// CHOICE[C63]: a body reads through a narrowed view and reaches others only by a declared verb or a port; every caller's limits travel.
/// What a body may ask of the core while it runs (DESIGN.md 4.3 item 11): a declared verb of
/// another pack, through the Gate; a port. The limits of the first caller and of every pack on the
/// way travel with the call (A16); the Gate judges it like any call and applies its batch as an act
/// of its own. There is no third way: no write, no permission check, no ask.
pub trait CoreCalls {
    /// Require this act's local batch to stand on exactly these Grant ids, in order, at
    /// entry, at any earlier hold and at the write. An empty slice requires no Grant ids.
    /// This is an extra precondition, not a power check or leave to write. It does not
    /// cover separate acts this body calls.
    fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
        let _ = expected;
        Err(Refusal::new(
            Name::new("gate.power_ended"),
            "this core cannot bind a batch to its Grants",
        ))
    }

    /// Calls a declared verb (of another pack, or of the core) through the Gate.
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall;
    /// Runs one act of the caller's program under the holders the Gate judged for this act,
    /// without adding this pack or passing on owner grade. Each call has its own receipt and
    /// may be held. Direct-only verbs cannot be called this way.
    fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let _ = (verb, input);
        InnerCall::Refused(Refusal::new(
            words::NOT_CALLER_PROGRAM_VERB,
            "this act does not run a caller's program",
        ))
    }
    /// Calls one operation of a port, the ONE way a body reaches a port (card T12). The answer is one of three, by
    /// the reach the operation declares: answered while the body runs (an operation inside the vault's machines, or a
    /// read outside, which the Gate sends inside the act and records as leaving before it leaves); journalled with
    /// the act, for an effect outside, whose outcome reaches the pack later under the key answered here, at the
    /// entry the verb names in `on_outcome`; or refused. An operation the verb did not list in `VerbDecl::ports` is
    /// refused with a word that names the missing line. An effect to people carries the envelope it was admitted
    /// with (`bound`), and the Gate compares that envelope again before the request leaves.
    ///
    /// An operation inside the vault's machines is filled by ONE pack, which the call names
    /// ([`PortCall::filled_by`]; need G1). The Gate runs that pack's entry for the operation (`VerbDecl::fills`)
    /// as an act of its own inside this one, and answers with the entry's output, or that it is held
    /// ([`PortAnswer::Held`]). The entry is handed: its own name, which says the operation; `request`, as the
    /// arguments of an input frame the Gate makes (no place, audience, payer, amount or recipient of the caller's
    /// reaches the frame); and an [`ActContext`] of its own act at the caller's place, with the filler's Settings.
    /// It can NOT reach: the caller pack's rows or Settings (its view is its own, narrowed by the Gate for its own
    /// act), the caller's view, or any port operation or verb beyond what its own declaration lists. Its writes
    /// are its own act's batch. Every holder on the way of the caller's act stays a holder of the entry's act and the
    /// filler is added: the entry's power is asked of the filler pack's own Grant alone (the declared port line is
    /// the leave to reach this ONE entry, so a filler gives its entry's power to no role), the sights of every
    /// holder and of the caller's audience narrow the entry's view, and each onward call of the entry is judged
    /// under all of them. A pack on the way that holds a Grant must hold one that reaches the act's place: a caller
    /// limited to one place cannot have a filler act at another. One call of an operation in one act is bound to
    /// the first filler and request that landed in it: asked again with another, it is refused
    /// (`gate.fill_changed`). An entry that writes is done once per call of the caller's act. An entry that only READS
    /// keeps no answer: it runs again whenever the caller's body runs again (after a hold, a refusal, a reopen), so
    /// a read entry must be safe to run twice.
    /// A pack that is named and does not fill the operation, is not installed, is switched off or was removed is
    /// refused with a word that says what is missing; no other filler answers in its place.
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer;
    /// Stages large bytes for this act and answers with their hash. Staged bytes are kept only when a row of
    /// the act's batch uses them (`Batch::use_blob`, on a row that same batch puts); the hash alone opens nothing.
    /// Each call stages its bytes to the disk at once, sealed, and the act keeps only their hash and length in
    /// working memory; they are kept only by the commit that pins them to their row: an act that refuses, is held
    /// or kept waiting, or whose batch uses none of them, leaves no byte (the core takes the staged file back). A
    /// staging the disk cannot take is refused `store.staging_not_written` and leaves nothing. Two bounds, each a
    /// Setting the refusal names: on one staging and on an act's sum.
    /// The bytes go with the LAST row that uses them: when that row is deleted or erased, their file leaves this
    /// machine after that commit. An archived row keeps its bytes (it may be restored).
    /// It can NOT bind bytes the act did not stage itself (a hash of bytes another row keeps is refused), nor
    /// bind bytes to a row its batch does not put, and it tells nothing of who else keeps the same bytes.
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal>;
    /// Reads a stretch of the large bytes the row at `row` uses: refused unless the act's own narrowed view gives
    /// that row and the row uses those bytes, with one word for a row that is not there, a row the view hides
    /// and a row that does not use them. The row then counts among what the act was shown. A stretch that ends
    /// past the end is refused (keep the length in the row). There is no read by hash alone. An act that read
    /// large bytes keeps no answer, and neither does an act whose body was handed such an act's answer: a repeat
    /// of it is told done with its answer not at hand. As built, the whole of the bytes is read and opened in
    /// working memory for every stretch.
    /// It can NOT reach bytes of a row another pack keeps or the audience may not see: the row is judged by the
    /// view the core made for this act; the `view` handed in is not what decides.
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal>;
    /// What the body may ask of Memory: its reads through the narrowed view and the record moves a pack may
    /// propose. The rules are Memory's; the body names only this trait.
    // CHOICE[T14]: Memory's own code makes the index, mark and lineage rows of a pack's record; the body gets the batch back.
    fn memory(&self) -> &dyn MemoryCalls;
    /// Need TASK-ABOUT-READ: an ERASE-ONLY bind. The entity or the Record at `entity` (need LANE-N2: a row about a
    /// project goes with the project's erase), of the calling pack's own kind and shown to the act's reader, goes
    /// with the erase of each row of `rows` (each shown to that reader too); else ONE word,
    /// `memory.not_shown`. The batch joins the body's answer. Binding again writes nothing. Unlike
    /// [`crate::rows::memory::NewEntity::written_from`], it does NOT narrow who reads the entity. A core that does not
    /// make this move refuses it (`memory.move_not_made`).
    /// It can NOT: reach a row by its delete, narrow or widen any reader, bind a row of another pack's kind or of
    /// the core's, bind a row of a plain table (a plain kind declares `KindDecl::goes_with` by key instead), or name a
    /// row its reader is not shown.
    fn bind_goes_with(
        &self,
        _view: &dyn View,
        _entity: &RowKey,
        _rows: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move bind_goes_with",
        ))
    }
    /// Need TASK-DEL: the delete of an entity of the calling pack's own kind ([`MemoryCalls::delete_own_kind`],
    /// with its checks) whose kind the pack declares with a parent field ([`crate::Declaration::parent_fields`]),
    /// with the caller's pick for its children: [`ChildPick::Cascade`], the whole subtree goes in the same batch, each
    /// row judged as its own delete; [`ChildPick::Promote`], each child is handed to the deleted one's parent (or
    /// none). A leaf goes whatever the pick; a parent with no pick is refused (`memory.children_need_a_pick`). A core
    /// that does not make this move refuses it (`memory.move_not_made`).
    /// It can NOT reach a row of another pack's kind or of the core's, nor a child the act's reader is not shown.
    fn delete_own_kind_picked(
        &self,
        _view: &dyn View,
        _cx: &core_rows::memory::WriteContext,
        _key: &RowKey,
        _pick: Option<ChildPick>,
    ) -> Result<Batch, Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move delete_own_kind_picked",
        ))
    }
    /// Need C-7: supersedes the claim at `old` ([`core_rows::memory::claim_key`]), a believed claim of the calling
    /// pack's OWN claim kind `kind` that the act's reader is shown, with `new`, of that kind and the same subject and
    /// predicate: the new claim names the old ([`core_rows::memory::ClaimBody::supersedes`]) and the old reads as
    /// superseded (closed as replaced, `replaced_by` the new id) once the new one is believed. The answer is the new
    /// claim's id and the batch, which joins the body's answer. Else ONE word, `memory.not_shown`, for an old claim
    /// that is not there, not shown, of another kind than `kind` or about another subject; a `kind` the calling pack
    /// does not declare is refused `memory.wrong_shape`. A core that does not make this move refuses it
    /// (`memory.move_not_made`).
    /// It can NOT reach a claim of another pack's kind or of the core's, nor one the reader is not shown, nor change a
    /// word of the old claim; a model's claim never replaces what a person stated.
    fn supersede_own_claim(
        &self,
        _view: &dyn View,
        _kind: &core_rows::store::KindDecl,
        _cx: &core_rows::memory::WriteContext,
        _old: &RowKey,
        _new: core_rows::memory::NewClaim,
    ) -> Result<(core_rows::memory::ClaimId, Batch), Refusal> {
        Err(Refusal::new(
            core_rows::memory::MOVE_NOT_MADE,
            "this core does not make the move supersede_own_claim",
        ))
    }
    /// Need G80: the value in force of one of the calling pack's OWN keys at one row of a kind the pack declared
    /// (`person: None`), or one person's own value at that row. The key declares the kind (`KeyDecl::rows_of`); the
    /// row is named by its key, and the core reads it through the view it made for this act. A value at a row is
    /// in force only while that row stands: after the row was removed or erased, and for a row made again under the
    /// same key, the answer is the key's value at the row's place as if nothing had been set at the row.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`), a row of a kind the key does not name
    /// (`setting.place_not_admitted`), a row the act's own view does not give, which reads as a row that is not there
    /// (`setting.no_row_there`), or a value another machine of the vault wrote: a value at a pack's row is kept
    /// on the machine it was set on.
    fn setting_at_row(
        &self,
        _key: &Name,
        _kind: &Name,
        _row: &RowKey,
        _person: Option<Id>,
    ) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting at a row",
        ))
    }
    /// Need G4 (the ruling on the second reading of audit M33): why an enqueue of the calling pack's OWN kind of
    /// work `kind` under `key` ([`Answer::enqueuing`]) would make NOTHING on this machine now, where that work stands
    /// failed and is not asked again. `Some(run.not_safe_to_repeat)`: a try of it landed and asked for a next one
    /// that its kind, not taken again, does not allow; so on every machine. `Some(run.not_the_executor)`: its entry
    /// was refused for good on another machine, and only that machine asks it again. `None`: nothing of that stands
    /// in the way (the enqueue makes the work or asks it again, or the work is queued, running or over).
    /// A value, never a refusal: the act is not refused for it, and the body says it in its own answer.
    /// It can NOT tell anything of work of a kind another pack declared (the work is looked for under the calling
    /// pack's own name), nor the work's bytes, its tries or who enqueued it.
    fn work_not_asked_again(&self, _kind: &Name, _key: &[u8]) -> Option<Name> {
        None
    }
    /// The ids of the vault's Owners who are in, in id order, as the Gate read them for this act (the packs' needs
    /// CRIT-OWNER, HEALTH-OWNER-ID, SPKR-N1, VIEWS-N6): the people an ask to the Owner goes to, and the list a
    /// body holds an id against ([`ActContext::actor_is_owner`] does that for the proved actor). `Ok` of an empty
    /// list: no Owner is in. `Err` (`pack.owners_not_told`): this core tells of none (the default body, a
    /// stand-in of a test), which is not "no Owner".
    /// It can NOT tell: the role, the Grants or the kind (human or agent) of anyone, an Owner included; who else is
    /// in the vault; an Owner's name, key or account; how any act was proved. It gives no power: an ask, and
    /// every act of the Owner's, is still judged by the Gate. A hook is handed no core and cannot ask.
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Err(Refusal::new(
            words::OWNERS_NOT_TOLD,
            "this core tells of no Owners",
        ))
    }
    /// Talk and tools: is this visible wake-pause note at the act's exact place provably
    /// the last decision, even counting archived or removed notes? No other row,
    /// identity, commit number or reason for uncertainty is returned.
    fn wake_pause_current(&self, _note: Id) -> bool {
        false
    }
    /// True when the call this body runs for was made by ANOTHER BODY while it ran (a nested call of the verb, or
    /// a fill), with an input that body chose; false when it came through the Gate's door or from the core's own
    /// tick. The proved actor of a nested call is the chain's first holder, so an "Owner only" verb asks both:
    /// `cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body()`.
    /// It can NOT tell which pack called, or anything of the acts further out. The default body says false.
    fn called_by_a_body(&self) -> bool {
        false
    }
    /// Need G34: the carry session this act is a step of, when the act is a step of a bridge's run whose session the
    /// Gate opened for the proved person who started it (`Declaration::carries`), and the session lives. `None`: no
    /// session, or it ended. The default body says `None`.
    /// It can NOT tell who the caller is, what the session binds, or open one.
    fn carry_session(&self) -> Option<crate::CarrySessionId> {
        None
    }
    /// Need G34: forwards a call of `verb` for the person the act's carry session binds, as that person's own
    /// direct call: judged on their power, holds, asks and payer line, at a place inside the session's place, its
    /// receipt naming them as actor and the carriage (bridge, pin, session, step). `narrowing` can only narrow the
    /// session ([`crate::Narrowing`]). The body names no session and no caller: the Gate takes both from the act it
    /// runs. Refused, among others: outside a live session (`gate.not_a_carry_entry`, `gate.carry_session_ended`), a
    /// verb outside the targets (`gate.carry_not_this_target`), a place outside (`gate.carry_outside_place`), a
    /// direct-only verb (`gate.direct_only`). The default body refuses `gate.not_a_carry_entry`.
    /// It can NOT: use any power of the bridge's, reach a direct-only verb at any depth, carry owner grade, or
    /// widen what the caller's direct call could do.
    fn forward(&self, verb: &Name, input: &[u8], narrowing: &crate::Narrowing) -> InnerCall {
        let _ = (verb, input, narrowing);
        InnerCall::Refused(Refusal::new(
            words::NOT_A_CARRY_ENTRY,
            "this act is no step of a carry session",
        ))
    }
    /// Need TAG-N4 of the fan-out: the value in force of one of the calling pack's OWN keys at `place`, a place
    /// INSIDE the place this act was judged at (`ActContext::place`), for the person the act is for and on this
    /// machine: what `ActContext::settings` would hold for an act at `place`. A job at the vault's level reads a
    /// project's value so. One entry of a Map key is `Value::as_map` of the answer.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`), or a place that is not inside the
    /// place the act was judged at (`setting.outside_the_judged_place`): another world, a project that does not
    /// descend from the act's, a wider facet or relationship.
    fn setting_at(&self, _key: &Name, _place: &Place) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting at a named place",
        ))
    }
    /// Need SHARE-PERSON-KEY of the fan-out: the value in force for ONE person of one of the calling pack's OWN
    /// keys that is kept at a person's place, at this act's place and on this machine.
    /// It can NOT read: a key another pack declared (`setting.unknown_key`); a key that admits no person's place
    /// (`setting.place_not_admitted`); and, unless the act is the pack's own (`ActContext::is_own_act_of`) and no
    /// body called it ([`CoreCalls::called_by_a_body`]), the value of any person but the act's actor and the one the
    /// act is for (`setting.another_persons_value`).
    fn setting_of_person(&self, _key: &Name, _person: Id) -> Result<Value, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no Setting of a named person",
        ))
    }
    /// Needs AV-3, C-4 and OPS-MARK-READ of the fan-out: the value in force of one of the calling pack's OWN keys
    /// for this act, with the signed acts that set it (each with its id, its moment and its signer) and the key's
    /// mark in force (risky or normal).
    /// It can NOT read a key another pack declared (`setting.unknown_key`), and it names no act where no signed
    /// act decided the value ([`crate::SettingOrigin::acts`]).
    fn setting_origin(&self, _key: &Name) -> Result<crate::SettingOrigin, Refusal> {
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "this core reads no origin of a Setting",
        ))
    }
    /// Need MR-8 of the fan-out: the outcome of the fill THIS act already started for the operation and the filler
    /// `call` names, as [`CoreCalls::call_port`] answers it when the act runs again: answered, held, done with its
    /// answer not at hand, or refused (`gate.fill_changed` when that fill was bound to another filler). The fill
    /// asked for is the one the NEXT `call_port` of that operation in this run would find (before any call of it:
    /// the first). `None`: this act started none that stands; a refused fill, and a fill whose entry only reads,
    /// leave none. It STARTS NOTHING and takes no number: the next `call_port` finds the same fill.
    /// Need MR-9: a kept answer of a fill whose entry read rows is judged as `call_port` judges it on a run again (the
    /// caller judged again, every row the fill read given by today's view, every source proved), for the request the
    /// fill was STARTED with, so a body whose request would read otherwise now (a row it was made from changed in a
    /// hold) is handed the answer of its own fill.
    /// It can NOT tell of a fill another act started, the request a fill was started with, or the answer of a fill
    /// the act's own rules would withhold from `call_port`; it runs no entry and opens no ask. No default body: a
    /// core that answered `None` without looking would hand a pack a fill it may start a second time.
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer>;
    /// The outcome of the named send ([`named`]) THIS filler act started before it was held, as
    /// the core kept it for the act's run again: finished with the answer its pack's reader made,
    /// failed before it left, or unknown. `None`: this act started no named send that stands; the
    /// default says so, as does every core that starts none. It STARTS NOTHING and sends nothing.
    /// It can NOT tell of a named send another act started, nor hand the far side's own bytes.
    fn named_outcome(&self) -> Option<named::Outcome> {
        None
    }
    /// Needs BOOK-N3 and MR-12 of the fan-out: the outcome of the inner act of `verb` with `input` that THIS act
    /// started before (in an earlier run, before a hold), as [`CoreCalls::call_verb`] would answer it when the act runs
    /// again: done with its answer, held, done with its answer not at hand, or refused. `None`: this act started no
    /// such inner act that stands. It is the act the NEXT `call_verb` of `verb` with `input` in this run would find, so
    /// a body asks it BEFORE it does its reads again. It STARTS NOTHING and takes no number: the next `call_verb`
    /// finds the same inner act. An answer made from rows is handed only as `call_verb` hands it on a run again (the
    /// inner act this act waited on, in this run); else it is `DoneNotAtHand(Withheld)`.
    /// It can NOT tell of an inner act another act started, nor run a verb or open an ask. The default body refuses
    /// (`pack.no_inner_outcome`): a stand-in of a test hands its own.
    fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
        let _ = (verb, input);
        Some(InnerCall::Refused(Refusal::new(
            words::NO_INNER_OUTCOME,
            "this core keeps no outcome of an inner call for this body",
        )))
    }
    /// Needs HEALTH-RANDOM and ESIGN-LINK of the fan-out: the NEXT 32 random bytes of this act (a link's token, the
    /// draw of a sample). The Gate draws them for the act and keeps them with it: a run again of the same act after
    /// an inner act it waited on was decided (also across a close and reopen) is handed the same bytes in the same
    /// order, so a request made from them reads the same each time; another act, and another pack's body inside this
    /// act, draws others; a call made again after the act ended refused draws anew. No caller can choose or foresee
    /// them.
    /// It can NOT reach: a clock, a host's own source of random numbers, or the bytes another act or pack drew.
    /// The default body refuses (`pack.no_act_random`): a stand-in of a test hands its own.
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Err(Refusal::new(
            words::NO_ACT_RANDOM,
            "this core draws no random bytes for an act",
        ))
    }
    /// Need RANK-N2 of the fan-out: the microseconds this run of the act's body has taken so far, as the Gate
    /// measures them on the host's steady clock (a clock that never goes back) from the moment it handed the body
    /// its act, rounded DOWN TO WHOLE MILLISECONDS (always a multiple of 1,000). A body measures its own deadline
    /// against it (a Setting of its pack, or a deadline its caller named in the input): the Gate sets no deadline of
    /// its own on a body, and the act's moment is `ActContext::at`.
    /// It can NOT reach any other clock, tell the time of day, or time one read or inner call finer than a
    /// millisecond. Refused (`pack.no_act_time`) where the host
    /// filled no steady clock, and by the default body.
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Err(Refusal::new(
            words::NO_ACT_TIME,
            "this core measures no time of an act",
        ))
    }
    /// Need TASKS-CALLER-PACK of the fan-out: the pack whose BODY made the call this body runs for (a nested call of
    /// the verb, or a fill), as the Gate proved it; `None` when no body called ([`CoreCalls::called_by_a_body`] is
    /// false). An offerer lets ONE named pack make a move no other caller may by asking this.
    /// It can NOT tell the packs further out, the first holder of the chain (that is `ActContext::actor`), the
    /// calling body's verb, or what that body read. The default body says `None`.
    fn calling_pack(&self) -> Option<Name> {
        None
    }
    /// Need CRIT-RUN-ACTOR of the fan-out: the run this act belongs to, when it is a try of a piece of work of the
    /// pack's own kind ([`crate::WorkDecl`]), or a call a body of that pack made inside such a try of a verb of the
    /// SAME pack (a verb or filler of another pack, and every act inside it, is told `None`): the work's kind and
    /// key, and the proved actor of the act that enqueued it (a person, a machine, or the pack in an act of its own). `None`
    /// for every other act, and for an act a body called that was held and runs later on its own.
    /// It can NOT tell the work's bytes, its tries, another pack's work, or the act's own actor (that is
    /// `ActContext::actor`: in a try, the pack itself); it gives no power: every act of the run is judged under the
    /// pack's own Grant. The default body says `None`.
    fn run_of_act(&self) -> Option<ActRun> {
        None
    }
    /// The proved agent run this act belongs to, supplied from Gate-only context (`None` for
    /// direct calls, lookalikes, and unrelated work). Observation only: it grants no privilege and
    /// selects no caller.
    fn agent_run(&self) -> Option<AgentRun> {
        None
    }
    /// Need CORR-MADE-WITH of the core wave: the model named on the receipt of the act that wrote `row` at
    /// `version` ([`core_rows::store::Row::version`]), as that receipt names it (`Receipt::made_with`, need N4).
    /// `None` alike for a row this act's own narrowed view does not give, a row that stands at another version
    /// now, a version that was erased or withheld, and an act whose receipt names no model: the answer never tells
    /// "no model" apart from "not shown". The row then counts among what the act was shown.
    /// It can NOT reach a row the act's view hides (the core judges the row by the view it made for this act; the
    /// `view` handed in is not what decides), a word of the receipt but its model, kit and answered names, or the
    /// receipt of any other act. The default body says `None`.
    fn made_with_of_version(
        &self,
        view: &dyn View,
        row: &RowKey,
        version: Id,
    ) -> Option<core_rows::act::MadeWith> {
        let _ = (view, row, version);
        None
    }
    /// Resolves ONLY the model name from the making receipt (`Receipt::made_with`) of a
    /// `conversation.turn` row held by the calling pack and readable through this act's own
    /// narrowed view. Returns `None` for any non-turn row, any calling pack that is not the
    /// installed `memory.conversation_keeper`, any row unseen by the caller, or any turn
    /// whose making receipt has no model attribution (such as a human-authored turn).
    fn turn_making_model(&self, row: &RowKey) -> Option<String> {
        let _ = row;
        None
    }
    /// Checks whether `room` is a standing room at this act's judged place and `person` is an
    /// active enrolled member on its roster (`false` for any calling pack other than the
    /// installed `memory.conversation_keeper`, any room outside this act's place, or any person
    /// not in the vault or not currently on the room's roster).
    fn room_has_member(&self, room: Id, person: Id) -> bool {
        let _ = (room, person);
        false
    }
    /// Checks whether `person` is active in the vault and currently holds `power` (a power of a
    /// verb declared by the calling pack) at this act's judged place (`false` for any other
    /// pack's power, any inactive person, or when no standing Grant or Owner role admits it).
    fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
        let _ = (person, power);
        false
    }
    /// Need PERSONA-N5-RECEIPT-READ of the core wave: the acts of `person` (the proved actor, or the one the act
    /// was for) whose receipts name a model, oldest first by (moment, receipt), strictly after `after` (a page's last
    /// `(at, receipt)`; `None` from the first), at most [`MODELS_OF_ACTS_PAGE`] of them. Judged as the person's
    /// own data, whoever's hand started the act: answered only when this pack, and the pack whose body called this
    /// act if one did ([`CoreCalls::calling_pack`]), each hold a standing yes of `person`'s over their own data that
    /// names [`READ_MODELS_OF_ACTS`] for the whole vault (no Owner gives that yes for them, and the person's own
    /// hand does not stand in for it), and the act is `person`'s own or this pack's own work; otherwise refused
    /// `pack.persons_models_not_shown`, alike for a person who is not in the vault. A receipt that arrives later from another machine with an
    /// earlier moment sorts before a page already read: read again from a moment back to see it.
    /// It can NOT tell anything of the acts of anyone else, nor a row an act wrote, its input, its answer or any word
    /// of its receipt but the verb, the moment and the model's names. The default body refuses
    /// (`pack.no_receipt_read`): a stand-in of a test hands its own.
    fn models_of_persons_acts(
        &self,
        person: Id,
        after: Option<(Moment, Id)>,
    ) -> Result<Vec<ModelOfAct>, Refusal> {
        let _ = (person, after);
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core reads no receipt for a body",
        ))
    }
    /// Need MR-SAID-DROP of the core wave: the first pattern of Secret's scan (N7) that `content` holds, by its
    /// name, read as the Gate reads what an act puts (each field of stored bytes, and the bytes as they are), with
    /// the pattern the act's Setting allows left out; `Ok(None)`: none. A body drops a value shaped like a key
    /// BEFORE it puts it in a row or a kept answer, which the Gate would refuse whole.
    /// It can NOT change what the Gate scans or allows: the act's puts are scanned again at its end, whatever this
    /// answered; it reads nothing of the vault and keeps nothing of `content`. The default body refuses
    /// (`pack.no_secret_scan`).
    fn first_secret_pattern(&self, content: &[u8]) -> Result<Option<Name>, Refusal> {
        let _ = content;
        Err(Refusal::new(
            words::NO_SECRET_SCAN,
            "this core runs no secret scan for a body",
        ))
    }
    /// The Gate's call-bound Owner-access decision for this act (`Direct`,
    /// `Named { grant, giver }`, `SettingOpen`, or `Closed`). Calling it in a body records an
    /// actual opening (`Named` or `SettingOpen`) once on this act's receipt; the default body
    /// answers `Closed`.
    fn owner_access(&self) -> core_decls::grant::OwnerAccess {
        core_decls::grant::OwnerAccess::Closed
    }
    /// Terminal refusal signal when a body refuses an Owner-gated action at its own `Closed` end
    /// after calling [`CoreCalls::owner_access`]. Returns `family` verbatim for the body to
    /// propagate; the default body arms nothing and never checks `owner_access()`.
    fn deny_opening(&self, family: Refusal) -> Refusal {
        family
    }
    /// Narrow read-back yes/no for a shown row version's making receipt: true ONLY when `row` is
    /// given by this act's own narrowed view at `version` (serving the row into what the act was
    /// shown) AND its making receipt (`Row::stamp.basis`) recorded an Owner-opened act (`Direct`,
    /// `Named`, or `SettingOpen`). False alike for absent, hidden, stale-version, or non-opened
    /// rows; exposes no other field of the receipt. The default body answers `false`.
    fn version_made_by_owner_access(&self, view: &dyn View, row: &RowKey, version: Id) -> bool {
        let _ = (view, row, version);
        false
    }
    /// When this body executes a resumed held inner act whose durable `gate.waiting` row still
    /// stands in the Gate for the same pack, verifies that `(cx, verb, args)` matches the exact
    /// resumed inner act (act id, actor, `for_whom`, place, verb, and arguments), consumes that
    /// one-shot match for this body run, and returns the waiting outer act's verb name. Returns
    /// `None` for any non-resumed call, any mismatched context/verb/arguments, any second call in
    /// the same body run, and by default.
    fn take_waiting_outer_verb(&self, cx: &ActContext, verb: &Name, args: &[u8]) -> Option<Name> {
        let _ = (cx, verb, args);
        None
    }
    /// For a resumed held inner act whose durable `gate.waiting` row matched
    /// [`CoreCalls::take_waiting_outer_verb`], reports whether `key` is readable (live or
    /// archived) as a Memory record through the waiting outer act's live narrowed view. Returns
    /// `false` by default and before a waiting outer act matches; exposes no row bytes.
    fn waiting_outer_reads_record(&self, key: &RowKey) -> bool {
        let _ = key;
        false
    }
    /// Calls a declared verb under a Gate-checked model-window plan and wait mode, returning the
    /// answer alongside the ordered leave report and optional local selection handle, or a typed
    /// no-send / immediate-unavailable / unavailable result. Absent support fails closed and never
    /// delegates to [`CoreCalls::call_verb`].
    fn call_window<'p>(
        &'p self,
        verb: &Name,
        input: &[u8],
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, InnerCall> {
        let _ = (verb, input, plan, mode);
        Window::Unavailable
    }
    /// Calls a port operation under a Gate-checked model-window plan and wait mode: the port
    /// counterpart of [`CoreCalls::call_window`]. Absent support fails closed and never delegates
    /// to [`CoreCalls::call_port`].
    fn fill_window<'p>(
        &'p self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, PortAnswer> {
        let _ = (call, request, bound, plan, mode);
        Window::Unavailable
    }
    /// Previews the leave report of a model-window plan against the current snapshot without
    /// binding, writing, sending, or side effects. Absent support returns `None`.
    fn preview_window(&self, verb: &Name, input: &[u8], plan: &Plan) -> Option<Report> {
        let _ = (verb, input, plan);
        None
    }
    /// Write-side typed run observation emitted by a producer body (`ProducerFact::Task`,
    /// `::Start`, `::Finish`, `::Plan`). The core binds it to the current act's receipt, proved
    /// actor, place, and moment. Default is a no-op on hosts that record no measurements.
    fn note_run_fact(&self, fact: ProducerFact) {
        let _ = fact;
    }
    /// Reads one page of eligible receipt-grouped typed run evidence inside `ask`, gated by the
    /// explicit `gate.read_run_evidence` power (`core_decls::grant::powers::READ_RUN_EVIDENCE`).
    /// Kept separate from `run_of_act` and personal model consent (`models_of_persons_acts`).
    /// Closed default refuses with `pack.no_receipt_read` (`words::NO_RECEIPT_READ`).
    fn run_evidence(&self, ask: &RunWindow) -> Result<RunPage, Refusal> {
        let _ = ask;
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core reads no run evidence for a body",
        ))
    }
    /// Binds derived rows at `anchor` to the opaque backing sources named by `refs` so an erase
    /// of those sources reaches the anchor. Closed default refuses with `pack.no_receipt_read`
    /// (`words::NO_RECEIPT_READ`) and grants no permission by default.
    fn bind_run_source(&self, anchor: &RowKey, refs: &[EvidenceRef]) -> Result<Batch, Refusal> {
        let _ = (anchor, refs);
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core binds no run evidence source for a body",
        ))
    }
}

/// The most acts [`CoreCalls::models_of_persons_acts`] answers in one page.
pub const MODELS_OF_ACTS_PAGE: usize = 256;

/// The power a person names in a yes over their own data (the core's verb `grant.give_own_data`, reach the whole
/// vault) to let ONE pack read the models of their acts ([`CoreCalls::models_of_persons_acts`]).
pub const READ_MODELS_OF_ACTS: Name = Name::new("gate.read_models_of_acts");

/// One act of a person's whose receipt names a model ([`CoreCalls::models_of_persons_acts`]; need
/// PERSONA-N5-RECEIPT-READ): the receipt's id, the verb, the moment and what made the words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOfAct {
    /// The act's receipt, by its id (`Row::stamp.basis` of a row the act wrote).
    pub receipt: Id,
    /// The verb of the act.
    pub verb: Name,
    /// The act's moment.
    pub at: Moment,
    /// The model named on the receipt.
    pub made_with: core_rows::act::MadeWith,
}

/// The run an act belongs to ([`CoreCalls::run_of_act`]; need CRIT-RUN-ACTOR): one piece of work of the pack's own
/// kind, and who started it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActRun {
    /// The kind of work, which is the name of its entry.
    pub kind: Name,
    /// The key the work was enqueued under ([`EnqueueWork::key`]).
    pub key: Vec<u8>,
    /// The proved actor of the act that enqueued the work; `None` for work enqueued before the core kept it.
    pub started_by: Option<Holder>,
}

/// Gate-proved identity of the active agent run an act belongs to ([`CoreCalls::agent_run`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    /// The run's own Gate-minted identifier (session-derived on a declared Run entry).
    pub id: Id,
    /// The proved agent/person id for this run.
    pub agent: Id,
    /// The immediate parent run id when this run was spawned inside another cut run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
}

/// The trait a COMPILED body implements (DESIGN.md 4.6, the fourth form).
// OPEN[S1-Q3]: answer A built; under B no pack implements this trait and the same calls cross to an organ.
pub trait CompiledBody {
    /// The pack whose body this is, and the pin it was compiled with: the build makes "the bodies
    /// this machine has" from these (DESIGN.md 4.5).
    fn pin(&self) -> crate::Pin;

    /// Runs a verb, or a job (by the job's name), of this pack.
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal>;

    /// Runs a hook of this pack. A hook never grants: its outcomes are only those of
    /// [`HookOutcome`], checked against its declaration by [`check_outcomes`].
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal>;

    /// Optional sampling by an installed BudgetHit observer. Not a host event.
    fn budget_progress(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    /// The pack's own test run (card T13). A pack's test run is ONE call of this entry by the Gate, at a tick, on
    /// a machine that has the body of the candidate's pin: it is handed nothing of the vault and writes nothing,
    /// and what it answers is the verdict for that one hash (`pack.record_verdict`). A body with no test passes.
    fn test_run(&self) -> TestRun {
        TestRun::default()
    }

    /// Reads the far side's answer to the look-up of one of this pack's own requests whose send ended unknown
    /// (card T12, "Unknown after a stop: GA-5, by the request's key"): the request carried the look-up
    /// ([`crate::RequestFrame::look_up`]) and left through `operation`. A PURE entry: it is handed nothing of the
    /// vault and may ask nothing of the core; `answer` has every secret stripped. Without an entry of the pack's
    /// own nobody can tell and the Owner is asked: a service that answers a search with 200 and an empty list
    /// would otherwise have that recorded as the send's answer. A pack whose look-up says it by the status alone
    /// calls [`crate::LookUpVerdict::by_status`] here by choice.
    /// A status is read in three places, each for another question: the answer to a SEND (2xx taken, 4xx it did
    /// not happen, the Gate's reading); the answer to the look-up the host asks itself for an intent with no
    /// look-up frame (the host's port knows its own question and takes 200 alone); and the answer to a look-up
    /// the pack shaped, which only the pack that wrote the question can read (here).
    fn read_look_up(&self, operation: &Name, answer: &crate::FarAnswer) -> crate::LookUpVerdict {
        let _ = (operation, answer);
        crate::LookUpVerdict::CannotTell
    }

    /// TRUST-N7: whether `input`, the bytes [`CompiledBody::call`] is handed for its verb `verb` (the frame with
    /// its arguments), reads as the input form this pack declares for that verb. The Gate asks it before an act is
    /// held, so a frame its own pack cannot read is refused (`gate.input_unreadable`) and never held. A PURE entry:
    /// it is handed nothing of the vault and no caller, so it can NOT see who calls, read a row or change anything,
    /// and a yes lets nothing through that the judgement refuses. The default says yes, as before it existed; a
    /// pack names its own forms by overriding it.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        let _ = (verb, input);
        true
    }

    /// The pack's own reader of ONE named send's answer, made for `frame` ([`named::Reader`]): it
    /// takes the answer's head, body and end as the core released them, and yields each port
    /// event's bytes with the content it carries, for the release checks, then one finished answer
    /// and the usage the far side reported. The core reads no vendor's form. `None` (the default):
    /// this pack reads no named answer, so no reader stands in for it and nothing is read for it.
    fn named_reader(&self, frame: &named::Frame) -> Option<Box<dyn named::Reader>> {
        let _ = frame;
        None
    }

    /// Pure installed-codec hook for resolving model-window catalogue facts and reproducing or
    /// projecting request bytes from Gate-witnessed inputs alone without granting new reads.
    /// `None` (the default): this body provides no window codec.
    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        None
    }
}

/// How one request of an act that left the Store ended, as the core tells the pack that sent it (card T12): the
/// arguments in the input frame of the entry the sending verb declared (`VerbDecl::on_outcome`). Every final
/// outcome is told, once: sent, failed, and not confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeTold {
    /// The act whose request this is: the id the request was sent under.
    pub act: Id,
    /// The number of the request within that act ([`crate::RequestKey::number`]).
    pub request: u32,
    /// The port the request left through.
    pub port: Name,
    pub outcome: OutsideOutcome,
}

/// How a request that left the Store ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutsideOutcome {
    /// The far side took it: its answer ([`crate::FarAnswer`], encoded), with every secret stripped by the broker.
    Sent { answer: Vec<u8> },
    /// It did not happen: the word it failed with.
    Failed { word: Name },
    /// Nobody could confirm it: it may have happened.
    NotConfirmed,
}

/// What a body's own test run found: what failed, one line each. Nothing failed: the candidate passes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TestRun {
    pub failed: Vec<String>,
}

impl TestRun {
    pub fn passed(&self) -> bool {
        self.failed.is_empty()
    }
}

/// What a hook reads at its point: the verb and its arguments; after the verb also the result, EXCEPT after a read
/// for a hook that declares `OutcomeKind::Enqueue`: it is handed `None`, so a read's answer never reaches the
/// pack's own work, where an erase of a row the read served would not follow it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookPoint {
    pub verb: Name,
    pub phase: Phase,
    pub args: Vec<u8>,
    pub result: Option<Vec<u8>>,
}

/// What a hook returns (ARCH-0080 "Outcomes"; DESIGN.md 4.2 item 5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookOutcome {
    Continue,
    /// New arguments; the Gate checks and judges them again as if the caller sent them.
    Rewrite(Vec<u8>),
    Skip {
        reason: String,
    },
    Ask {
        question: String,
    },
    AddNote(String),
    Annotate(String),
    /// Field names removed from this caller's view of the result. The vault keeps the real result.
    Redact {
        fields: Vec<String>,
    },
    /// Rows proposed; they go through the Gate as a proposal, never applied as they are.
    Propose(Batch),
    /// A call of a declared verb, for later.
    Enqueue {
        verb: Name,
        input: Vec<u8>,
    },
}

impl HookOutcome {
    pub fn kind(&self) -> OutcomeKind {
        match self {
            HookOutcome::Continue => OutcomeKind::Continue,
            HookOutcome::Rewrite(_) => OutcomeKind::Rewrite,
            HookOutcome::Skip { .. } => OutcomeKind::Skip,
            HookOutcome::Ask { .. } => OutcomeKind::Ask,
            HookOutcome::AddNote(_) => OutcomeKind::AddNote,
            HookOutcome::Annotate(_) => OutcomeKind::Annotate,
            HookOutcome::Redact { .. } => OutcomeKind::Redact,
            HookOutcome::Propose(_) => OutcomeKind::Propose,
            HookOutcome::Enqueue { .. } => OutcomeKind::Enqueue,
        }
    }
}

/// How one run of a hook ended, as the receipt records it. "Could not start" is apart from
/// "failed" (step 2, D5; #9805): a hook whose body is not here, or whose runner is empty, did not
/// fail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookEnd {
    Returned(Vec<HookOutcome>),
    Failed { why: String },
    CouldNotStart { why: String },
}

/// The engine refuses any outcome kind a hook did not declare, or that its phase does not allow
/// (ARCH-0080 "The selector": `outcomes`).
pub fn check_outcomes(decl: &HookDecl, outcomes: &[HookOutcome]) -> Result<(), Refusal> {
    let phase = decl.at.phase();
    for o in outcomes {
        let k = o.kind();
        if !decl.outcomes.contains(&k) || !k.allowed_in(phase) {
            return Err(Refusal::new(
                words::HOOK_OUTCOME_NOT_ALLOWED,
                format!(
                    "the hook {} returned {k:?}, which it did not declare for this point",
                    decl.name
                ),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The frame around a verb's input
// ---------------------------------------------------------------------------------------------

/// Someone an act shows something to (step 2, D2: people or contacts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Audience {
    /// A person of the vault, by id.
    Person(Id),
    /// A contact, a party outside the vault, by its entity's id.
    // TRIAL[seam-recipients]: an id the pack looked up itself; for a send, brief 20 resolves `ActInput::recipients` by address and this form goes.
    Contact(Id),
}

/// The frame around a verb's input: what the core must read to judge the act, in a form the core
/// knows; and the arguments, which only the body reads.
// TRIAL[pack-10]: an opaque input cannot be read by data alone; the place, audience, amount and payer are read from this frame the core defines, never from the pack's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ActInput {
    /// The place of the act, for a verb that reads it from its input (`PlaceFrom::Input`). For a verb that acts at
    /// the call's place it stays `None`, with one exception (the packs' need C-9): an INNER call made by a pack's
    /// own act (its job's firing, its entry that hears, an act inside one) may name a place inside the place that
    /// act was judged at (a job at the vault's level: a place where a row its view gave it stands, so the heard
    /// row's own), and is judged there
    /// under the calling pack's own Grant; a place outside it is refused (`gate.outside_the_place`). In an act a
    /// person started it is refused as before (`pack.input_frame`).
    pub place: Option<Place>,
    pub audience: Vec<Audience>,
    /// The payer's line, by its plain id ("an id is not a lean").
    pub payer: Option<Id>,
    pub amount: Option<u64>,
    pub args: Vec<u8>,
    /// The addresses the act reaches, for a verb that reads them (`VerbDecl::reads_recipients`).
    #[serde(default)]
    pub recipients: Vec<Recipient>,
    /// The rows this act's run will bind (need BOUND-KEYS, MQ-N9): when the act is held, its ask freezes each named
    /// row as the caller's view gives it then (the view of the pack whose body made the call, as that body read it),
    /// shows each on the ask with the version the caller was shown, and the Owner's yes is a yes to them; a named row
    /// the caller's view does not give is answered as a row not there, at the ask and at the yes, and covers nothing.
    /// A call of a core verb that no pack's body made names none (`pack.input_frame`). A yes runs the act only while
    /// every named row still stands so in the caller's view; below the act, an act bound to a row goes with no second
    /// ask only when the ask carried that row or this list names it with a version the caller was shown. It can NOT
    /// reach a row: naming one binds nothing, shows the body nothing and gives it no view it did not have; the ask
    /// shows a row's key and version, never its content; a row the body's view does not give is still not bound.
    /// Empty for a call that names none (every frame written before it).
    #[serde(default)]
    pub binds: Vec<RowKey>,
}

/// How an address is named on what is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RecipientRole {
    To,
    Cc,
    /// Reached, and not shown to the other recipients.
    Bcc,
}

/// One address an act reaches. The pack names it; the Gate resolves whose it is and whether it may be shown.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Recipient {
    pub role: RecipientRole,
    /// The address as it will be sent to (a mail address, a number, a handle).
    pub address: String,
}

/// Large bytes a send carries, as evidence of exactly which bytes were admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AttachmentEvidence {
    pub hash: BlobHash,
    pub len: u64,
}

/// The purpose of the id an envelope is bound under.
pub const PURPOSE_BOUND_ENVELOPE: Purpose = Purpose::new("pack.bound_envelope");

// CHOICE[bound-envelope]: what a send was admitted with is one value with one id; the request leaves only while that id still matches.
/// What a send to people is bound to when it is admitted: the exact revision of the outgoing row, every
/// recipient, the account it leaves from and the large bytes it carries. The Gate records [`Self::binding`] at
/// admission and compares it again before the request leaves, so a send that changed after the approval does not
/// leave under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundEnvelope {
    /// The outgoing row.
    pub row: RowKey,
    /// The version of that row that was admitted (`Row::version`).
    pub revision: Id,
    /// Every address the request reaches, Bcc included.
    pub recipients: Vec<Recipient>,
    /// The account it leaves from: the id of the kept login. No key is named.
    pub account: Id,
    pub attachments: Vec<AttachmentEvidence>,
}

impl BoundEnvelope {
    /// The envelope of a call that is bound to ONE ROW and says nothing more: the row at the version read, no
    /// recipient and no attachment. For a port operation inside the vault's machines (`Reach::Inside`), where the
    /// Gate reads the row and its revision alone: a fill that is held ends refused once that row is gone or
    /// changed, and the row's erase takes what the Gate kept of the fill with it. `account`: who the call is made
    /// for, as an id (the act's actor); no key is named. It is NOT the envelope of a send to people, which names
    /// every address the request reaches.
    pub fn of_row(row: RowKey, revision: Id, account: Id) -> BoundEnvelope {
        BoundEnvelope {
            row,
            revision,
            recipients: Vec::new(),
            account,
            attachments: Vec::new(),
        }
    }

    /// The id the envelope is bound under: the pin of its stored form, with the recipients and the attachments
    /// in one order, so that the same envelope always gives the same id.
    pub fn binding(&self) -> Id {
        let mut ordered = self.clone();
        ordered.recipients.sort();
        ordered.attachments.sort();
        let stored = form::encode(&ordered)
            .expect("an envelope is plain data: ids, names, addresses and numbers");
        form::pin_of_stored(PURPOSE_BOUND_ENVELOPE, &stored)
    }
}

impl ActInput {
    // TRIAL[seam-T16]: the frame is positional bytes; brief 22 moves it to `core_rows::form` when a frame is first kept in a row.
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a frame encodes: every field is plain data")
    }
}

/// What the core reads off an input for one verb, as its declaration says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputRead {
    pub place: Place,
    pub audience: Vec<Audience>,
    pub money: Option<MoneyRead>,
    pub args: Vec<u8>,
    /// The addresses the act reaches; empty for a verb that reads none.
    pub recipients: Vec<Recipient>,
}

/// The amount to hold and the line that pays, for a verb that can make money leave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoneyRead {
    pub amount: Amount,
    pub unit: Name,
    pub line: LineRead,
}

/// Where the amount is: in the input, or in a Setting the Gate reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amount {
    Given(u64),
    Setting(Name),
}

/// Which line pays: one the input names, or the line of the act's place (Line finds it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineRead {
    Line(Id),
    OfPlace,
}

/// Reads the frame of an input as the verb's declaration says. A frame that does not carry what
/// the declaration says is refused; a frame that carries what the declaration does not read is
/// refused too, so nothing the core would judge is silently passed by.
pub fn read_input(verb: &VerbDecl, call_place: &Place, bytes: &[u8]) -> Result<InputRead, Refusal> {
    let bad = |why: &str| {
        Err(Refusal::new(
            words::INPUT_FRAME,
            format!("the input of {}: {why}", verb.name),
        ))
    };
    let Ok(frame) = postcard::from_bytes::<ActInput>(bytes) else {
        return bad("the frame does not decode");
    };
    let place = match (verb.place, frame.place) {
        (PlaceFrom::Call, None) => *call_place,
        (PlaceFrom::Input, Some(p)) => p,
        (PlaceFrom::Call, Some(_)) => {
            return bad("it names a place, and the verb acts at the call's place");
        }
        (PlaceFrom::Input, None) => {
            return bad("it names no place, and the verb reads its place from the input");
        }
    };
    match verb.shows_to {
        ShownTo::Caller if !frame.audience.is_empty() => {
            return bad("it names an audience, and the verb shows only to the caller");
        }
        ShownTo::Input { people, contacts } => {
            for a in &frame.audience {
                let fits = match a {
                    Audience::Person(_) => people,
                    Audience::Contact(_) => contacts,
                };
                if !fits {
                    return bad("it names someone of a sort the verb does not show to");
                }
            }
        }
        ShownTo::Caller => {}
    }
    let money = match &verb.money {
        None => {
            if frame.amount.is_some() || frame.payer.is_some() {
                return bad("it carries an amount or a payer, and the verb makes no money leave");
            }
            None
        }
        Some(m) => {
            let (amount, unit) = match &m.quote {
                Quote::Setting { key, unit } => {
                    if frame.amount.is_some() {
                        return bad("it carries an amount, and the verb's amount is a Setting");
                    }
                    (Amount::Setting(key.clone()), unit.clone())
                }
                Quote::Input { unit } => match frame.amount {
                    Some(a) => (Amount::Given(a), unit.clone()),
                    None => {
                        return bad("it carries no amount, and the verb quotes it from the input");
                    }
                },
            };
            let line = match (m.payer, frame.payer) {
                (PayerLine::Input, Some(l)) => LineRead::Line(l),
                (PayerLine::Input, None) => {
                    return bad("it names no payer's line, and the verb reads it from the input");
                }
                (PayerLine::OfPlace, None) => LineRead::OfPlace,
                (PayerLine::OfPlace, Some(_)) => {
                    return bad(
                        "it names a payer's line, and the verb pays from the line of its place",
                    );
                }
            };
            Some(MoneyRead { amount, unit, line })
        }
    };
    if !verb.reads_recipients && !frame.recipients.is_empty() {
        return bad("it names recipients, and the verb reads none");
    }
    Ok(InputRead {
        place,
        audience: frame.audience,
        money,
        args: frame.args,
        recipients: frame.recipients,
    })
}

#[cfg(test)]
mod outcome_told {
    use super::*;

    /// Card T12: the three final outcomes of a request reach the entry as three values of one form, in the
    /// arguments of an act's input frame.
    #[test]
    fn t12_a_sent_a_failed_and_an_unconfirmed_outcome_are_told_in_one_form() {
        let told = |outcome| OutcomeTold {
            act: Id::of(Purpose::new("test.pack_api"), &[b"an act"]),
            request: 2,
            port: Name::new("mail.wire"),
            outcome,
        };
        let all = [
            told(OutsideOutcome::Sent {
                answer: b"taken".to_vec(),
            }),
            told(OutsideOutcome::Failed {
                word: Name::new("mail.refused_by_the_far_side"),
            }),
            told(OutsideOutcome::NotConfirmed),
        ];
        for one in &all {
            let frame = ActInput {
                args: postcard::to_allocvec(one).expect("it encodes"),
                ..ActInput::default()
            }
            .encode();
            let back: ActInput = postcard::from_bytes(&frame).expect("the frame reads");
            assert_eq!(
                &postcard::from_bytes::<OutcomeTold>(&back.args).expect("the arguments read"),
                one
            );
        }
        assert!(all[0] != all[1] && all[1] != all[2]);
    }
}

#[cfg(test)]
mod test_entry {
    use super::*;

    struct Body(Vec<String>, bool);

    impl CompiledBody for Body {
        fn pin(&self) -> crate::Pin {
            crate::Declaration::new(Name::new("tested"), crate::Version::new(1, 0, 0)).pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
        fn test_run(&self) -> TestRun {
            if self.1 {
                TestRun {
                    failed: self.0.clone(),
                }
            } else {
                TestRun::default()
            }
        }
    }

    /// Card T13: a body with no test of its own passes its test run; a body's own test run says what failed.
    #[test]
    fn t13_a_body_with_no_test_passes_and_a_bodys_own_test_run_says_what_failed() {
        struct NoTest;
        impl CompiledBody for NoTest {
            fn pin(&self) -> crate::Pin {
                Body(Vec::new(), false).pin()
            }
            fn call(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &[u8],
                _: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                Ok(Answer::default())
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }
        assert!(
            NoTest.test_run().passed(),
            "the contract's own entry passes"
        );
        assert!(Body(Vec::new(), true).test_run().passed());
        let failing = Body(vec!["a note is not found by its word".to_string()], true).test_run();
        assert!(!failing.passed());
        assert_eq!(failing.failed.len(), 1);
    }
}
