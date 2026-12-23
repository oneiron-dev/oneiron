//! The builder's own side of the vault's seats' door, and what the native parts are driven through: talk, the one
//! code-mode import a tool step makes, the live offers a pin is checked against, the step journal, and what a model
//! send asks of a limit. Every call is proved by the builder's key and judged by the Gate; nothing here decides.

use super::{attempt, speech};
use core_gate::effect::IntentKey;
use core_gate::meter;
use core_gate::types::ReadState;
use core_gate::{CallAnswer, CallId, HeldId, Receipt};
use core_line::UnitClass;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::outside::named::Frame;
use core_pack_api::rows::scope::{Moment, Place};
use host_native_tools::CallerPort;
use host_node::clock::native::{NativeState, NativeStep, Permission, Steps};
use host_node::door::{self, OwnKey};
use pack_code_mode::forms::Execute;
use pack_code_mode::verbs::EXECUTE;
use pack_model_routing::forms::{AttemptAnswered, Bind, OffersAsked, OffersShownOnRoutes};
use pack_model_routing::job_offer::{AccountTime, Catalogue, LiveFacts, OfferFacts, PlanRefusal};
use pack_notes::forms::{ListArgs, NoteSeen};
use pack_talk::forms::{
    PostArgs, Posted, ReadRoomArgs, ReadTurnArgs, RoomPage, TurnRead, TurnSeen,
};
use pack_talk::verbs as talk;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often a held ask is looked at again. A look is two calls at a door that does one act at a time, and a model takes
/// seconds to answer.
const LOOK: Duration = Duration::from_millis(250);

/// How often a held ask is waited for anew: whether its order still runs.
const ASKED_AGAIN: Duration = Duration::from_secs(1);

/// The words of the calls whose answer is only read: they may be asked again, and change nothing.
const READS: [Name; 3] = [
    pack_tasks::verbs::GET,
    pack_program::verbs::READ,
    pack_program::verbs::LANDING,
];

pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_millis() as u64)
}

fn refused(why: &str) -> Refusal {
    Refusal::new(Name::new("native.stopped"), why)
}

/// What the door told of one call.
pub(crate) enum Told {
    Answered(Box<CallAnswer>, Value),
    /// No answer, or one that is not this caller's: nobody can say what became of the call.
    Lost,
}

/// The seats' side of one vault's door, as one builder.
pub(crate) struct Seats {
    pub at: PathBuf,
    pub key: OwnKey,
    pub builder: Id,
}

impl Seats {
    /// Makes the call its caller names `name`: told again under the same name it is the same call, never another.
    pub(crate) fn call(&self, place: Place, verb: &Name, args: &[u8], name: &str) -> Told {
        let params = json!({
            "verb": verb.as_str(), "place": place, "args_raw": hex::encode(args), "call": name,
        });
        let Ok((mut reply, _)) = door::call_as(&self.at, &self.key, &params.to_string()) else {
            return Told::Lost;
        };
        if let Some(error) = reply.get("error") {
            let word = error
                .pointer("/data/word")
                .and_then(Value::as_str)
                .unwrap_or("");
            let Ok(word) = Name::parse(word) else {
                return Told::Lost;
            };
            let refusal = Refusal::new(word, error["message"].as_str().unwrap_or_default());
            return Told::Answered(
                Box::new(CallAnswer::Refused {
                    refusal,
                    receipt: None,
                }),
                Value::Null,
            );
        }
        let mut result = reply["result"].take();
        let native = result["native"].take();
        let Ok(receipt) = serde_json::from_value::<Receipt>(result["receipt"].take()) else {
            return Told::Lost;
        };
        let me = Holder::person(core_pack_api::decls::people::PersonId(self.builder));
        if receipt.actor != me
            || receipt.for_whom != me
            || receipt.verb != *verb
            || receipt.place != place
        {
            return Told::Lost;
        }
        let answer = match result["answer"].as_str() {
            Some("done") => {
                let Some(output) = result["output_raw"].as_str().and_then(hex::decode_vec) else {
                    return Told::Lost;
                };
                CallAnswer::Done { output, receipt }
            }
            Some("held") => {
                let Ok(held) = serde_json::from_value::<HeldId>(result["held"].take()) else {
                    return Told::Lost;
                };
                CallAnswer::Held { held, receipt }
            }
            _ => return Told::Lost,
        };
        Told::Answered(Box::new(answer), native)
    }

