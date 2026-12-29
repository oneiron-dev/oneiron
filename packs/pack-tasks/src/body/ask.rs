//! The ask as a child task: `tasks.ask`, `tasks.consult`, `tasks.answer`, `tasks.ask.withdraw` and the cutoff job.
//! An ask is a task of the role `ask`; each word is one row; the settlement is ONE row, written once, expecting
//! none; the cutoff is one armed job for the ask's own "until". No answer allows an effect.

use super::rows::{Loaded, Meta, act_row_id, id_key, settlement_key, task_key};
use super::{Act, Reading, done, refuse};
use crate::ask_rule::{self, ASK_LIMITS, AskSpec, Decide, Settled, WordSeen};
use crate::facts::Fact;
use crate::forms::{AnswerArgs, AnswerRow, Answered, AskArgs, Asked, ConsultArgs, KeyedAskArgs, KeyedAsked, Moved, SettlementRow, TaskRef};
use crate::state::TaskState;
use crate::tree::{self, Role};
use crate::{ask_label_guard, consult, jobs, keys, kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};

impl Loaded {
    /// Only the asker gets the menu, and only the recorded cutoff proves that no answer came.
    pub(super) fn lapsed_consult(&self, reader: Id) -> bool {
        self.state == TaskState::Settled
            && self.standing.owner == Some(reader)
            && self.meta.ask.as_ref().is_some_and(|spec| spec.consult)
            && matches!(self.settled, Some((Settled::NoAnswer, _)))
    }
}

