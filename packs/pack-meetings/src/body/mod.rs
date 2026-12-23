//! The compiled body: the reads, the writes of an outcome and an opt-in, the watch with its two jobs, and the parts
//! they share (reading the event through `calendar.read`, the believed claims about it, the Settings in force).

mod jobs;
mod reads;
mod writes;

use crate::calendar_forms::EventSeen;
use crate::forms::{Basis, EventRef, Outcome, OutcomeValue, WatchRow};
use crate::meeting_test::{self, EventFacts};
use crate::{PACK, calendar, declaration, jobs as job, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::{
    ClaimBody, EntityId, Filter, Seen, Source, TABLE_CLAIM, TABLE_ENTITY, WriteContext, Writer,
    WriterClass, claim_of_key,
};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The body of the meetings pack.
pub struct MeetingsBody {
    declaration: Declaration,
}

/// One believed claim about an event: its key and its stored form.
pub(crate) struct Believed {
    pub key: RowKey,
    pub claim: ClaimBody,
}

impl MeetingsBody {
    pub fn new() -> MeetingsBody {
        MeetingsBody {
            declaration: declaration(),
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|_| unreadable(&format!("the arguments of {verb}")))
    }

    /// A whole-number Setting in force, read by [`declaration::setting_secs`]: a value that is no whole number or is
    /// outside the key's range reads as the key's default (PACK.md says so).
    fn int(&self, cx: &ActContext, key: &Name) -> u64 {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        declaration::setting_secs(
            cx.settings.get(key).and_then(|v| v.as_int()),
            decl.default.as_int().unwrap_or(0),
            declaration::range_of(key),
        )
    }

    /// A switch in force.
    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        cx.settings
            .get(key)
            .and_then(|v| v.as_bool())
            .or(decl.default.as_bool())
            .unwrap_or(true)
    }
}