    fn read<T: DeserializeOwned>(
        &self,
        place: Place,
        verb: &Name,
        args: &impl serde::Serialize,
    ) -> Option<T> {
        let args = postcard::to_allocvec(args).ok()?;
        let Told::Answered(answer, _) = self.call(place, verb, &args, &door::fresh_name()) else {
            return None;
        };
        let CallAnswer::Done { output, .. } = *answer else {
            return None;
        };
        postcard::from_bytes(&output).ok()
    }

    /// Whether the note `word` is the last word on the wakes of `place`. `None`: the vault did not say.
    pub(crate) fn is_last_word(&self, place: Place, word: Id) -> Option<bool> {
        let last = ListArgs {
            tag: Some("wake-pause".into()),
            count: Some(1),
            ..Default::default()
        };
        let seen: Vec<NoteSeen> = self.read(place, &pack_notes::verbs::LIST, &last)?;
        Some(seen.first().is_some_and(|note| note.note == word))
    }

    /// The offers of `role` this builder is shown now, with what a pin of one takes: one snapshot of the host's.
    pub(crate) fn offers(
        &self,
        place: Place,
        role: &str,
        difficulty: &str,
        need: &str,
        max_ms: u64,
    ) -> Option<Offers> {
        let calls: Vec<Value> = door::fresh_proofs_as(&self.at, &self.key, 3)
            .ok()?
            .into_iter()
            .map(|(call, proof)| json!({"call": call, "as": proof}))
            .collect();
        // The ticket is another's: this asks about none of the builder's own, and gets the live facts.
        let none = Id::of(Purpose::new("native.offers"), &[&self.builder.to_stored()]);
        let params = json!({
            "place": place,
            "args": {"ticket": none, "lead": self.builder, "role": role, "difficulty": difficulty, "need": need, "max_ms": max_ms, "existing_only": false},
            "calls": calls,
        });
        let reply = door::ask_raw(&self.at, "detached_facts", &params.to_string()).ok()?;
        Offers::read(&reply["result"])
    }
}

type OfferWire = (
    String,
    String,
    Id,
    bool,
    Vec<String>,
    u64,
    u32,
    String,
    Option<String>,
    Option<(u64, u32, u32)>,
    u64,
);

/// The live offers and rules as the vault showed them to the builder.
pub(crate) struct Offers {
    facts: LiveFacts,
    shown: OffersShownOnRoutes,
    pins: BTreeMap<String, (String, u64, u64)>,
}

impl Offers {
    fn read(result: &Value) -> Option<Self> {
        fn raw<T: DeserializeOwned>(result: &Value, field: &str) -> Option<T> {
            let bytes = hex::decode_vec(result[field].as_str()?)?;
            match postcard::take_from_bytes(&bytes).ok()? {
                (value, []) => Some(value),
                _ => None,
            }
        }
        let id = |field: &str| Id::from_stored(&hex::decode_vec(result[field].as_str()?)?);
        (result["status"] == "facts").then_some(())?;
        let offers: Vec<OfferWire> = raw(result, "offers_raw")?;
        let offers = offers
            .into_iter()
            .map(
                |(
                    name,
                    account,
                    revision,
                    gate_open,
                    allowed_needs,
                    quota_left,
                    model_room,
                    family,
                    reviewer,
                    time,
                    cost_micro_usd,
                )| {
                    let subscription =
                        time.map(|(seconds_left, in_use, concurrent_cap)| AccountTime {
                            seconds_left,
                            in_use,
                            concurrent_cap,
                        });
                    (
                        name,
                        OfferFacts {
                            account,
                            revision,
                            gate_open,
                            allowed_needs,
                            quota_left,
                            model_room,
                            family,
                            reviewer,
                            subscription,
                            cost_micro_usd,
                        },
                    )
                },
            )
            .collect();
        Some(Self {
            facts: LiveFacts {
                at: Moment(result["at"].as_u64()?),
                person: id("person")?,
                roles: raw::<SettingValue>(result, "roles_raw")?,
                rule_revision: id("rule_revision")?,
                total_room: 16,
                reviewers: BTreeMap::new(),
                offers,
            },
            shown: raw(result, "shown_raw")?,
            pins: serde_json::from_value(result["pins"].clone()).ok()?,
        })
    }

    /// The models of the offers the builder may use now.
    pub(crate) fn models(&self) -> Vec<String> {
        self.shown
            .offers
            .able
            .iter()
            .map(|offer| offer.model.clone())
            .collect()
    }

    /// The far side's name of the offer's model, the tokens its window takes and the most it answers with.
    pub(crate) fn pin(&self, offer: &str) -> Option<&(String, u64, u64)> {
        self.pins.get(offer)
    }
}

