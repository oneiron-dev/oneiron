//! The compiled body of the pack `browser`: the client of a guest's driver.
//!
//! `seat`: the seat, the takeover, the site actions and the trail's read. `page`: what an agent is shown and what
//! it does on the page, each act through the port the driver answers.

mod page;
mod seat;

use crate::forms::{
    ActArgs, FillArgs, ObserveArgs, OfferArgs, PictureArgs, PressArgs, PressStep, SeatHolder,
    SeatRef, SeatRow, SiteAction,
};
use crate::{declaration, kinds, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint,
    InputRead, LookUpVerdict, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct BrowserBody {
    declaration: Declaration,
    pin: Pin,
}

impl BrowserBody {
    pub fn new() -> BrowserBody {
        let declaration = declaration();
        let pin = declaration.pin();
        BrowserBody { declaration, pin }
    }

    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("the declaration this body is made from holds every kind of the pack")
    }

    /// The value in force of a key of the pack: the act's, else the declared default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || {
            self.declaration
                .keys
                .iter()
                .find(|k| &k.name == key)
                .map(|k| k.default.clone())
        };
        cx.settings
            .get(key)
            .cloned()
            .or_else(declared)
            .expect("a key the body reads is a key the pack declares")
    }

    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().unwrap_or(false)
    }
}