impl Default for MeetingsBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for MeetingsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name != &verbs::OUTCOME_ANSWER && name != &verbs::OPT_IN_SET {
            return Ok(PowerRequirement::ordinary());
        }
        if name == &verbs::OUTCOME_ANSWER {
            let _: crate::forms::OutcomeAnswer = self.args(name, cx, input)?;
        } else {
            let _: crate::forms::OptIn = self.args(name, cx, input)?;
        }
        if !matches!(
            pick.writer().map(|w| w.class),
            Some(WriterClass::Human | WriterClass::Agent)
        ) {
            return Err(Refusal::new(
                words::NOT_A_PERSON,
                "only a person answers for a meeting or opts it in",
            ));
        }
        if pick.called_by_a_body() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                "answering for a meeting or opting it in requires a direct call with meeting authority",
            ));
        }
        Ok(PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::IS_MEETING => {
                self.is_meeting(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &verbs::BRIEF_RENDER => self.render(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::OUTCOME_READ => {
                self.outcome_read(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &verbs::OUTCOME_RECORD => {
                self.outcome_record(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &verbs::OUTCOME_ANSWER => {
                self.outcome_answer(cx, view, self.args(n, cx, input)?, core)
            }
            n if n == &verbs::OPT_IN_SET => self.opt_in(cx, view, self.args(n, cx, input)?, core),
            n if n == &verbs::WATCH => {
                let EventRef { event } = self.args(n, cx, input)?;
                self.watch(cx, view, event, core)
            }
            n if n == &job::BRIEF_DELIVER => self.deliver(cx, view, input, core),
            n if n == &job::OUTCOME_ASK => self.ask(cx, view, input, core),
            n if n == &job::HEARD => self.heard(cx, view, input, core),
            other => Err(no_such_entry(other)),
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The writer Memory proved for this act (the Gate fills it for every act, page 09). None is refused: no work is
/// stamped on a writer nobody proved.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> Result<WriteContext, Refusal> {
    let writer = core.memory().writer().ok_or_else(|| {
        Refusal::new(
            words::NOT_A_PERSON,
            "the act carries no writer Memory proved",
        )
    })?;
    Ok(WriteContext { writer, at: cx.at })
}

/// The label of what the pack derives (a brief, an outcome from evidence) by the proved writer's class: a person's
/// or an agent's reading is observed; the pack's own job (a machine) writes a tool's output.
fn derived_source(written: &WriteContext) -> Source {
    match written.writer.class {
        WriterClass::Human | WriterClass::Agent => Source::Observed,
        _ => Source::ToolOutput,
    }
}

/// A person in an act of their own with Owner access (standing Owner, named `owner_open` Grant,
/// or settled `owner_open` Setting `true`): Memory's proved writer is human, no other pack's body
/// made the call, and the Gate's `owner_access()` decision is open.
fn owner_in_person(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if !matches!(
        core.memory().writer().map(|w| w.class),
        Some(WriterClass::Human | WriterClass::Agent)
    ) {
        return Err(Refusal::new(
            words::NOT_A_PERSON,
            "only a person answers for a meeting or opts it in",
        ));
    }
    if core.called_by_a_body() || !core.grant_basis().is_granted() {
        return Err(Refusal::new(
            words::NOT_THE_OWNER,
            "answering for a meeting or opting it in requires a direct call with meeting authority",
        ));
    }
    Ok(())
}

/// What `calendar.read` answered of an event: the event; calendar's own refusal (its word is `calendar.`'s: not
/// there, not shown at that place), which CONFIRMS there is nothing to watch; or no answer (the core refused the
/// call, e.g. calendar is switched off; the inner act waits; its answer is not at hand or does not read), which
/// confirms nothing and is tried again.
pub(crate) enum EventRead {
    Seen(Box<EventSeen>),
    Absent,
    NoAnswer,
}

/// The event as `calendar.read` gives it to this act, at `place` when the act names one (the heard row's, the
/// watch row's).
fn read_event_as(core: &dyn CoreCalls, event: Id, place: Option<Place>) -> EventRead {
    match core.call_verb(
        &calendar::READ,
        &ActInput {
            place,
            args: encode(&EventRef { event }),
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map_or(EventRead::NoAnswer, |seen| EventRead::Seen(Box::new(seen))),
        InnerCall::Refused(refusal) if refusal.word.as_str().starts_with("calendar.") => {
            EventRead::Absent
        }
        InnerCall::Refused(_) | InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            EventRead::NoAnswer
        }
    }
}

/// The event for a verb's caller: anything but the event is one refusal, no such event.
fn read_event(core: &dyn CoreCalls, event: Id, place: Option<Place>) -> Result<EventSeen, Refusal> {
    match read_event_as(core, event, place) {
        EventRead::Seen(seen) => Ok(*seen),
        EventRead::Absent | EventRead::NoAnswer => Err(no_such_event()),
    }
}

/// The pack's OWN claims about the event `seen` (its outcomes and opt-ins) that the act's view gives and that are
/// believed at the act's moment, read by the event's own key prefix (a claim's key starts with its subject: page 14's
/// paged read, no scan of the claim table). The event's facts are what `calendar.read` answers: no claim of another
/// pack is read. A claim counts by what Memory says of its writer, never by words in its value
/// ([`stamped_as_its_kind_asks`]).
fn own_claims(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seen: &EventSeen,
) -> Vec<Believed> {
    let owners = core.owners().unwrap_or_default();
    let filter = Filter {
        kinds: vec![kinds::OUTCOME, kinds::OPT_IN],
        ..Filter::default()
    };
    let start = reads::span_secs(seen).0;
    core.memory()
        .read_rows_after(
            view,
            &TABLE_CLAIM,
            &filter,
            &seen.event.to_stored(),
            None,
            0,
        )
        .into_iter()
        .filter_map(|row| {
            let claim = row.row.read::<ClaimBody>()?;
            let counts = claim.subject == EntityId(seen.event)
                && claim.believed_at(cx.at)
                && stamped_as_its_kind_asks(cx, view, core, &row, &claim, &owners, start);
            counts.then_some(Believed {
                key: row.key,
                claim,
            })
        })
        .collect()
}

/// An Owner's own hand: Memory's stamp says a person wrote it, and that person is an Owner.
fn owners_hand(claim: &ClaimBody, owners: &[Id]) -> bool {
    claim.writer.class == WriterClass::Human && owners.contains(&claim.writer.id)
}

/// The publisher's kind of write of a `calendar.status` claim: an import or a tool's output not from a person's or an
/// agent's hand, or an Owner in person (calendar's own cancel, basis `owner`). A member's or an agent's hand is none.
pub(crate) fn publisher_stamp(claim: &ClaimBody, owners: &[Id]) -> bool {
    let machine = !matches!(claim.writer.class, WriterClass::Human | WriterClass::Agent)
        && matches!(claim.source, Source::Imported | Source::ToolOutput);
    machine || owners_hand(claim, owners)
}

/// Whether Memory's stamp says a machine's outcome was written in this pack's OWN act (its hearing: the proved actor
/// is the pack's holder, page 09) or by an Owner in person. What the stamp cannot tell: WHICH verb wrote it. An
/// agent's or a member's `meetings.outcome.record` and the same hand through Memory's generic door are one stamp, so
/// neither counts at the head until the core tells them apart (CLAIM-KIND-DOOR).
pub(crate) fn machine_writer(writer: &Writer, owners: &[Id]) -> bool {
    writer.id == pack_holder(&PACK).id
        || (writer.class == WriterClass::Human && owners.contains(&writer.id))
}

/// Human claim authority: an Owner's own hand, or a human's claim whose stored row version's
/// making receipt recorded an Owner-opened act (`Direct`, `Named`, or `SettingOpen`).
fn owner_authorized_hand(
    view: &dyn View,
    core: &dyn CoreCalls,
    row: &Seen,
    claim: &ClaimBody,
    owners: &[Id],
) -> bool {
    owners_hand(claim, owners)
        || (matches!(claim.writer.class, WriterClass::Human | WriterClass::Agent)
            && core.version_made_by_owner_access(view, &row.key, row.row.version()))
}

/// Whether a claim of this pack counts, by Memory's stamp and making decision (HIGH 1 of the second reading; HIGH 2
/// of the third): an opt-in and an owner-attested answer only from an Owner's own hand or a human claim whose making
/// receipt recorded an Owner-access opening; a machine's outcome only as THIS build earns one: `cancelled_pre_start`,
/// stamped as [`machine_writer`] asks, while one of its sources the view shows earns that same value again by the
/// cancel's own check ([`writes::cancel_earned`], run at every read, `start_secs` the event's start).
#[allow(clippy::too_many_arguments)]
fn stamped_as_its_kind_asks(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    row: &Seen,
    claim: &ClaimBody,
    owners: &[Id],
    start_secs: u64,
) -> bool {
    if claim.predicate == kinds::OPT_IN {
        return owner_authorized_hand(view, core, row, claim, owners);
    }
    match OutcomeValue::decode(&claim.value) {
        Some(value) if value.basis == Basis::OwnerAttested => {
            owner_authorized_hand(view, core, row, claim, owners)
        }
        Some(value)
            if value.outcome == Outcome::CancelledPreStart
                && machine_writer(&claim.writer, owners) =>
        {
            core.memory()
                .sources_of(view, &row.key)
                .is_some_and(|sources| {
                    sources.shown.iter().any(|source| {
                        writes::cancel_earned(cx, view, core, source, claim.subject.0, start_secs)
                            .is_ok_and(|earned| earned == value)
                    })
                })
        }
        _ => false,
    }
}

/// The facts of the event: `calendar.read`'s answer and the opt-in in force.
fn facts_of(seen: &EventSeen, claims: &[Believed]) -> EventFacts {
    meeting_test::facts(seen, opt_in_value(claims) == Some("on"))
}

/// The believed outcome claims among `claims`, each with its id and value (a value that does not decode is left out).
fn outcomes(claims: &[Believed]) -> Vec<(Id, OutcomeValue)> {
    claims
        .iter()
        .filter(|b| b.claim.predicate == kinds::OUTCOME)
        .filter_map(|b| {
            Some((
                claim_of_key(&b.key)?.1.0,
                OutcomeValue::decode(&b.claim.value)?,
            ))
        })
        .collect()
}

/// The value of the newest believed opt-in claim (by its belief moment, then its key).
fn opt_in_value(claims: &[Believed]) -> Option<&str> {
    claims
        .iter()
        .filter(|b| b.claim.predicate == kinds::OPT_IN)
        .max_by_key(|b| (b.claim.believed.from, &b.key.key))
        .map(|b| b.claim.value.as_str())
}

/// The key of the watch row of one event: under the event's stored id, so it goes with the event.
pub(crate) fn watch_key(event: Id) -> RowKey {
    RowKey::new(
        kinds::WATCH,
        [event.to_stored().as_slice(), b"/watch"].concat(),
    )
}

/// The key of the event's entity.
fn event_key(event: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, event)
}

fn read_watch(
    view: &dyn View,
    key: &RowKey,
) -> Option<(core_pack_api::rows::store::Row, WatchRow)> {
    let row = view.get(key)?;
    let watch = row.read_in_form::<WatchRow>().ok()?;
    Some((row, watch))
}

/// A job's verb is the pack's own firing alone: any other caller is refused FIRST, by one word, before any row is
/// looked up (MEET-N3: an armed job's verb cannot be declared core-only), so no hand call tells a watched row from none.
fn own_firing(cx: &ActContext) -> Result<(), Refusal> {
    if cx.is_own_act_of(&PACK) {
        return Ok(());
    }
    Err(Refusal::new(
        words::JOB_ONLY,
        "only the pack's own firing runs this job",
    ))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack encodes")
}

fn done<T: Serialize>(output: &T, batch: core_pack_api::rows::store::Batch) -> Answer {
    Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} do not read as the form"),
    )
}

fn no_such_event() -> Refusal {
    Refusal::new(
        words::NO_SUCH_EVENT,
        "no event with that id is shown at the call's place",
    )
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the meetings pack has no verb, job or hook {name}"),
    )
}