impl Catalogue for Offers {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        Ok(self.facts.clone())
    }

    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        match &asked.bind {
            Bind::Role(role) if *role == self.shown.offers.role => Ok(self.shown.clone()),
            _ => Err(PlanRefusal::NoAnswer),
        }
    }
}

/// The builder's talk: a post is the one call its caller named, and never told under another name.
pub(crate) struct Speaker<'a> {
    pub seats: &'a Seats,
    pub name: String,
    /// The receipt of the post, once the vault took it.
    pub posted: Option<Receipt>,
}

impl speech::Talk for Speaker<'_> {
    fn read(&mut self, place: Place, args: ReadTurnArgs) -> Option<(TurnSeen, Option<Id>)> {
        let page = ReadRoomArgs {
            room: args.room,
            after: None,
            rows: Some(1),
            order: Default::default(),
            limit: None,
        };
        let read: TurnRead = self.seats.read(place, &talk::READ_TURN, &args)?;
        let room: RoomPage = self.seats.read(place, &talk::READ_ROOM, &page)?;
        Some((read.turn?, room.head))
    }

    fn post(&mut self, call: CallId, place: Place, args: PostArgs) -> Option<Posted> {
        (call == CallId::of(&[self.name.as_bytes()])).then_some(())?;
        let args = postcard::to_allocvec(&args).ok()?;
        let Told::Answered(answer, _) = self.seats.call(place, &talk::TURN_POST, &args, &self.name)
        else {
            return None;
        };
        let CallAnswer::Done { output, receipt } = *answer else {
            return None;
        };
        (receipt.call == call).then_some(())?;
        self.posted = Some(receipt);
        postcard::from_bytes(&output).ok()
    }
}

/// The turn's steps in the clock's own journal: each intent before its effect, each observation after it.
pub(crate) struct Journal {
    steps: Steps,
    /// What every step of this turn says alike; the try is known once the vault gave it.
    pub(crate) about: NativeStep,
    ordinal: u64,
    after: Option<String>,
    reads: u64,
}

impl Journal {
    pub(crate) fn new(steps: Steps, about: NativeStep) -> Self {
        Self {
            steps,
            about,
            ordinal: 0,
            after: None,
            reads: 0,
        }
    }

    /// The number the next step takes.
    pub(crate) fn next(&self) -> u64 {
        self.ordinal + 1
    }

    /// Writes the intent of one step. `None`: it is not this turn's to make, and nothing may be done.
    pub(crate) fn begin(
        &mut self,
        operation: &str,
        tool: Option<&Name>,
        input: &[u8],
        call: &str,
    ) -> Option<NativeStep> {
        let step = NativeStep {
            ordinal: self.next(),
            operation: operation.into(),
            tool: tool.map(|tool| tool.as_str().into()),
            input: file_hash(input),
            call: call.into(),
            after: self.after.clone(),
            ..self.about.clone()
        };
        self.steps.begin(&step).then_some(())?;
        self.ordinal += 1;
        Some(step)
    }

    fn next_after(step: &NativeStep, effect: &str) -> String {
        format!("{}:{effect}", step.ordinal)
    }

    /// The step took effect (or was refused, which is an answer too): the next step follows it.
    pub(crate) fn applied(&mut self, step: &NativeStep, effect: &str) -> bool {
        let next = Self::next_after(step, effect);
        self.after = Some(next.clone());
        self.steps.end(
            step,
            NativeState::Applied {
                effect: effect.into(),
                next,
            },
        )
    }

    /// The step waits and will not be waited for: nobody makes it again.
    pub(crate) fn held(&mut self, step: &NativeStep, hold: &str) -> bool {
        let next = Self::next_after(step, hold);
        self.steps.end(
            step,
            NativeState::Held {
                hold: hold.into(),
                next,
            },
        )
    }

    pub(crate) fn complete(&mut self, step: &NativeStep, receipt: &str) -> bool {
        self.steps.end(
            step,
            NativeState::Complete {
                receipt: receipt.into(),
            },
        )
    }
}

/// The builder's code mode: each program is one step of the journal and makes the one import it names.
pub(crate) struct Hands<'a> {
    pub seats: &'a Seats,
    pub journal: &'a mut Journal,
    pub permission: &'a Permission,
    /// Actor, version, try, route and brief, proved again before an effect.
    pub proved: &'a mut dyn FnMut() -> bool,
}

