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

pub use calls_agent::{
    AgentRun, AppliedView, BOARD_LAYOUT, ChangeSaid, ChildChange, ChildContext, ChildLayout,
    LayoutSeed, NextLayout, board_layout_key,
};
pub use calls_scan::BlobTaint;
pub use calls_text::{TextBranch, TextInForce};
pub use calls_view::{ServedLink, ViewRead};

use crate::declaration::{
    HookDecl, OutcomeKind, PayerLine, Phase, PlaceFrom, PortCall, Quote, ShownTo, VerbDecl,
};
use crate::leave::{Plan, Report, WaitMode, Window, WindowCodec};
use crate::outside::PortAnswer;
use crate::outside::duplex;
use crate::outside::named;
use crate::run_evidence::{EvidenceRef, ProducerFact, RunPage, RunWindow};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
pub use core_decls::grant::{GrantBasis, OwnerAccess};
use core_decls::setting::Value;
use core_rows::form;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{Batch, BlobHash, ByteRange, RowIndex, RowKey, View};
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
    /// What this act paid a far side (needs WEB-N2 and G21); `None` (the default): nothing, or nobody said how much.
    /// Honoured only for an act that made a PAID READ (a read outside its pack's table of requests sorts as `Pay`),
    /// or that holds money on a line; from any other act it refuses the whole act (`gate.cost_not_paid`). The Gate
    /// writes it on the act's receipt (`Receipt::cost`), and settles the act's hold at it when the line counts in the
    /// same unit (in another unit, or with no cost stated, the whole hold is paid). It can NOT charge more than was
    /// held (LN-3), nor put a cost on the receipt of an act that is refused or waits.
    pub cost: Option<Cost>,
    /// The rows pieces of work of [`Answer::work`] are about (need MQ-N2), one entry per piece and row; empty (the
    /// default): about no row. The erase of a named row takes the work's key, bytes and left-over from Run's index
    /// (work still open keeps them until it ends), and the work stays a bare fact that it ran. It can NOT make the work's entry read
    /// the row, nor name a piece this answer does not enqueue (such an entry is ignored).
    pub work_about: Vec<WorkAbout>,
    /// The source rows the Gate's row of a recorded read (`VerbDecl::logged_in`) was written from,
    /// when its kind declares `ReaderRule::ReadersOfSources`. Empty for every other verb.
    pub logged_from: Vec<RowKey>,
}

/// What an act paid a far side ([`Answer::cost`]).
pub use core_rows::act::Cost;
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
    /// Arm a `runs_armers_program` job for the row at `about`, due once at `due_at`, pinned to
    /// `program` (a Memory record or skill entity written by the armer).
    ArmProgram {
        job: Name,
        about: RowKey,
        due_at: Moment,
        program: RowKey,
    },
    /// Disarm `job` for the row at `about`.
    Disarm { job: Name, about: RowKey },
}

/// The language of an armer's program run through the code-mode door.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArmersProgramLanguage {
    Python,
    JavaScript,
    TypeScript,
}