impl Default for BrowserBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for BrowserBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use crate::verbs::*;
        use core_pack_api::PowerRequirement;
        if name == &SITE_ACTION_PUT {
            let _: SiteAction = self.args(name, cx, input)?;
            return Ok(PowerRequirement::optional_act_power());
        }
        let seat_id = if name == &CLOSE
            || name == &SEAT_READ
            || name == &TAKEOVER_TAKE
            || name == &TAKEOVER_RELEASE
            || name == &STEP_LIST
            || name == &RECORDED_READ
        {
            self.args::<SeatRef>(name, cx, input)?.seat
        } else if name == &TAKEOVER_OFFER {
            self.args::<OfferArgs>(name, cx, input)?.seat
        } else if name == &OBSERVE {
            self.args::<ObserveArgs>(name, cx, input)?.seat
        } else if name == &PICTURE_READ {
            self.args::<PictureArgs>(name, cx, input)?.seat
        } else if name == &ACT {
            self.args::<ActArgs>(name, cx, input)?.seat
        } else if name == &PRESS_PREPARE {
            self.args::<PressArgs>(name, cx, input)?.seat
        } else if PRESSES.contains(name) {
            self.args::<PressStep>(name, cx, input)?.seat
        } else if name == &FILL_SECRET {
            self.args::<FillArgs>(name, cx, input)?.seat
        } else {
            return Ok(PowerRequirement::ordinary());
        };
        if (name == &TAKEOVER_TAKE || name == &TAKEOVER_RELEASE)
            && !(cx.actor.kind == core_pack_api::decls::grant::HolderKind::Person
                && pick
                    .writer()
                    .is_some_and(|w| w.class == core_pack_api::rows::memory::WriterClass::Human))
        {
            return Err(Refusal::new(
                words::PERSON_ONLY,
                "a person takes a browser and hands it back",
            ));
        }
        let key = seat_key(seat_id);
        let Some((row, seat)) = view
            .get(&key)
            .filter(|r| r.kind == kinds::SEAT && r.place.is_inside(&cx.place))
            .and_then(|r| r.read_in_form::<SeatRow>().ok().map(|s| (r, s)))
        else {
            if name == &SEAT_READ
                || name == &STEP_LIST
                || name == &RECORDED_READ
                || name == &OBSERVE
                || name == &PICTURE_READ
            {
                return Ok(PowerRequirement::ordinary());
            }
            return Err(no_such_seat());
        };
        let bound = vec![(key, row.version())];
        let run = [Some(seat.opener), seat.for_whom];
        let of_run = [cx.actor.id, cx.for_whom.id]
            .iter()
            .any(|id| run.contains(&Some(*id)))
            || seat.holder == SeatHolder::Person(cx.actor.id);
        if of_run {
            if name == &TAKEOVER_RELEASE && !seat::flagged_steps(view, seat_id).is_empty() {
                return Ok(PowerRequirement::optional_act_power_bound(bound));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        Ok(PowerRequirement::act_power_bound(bound))
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        use crate::verbs::*;
        if name == &OPEN {
            seat::open(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &CLOSE {
            seat::close(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &SEAT_READ {
            seat::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_OFFER {
            seat::offer(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_ASK {
            seat::show_ask(view, core, input)
        } else if name == &TAKEOVER_TAKE {
            seat::take(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_RELEASE {
            seat::release(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &SITE_ACTION_PUT {
            seat::site_action_put(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &STEP_LIST {
            seat::step_list(cx, view, core, self.args(name, cx, input)?)
        } else if name == &OBSERVE {
            page::observe(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &PICTURE_READ {
            page::picture(cx, view, core, self.args(name, cx, input)?)
        } else if name == &ACT {
            page::act(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &PRESS_PREPARE {
            page::prepare(self, cx, view, core, self.args(name, cx, input)?)
        } else if PRESSES.contains(name) {
            let frame = self.frame(name, cx, input)?;
            // The amount the Gate holds for a pay press: the one the frame of the call names.
            let held = frame.money.as_ref().and_then(|money| match money.amount {
                core_pack_api::Amount::Given(amount) => Some(amount),
                core_pack_api::Amount::Setting(_) => None,
            });
            page::press(self, name, cx, view, core, decode(name, &frame.args)?, held)
        } else if name == &FILL_SECRET {
            page::fill_secret(cx, view, core, self.args(name, cx, input)?)
        } else if name == &STEP_SETTLE {
            page::settle(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &WEB_RENDER {
            page::render(core, self.args(name, cx, input)?)
        } else if name == &RECORDED_READ {
            page::recorded(cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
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

    /// What became of an act or a press nobody heard the answer of: the driver is asked for the receipt of that
    /// act. Only a receipt that carries an act id and says its input was sent whole proves it was made. Anything
    /// else proves nothing: an input that was sent is never sent again (the old rule of the unknown outcome,
    /// FIX 8010 and FIX 10426), so this never answers "not there". This reader is handed the answer alone and not
    /// the act it was asked for: that the receipt is of THIS act is checked where the outcome is told
    /// (`page::settle`), and the step stays unknown on any other (the pack's need BROWSER-N5).
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let effect = operation == &ports::DRIVER_ACT || operation == &ports::DRIVER_PRESS;
        let proves = |receipt: &crate::forms::driver::EffectReceipt| {
            effect
                && receipt.outcome.is_none()
                && receipt.act.as_deref().is_some_and(|act| !act.is_empty())
        };
        match page::receipt_of(answer).filter(proves) {
            Some(_) => LookUpVerdict::Taken(answer.clone()),
            None => LookUpVerdict::CannotTell,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A look-up answers "taken" only on a receipt of an effect that names its act and whose input was sent whole.
    #[test]
    fn a_look_up_is_taken_only_on_a_receipt_that_names_its_act_and_never_reads_as_not_there() {
        let body = BrowserBody::new();
        let answer = |status: u16, json: serde_json::Value| FarAnswer {
            status,
            body: json.to_string().into_bytes(),
            ..FarAnswer::default()
        };
        let receipt = |act: Option<&str>, outcome: Option<&str>| serde_json::json!({ "seq": 1, "verb": "click", "url": "https://shop.example/account", "title": "Account", "act": act, "outcome": outcome });
        let taken = |operation: &Name, answer: &FarAnswer| {
            matches!(
                body.read_look_up(operation, answer),
                LookUpVerdict::Taken(_)
            )
        };
        let cannot_tell = |operation: &Name, answer: &FarAnswer| {
            matches!(
                body.read_look_up(operation, answer),
                LookUpVerdict::CannotTell
            )
        };
        assert!(taken(
            &ports::DRIVER_PRESS,
            &answer(200, receipt(Some("0a1b"), None))
        ));
        assert!(taken(
            &ports::DRIVER_ACT,
            &answer(200, receipt(Some("0a1b"), None))
        ));
        for (what, far) in [
            (
                "a receipt that names no act",
                answer(200, receipt(None, None)),
            ),
            (
                "a receipt with an empty act",
                answer(200, receipt(Some(""), None)),
            ),
            (
                "a receipt whose outcome is unknown",
                answer(200, receipt(Some("0a1b"), Some("unknown"))),
            ),
            (
                "no receipt of that act",
                answer(404, serde_json::json!({ "code": "browser_input_invalid" })),
            ),
            (
                "a history that cannot be read",
                answer(503, serde_json::json!({ "code": "browser_unavailable" })),
            ),
            (
                "an answer that is no receipt",
                answer(200, serde_json::json!({ "steps": [] })),
            ),
        ] {
            assert!(
                cannot_tell(&ports::DRIVER_PRESS, &far),
                "{what} cannot tell"
            );
        }
        assert!(
            cannot_tell(
                &ports::DRIVER_OBSERVE,
                &answer(200, receipt(Some("0a1b"), None))
            ),
            "a read has no look-up"
        );
    }
}

/// The key of a seat's row: the stored id of its run's opening step, then `/seat`, so an erase of that step takes it.
fn seat_key(seat: Id) -> RowKey {
    RowKey::new(
        kinds::TABLE_SEAT,
        [&seat.to_stored()[..], b"/seat"].concat(),
    )
}

/// The keys of a seat's step states start with this: the stored id of its run, then `/step/`.
fn step_state_prefix(seat: Id) -> Vec<u8> {
    [&seat.to_stored()[..], b"/step/"].concat()
}

fn step_state_key(seat: Id, sequence: u64) -> RowKey {
    RowKey::new(
        kinds::TABLE_STEP_STATE,
        [step_state_prefix(seat), sequence.to_be_bytes().to_vec()].concat(),
    )
}

fn no_such_seat() -> Refusal {
    Refusal::new(
        words::NO_SUCH_SEAT,
        "no browser seat with that id is shown here",
    )
}

/// Whether the caller is of the seat's run: who opened it, whom it was opened for (the person an agent acts for),
/// the person who holds the guest, or an Owner of the vault (a takeover's ask is shown to the Owners, and an Owner
/// opens every row). A place and a power make nobody of a run.
fn of_the_run(cx: &ActContext, core: &dyn CoreCalls, seat: &SeatRow) -> bool {
    let run = [Some(seat.opener), seat.for_whom];
    [cx.actor.id, cx.for_whom.id]
        .iter()
        .any(|id| run.contains(&Some(*id)))
        || seat.holder == SeatHolder::Person(cx.actor.id)
        || core.grant_basis().is_granted()
}

/// A seat by its id, for a caller of its run, cut to the call's place. A SEAT IS ITS RUN'S: a seat out of reach
/// and a seat of another run are answered exactly as a seat that is not there. Every verb on a seat starts here.
fn seat_row(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
) -> Result<(Row, SeatRow), Refusal> {
    let row = view
        .get(&seat_key(seat))
        .filter(|row| row.kind == kinds::SEAT && row.place.is_inside(&cx.place));
    row.and_then(|row| row.read_in_form::<SeatRow>().ok().map(|read| (row, read)))
        .filter(|(_, seat)| of_the_run(cx, core, seat))
        .ok_or_else(no_such_seat)
}

/// While a person is awaited or holds the guest, every call on the seat but that person's own is refused: the
/// agent's, another member's of the run and an Owner's alike (the old rule that a person's hold ends only by that
/// person; the host's cancel is the driver's host's and no verb of this pack).
fn not_held_by_another(cx: &ActContext, seat: &SeatRow) -> Result<(), Refusal> {
    match seat.holder {
        SeatHolder::Agent | SeatHolder::Nobody => Ok(()),
        SeatHolder::Person(person)
            if cx.actor.kind == HolderKind::Person && cx.actor.id == person =>
        {
            Ok(())
        }
        SeatHolder::Awaited => Err(Refusal::new(
            words::HELD_BY_PERSON,
            "a person was asked to take the browser (asked); it answers again once they hand it back",
        )),
        SeatHolder::Person(_) => Err(Refusal::new(
            words::HELD_BY_PERSON,
            "a person has the browser (held); it answers again once they hand it back",
        )),
    }
}

/// An agent verb's first check (the old `agent_has`): the agent has the guest. While a person is awaited or
/// holds it, the verb is refused; the person who holds it is let through. An ended seat answers nothing.
fn agent_has(cx: &ActContext, seat: &SeatRow) -> Result<(), Refusal> {
    match seat.holder {
        SeatHolder::Nobody => Err(Refusal::new(
            words::SEAT_ENDED,
            "the browser seat has ended",
        )),
        _ => not_held_by_another(cx, seat),
    }
}

/// The human who calls: the proved writer of the act as the vault's own row of that person classes it. An agent
/// of the vault, a machine and a pack are none.
fn is_human(cx: &ActContext, core: &dyn CoreCalls) -> bool {
    cx.actor.kind == HolderKind::Person
        && core
            .memory()
            .writer()
            .is_none_or(|writer| writer.class == WriterClass::Human)
}

/// The proved writer of the act; where Memory names none, the actor: a person as a human, anything else as an agent.
fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let class = if cx.actor.kind == HolderKind::Person {
        WriterClass::Human
    } else {
        WriterClass::Agent
    };
    WriteContext {
        writer: core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class,
        }),
        at: cx.at,
    }
}

/// The label of a record's words, by its proved writer (the core's rule: the label follows the writer). What the
/// caller states in its own words (`stated`) is a person's statement or an agent's output; what the pack saw at
/// the page is observed by either. Any other writer (another pack's own work, a machine) brings a tool's output.
fn source_of(writer: &WriteContext, stated: bool) -> Source {
    match (writer.writer.class, stated) {
        (WriterClass::Human, true) => Source::UserStated,
        (WriterClass::Agent, true) => Source::Generated,
        (WriterClass::Human | WriterClass::Agent, false) => Source::Observed,
        _ => Source::ToolOutput,
    }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the arguments of {verb} do not read as its input form"),
        )
    })
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    })
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the pack browser has no verb, job or hook {name}"),
    )
}