impl CallerPort for Hands<'_> {
    fn call_verb(&mut self, name: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        let program: Execute = pack_code_mode::forms::read(&args)
            .ok_or_else(|| refused("the tool's program does not read"))?;
        let ([import], true) = (&program.imports[..], name == EXECUTE) else {
            return Err(refused("a tool step is one program with one import"));
        };
        let reads = READS.contains(import);
        if !self.permission.is_live() || (!reads && !(self.proved)()) {
            return Err(refused("the turn's permission ended before the effect"));
        }
        // An effect is one step under one name; a read may be asked again, so each is numbered.
        self.journal.reads += u64::from(reads);
        let operation = if reads {
            format!("read.{}", self.journal.reads)
        } else {
            "tool".to_string()
        };
        let call = format!(
            "native/{}/{}",
            self.journal.about.session,
            self.journal.next()
        );
        let step = self
            .journal
            .begin(&operation, Some(import), &args, &call)
            .ok_or_else(|| refused("the step is not this turn's to make"))?;
        let Told::Answered(answer, _) = self.seats.call(place, &EXECUTE, &args, &call) else {
            // Its step stays open: whoever comes next finds an effect nobody can tell of, and repeats nothing.
            return Err(refused("no answer came for the step"));
        };
        let (kept, told) = match *answer {
            CallAnswer::Done { output, receipt } => (
                self.journal.applied(&step, &receipt.id.0.to_hex()),
                Ok(output),
            ),
            CallAnswer::Refused { refusal, .. } => (
                self.journal
                    .applied(&step, &format!("refused:{}", refusal.word.as_str())),
                Err(refusal),
            ),
            CallAnswer::Held { held, .. } => (
                self.journal.held(&step, &held.0.to_hex()),
                Err(refused("the step waits for an answer")),
            ),
        };
        if !kept {
            return Err(refused("what became of the step was not kept"));
        }
        told
    }

    fn now(&self) -> Moment {
        Moment(unix_ms())
    }
}

/// What one ask of the model came to.
pub(crate) enum Asked {
    Answered(Box<attempt::Delivered>),
    /// The permission or the order ended while it waited: the hold it waits under.
    Stopped(String),
    /// It was refused, ended without an answer, or nobody can tell: it is not asked again.
    Failed(String),
}

/// The name the door reads the attempt's own id from.
pub(crate) fn name_of(step: &attempt::Step) -> String {
    format!(
        "native.attempt:{}:{}:{}:{}:{}",
        step.session.to_hex(),
        step.turn.to_hex(),
        step.ordinal,
        step.operation,
        step.digest.to_hex()
    )
}

/// Asks the pinned model once and waits for that ask alone, under its first name and bytes, while the permission lives
/// and the order `runs`.
pub(crate) fn ask(
    seats: &Seats,
    place: Place,
    pin: &attempt::Pin,
    step: &attempt::Step,
    permission: &Permission,
    runs: &dyn Fn() -> bool,
) -> Asked {
    let name = name_of(step);
    let mut state = attempt::State::default();
    let mut told = Told::Lost;
    let mut kept: Option<Vec<u8>> = None;
    // The attempt frames its question; the door frames the same arguments again.
    let tell =
        |_: CallId, verb: Name, bytes: Vec<u8>, kept: &mut Option<Vec<u8>>, told: &mut Told| {
            let lost = || CallAnswer::Refused {
                refusal: refused("no answer came for the ask"),
                receipt: None,
            };
            let Ok(input) = postcard::from_bytes::<ActInput>(&bytes) else {
                return lost();
            };
            *told = seats.call(place, &verb, &input.args, &name);
            *kept = Some(input.args);
            match told {
                Told::Answered(answer, _) => (**answer).clone(),
                Told::Lost => lost(),
            }
        };
    attempt::drive(
        &mut state,
        pin,
        step,
        |call, verb, bytes| tell(call, verb, bytes, &mut kept, &mut told),
        attempt::Evidence::Waiting,
    );
    let why = |told: &Told| match told {
        Told::Answered(answer, _) => match &**answer {
            CallAnswer::Refused { refusal, .. } => {
                format!("{}: {}", refusal.word.as_str(), refusal.why)
            }
            CallAnswer::Done { .. } => "the ask ended with no answer to hand over".to_string(),
            CallAnswer::Held { .. } => "the ask waits for something else than its send".to_string(),
        },
        Told::Lost => "no answer came for the ask".to_string(),
    };
    let mut proved = Instant::now();
    loop {
        let attempt::State::Held(_, _, _, wait, first) = &state else {
            return Asked::Failed(why(&told));
        };
        let due = proved.elapsed() >= ASKED_AGAIN;
        if !permission.is_live() || (due && !runs()) {
            return Asked::Stopped(wait.0.to_hex());
        }
        if due {
            proved = Instant::now();
        }
        std::thread::sleep(LOOK);
        let Some(args) = kept.clone() else {
            return Asked::Failed(why(&told));
        };
        let seen = seats.call(
            place,
            &pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT,
            &args,
            &name,
        );
        let Told::Answered(answer, native) = &seen else {
            // The same call told again later is the same call: a lost look says nothing of the ask.
            continue;
        };
        match &**answer {
            // This look is the attempt's own wait seen again. Asking once more to say so could be told the answer,
            // which is handed over one time only.
            CallAnswer::Held { held, receipt } => {
                let same = held == wait && receipt == first;
                let fill = serde_json::from_value::<CallId>(native["fill"].clone());
                let other = fill.is_ok_and(|fill| {
                    !matches!(
                        attempt::Evidence::observing(&state, fill),
                        attempt::Evidence::Waiting
                    )
                });
                if !same || other {
                    return Asked::Failed(why(&seen));
                }
            }
            CallAnswer::Done { .. } => {
                let made = serde_json::from_value::<Receipt>(native["made"].clone()).ok();
                let output = native["output_raw"].as_str().and_then(hex::decode_vec);
                let output =
                    output.and_then(|bytes| postcard::from_bytes::<AttemptAnswered>(&bytes).ok());
                let evidence = attempt::Evidence::End(made, output);
                let delivered = attempt::drive(
                    &mut state,
                    pin,
                    step,
                    |call, verb, bytes| tell(call, verb, bytes, &mut kept, &mut told),
                    evidence,
                );
                return delivered.map_or_else(
                    || Asked::Failed(why(&seen)),
                    |delivered| Asked::Answered(Box::new(delivered)),
                );
            }
            CallAnswer::Refused { .. } => return Asked::Failed(why(&seen)),
        }
    }
}