impl Act<'_> {
    /// A reminder is a notice on the reader's board, not another settlement or a new ask.
    /// Read the recipient's delay against the original ask, even after a reopen.
    pub(super) fn reminder(&self, task: &Loaded, reader: Id) -> Option<Moment> {
        let spec = task.meta.ask.as_ref()?;
        if task.state != TaskState::Asked
            || !ask_rule::may_answer(spec, reader)
            || task.answers.iter().any(|(word, _)| word.by == reader)
            || spec.until.is_some_and(|until| until <= self.cx.at)
        {
            return None;
        }
        let delay = self.cx.settings.get(&keys::ASK_REMIND_AFTER)?.as_int()?;
        if delay <= 0 {
            return None;
        }
        let start = super::newest::made(task)?.at;
        let due = Moment(start.0.checked_add(delay as u64)?);
        (due <= self.cx.at).then_some(due)
    }

    pub(super) fn recovery(&self) -> Vec<consult::Recovery> {
        let value = self.cx.settings.get(&keys::CONSULT_EXPIRY_RECOVERY);
        consult::menu(value.unwrap_or(&Value::Absent))
    }

    /// The guard on an ask's text, while the risky key `tasks.ask.secret_label_guard` is on.
    fn guard(&self, spec: &AskSpec) -> Result<(), Refusal> {
        if !self.cx.settings.get(&keys::ASK_SECRET_LABEL_GUARD).and_then(Value::as_bool).unwrap_or(true) {
            return Ok(());
        }
        let width = self.cx.settings.get(&keys::ASK_SECRET_LABEL_QUALIFIER_WORDS).and_then(Value::as_int).unwrap_or(ask_label_guard::DEFAULT_QUALIFIER_WORDS).clamp(0, 16) as usize;
        ask_label_guard::check_spec(spec, width).map_err(|named| {
            refuse(words::ASK_NAMES_A_SECRET, format!("the ask's {} names a {}: ask for a secret through the vault's secrets, not in a question (the key {} lets such an ask through)", named.field, named.kind, keys::ASK_SECRET_LABEL_GUARD))
        })
    }

    /// Makes the ask's task, its owner fact and its cutoff. `parent`: the task it is asked for.
    /// `caller_key`: with it the ask's id is made from the key, the place, the asker and the calling pack, and an
    /// ask of that key that stands, and that this act reads, is answered with nothing written, BEFORE the checks only
    /// a new ask needs (its `until`, the guard, the parent, the sources shown): a late retry is answered, not refused.
    fn put_ask(&self, parent: Option<Id>, spec: AskSpec, context: Vec<Id>, parties: Option<Fact>, caller_key: Option<&[u8]>) -> Result<Answer, Refusal> {
        self.fits_a_callers_key(caller_key)?;
        let keyed = caller_key.map(|key| self.keyed_ask_origin(key));
        // Memory's rule for an entity's id: its kind and its origin (`EntityId::of`), as pack-agent-definitions reads it.
        if let Some(origin) = &keyed
            && let Some(standing) = ready!(self.try_load(EntityId::of(&[
                kinds::TASK.as_str().as_bytes(), origin,
            ]).0))
        {
            return done(&KeyedAsked { asked: Asked { ask: standing.id, state: standing.state }, already_stood: true }, Batch::new());
        }
        self.guard(&spec)?;
        ask_rule::check(&spec, &ASK_LIMITS).map_err(|fault| refuse(words::ASK_MALFORMED, fault.why))?;
        // An "until" that has passed would settle the ask by its default at the next tick, before anyone read it.
        if spec.until.is_some_and(|until| until <= self.cx.at) {
            return Err(refuse(words::ASK_MALFORMED, "an ask's until must be in the future"));
        }
        let parent = ready!(parent.map(|parent| self.load(parent)).transpose());
        if let Some(parent) = &parent {
            // The holder of a task asks for it, or its owner.
            if parent.standing.holder.map(|holder| holder.by) != Some(self.me()) && parent.standing.owner != Some(self.me()) {
                return Err(refuse(words::NOT_HOLDER, "only the holder or the owner of a task asks for it"));
            }
        }
        if !tree::may_be_child_of(Role::Ask, parent.as_ref().map(|parent| parent.meta.role)) {
            return Err(refuse(words::ROLE_NOT_A_CHILD, "an ask does not hang there"));
        }
        let until = spec.until;
        let line = spec.what.clone();
        // An ask about a person or an agent is written from that one's row: it goes with that one's erase.
        let about = spec.about.map(|about| RowKey::by_id(TABLE_ENTITY, about)).into_iter().collect();
        let meta = Meta { parent: parent.map(|parent| parent.id), ask: Some(spec), context, ..Meta::of_role(Role::Ask) };
        let (ask, mut batch) = match keyed.clone() {
            None => self.put_task(line, &meta, b"ask", None, about)?,
            Some(origin) => self.put_task_of(origin, line, &meta, None, about)?,
        };
        // The second guard: should the id rule copied above ever miss Memory's, a keyed ask that stands is still
        // answered here, before its row is written again in place.
        if keyed.is_some()
            && let Some(standing) = ready!(self.try_load(ask))
        {
            return done(&KeyedAsked { asked: Asked { ask: standing.id, state: standing.state }, already_stood: true }, Batch::new());
        }
        batch = batch.put(self.fact(ask, self.cx.place, Fact::Owner { owner: self.me() })?);
        if let Some(parties) = parties {
            batch = batch.put(self.fact(ask, self.cx.place, parties)?);
        }
        let answer = done(&KeyedAsked { asked: Asked { ask, state: TaskState::Asked }, already_stood: false }, batch)?;
        // The cutoff: one deadline for this ask, armed in this commit.
        Ok(match until {
            Some(until) => answer.arming(jobs::ASK_CUTOFF, task_key(ask), until),
            None => answer,
        })
    }

    pub fn ask(&self, args: KeyedAskArgs) -> Result<Answer, Refusal> {
        let KeyedAskArgs { ask: AskArgs { task, spec }, caller_key } = args;
        if spec.consult {
            return Err(refuse(words::ASK_MALFORMED, "a consult is made by tasks.consult"));
        }
        self.put_ask(task, spec, Vec::new(), None, caller_key.as_deref())
    }

    pub fn consult(&self, args: ConsultArgs) -> Result<Answer, Refusal> {
        self.fits("the context", args.context.len(), consult::MAX_REFS)?;
        consult::check_context(&args.context).map_err(|fault| refuse(words::ASK_MALFORMED, fault.why))?;
        let parties = Fact::ConsultAssignee { asker: self.me(), assignee: Some(args.who) };
        self.put_ask(args.task, consult::spec_of(args.what, args.who, args.until), args.context, Some(parties), None)
    }

    pub(super) fn open_ask(&self, id: Id) -> Reading<(Loaded, AskSpec)> {
        let ask = self.load(id)?;
        match (ask.meta.role, ask.meta.ask.clone()) {
            (Role::Ask, Some(spec)) => Ok((ask, spec)),
            _ => Err(refuse(words::NO_SUCH_TASK, "no ask with that id at this place").into()),
        }
    }

    /// The ONE settlement row of an ask, written once (expecting none), with the cutoff disarmed. Once it stands
    /// it IS what the ask settled to, on every machine that holds it: no read works it out again.
    // NEED[TASK-ONE-SETTLER]: two machines that have not met can each write this row for one ask; see NOTES.md.
    pub(super) fn settle(&self, ask: &Loaded, spec: &AskSpec, how: Settled, answers: Vec<Id>, batch: Batch, answer: Answer) -> Result<Answer, Refusal> {
        let key = settlement_key(ask.id);
        let row = self.draft(&kinds::SETTLEMENT, key.clone(), ask.place, &SettlementRow { ask: ask.id, how, answers })?;
        let answer = Answer { batch: batch.expect(key, Expected::Absent).put(row), ..answer };
        Ok(if spec.until.is_some() { answer.disarming(jobs::ASK_CUTOFF, task_key(ask.id)) } else { answer })
    }

    pub(super) fn put_answer(&self, ask: &Loaded, option: String, evidence: Vec<Id>) -> Result<(Id, Batch), Refusal> {
        let own = act_row_id(self.cx.act, b"answer");
        let row = AnswerRow { ask: ask.id, by: self.me(), option, evidence };
        let draft = self.draft(&kinds::ANSWER, id_key(&kinds::ANSWER, ask.id, own), ask.place, &row)?;
        Ok((own, Batch::new().put(draft)))
    }

    /// `tasks.answer`: one word. It settles the ask in this commit when the rule is met; a word after the
    /// settlement (and one stamped after "until") is kept and changes nothing.
    pub fn answer(&self, args: AnswerArgs) -> Result<Answer, Refusal> {
        self.fits("the evidence", args.evidence.len(), consult::MAX_REFS)?;
        let (ask, spec) = ready!(self.open_ask(args.ask));
        // CHOICE[TASK-G5]: until a power over one's own rows exists, the body lets through only those the ask names.
        // For a consult the one named is the party its asker's fact proves (`Act::try_load`), never the entity's field.
        if !ask_rule::may_answer(&spec, self.me()) {
            return Err(refuse(words::NOT_ASKED, "the ask does not name the caller"));
        }
        if let Some(text) = &args.text {
            if spec.consult || spec.decide != Some(Decide::First) {
                return Err(refuse(words::NO_SUCH_OPTION, "this ask requires an option"));
            }
            if !args.option.is_empty() {
                return Err(refuse(words::ASK_MALFORMED, "answer in words or pick an option, not both"));
            }
            self.not_blank("an answer", text)?;
            self.fits("an answer", text.len(), ASK_LIMITS.text_bytes)?;
        } else if !spec.options.iter().any(|option| option.id == args.option) {
            return Err(refuse(words::NO_SUCH_OPTION, "the ask has no such option"));
        } else if spec.consult {
            consult::check_answer(&args.option, &args.evidence).map_err(|fault| refuse(words::ASK_MALFORMED, fault.why))?;
        }
        if ask.state == TaskState::Withdrawn {
            return Err(refuse(words::NOT_IN_THAT_STATE, "the ask was withdrawn"));
        }
        let (own, batch) = self.put_answer(&ask, args.option.clone(), args.evidence)?;
        if ask.settled.is_some() {
            return Ok(done(&Answered { ask: ask.id, state: TaskState::Settled, counted: false }, batch)?.ending_in(receipts::ANSWERED));
        }
        if let Some(text) = args.text
            && spec.until.is_none_or(|until| self.cx.at <= until)
        {
            let batch = self.with_closing_result(&ask, text, batch)?;
            let answered = done(&Answered { ask: ask.id, state: TaskState::Settled, counted: true }, Batch::new())?;
            return Ok(self.settle(&ask, &spec, Settled::InWords, vec![own], batch, answered)?.ending_in(receipts::SETTLED));
        }
        let mut said: Vec<WordSeen> = ask.answers.iter().map(|(seen, _)| seen.clone()).collect();
        said.push(WordSeen { id: own, by: self.me(), option: args.option, at: self.cx.at });
        match ask_rule::settled_at(&spec, &said, ask.standing.cancelled_at, self.cx.at) {
            Some((how, answers)) => {
                let answered = done(&Answered { ask: ask.id, state: TaskState::Settled, counted: answers.contains(&own) }, Batch::new())?;
                Ok(self.settle(&ask, &spec, how, answers, batch, answered)?.ending_in(receipts::SETTLED))
            }
            None => Ok(done(&Answered { ask: ask.id, state: TaskState::Asked, counted: ask_rule::counted(&spec, &said).iter().any(|word| word.id == own) }, batch)?.ending_in(receipts::ANSWERED)),
        }
    }

    /// `tasks.ask.withdraw`: the asker cancels the ask before it settled.
    pub fn withdraw(&self, args: TaskRef) -> Result<Answer, Refusal> {
        let (ask, spec) = ready!(self.open_ask(args.task));
        if ask.standing.owner != Some(self.me()) {
            return Err(refuse(words::NOT_OWNER, "only the asker withdraws an ask"));
        }
        if ask.state != TaskState::Asked {
            return Err(refuse(words::NOT_IN_THAT_STATE, format!("the ask reads as {}", ask.state.word())));
        }
        let batch = Batch::new().put(self.fact(ask.id, ask.place, Fact::Cancelled { by: self.me() })?);
        let answer = done(&Moved { task: ask.id, state: TaskState::Withdrawn, attempt: None }, batch)?;
        Ok(if spec.until.is_some() { answer.disarming(jobs::ASK_CUTOFF, task_key(ask.id)) } else { answer })
    }

    /// The job `tasks.ask.cutoff`, armed for one ask at its "until": it writes the ask's settlement row once, with
    /// what the ask's words give if they meet the rule, else the asker's default (a consult: "no answer came"). A
    /// second firing, and a firing for an ask whose settlement stands (written here or arrived from another
    /// machine), writes nothing.
    pub fn cutoff(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let ask = ready!(self.own_job_task(&jobs::ASK_CUTOFF, input));
        let due = ask.and_then(|ask| ask.meta.ask.clone().map(|spec| (ask, spec))).filter(|(ask, spec)| ask.settled.is_none() && spec.until.is_some_and(|until| until <= self.cx.at));
        let Some((ask, spec)) = due else { return done(&false, Batch::new()) };
        // Withdrawn before "until": nothing settles.
        let words: Vec<WordSeen> = ask.answers.iter().map(|(seen, _)| seen.clone()).collect();
        let Some((how, answers)) = ask_rule::settled_at(&spec, &words, ask.standing.cancelled_at, self.cx.at) else { return done(&false, Batch::new()) };
        // The cutoff is spent by this firing: the spec is read with no "until", so nothing is disarmed.
        Ok(self.settle(&ask, &AskSpec { until: None, ..spec }, how, answers, Batch::new(), done(&true, Batch::new())?)?.ending_in(receipts::SETTLED))
    }
}