/// What a firing of a `runs_armers_program` job hands the core to run the program its armer
/// pinned at arming time through the code-mode door (`codemode.execute`) as the armer. It carries
/// no source bytes and no program id: the Gate takes both the armer and the pinned program row
/// strictly from the due row in flight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmersProgramCall {
    pub input: Vec<u8>,
    pub imports: Vec<Name>,
    pub language: ArmersProgramLanguage,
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
    /// The same answer, which also arms a `runs_armers_program` job `job` for the row at `about`,
    /// due once at `due_at`, pinned to `program` ([`ArmMove::ArmProgram`]).
    pub fn arming_program(
        mut self,
        job: Name,
        about: RowKey,
        due_at: Moment,
        program: RowKey,
    ) -> Answer {
        self.arms.push(ArmMove::ArmProgram {
            job,
            about,
            due_at,
            program,
        });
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

macro_rules! with_duty_modules {
    ($(#[$attr:meta])* pub trait $name:ident { $($duty:ident::methods!();)+ }) => {
        $(mod $duty;)+
        $(#[$attr])*
        pub trait $name {
            $($duty::methods!();)+
        }
    };
}

with_duty_modules! {
// CHOICE[C63]: a body reads through a narrowed view and reaches others only by a declared verb or a port; every caller's limits travel.
/// What a body may ask of the core while it runs (DESIGN.md 4.3 item 11): a declared verb of
/// another pack, through the Gate; a port. The limits of the first caller and of every pack on the
/// way travel with the call (A16); the Gate judges it like any call and applies its batch as an act
/// of its own. There is no third way: no write, no permission check, no ask.
pub trait CoreCalls {
    calls_act::methods!();
    calls_agent::methods!();
    calls_blobs::methods!();
    calls_caller::methods!();
    calls_carry::methods!();
    calls_evidence::methods!();
    calls_fork::methods!();
    calls_grants::methods!();
    calls_memory::methods!();
    calls_models::methods!();
    calls_named::methods!();
    calls_ports::methods!();
    calls_producer::methods!();
    calls_scan::methods!();
    calls_settings::methods!();
    calls_signatures::methods!();
    calls_talk::methods!();
    calls_text::methods!();
    calls_verbs::methods!();
    calls_view::methods!();
    calls_window::methods!();
    calls_work::methods!();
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

/// The power requirement selected BEFORE execution for a verb with a declared act power.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PowerRequirement {
    /// Only the verb's ordinary power is required (legitimate self/party/token/lead/own-run path).
    Ordinary {
        /// Row versions observed while selecting this branch, pinned at commit.
        bound: Vec<(RowKey, Id)>,
    },
    /// This branch requires the verb's registered act power (`x.power.y`), which suffices for entry.
    ActPower {
        /// Optional explicit reach overriding `Reach::At(place)`.
        reach: Option<core_decls::grant::Reach>,
        /// Row versions observed while selecting this branch, pinned at commit.
        bound: Vec<(RowKey, Id)>,
        /// Optional risky text Setting key owned by the verb's pack whose space-separated
        /// hex person IDs grant legacy read-only evidence alongside the ordinary verb power.
        named_readers_setting: Option<Name>,
    },
    /// Masked or dual-mode operation: succeeds with full access if `x.power.y` is held (suffices
    /// for entry), else succeeds with the ordinary lesser/masked answer if `verb.power` is held
    /// (with no ask), else shortfalls.
    OptionalActPower {
        /// Row versions observed while selecting this branch, pinned at commit.
        bound: Vec<(RowKey, Id)>,
    },
}

impl PowerRequirement {
    pub fn ordinary() -> Self {
        Self::Ordinary { bound: Vec::new() }
    }

    pub fn ordinary_bound(bound: Vec<(RowKey, Id)>) -> Self {
        Self::Ordinary { bound }
    }

    pub fn act_power() -> Self {
        Self::ActPower {
            reach: None,
            bound: Vec::new(),
            named_readers_setting: None,
        }
    }

    pub fn act_power_bound(bound: Vec<(RowKey, Id)>) -> Self {
        Self::ActPower {
            reach: None,
            bound,
            named_readers_setting: None,
        }
    }

    pub fn act_power_at(reach: core_decls::grant::Reach, bound: Vec<(RowKey, Id)>) -> Self {
        Self::ActPower {
            reach: Some(reach),
            bound,
            named_readers_setting: None,
        }
    }

    pub fn act_power_or_named_readers(setting: Name) -> Self {
        Self::ActPower {
            reach: None,
            bound: Vec::new(),
            named_readers_setting: Some(setting),
        }
    }

    pub fn optional_act_power() -> Self {
        Self::OptionalActPower { bound: Vec::new() }
    }

    pub fn optional_act_power_bound(bound: Vec<(RowKey, Id)>) -> Self {
        Self::OptionalActPower { bound }
    }

    pub fn bound(&self) -> &[(RowKey, Id)] {
        match self {
            Self::Ordinary { bound }
            | Self::ActPower { bound, .. }
            | Self::OptionalActPower { bound } => bound,
        }
    }
}

/// Strictly read-only helper passed to [`CompiledBody::select_power`].
/// Exposes zero mutation, zero nested execution, zero ports, and zero effects.
pub trait PowerSelect {
    /// True when this call originated inside another pack's body.
    fn called_by_a_body(&self) -> bool {
        false
    }

    /// Proved Memory writer of this call, read-only.
    fn writer(&self) -> Option<core_rows::memory::Writer> {
        None
    }

    /// Gate-proved active agent run of this call, read-only (`None` outside an active run).
    fn agent_run(&self) -> Option<AgentRun> {
        None
    }

    /// True when the proved actor is in the spawn lineage of `person`.
    fn actor_in_lineage_of(&self, _person: Id) -> bool {
        false
    }

    /// Read-only Memory row lookup through the caller's narrowed view.
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<core_rows::store::Row> {
        let _ = (view, key);
        None
    }

    /// Read-only Memory scan through the caller's narrowed view.
    fn read_rows(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &core_rows::memory::Filter,
        limit: usize,
    ) -> Vec<core_rows::memory::Seen> {
        let _ = (view, table, filter, limit);
        Vec::new()
    }

    /// Read-only Memory sources lookup through the caller's narrowed view.
    fn sources_of(&self, view: &dyn View, key: &RowKey) -> Option<core_rows::memory::SourcesOf> {
        let _ = (view, key);
        None
    }

    /// Read-only document text lookup through the caller's narrowed view.
    fn read_document(
        &self,
        view: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<String> {
        let _ = (view, entity);
        None
    }

    /// Pure read-only query of a declared `Access::Read` verb (zero effects, zero ports, zero
    /// receipts, zero mutations, strictly within caller's standing Grant and read scope),
    /// returning the output bytes and observed row versions to bind at commit.
    fn read_declared_fact(
        &self,
        verb: &Name,
        args: &[u8],
    ) -> Option<Result<(Vec<u8>, Vec<(RowKey, Id)>), Refusal>> {
        let _ = (verb, args);
        None
    }

    /// Read-only row-scoped Setting lookup.
    fn setting_at_row(&self, key: &Name, row: &RowKey) -> Result<Value, Refusal> {
        let _ = (key, row);
        Err(Refusal::new(
            words::NO_SETTING_AT_ROW,
            "selector cannot read a row-scoped Setting",
        ))
    }

    /// Narrow read-back check of whether a shown row version was made by an act-power-opened act.
    fn version_made_by_owner_access(&self, view: &dyn View, row: &RowKey, version: Id) -> bool {
        let _ = (view, row, version);
        false
    }

    /// Read-only Memory handle through the caller's narrowed view.
    fn memory(&self) -> Option<&dyn core_rows::memory::MemoryCalls> {
        None
    }

    /// True when this verb carries `VerbMark::AsksLiveAgent` and `agent` is a live admitted agent.
    fn person_is_live_agent(&self, _agent: Id) -> bool {
        false
    }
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

    /// Pure pre-judgement power requirement selector for a verb declaring an act power.
    ///
    /// Default: [`PowerRequirement::act_power()`] (unconditional act power from the declaration).
    /// Conditional packs override this sharing their body's pure argument/row predicate and
    /// returning any observed row versions in `bound` for commit pinning. Performs no mutation,
    /// nested execution, port/provider call, or disclosure of an undisclosed record.
    fn select_power(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _pick: &dyn PowerSelect,
    ) -> Result<PowerRequirement, Refusal> {
        Ok(PowerRequirement::act_power())
    }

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

    /// Pure step function for a broker-held duplex awaited send ([`duplex`]).
    /// Given one clean event and the codec's previous state, returns ordered outbound message(s),
    /// progress pieces, next state, and whether the exchange continues or reaches a terminal.
    /// Pure: handed no socket, no credentials, no vault view, no `CoreCalls`, and no destination
    /// or spend override. Default: unsupported (`duplex::words::UNSUPPORTED`).
    fn session_step(&self, input: duplex::StepInput<'_>) -> Result<duplex::StepOutput, Refusal> {
        let _ = input;
        Err(Refusal::new(
            duplex::words::UNSUPPORTED,
            "this pack body does not support duplex sessions",
        ))
    }

    /// The files of its declaration this body was built with, by the paths it declares them under: what a machine that
    /// links the pack can serve of them. The Gate serves a file only while its bytes are those the pin in force
    /// declares, whoever holds them; a pack that names none here has its files served from nowhere.
    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        Vec::new()
    }

    /// Of the pack that keeps the branches of other packs' texts (`KindDecl::writer_admission` names it): the call of
    /// its own that settles `line`, a changed file staged beside a branch, at exactly `at`: a verb and its arguments.
    /// The Gate asks an Owner to confirm that very call and makes it for no one else. A PURE entry; `None` (the
    /// default): this pack settles none.
    fn settles_update(
        &self,
        line: core_rows::document::DocumentId,
        at: &core_rows::layout::DocumentCut,
    ) -> Option<(Name, Vec<u8>)> {
        let _ = (line, at);
        None
    }

    /// What a call of this pack's verb `verb` was made on, read off `args`, the arguments inside its frame: rows that
    /// stand, and the power that reads them. The Gate asks it where the caller holds no power for the call and no Grant
    /// of theirs may ask for it: whoever may read all of it may still ask, and a holder of the power is asked for this
    /// one call as it came. A PURE entry; `None` (the default): the call was made on nothing that stands, and it is
    /// refused for the missing power.
    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        let _ = (verb, args);
        None
    }

    /// Of the pack that keeps what a run is started from: the rows of Memory that hold the words of `kept`, beside the
    /// row of the very version the run is made of. The Gate gives them, with its prompt, to a run that reads nothing
    /// else of Memory, and takes only rows of this pack's own kinds. `view` is what the agent of that run sees of this
    /// pack at its start. It writes nothing and asks nothing of the core; the default: no other row holds any.
    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        let _ = (view, kept);
        Vec::new()
    }

    /// Pure installed-codec hook for resolving model-window catalogue facts and reproducing or
    /// projecting request bytes from Gate-witnessed inputs alone without granting new reads.
    /// `None` (the default): this body provides no window codec.
    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        None
    }

    /// The indexes of this pack's own tables that its reads go by ([`View::indexed`]), as the core's own go by
    /// theirs (row the-inbox-page-reads-one-agents-wakes-by-an-index): the Gate hands each to the Store it opens, which
    /// keeps it in memory beside the rows, made from the rows it holds then and kept by every commit after. One whose
    /// name or table does not stand under the pack's own name is not kept. None (the default): its reads scan.
    fn row_indexes(&self) -> Vec<RowIndex> {
        Vec::new()
    }
}

/// What a call was made on ([`CompiledBody::made_on`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeOn {
    /// The power that reads it.
    pub read: Name,
    /// The rows it stands in.
    pub rows: Vec<RowKey>,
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
    /// How many milliseconds the act's reads may take from the moment its body runs, on the host's steady clock (row
    /// an-acts-deadline-cuts-the-cores-reads). Once they are spent, a search, a walk or a list of Memory's stops where
    /// it is and answers with what it found by then, and the receipt says `partial`; a deadline refuses nothing. A read
    /// verb of the core's ends by it as it stands here; a pack's body from where it says so
    /// (`CoreCalls::reads_end_by`); a write reads whole, whatever it says. `None`: the reads run to their end, and the
    /// frame is byte for byte the one written before this field was here.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::room_binding::read_tail"
    )]
    pub deadline_ms: Option<u64>,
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
    OfPlaceIfPresent,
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
                (PayerLine::OfPlaceIfPresent, None) => LineRead::OfPlaceIfPresent,
                (PayerLine::OfPlaceIfPresent, Some(_)) => {
                    return bad(
                        "it names a payer's line, and the verb pays from the line of its place when one stands",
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

std::thread_local! {
    static SKIP_SPECULATIVE_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Scoped, non-`Send`, depth-counted RAII guard telling speculative read-only pack verbs (such as
/// `recall.prewarm`) on the current thread to skip expensive local search and answer
/// `busy = true, warmed = false` while still letting the Gate execute full proof, challenge,
/// Grant, sight, and receipt semantics. Depth counting keeps overlapping/out-of-order drops exact,
/// and `!Send` prevents dropping on a different thread (P2-F).
pub struct SkipSpeculativeGuard(std::marker::PhantomData<*const ()>);

impl Drop for SkipSpeculativeGuard {
    fn drop(&mut self) {
        SKIP_SPECULATIVE_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// Marks the current thread as unwilling to run expensive speculative searches until dropped.
pub fn skip_speculative_work_here() -> SkipSpeculativeGuard {
    SKIP_SPECULATIVE_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
    SkipSpeculativeGuard(std::marker::PhantomData)
}

/// True when the host has marked the current thread off-limits for speculative search work
/// (e.g. the sole writer loop when an off-loop read pool is enabled, or a mixed RPC batch).
pub fn speculative_work_skipped_here() -> bool {
    SKIP_SPECULATIVE_DEPTH.with(|depth| depth.get() > 0)
}