/// What a native builder's send asks of a limit. The line is the open one, issued on this machine and no money, whose
/// payer, unit and provider a signed limit names: such a send takes one of its unit. Where no signed limit names any
/// of them the send asks for nothing of the line and only its record is kept. The Gate judges both.
pub fn quote(
    read: &ReadState,
    call: CallId,
    person: Id,
    place: Place,
    request: &[u8],
) -> Result<meter::Quote, Refusal> {
    use core_pack_api::rows::store::View;
    use pack_budget_presets::policy::{Class, Entry};
    let none = |why: &str| Refusal::new(core_gate::words::NOT_AVAILABLE_HERE, why.to_string());
    let frame = Frame::read(request)?;
    let view: &dyn View = &read.snapshot;
    // The newest signed words of each source stand for it.
    let signed: BTreeMap<_, _> = view
        .scan(&pack_budget_presets::kinds::TABLE_LIMITS, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<Entry>().ok())
        .map(|entry| (entry.change.source.clone(), entry.change.limits))
        .collect();
    let limits: Vec<_> = signed.into_values().flatten().collect();
    let lines: Vec<core_line::LineRow> = view
        .scan(&core_line::TABLE_LINE, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read())
        .filter(|line: &core_line::LineRow| {
            line.unit.class != UnitClass::Cash
                && line.issuer.0 == read.machine
                && line.place == place
        })
        .collect();
    let class = |class| match class {
        UnitClass::Credit => Class::Credit,
        UnitClass::ComputeSeconds => Class::ComputeSeconds,
        UnitClass::Cash => Class::Cash,
    };
    let covered = lines.iter().find(|line| {
        limits.iter().any(|limit| {
            let named = &limit.scope.line;
            named.provider == frame.name
                && named.payer == line.payer
                && named.class == class(line.unit.class)
                && named.unit == line.unit.name
        })
    });
    let line = covered
        .or_else(|| lines.first())
        .ok_or_else(|| none("no open line of this machine takes the send"))?;
    let key = IntentKey { call, number: 0 };
    Ok(meter::Quote {
        request: core_line::IssuerRequest {
            issuer: line.issuer,
            generation: line.generation,
            hold: core_line::HoldRequest {
                line: line.line,
                amount: u64::from(covered.is_some()),
                unit: line.unit.clone(),
                held_for: core_line::HeldFor::Act(call.0),
            },
        },
        effect: key.sent_under(),
        client: line.issuer,
        person,
        provider: frame.name,
        account: frame
            .request
            .login
            .map_or_else(|| "local".into(), |login| login.account.to_hex()),
        parents: vec![],
        mode: meter::Mode::Measured,
        quantum_ms: 1,
        units: 1,
        restrictions: vec![],
    })
}
